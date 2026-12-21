//! Connects to an Android device over USB without ADB, using the Android Open Accessory (AOA)
//! protocol.
//!
//! The host asks the device to switch to accessory mode, claims the bulk endpoints it then
//! exposes and carries every TCP connection the companion app makes to its own loopback ports
//! across them. This is what `adb reverse` does, so the rest of the stream (video, input) works
//! the same either way and the device does not need USB debugging.
//!
//! The USB device is driven through usbfs directly, which keeps the transport free of extra
//! dependencies. The app side of the pipe is `UsbAccessoryBridge.kt`.

use crate::daemon::DaemonError;
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Key identifying a device reached over USB rather than ADB.
pub const SERIAL_PREFIX: &str = "usb:";

/// Strings the host announces when switching a device to accessory mode. The app's accessory
/// filter (`accessory_filter.xml`) must match the first three.
const AOA_MANUFACTURER: &str = "Nib";
const AOA_MODEL: &str = "Nib";
const AOA_DESCRIPTION: &str = "Nib second display";
const AOA_VERSION: &str = "1";
const AOA_URI: &str = "https://github.com/vicajilau/nib";

const AOA_GET_PROTOCOL: u8 = 51;
const AOA_SEND_STRING: u8 = 52;
const AOA_START: u8 = 53;

const GOOGLE_VENDOR: u16 = 0x18d1;
/// Product ids a device shows while in accessory mode (with and without ADB alongside).
const ACCESSORY_PRODUCTS: [u16; 4] = [0x2d00, 0x2d01, 0x2d04, 0x2d05];

/// Vendors whose devices are probed for accessory support. A device in the middle of switching
/// to accessory mode shows up under Google's id regardless of its maker.
const ANDROID_VENDORS: [u16; 27] = [
    0x18d1, 0x04e8, 0x2717, 0x22b8, 0x12d1, 0x0bb4, 0x1004, 0x0fce, 0x2a70, 0x22d9, 0x2d95, 0x05c6,
    0x19d2, 0x0502, 0x0b05, 0x17ef, 0x1bbb, 0x1949, 0x054c, 0x0489, 0x413c, 0x1782, 0x2ae5, 0x2916,
    0x0e8d, 0x1ebf, 0x0471,
];

/// Largest transfer handed to usbfs in one go.
const CHUNK: usize = 16 * 1024;
const MAX_PAYLOAD: usize = 1 << 20;

/// An Android device found on the USB bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDevice {
    /// Directory name under `/sys/bus/usb/devices`, e.g. `1-5`. It identifies the port the
    /// device is plugged into and stays the same when the device re-enumerates.
    pub port: String,
    pub vendor: u16,
    pub product: u16,
    pub serial: String,
    pub name: String,
}

impl UsbDevice {
    /// The identifier the rest of the app uses for this device.
    pub fn key(&self) -> String {
        let id = if self.serial.is_empty() {
            &self.port
        } else {
            &self.serial
        };
        format!("{SERIAL_PREFIX}{id}")
    }

    fn is_in_accessory_mode(&self) -> bool {
        self.vendor == GOOGLE_VENDOR && ACCESSORY_PRODUCTS.contains(&self.product)
    }

    fn node(&self) -> Option<PathBuf> {
        let dir = Path::new("/sys/bus/usb/devices").join(&self.port);
        let bus: u32 = read_sysfs(&dir.join("busnum"))?.parse().ok()?;
        let dev: u32 = read_sysfs(&dir.join("devnum"))?.parse().ok()?;
        Some(PathBuf::from(format!("/dev/bus/usb/{bus:03}/{dev:03}")))
    }
}

fn read_sysfs(path: &Path) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_string())
}

/// Android devices currently on the bus.
pub fn list_devices() -> Vec<UsbDevice> {
    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let id = |file: &str| u16::from_str_radix(&read_sysfs(&dir.join(file))?, 16).ok();
        let (Some(vendor), Some(product)) = (id("idVendor"), id("idProduct")) else {
            continue;
        };
        if !ANDROID_VENDORS.contains(&vendor) {
            continue;
        }
        let name = ["product", "manufacturer"]
            .iter()
            .find_map(|f| read_sysfs(&dir.join(f)).filter(|s| !s.is_empty()))
            .unwrap_or_default();
        devices.push(UsbDevice {
            port: entry.file_name().to_string_lossy().into_owned(),
            vendor,
            product,
            serial: read_sysfs(&dir.join("serial")).unwrap_or_default(),
            name,
        });
    }
    devices
}

/// Keys of devices that are in the middle of switching to accessory mode. They drop off the bus
/// for a moment while they do, which must not look like unplugging them.
static SWITCHING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Devices to keep listing although they aren't on the bus right now.
pub fn switching() -> Vec<String> {
    SWITCHING.lock().unwrap().clone()
}

/// Marks a device as switching for as long as it lives.
struct SwitchGuard(String);

impl SwitchGuard {
    fn new(key: String) -> Self {
        SWITCHING.lock().unwrap().push(key.clone());
        Self(key)
    }
}

impl Drop for SwitchGuard {
    fn drop(&mut self) {
        SWITCHING.lock().unwrap().retain(|k| *k != self.0);
    }
}

/// Looks a device up by the key `UsbDevice::key` gave it.
pub fn find_device(key: &str) -> Option<UsbDevice> {
    list_devices().into_iter().find(|d| d.key() == key)
}

// --- usbfs --------------------------------------------------------------------------------

#[repr(C)]
struct CtrlTransfer {
    request_type: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
    timeout: u32,
    data: *mut c_void,
}

#[repr(C)]
struct BulkTransfer {
    endpoint: u32,
    length: u32,
    timeout: u32,
    data: *mut c_void,
}

#[repr(C)]
struct Urb {
    kind: u8,
    endpoint: u8,
    status: i32,
    flags: u32,
    buffer: *mut c_void,
    buffer_length: i32,
    actual_length: i32,
    start_frame: i32,
    stream_or_packets: u32,
    error_count: i32,
    signr: u32,
    usercontext: *mut c_void,
}

const URB_TYPE_BULK: u8 = 3;

const fn ioc(direction: u32, nr: u32, size: usize) -> libc::c_ulong {
    ((direction << 30) | ((size as u32) << 16) | ((b'U' as u32) << 8) | nr) as libc::c_ulong
}
const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;
const USBDEVFS_CONTROL: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, 0, size_of::<CtrlTransfer>());
const USBDEVFS_BULK: libc::c_ulong = ioc(IOC_READ | IOC_WRITE, 2, size_of::<BulkTransfer>());
const USBDEVFS_SUBMITURB: libc::c_ulong = ioc(IOC_READ, 10, size_of::<Urb>());
const USBDEVFS_DISCARDURB: libc::c_ulong = ioc(0, 11, 0);
const USBDEVFS_REAPURBNDELAY: libc::c_ulong = ioc(IOC_WRITE, 13, size_of::<*mut Urb>());
const USBDEVFS_RESET: libc::c_ulong = ioc(0, 20, 0);
const USBDEVFS_CLAIMINTERFACE: libc::c_ulong = ioc(IOC_READ, 15, size_of::<u32>());

fn open_node(path: &Path) -> Result<File, DaemonError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| {
            let hint = if e.kind() == std::io::ErrorKind::PermissionDenied {
                ". Install Nib's udev rule (data/udev/70-nib-usb.rules) so your user can use it"
            } else {
                ""
            };
            DaemonError::other(format!(
                "Couldn't open the USB device {}: {e}{hint}",
                path.display()
            ))
        })
}

fn control(
    file: &File,
    request_type: u8,
    request: u8,
    index: u16,
    data: &mut [u8],
) -> std::io::Result<usize> {
    let mut transfer = CtrlTransfer {
        request_type,
        request,
        value: 0,
        index,
        length: data.len() as u16,
        timeout: 2000,
        data: data.as_mut_ptr().cast(),
    };
    // SAFETY: `transfer` and the buffer it points to outlive the call, and the request code and
    // structure match usbfs's `usbdevfs_ctrltransfer`.
    let n = unsafe { libc::ioctl(file.as_raw_fd(), USBDEVFS_CONTROL, &mut transfer) };
    if n < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

/// Resets a device's USB connection. A device in accessory mode goes back to its normal mode
/// and, the next time it is switched, Android tells the app about it again.
fn reset(device: &UsbDevice) {
    let Some(node) = device.node() else {
        return;
    };
    if let Ok(file) = open_node(&node) {
        // SAFETY: USBDEVFS_RESET takes no argument.
        unsafe { libc::ioctl(file.as_raw_fd(), USBDEVFS_RESET) };
    }
}

/// Waits until the device on `port` is back on the bus and no longer in accessory mode.
fn wait_for_normal_mode(port: &str) -> Option<UsbDevice> {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(200));
        let found = list_devices().into_iter().find(|d| d.port == port);
        if let Some(device) = found.filter(|d| !d.is_in_accessory_mode()) {
            return Some(device);
        }
    }
    None
}

/// Asks the device to switch to accessory mode, then waits for it to show up again.
fn enter_accessory_mode(device: &UsbDevice) -> Result<UsbDevice, DaemonError> {
    let _switching = SwitchGuard::new(device.key());
    let node = device
        .node()
        .ok_or_else(|| DaemonError::other("The USB device disappeared"))?;
    {
        let file = open_node(&node)?;
        let mut version = [0u8; 2];
        control(&file, 0xC0, AOA_GET_PROTOCOL, 0, &mut version)
            .map_err(|e| DaemonError::other(format!("The device doesn't answer: {e}")))?;
        if u16::from_le_bytes(version) < 1 {
            return Err(DaemonError::other(
                "The device doesn't support accessory mode",
            ));
        }
        let serial = device.key();
        let strings = [
            AOA_MANUFACTURER,
            AOA_MODEL,
            AOA_DESCRIPTION,
            AOA_VERSION,
            AOA_URI,
            &serial,
        ];
        for (index, text) in strings.iter().enumerate() {
            let mut bytes = text.as_bytes().to_vec();
            bytes.push(0);
            control(&file, 0x40, AOA_SEND_STRING, index as u16, &mut bytes)
                .map_err(|e| DaemonError::other(format!("Couldn't describe Nib: {e}")))?;
        }
        control(&file, 0x40, AOA_START, 0, &mut [])
            .map_err(|e| DaemonError::other(format!("Couldn't start accessory mode: {e}")))?;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(150));
        if let Some(found) = list_devices()
            .into_iter()
            .find(|d| d.port == device.port && d.is_in_accessory_mode())
        {
            return Ok(found);
        }
    }
    Err(DaemonError::other(
        "The device didn't switch to accessory mode",
    ))
}

/// Bulk endpoints of the interface that carries the accessory pipe.
#[derive(Debug, PartialEq, Eq)]
struct Pipe {
    interface: u8,
    endpoint_in: u8,
    endpoint_out: u8,
}

/// Finds the accessory interface in a raw configuration descriptor. The ADB interface that
/// can sit alongside it also has bulk endpoints, so it is skipped by its class codes.
fn find_pipe(descriptors: &[u8]) -> Option<Pipe> {
    let mut interface: Option<(u8, bool)> = None; // (number, is the ADB interface)
    let (mut ep_in, mut ep_out) = (None, None);
    let mut found = Vec::new();
    let mut finish = |interface: Option<(u8, bool)>,
                      ep_in: &mut Option<u8>,
                      ep_out: &mut Option<u8>| {
        if let (Some((number, false)), Some(i), Some(o)) = (interface, ep_in.take(), ep_out.take())
        {
            found.push(Pipe {
                interface: number,
                endpoint_in: i,
                endpoint_out: o,
            });
        }
        *ep_in = None;
        *ep_out = None;
    };
    let mut at = 0;
    while at + 2 <= descriptors.len() {
        let len = descriptors[at] as usize;
        if len < 2 || at + len > descriptors.len() {
            break;
        }
        let body = &descriptors[at..at + len];
        match body[1] {
            4 if len >= 9 => {
                finish(interface, &mut ep_in, &mut ep_out);
                let is_adb = body[5] == 0xff && body[6] == 0x42;
                interface = Some((body[2], is_adb));
            }
            5 if len >= 7 && body[3] & 3 == 2 => {
                if body[2] & 0x80 != 0 {
                    ep_in.get_or_insert(body[2]);
                } else {
                    ep_out.get_or_insert(body[2]);
                }
            }
            _ => {}
        }
        at += len;
    }
    finish(interface, &mut ep_in, &mut ep_out);
    found.into_iter().next()
}

/// An open accessory pipe: bulk transfers to and from the device.
struct Accessory {
    file: File,
    pipe: Pipe,
}

impl Accessory {
    fn open(device: &UsbDevice) -> Result<Self, DaemonError> {
        let dir = Path::new("/sys/bus/usb/devices").join(&device.port);
        let descriptors = fs::read(dir.join("descriptors"))
            .map_err(|e| DaemonError::other(format!("Couldn't read the USB descriptors: {e}")))?;
        let pipe = find_pipe(&descriptors)
            .ok_or_else(|| DaemonError::other("The device exposes no accessory pipe"))?;
        let node = device
            .node()
            .ok_or_else(|| DaemonError::other("The USB device disappeared"))?;
        let file = open_node(&node)?;
        let mut interface = pipe.interface as u32;
        // SAFETY: the argument is a pointer to a u32, as USBDEVFS_CLAIMINTERFACE expects.
        if unsafe { libc::ioctl(file.as_raw_fd(), USBDEVFS_CLAIMINTERFACE, &mut interface) } < 0 {
            return Err(DaemonError::other(format!(
                "Couldn't claim the USB interface: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(Self { file, pipe })
    }

    fn write_all(&self, data: &[u8]) -> std::io::Result<()> {
        for chunk in data.chunks(CHUNK) {
            let mut sent = 0;
            while sent < chunk.len() {
                let rest = &chunk[sent..];
                let mut transfer = BulkTransfer {
                    endpoint: self.pipe.endpoint_out as u32,
                    length: rest.len() as u32,
                    timeout: 10_000,
                    data: rest.as_ptr() as *mut c_void,
                };
                // SAFETY: the buffer outlives the call and the structure matches
                // `usbdevfs_bulktransfer`. The kernel only reads from it for an OUT endpoint.
                let n = unsafe { libc::ioctl(self.file.as_raw_fd(), USBDEVFS_BULK, &mut transfer) };
                if n < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                sent += n as usize;
            }
        }
        Ok(())
    }

    /// Reads until `stop` is set or the device goes away, passing each transfer on. Uses an
    /// asynchronous transfer so that waiting never loses data, as a timed-out blocking read can.
    fn read_loop(&self, stop: &AtomicBool, mut on_data: impl FnMut(&[u8])) -> std::io::Result<()> {
        let mut buffer = vec![0u8; CHUNK];
        while !stop.load(Ordering::Relaxed) {
            let mut urb = Urb {
                kind: URB_TYPE_BULK,
                endpoint: self.pipe.endpoint_in,
                status: 0,
                flags: 0,
                buffer: buffer.as_mut_ptr().cast(),
                buffer_length: buffer.len() as i32,
                actual_length: 0,
                start_frame: 0,
                stream_or_packets: 0,
                error_count: 0,
                signr: 0,
                usercontext: std::ptr::null_mut(),
            };
            let fd = self.file.as_raw_fd();
            // SAFETY: `urb` and `buffer` stay alive until the transfer is reaped or discarded
            // below, and the structure matches `usbdevfs_urb`.
            if unsafe { libc::ioctl(fd, USBDEVFS_SUBMITURB, &mut urb) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
            let mut finished = false;
            while !finished {
                let mut poll = libc::pollfd {
                    fd,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                // SAFETY: `poll` is a valid pollfd and the count matches.
                unsafe { libc::poll(&mut poll, 1, 200) };
                if poll.revents & libc::POLLERR != 0 {
                    return Err(std::io::Error::other("the USB device went away"));
                }
                if poll.revents & libc::POLLOUT != 0 {
                    let mut done: *mut Urb = std::ptr::null_mut();
                    // SAFETY: the argument is a pointer to a pointer, as the request expects.
                    if unsafe { libc::ioctl(fd, USBDEVFS_REAPURBNDELAY, &mut done) } >= 0 {
                        finished = true;
                    }
                } else if stop.load(Ordering::Relaxed) {
                    // SAFETY: `urb` is the transfer submitted above.
                    unsafe { libc::ioctl(fd, USBDEVFS_DISCARDURB, &mut urb) };
                    let mut done: *mut Urb = std::ptr::null_mut();
                    // SAFETY: as above. Reaping the cancelled transfer frees the buffer for us.
                    unsafe { libc::ioctl(fd, USBDEVFS_REAPURBNDELAY, &mut done) };
                    return Ok(());
                }
            }
            if urb.status != 0 {
                return Err(std::io::Error::from_raw_os_error(-urb.status));
            }
            on_data(&buffer[..urb.actual_length.max(0) as usize]);
        }
        Ok(())
    }
}

// --- framing ------------------------------------------------------------------------------

/// What one end tells the other, in order, on the single pipe all connections share.
#[derive(Debug, PartialEq, Eq)]
enum Frame {
    /// Device to host, once: what the host needs to know about the device (`key=value` lines).
    Hello(Vec<u8>),
    /// Device to host: a connection was accepted on one of the app's ports.
    Open {
        channel: u32,
        port: u16,
    },
    Data {
        channel: u32,
        payload: Vec<u8>,
    },
    Close {
        channel: u32,
    },
}

const HEADER: usize = 9;

fn encode(frame: &Frame) -> Vec<u8> {
    let (kind, channel, payload): (u8, u32, Vec<u8>) = match frame {
        Frame::Hello(p) => (1, 0, p.clone()),
        Frame::Open { channel, port } => (2, *channel, port.to_le_bytes().to_vec()),
        Frame::Data { channel, payload } => (3, *channel, payload.clone()),
        Frame::Close { channel } => (4, *channel, Vec::new()),
    };
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.push(kind);
    out.extend_from_slice(&channel.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

/// Reassembles frames from the arbitrary pieces a USB transfer delivers.
#[derive(Default)]
struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    /// Adds received bytes and returns every frame now complete, or `None` if the stream is
    /// malformed.
    fn push(&mut self, bytes: &[u8]) -> Option<Vec<Frame>> {
        self.pending.extend_from_slice(bytes);
        let mut frames = Vec::new();
        let mut at = 0;
        while self.pending.len() - at >= HEADER {
            let header = &self.pending[at..at + HEADER];
            let channel = u32::from_le_bytes(header[1..5].try_into().ok()?);
            let len = u32::from_le_bytes(header[5..9].try_into().ok()?) as usize;
            if len > MAX_PAYLOAD {
                return None;
            }
            if self.pending.len() - at < HEADER + len {
                break;
            }
            let payload = self.pending[at + HEADER..at + HEADER + len].to_vec();
            frames.push(match header[0] {
                1 => Frame::Hello(payload),
                2 => Frame::Open {
                    channel,
                    port: u16::from_le_bytes(payload.get(..2)?.try_into().ok()?),
                },
                3 => Frame::Data { channel, payload },
                4 => Frame::Close { channel },
                _ => return None,
            });
            at += HEADER + len;
        }
        self.pending.drain(..at);
        Some(frames)
    }
}

/// What the app reports about its device when the pipe opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceHello {
    pub name: String,
    pub is_tablet: bool,
    pub width: u32,
    pub height: u32,
}

fn parse_hello(payload: &[u8]) -> Option<DeviceHello> {
    let text = String::from_utf8_lossy(payload);
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    let (width, height) = (
        value("width")?.parse().ok()?,
        value("height")?.parse().ok()?,
    );
    Some(DeviceHello {
        name: value("name").unwrap_or_default().to_string(),
        is_tablet: value("tablet") == Some("1"),
        width,
        height,
    })
}

// --- bridge -------------------------------------------------------------------------------

type Channels = Arc<Mutex<HashMap<u32, TcpStream>>>;

/// Carries the app's loopback connections to this computer's own ports, for as long as the
/// device stays plugged in.
pub struct UsbBridge {
    /// Port the device is plugged into, to put it back in its normal mode when done.
    port: String,
    stop: Arc<AtomicBool>,
    channels: Channels,
    threads: Vec<JoinHandle<()>>,
}

impl UsbBridge {
    /// Switches the device to accessory mode if needed and opens the pipe, then waits for the
    /// app to introduce its device. `ports` maps each of the app's ports to the local one that
    /// serves it. The first time, the app has to be accepted on the device, so this waits.
    pub fn connect(
        key: &str,
        ports: HashMap<u16, u16>,
    ) -> Result<(Self, DeviceHello), DaemonError> {
        let device = find_device(key)
            .ok_or_else(|| DaemonError::other("The device isn't connected over USB"))?;
        // Always start from the normal mode: a device left in accessory mode by an earlier
        // session wouldn't tell its app that the accessory is there again.
        let switching = SwitchGuard::new(device.key());
        let device = if device.is_in_accessory_mode() {
            reset(&device);
            wait_for_normal_mode(&device.port)
                .ok_or_else(|| DaemonError::other("The device didn't leave accessory mode"))?
        } else {
            device
        };
        let device = enter_accessory_mode(&device)?;
        drop(switching);
        let port = device.port.clone();
        let accessory = Arc::new(Accessory::open(&device)?);

        let stop = Arc::new(AtomicBool::new(false));
        let channels: Channels = Arc::default();
        let (frames_tx, frames_rx) = mpsc::channel::<Vec<u8>>();
        let (hello_tx, hello_rx) = mpsc::channel::<DeviceHello>();
        let mut threads = Vec::new();

        let writer = accessory.clone();
        let writer_stop = stop.clone();
        threads.push(thread::spawn(move || {
            for bytes in frames_rx {
                if writer.write_all(&bytes).is_err() {
                    writer_stop.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }));

        let reader = accessory;
        let reader_stop = stop.clone();
        let reader_channels = channels.clone();
        threads.push(thread::spawn(move || {
            let mut decoder = Decoder::default();
            let mut readers: Vec<JoinHandle<()>> = Vec::new();
            let result = reader.read_loop(&reader_stop, |bytes| {
                let Some(frames) = decoder.push(bytes) else {
                    tracing::error!("Malformed data from the device; closing the USB link");
                    reader_stop.store(true, Ordering::Relaxed);
                    return;
                };
                for frame in frames {
                    match frame {
                        Frame::Hello(payload) => {
                            if let Some(hello) = parse_hello(&payload) {
                                let _ = hello_tx.send(hello);
                            }
                        }
                        Frame::Open { channel, port } => {
                            let target = ports.get(&port).copied();
                            let stream =
                                target.and_then(|p| TcpStream::connect(("127.0.0.1", p)).ok());
                            let Some(stream) = stream else {
                                let _ = frames_tx.send(encode(&Frame::Close { channel }));
                                continue;
                            };
                            let _ = stream.set_nodelay(true);
                            let Ok(mut input) = stream.try_clone() else {
                                continue;
                            };
                            reader_channels.lock().unwrap().insert(channel, stream);
                            let tx = frames_tx.clone();
                            let table = reader_channels.clone();
                            readers.push(thread::spawn(move || {
                                let mut buf = vec![0u8; CHUNK - HEADER];
                                while let Ok(n) = input.read(&mut buf) {
                                    if n == 0 {
                                        break;
                                    }
                                    let data = Frame::Data {
                                        channel,
                                        payload: buf[..n].to_vec(),
                                    };
                                    if tx.send(encode(&data)).is_err() {
                                        return;
                                    }
                                }
                                if table.lock().unwrap().remove(&channel).is_some() {
                                    let _ = tx.send(encode(&Frame::Close { channel }));
                                }
                            }));
                        }
                        Frame::Data { channel, payload } => {
                            let stream = reader_channels
                                .lock()
                                .unwrap()
                                .get(&channel)
                                .and_then(|s| s.try_clone().ok());
                            if let Some(mut stream) = stream {
                                if stream.write_all(&payload).is_err() {
                                    reader_channels.lock().unwrap().remove(&channel);
                                    let _ = frames_tx.send(encode(&Frame::Close { channel }));
                                }
                            }
                        }
                        Frame::Close { channel } => {
                            if let Some(stream) = reader_channels.lock().unwrap().remove(&channel) {
                                let _ = stream.shutdown(Shutdown::Both);
                            }
                        }
                    }
                }
            });
            if let Err(e) = result {
                tracing::info!("USB link closed: {e}");
            }
            reader_stop.store(true, Ordering::Relaxed);
            for (_, stream) in reader_channels.lock().unwrap().drain() {
                let _ = stream.shutdown(Shutdown::Both);
            }
            drop(frames_tx);
            for handle in readers {
                let _ = handle.join();
            }
        }));

        let bridge = Self {
            port,
            stop,
            channels,
            threads,
        };
        match hello_rx.recv_timeout(Duration::from_secs(30)) {
            Ok(hello) => Ok((bridge, hello)),
            Err(_) => Err(DaemonError::other(
                "The Nib app on the device didn't answer. Open it, or accept the prompt that \
                 appears on the device",
            )),
        }
    }

    /// Whether the link is still up.
    pub fn is_alive(&self) -> bool {
        !self.stop.load(Ordering::Relaxed)
    }

    /// Closes every connection and the pipe.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for (_, stream) in self.channels.lock().unwrap().drain() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        let was_running = !self.threads.is_empty();
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        if was_running {
            if let Some(device) = list_devices()
                .into_iter()
                .find(|d| d.port == self.port && d.is_in_accessory_mode())
            {
                reset(&device);
            }
        }
    }
}

impl Drop for UsbBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers_match_the_kernel_headers() {
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(USBDEVFS_CONTROL, 0xC018_5500);
            assert_eq!(USBDEVFS_BULK, 0xC018_5502);
            assert_eq!(USBDEVFS_SUBMITURB, 0x8038_550A);
            assert_eq!(USBDEVFS_DISCARDURB, 0x0000_550B);
            assert_eq!(USBDEVFS_REAPURBNDELAY, 0x4008_550D);
            assert_eq!(USBDEVFS_CLAIMINTERFACE, 0x8004_550F);
        }
    }

    #[test]
    fn frames_survive_being_split_anywhere() {
        let frames = vec![
            Frame::Hello(b"width=2560\nheight=1600\n".to_vec()),
            Frame::Open {
                channel: 7,
                port: 6000,
            },
            Frame::Data {
                channel: 7,
                payload: vec![1, 2, 3, 4, 5],
            },
            Frame::Close { channel: 7 },
        ];
        let wire: Vec<u8> = frames.iter().flat_map(encode).collect();
        for cut in 0..wire.len() {
            let mut decoder = Decoder::default();
            let mut got = decoder.push(&wire[..cut]).unwrap();
            got.extend(decoder.push(&wire[cut..]).unwrap());
            assert_eq!(got, frames, "split at {cut}");
        }
    }

    #[test]
    fn a_corrupt_stream_is_rejected() {
        let mut decoder = Decoder::default();
        assert!(decoder.push(&[9, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
        let mut huge = vec![3, 0, 0, 0, 0];
        huge.extend_from_slice(&(MAX_PAYLOAD as u32 + 1).to_le_bytes());
        assert!(Decoder::default().push(&huge).is_none());
    }

    #[test]
    fn hello_reads_the_device_details() {
        let hello = parse_hello(b"name=Redmi Pad 2 Pro\ntablet=1\nwidth=2560\nheight=1600\n");
        assert_eq!(
            hello,
            Some(DeviceHello {
                name: "Redmi Pad 2 Pro".into(),
                is_tablet: true,
                width: 2560,
                height: 1600,
            })
        );
        assert_eq!(parse_hello(b"name=Phone\n"), None);
    }

    /// Configuration with the accessory interface and, after it, the ADB one.
    fn accessory_and_adb() -> Vec<u8> {
        let interface = |n: u8, class: u8, sub: u8| [9, 4, n, 0, 2, class, sub, 0, 0];
        let endpoint = |addr: u8| [7, 5, addr, 2, 0, 2, 0];
        let mut d = vec![9, 2, 0, 0, 2, 1, 0, 0x80, 0x32];
        d.extend(interface(0, 0xff, 0xff));
        d.extend(endpoint(0x81));
        d.extend(endpoint(0x01));
        d.extend(interface(1, 0xff, 0x42));
        d.extend(endpoint(0x82));
        d.extend(endpoint(0x02));
        d
    }

    #[test]
    fn the_accessory_interface_is_chosen_over_adb() {
        assert_eq!(
            find_pipe(&accessory_and_adb()),
            Some(Pipe {
                interface: 0,
                endpoint_in: 0x81,
                endpoint_out: 0x01,
            })
        );
    }

    #[test]
    fn a_device_with_only_adb_has_no_pipe() {
        let mut d = vec![
            9, 2, 0, 0, 1, 1, 0, 0x80, 0x32, 9, 4, 0, 0, 2, 0xff, 0x42, 0, 0,
        ];
        d.extend([7, 5, 0x81, 2, 0, 2, 0, 7, 5, 0x01, 2, 0, 2, 0]);
        assert_eq!(find_pipe(&d), None);
    }

    #[test]
    fn devices_are_keyed_by_serial_or_else_port() {
        let mut device = UsbDevice {
            port: "1-5".into(),
            vendor: 0x2717,
            product: 0xff08,
            serial: "ABC123".into(),
            name: String::new(),
        };
        assert_eq!(device.key(), "usb:ABC123");
        device.serial.clear();
        assert_eq!(device.key(), "usb:1-5");
    }
}

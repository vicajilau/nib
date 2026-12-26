use super::list_devices;
use super::usbfs::{
    control, open_node, BulkTransfer, Urb, URB_TYPE_BULK, USBDEVFS_BULK, USBDEVFS_CLAIMINTERFACE,
    USBDEVFS_DISCARDURB, USBDEVFS_REAPURBNDELAY, USBDEVFS_SUBMITURB,
};
use super::SwitchGuard;
use super::UsbDevice;
use super::CHUNK;
use crate::daemon::DaemonError;
use std::ffi::c_void;
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Strings the host announces when switching a device to accessory mode. The app's accessory
/// filter (`accessory_filter.xml`) must match the first three.
pub(super) const AOA_MANUFACTURER: &str = "Nib";
pub(super) const AOA_MODEL: &str = "Nib";
pub(super) const AOA_DESCRIPTION: &str = "Nib second display";
pub(super) const AOA_VERSION: &str = "1";
pub(super) const AOA_URI: &str = "https://github.com/vicajilau/nib";

pub(super) const AOA_GET_PROTOCOL: u8 = 51;
pub(super) const AOA_SEND_STRING: u8 = 52;
pub(super) const AOA_START: u8 = 53;

/// Waits until the device on `port` is back on the bus and no longer in accessory mode.
pub(super) fn wait_for_normal_mode(port: &str) -> Option<UsbDevice> {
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
pub(super) fn enter_accessory_mode(device: &UsbDevice) -> Result<UsbDevice, DaemonError> {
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
pub(super) struct Pipe {
    pub(super) interface: u8,
    pub(super) endpoint_in: u8,
    pub(super) endpoint_out: u8,
}

/// Finds the accessory interface in a raw configuration descriptor. The ADB interface that
/// can sit alongside it also has bulk endpoints, so it is skipped by its class codes.
pub(super) fn find_pipe(descriptors: &[u8]) -> Option<Pipe> {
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
pub(super) struct Accessory {
    pub(super) file: File,
    pub(crate) pipe: Pipe,
}

impl Accessory {
    pub(crate) fn open(device: &UsbDevice) -> Result<Self, DaemonError> {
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

    pub(crate) fn write_all(&self, data: &[u8]) -> std::io::Result<()> {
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
    pub(crate) fn read_loop(
        &self,
        stop: &AtomicBool,
        mut on_data: impl FnMut(&[u8]),
    ) -> std::io::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}

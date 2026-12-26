use super::UsbDevice;
use crate::daemon::DaemonError;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::Path;

// --- usbfs --------------------------------------------------------------------------------

#[repr(C)]
pub(super) struct CtrlTransfer {
    pub(super) request_type: u8,
    pub(super) request: u8,
    pub(super) value: u16,
    pub(super) index: u16,
    pub(super) length: u16,
    pub(super) timeout: u32,
    pub(super) data: *mut c_void,
}

#[repr(C)]
pub(super) struct BulkTransfer {
    pub(super) endpoint: u32,
    pub(super) length: u32,
    pub(super) timeout: u32,
    pub(super) data: *mut c_void,
}

#[repr(C)]
pub(super) struct Urb {
    pub(super) kind: u8,
    pub(super) endpoint: u8,
    pub(crate) status: i32,
    pub(super) flags: u32,
    pub(super) buffer: *mut c_void,
    pub(super) buffer_length: i32,
    pub(crate) actual_length: i32,
    pub(super) start_frame: i32,
    pub(super) stream_or_packets: u32,
    pub(super) error_count: i32,
    pub(super) signr: u32,
    pub(super) usercontext: *mut c_void,
}

pub(super) const URB_TYPE_BULK: u8 = 3;

pub(super) const fn ioc(direction: u32, nr: u32, size: usize) -> libc::c_ulong {
    ((direction << 30) | ((size as u32) << 16) | ((b'U' as u32) << 8) | nr) as libc::c_ulong
}
pub(super) const IOC_WRITE: u32 = 1;
pub(super) const IOC_READ: u32 = 2;
pub(super) const USBDEVFS_CONTROL: libc::c_ulong =
    ioc(IOC_READ | IOC_WRITE, 0, size_of::<CtrlTransfer>());
pub(super) const USBDEVFS_BULK: libc::c_ulong =
    ioc(IOC_READ | IOC_WRITE, 2, size_of::<BulkTransfer>());
pub(super) const USBDEVFS_SUBMITURB: libc::c_ulong = ioc(IOC_READ, 10, size_of::<Urb>());
pub(super) const USBDEVFS_DISCARDURB: libc::c_ulong = ioc(0, 11, 0);
pub(super) const USBDEVFS_REAPURBNDELAY: libc::c_ulong = ioc(IOC_WRITE, 13, size_of::<*mut Urb>());
pub(super) const USBDEVFS_RESET: libc::c_ulong = ioc(0, 20, 0);
pub(super) const USBDEVFS_CLAIMINTERFACE: libc::c_ulong = ioc(IOC_READ, 15, size_of::<u32>());

pub(super) fn open_node(path: &Path) -> Result<File, DaemonError> {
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

pub(super) fn control(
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
pub(super) fn reset(device: &UsbDevice) {
    let Some(node) = device.node() else {
        return;
    };
    match open_node(&node) {
        Ok(file) => {
            // SAFETY: USBDEVFS_RESET takes no argument.
            if unsafe { libc::ioctl(file.as_raw_fd(), USBDEVFS_RESET) } < 0 {
                tracing::debug!(
                    "Could not reset the USB device: {}",
                    std::io::Error::last_os_error()
                );
            }
        }
        Err(e) => tracing::debug!("Could not open the USB device to reset it: {e}"),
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
}

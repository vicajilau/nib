use super::enter_accessory_mode;
use super::find_device;
use super::list_devices;
use super::reset;
use super::wait_for_normal_mode;
use super::Accessory;
use super::SwitchGuard;
use crate::daemon::auth::Token;
use crate::daemon::mux::{Congestion, DeviceHello, Mux};
use crate::daemon::DaemonError;
use std::collections::HashMap;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Carries the app's loopback connections to this computer's own ports, for as long as the
/// device stays plugged in.
pub struct UsbBridge {
    /// Port the device is plugged into, to put it back in its normal mode when done.
    port: String,
    mux: Mux,
}

impl UsbBridge {
    /// Switches the device to accessory mode if needed and opens the pipe, then waits for the
    /// app to introduce its device. `ports` maps each of the app's ports to the local one that
    /// serves it. The first time, the app has to be accepted on the device, so this waits.
    pub fn connect(
        key: &str,
        ports: HashMap<u16, u16>,
        token: Token,
    ) -> Result<(Self, DeviceHello), DaemonError> {
        let device = find_device(key)
            .ok_or_else(|| DaemonError::other("The device isn't connected over USB"))?;
        // Always start from the normal mode: a device left in accessory mode by an earlier
        // session wouldn't tell its app that the accessory is there again.
        let switching = SwitchGuard::new(device.key());
        let device = if device.is_in_accessory_mode() {
            // The kernel can take a minute to give the call back when the device doesn't answer,
            // so it is made apart and what is waited for is the device coming back.
            let stuck = device.clone();
            thread::spawn(move || reset(&stuck));
            wait_for_normal_mode(&device.port)
                .ok_or_else(|| DaemonError::other("The device didn't leave accessory mode"))?
        } else {
            device
        };
        let device = enter_accessory_mode(&device)?;
        drop(switching);
        let port = device.port.clone();
        let accessory = Arc::new(Accessory::open(&device)?);

        let writer = accessory.clone();
        let (mux, hello_rx) = Mux::start(
            move |bytes| writer.write_all(bytes),
            move |stop, on_data| accessory.read_loop(stop, on_data),
            ports,
            token,
        );
        let bridge = Self { port, mux };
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
        self.mux.is_alive()
    }

    /// Tells whether the link is behind.
    pub fn congestion(&self) -> Congestion {
        self.mux.congestion()
    }

    /// Closes every connection and the pipe, and puts the device back in its normal mode.
    pub fn stop(&mut self) {
        let was_running = self.mux.stop();
        if was_running {
            if let Some(device) = list_devices()
                .into_iter()
                .find(|d| d.port == self.port && d.is_in_accessory_mode())
            {
                // The kernel can take a long time to give the call back when the device doesn't
                // answer, and stopping is done from the interface's own thread.
                thread::spawn(move || reset(&device));
            }
        }
    }
}

impl Drop for UsbBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

//! Input injection through libei, on the connection the portal's `ConnectToEIS` hands out.
//!
//! The portal's own `Notify*` calls validate positions against a stream size that virtual
//! monitors don't report, so they can't place anything there. libei talks to the compositor
//! directly, which describes each captured output as a region matched by `mapping_id`.

use crate::daemon::input_injector::InputEvent;
use crate::daemon::DaemonError;
use futures_util::StreamExt;
use reis::ei;
use reis::event::{Connection, Device, DeviceCapability, EiEvent};
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use tokio::sync::{mpsc, oneshot};

/// Linux evdev code of the left mouse button.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

/// Connects to the compositor over `fd` and starts a thread that injects every event received
/// on the returned channel into the output identified by `mapping_id`. Positions are relative to
/// the streamed frame, of size `frame`. The thread ends,
/// lifting whatever is still pressed, once every sender is dropped.
///
/// A thread of its own because `reis`'s event stream isn't `Send`.
pub async fn start(
    fd: OwnedFd,
    mapping_id: Option<String>,
    frame: (u32, u32),
) -> Result<mpsc::UnboundedSender<InputEvent>, DaemonError> {
    let (tx, rx) = mpsc::unbounded_channel();
    let (ready_tx, ready_rx) = oneshot::channel();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::Builder::new()
        .name("nib-libei".into())
        .spawn(move || runtime.block_on(run(fd, mapping_id, frame, rx, ready_tx)))?;
    ready_rx
        .await
        .map_err(|_| DaemonError::other("libei thread died"))??;
    Ok(tx)
}

async fn run(
    fd: OwnedFd,
    mapping_id: Option<String>,
    frame: (u32, u32),
    mut input: mpsc::UnboundedReceiver<InputEvent>,
    ready: oneshot::Sender<Result<(), DaemonError>>,
) {
    let handshake = async {
        let context = ei::Context::new(UnixStream::from(fd))?;
        context
            .handshake_tokio("nib", ei::handshake::ContextType::Sender)
            .await
            .map_err(|e| DaemonError::other(format!("libei: {e}")))
    };
    let (connection, mut events) = match handshake.await {
        Ok(connected) => connected,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(()));

    let mut injector = Injector::new(connection, mapping_id, frame);
    loop {
        tokio::select! {
            server = events.next() => match server {
                Some(Ok(event)) => injector.handle_server(event),
                Some(Err(e)) => {
                    tracing::error!("libei connection failed: {}", e);
                    break;
                }
                None => break,
            },
            event = input.recv() => match event {
                Some(event) => injector.inject(event),
                None => break,
            },
        }
    }
    injector.release_all();
}

/// A resumed libei device together with the region of the captured output on it.
#[derive(Clone)]
struct Target {
    device: Device,
    origin: (u32, u32),
    size: (u32, u32),
    frame_size: (u32, u32),
}

impl Target {
    /// Converts normalized (0.0..1.0) coordinates into the compositor's logical space. The
    /// far edge is pulled in slightly because a region does not contain it.
    fn position(&self, x: f32, y: f32) -> (f32, f32) {
        position_in(self.origin, self.size, self.frame_size, (x, y))
    }
}

fn position_in(
    origin: (u32, u32),
    size: (u32, u32),
    frame: (u32, u32),
    (x, y): (f32, f32),
) -> (f32, f32) {
    // The output is scaled to fit the frame, leaving black bars on one axis if their shapes
    // differ. `shown` is the fraction of each axis the output covers.
    let aspect = |(w, h): (u32, u32)| w as f32 / h as f32;
    let ratio = aspect(size) / aspect(frame);
    let shown = (ratio.min(1.0), (1.0 / ratio).min(1.0));
    let along = |origin: u32, size: u32, shown: f32, fraction: f32| {
        let inside = ((fraction - (1.0 - shown) / 2.0) / shown).clamp(0.0, 1.0);
        origin as f32 + (inside * size as f32).min(size as f32 - 0.5)
    };
    (
        along(origin.0, size.0, shown.0, x),
        along(origin.1, size.1, shown.1, y),
    )
}

struct Injector {
    connection: Connection,
    mapping_id: Option<String>,
    frame_size: (u32, u32),
    /// Devices come and go as outputs appear and disappear, so these are optional.
    touch: Option<Target>,
    pointer: Option<Target>,
    /// The compositor's pointer that moves by amounts and has the wheel, which belongs to no
    /// output. It is the one a trackpad drives.
    mouse: Option<Device>,
    /// The buttons of the mouse that are down, by their evdev code.
    mouse_buttons: Vec<u32>,
    /// Maps the client's finger slot to the libei touch id of the contact in progress.
    fingers: HashMap<i32, u32>,
    next_touch_id: u32,
    sequence: u32,
    button_down: bool,
}

impl Injector {
    fn new(connection: Connection, mapping_id: Option<String>, frame: (u32, u32)) -> Self {
        Self {
            connection,
            mapping_id,
            frame_size: frame,
            touch: None,
            pointer: None,
            mouse: None,
            mouse_buttons: Vec::new(),
            fingers: HashMap::new(),
            next_touch_id: 0,
            sequence: 0,
            button_down: false,
        }
    }

    fn handle_server(&mut self, event: EiEvent) {
        match event {
            EiEvent::SeatAdded(e) => {
                e.seat.bind_capabilities(
                    DeviceCapability::Touch
                        | DeviceCapability::PointerAbsolute
                        | DeviceCapability::Pointer
                        | DeviceCapability::Scroll
                        | DeviceCapability::Button,
                );
            }
            EiEvent::DeviceResumed(e) => self.add_device(e.device),
            EiEvent::DevicePaused(e) => self.remove_device(&e.device),
            EiEvent::DeviceRemoved(e) => self.remove_device(&e.device),
            _ => {}
        }
        self.flush();
    }

    fn add_device(&mut self, device: Device) {
        if device.has_capability(DeviceCapability::Pointer)
            && !device.has_capability(DeviceCapability::PointerAbsolute)
        {
            self.sequence += 1;
            device
                .device()
                .start_emulating(self.connection.serial(), self.sequence);
            tracing::info!("libei mouse {:?} ready", device.name());
            self.mouse = Some(device);
            return;
        }
        let target = device
            .regions()
            .iter()
            .find(|r| self.mapping_id.is_none() || r.mapping_id == self.mapping_id)
            .map(|r| Target {
                device: device.clone(),
                origin: (r.x, r.y),
                size: (r.width, r.height),
                frame_size: self.frame_size,
            });
        let Some(target) = target else {
            return;
        };
        let is_touch = device.has_capability(DeviceCapability::Touch);
        let is_pointer = device.has_capability(DeviceCapability::PointerAbsolute);
        if !is_touch && !is_pointer {
            return;
        }

        self.sequence += 1;
        device
            .device()
            .start_emulating(self.connection.serial(), self.sequence);
        tracing::info!(
            "libei device {:?} ready: {:?} at {:?}",
            device.name(),
            target.size,
            target.origin
        );
        if is_touch {
            self.touch = Some(target.clone());
        }
        if is_pointer {
            self.pointer = Some(target);
        }
    }

    fn remove_device(&mut self, device: &Device) {
        if self.mouse.as_ref().is_some_and(|m| m == device) {
            self.mouse = None;
            self.mouse_buttons.clear();
        }
        if self.touch.as_ref().is_some_and(|t| t.device == *device) {
            self.touch = None;
            self.fingers.clear();
        }
        if self.pointer.as_ref().is_some_and(|t| t.device == *device) {
            self.pointer = None;
            self.button_down = false;
        }
    }

    fn inject(&mut self, event: InputEvent) {
        match event {
            InputEvent::TouchDown { x, y, id } => {
                // A second "down" on a live slot means its "up" was lost.
                self.lift(id);
                let touch_id = self.next_touch_id;
                if self.with_touch(|touch, target| {
                    let (px, py) = target.position(x, y);
                    touch.down(touch_id, px, py);
                }) {
                    self.next_touch_id = self.next_touch_id.wrapping_add(1);
                    self.fingers.insert(id, touch_id);
                }
            }
            InputEvent::TouchMove { x, y, id } => {
                if let Some(&touch_id) = self.fingers.get(&id) {
                    self.with_touch(|touch, target| {
                        let (px, py) = target.position(x, y);
                        touch.motion(touch_id, px, py);
                    });
                }
            }
            InputEvent::TouchUp { id } => self.lift(id),
            InputEvent::StylusDown { x, y } => {
                self.move_pointer(x, y);
                self.press(true);
            }
            InputEvent::StylusMove { x, y } => self.move_pointer(x, y),
            InputEvent::StylusUp { x, y } => {
                self.move_pointer(x, y);
                self.press(false);
            }
            InputEvent::PointerBy { dx, dy } => {
                if let Some(mouse) = &self.mouse {
                    if let Some(pointer) = mouse.interface::<ei::Pointer>() {
                        pointer.motion_relative(dx, dy);
                        self.frame(mouse);
                    }
                }
            }
            InputEvent::PointerButton { button, down } => {
                let code = match button {
                    1 => BTN_LEFT,
                    2 => BTN_MIDDLE,
                    _ => BTN_RIGHT,
                };
                self.press_mouse(code, down);
            }
            InputEvent::Scroll { dx, dy } => {
                if let Some(mouse) = &self.mouse {
                    if let Some(scroll) = mouse.interface::<ei::Scroll>() {
                        scroll.scroll(dx, dy);
                        self.frame(mouse);
                    }
                }
            }
            // Typing goes through the portal, so keys never get here.
            InputEvent::Key { .. } | InputEvent::Visibility { .. } => {}
        }
        self.flush();
    }

    fn lift(&mut self, slot: i32) {
        if let Some(touch_id) = self.fingers.remove(&slot) {
            self.with_touch(|touch, _| touch.up(touch_id));
        }
    }

    /// Runs `send` on the touchscreen and commits it as one frame. Returns whether there was a
    /// touchscreen to send to.
    fn with_touch(&self, send: impl FnOnce(&ei::Touchscreen, &Target)) -> bool {
        let Some(target) = &self.touch else {
            return false;
        };
        let Some(touch) = target.device.interface::<ei::Touchscreen>() else {
            return false;
        };
        send(&touch, target);
        self.frame(&target.device);
        true
    }

    fn move_pointer(&self, x: f32, y: f32) {
        let Some(target) = &self.pointer else {
            return;
        };
        if let Some(pointer) = target.device.interface::<ei::PointerAbsolute>() {
            let (px, py) = target.position(x, y);
            pointer.motion_absolute(px, py);
            self.frame(&target.device);
        }
    }

    fn press(&mut self, down: bool) {
        if self.button_down == down {
            return;
        }
        let Some(target) = &self.pointer else {
            return;
        };
        if let Some(button) = target.device.interface::<ei::Button>() {
            let state = if down {
                ei::button::ButtonState::Press
            } else {
                ei::button::ButtonState::Released
            };
            button.button(BTN_LEFT, state);
            self.frame(&target.device);
            self.button_down = down;
        }
    }

    fn press_mouse(&mut self, code: u32, down: bool) {
        if self.mouse_buttons.contains(&code) == down {
            return;
        }
        let Some(mouse) = &self.mouse else {
            return;
        };
        if let Some(button) = mouse.interface::<ei::Button>() {
            let state = if down {
                ei::button::ButtonState::Press
            } else {
                ei::button::ButtonState::Released
            };
            button.button(code, state);
            self.frame(mouse);
            if down {
                self.mouse_buttons.push(code);
            } else {
                self.mouse_buttons.retain(|c| *c != code);
            }
        }
    }

    fn release_all(&mut self) {
        for code in self.mouse_buttons.clone() {
            self.press_mouse(code, false);
        }
        for slot in self.fingers.keys().copied().collect::<Vec<_>>() {
            self.lift(slot);
        }
        self.press(false);
        self.flush();
    }

    fn frame(&self, device: &Device) {
        device
            .device()
            .frame(self.connection.serial(), glib::monotonic_time() as u64);
    }

    fn flush(&self) {
        if let Err(e) = self.connection.flush() {
            tracing::warn!("libei flush failed: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_offset_by_the_region_and_stay_inside_it() {
        let origin = (6400, 0);
        let size = (1920, 1200);
        let at = |point| position_in(origin, size, size, point);
        assert_eq!(at((0.0, 0.0)), (6400.0, 0.0));
        assert_eq!(at((0.5, 0.5)), (7360.0, 600.0));
        assert_eq!(at((1.0, 2.0)), (8319.5, 1199.5));
    }

    #[test]
    fn positions_skip_the_black_bars_around_an_output_of_another_shape() {
        // A 16:9 output in a 16:10 frame: 5% of the height is black above and below.
        let at = |point| position_in((0, 0), (2560, 1440), (2560, 1600), point);
        let close = |(x, y): (f32, f32), (ex, ey): (f32, f32)| {
            assert!(
                (x - ex).abs() < 0.01 && (y - ey).abs() < 0.01,
                "{x},{y} != {ex},{ey}"
            );
        };
        close(at((0.5, 0.05)), (1280.0, 0.0));
        close(at((0.5, 0.5)), (1280.0, 720.0));
        close(at((0.5, 0.0)), (1280.0, 0.0));
        close(at((0.5, 0.95)), (1280.0, 1439.5));
    }

    mod from_anywhere {
        use super::*;
        use proptest::prelude::*;

        /// Any number the device sends, including ones that are not numbers.
        fn any_coordinate() -> impl Strategy<Value = f32> {
            prop_oneof![
                -2.0f32..3.0,
                any::<f32>(),
                Just(f32::NAN),
                Just(f32::INFINITY),
                Just(f32::NEG_INFINITY),
            ]
        }

        proptest! {
            /// A touch never lands outside the output it was meant for, whatever the device says
            /// and however the output and the stream are shaped.
            #[test]
            fn a_position_never_leaves_its_output(
                origin in (0u32..10_000, 0u32..10_000),
                size in (1u32..8_000, 1u32..8_000),
                frame in (1u32..8_000, 1u32..8_000),
                point in (any_coordinate(), any_coordinate()),
            ) {
                let (x, y) = position_in(origin, size, frame, point);
                prop_assert!(x >= origin.0 as f32 && x < (origin.0 + size.0) as f32, "x = {x}");
                prop_assert!(y >= origin.1 as f32 && y < (origin.1 + size.1) as f32, "y = {y}");
            }
        }
    }
}

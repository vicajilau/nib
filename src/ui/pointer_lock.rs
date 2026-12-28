//! Keeps the pointer of this computer still over a window and reports how far it would have moved,
//! so that a trackpad can drive the pointer of another computer as a mouse does.
//!
//! GTK has no way to do it. Wayland does: the compositor holds the pointer ("locks" it) and says how
//! much the hand moved ("relative pointer"). Both are asked on a queue of their own over the
//! connection GDK already has. Without Wayland, or if the compositor lacks either, there is no
//! lock and the window goes on pointing at a place.

use gdk4_wayland::prelude::*;
use gtk4::prelude::*;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::pointer_constraints::zv1::client::{
    zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
    zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
};
use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
    zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
};

#[derive(Default)]
struct State {
    /// How far the pointer has moved since it was last asked.
    moved: (f64, f64),
    locked: bool,
    reported: bool,
}

impl Dispatch<ZwpRelativePointerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx, dy, .. } = event {
            if state.moved == (0.0, 0.0) && !state.reported {
                tracing::info!("The first movement of the held pointer arrived");
                state.reported = true;
            }
            state.moved.0 += dx;
            state.moved.1 += dy;
        }
    }
}

impl Dispatch<ZwpLockedPointerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_locked_pointer_v1::Event::Locked => {
                tracing::info!("The pointer is held over the viewer");
                state.locked = true;
            }
            zwp_locked_pointer_v1::Event::Unlocked => {
                tracing::info!("The pointer is no longer held over the viewer");
                state.locked = false;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore wl_pointer::WlPointer);
delegate_noop!(State: ZwpPointerConstraintsV1);
delegate_noop!(State: ZwpRelativePointerManagerV1);

/// The pointer, kept still over a window while it is locked.
pub struct PointerLock {
    queue: EventQueue<State>,
    state: State,
    connection: Connection,
    constraints: ZwpPointerConstraintsV1,
    pointer: wl_pointer::WlPointer,
    surface: wayland_client::protocol::wl_surface::WlSurface,
    relative: ZwpRelativePointerV1,
    locked: Option<ZwpLockedPointerV1>,
}

impl PointerLock {
    /// What can lock the pointer over `window`, if this desktop allows it. The window has to be
    /// on screen already.
    pub fn new(window: &gtk4::Window) -> Option<Self> {
        let surface = window
            .surface()?
            .downcast::<gdk4_wayland::WaylandSurface>()
            .ok()?;
        let display = WidgetExt::display(window)
            .downcast::<gdk4_wayland::WaylandDisplay>()
            .ok()?;
        let seat = display
            .default_seat()?
            .downcast::<gdk4_wayland::WaylandSeat>()
            .ok()?
            .wl_seat()?;
        let surface = surface.wl_surface()?;
        let connection = Connection::from_backend(display.wl_display()?.backend().upgrade()?);
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        let qh = queue.handle();
        let constraints: ZwpPointerConstraintsV1 = globals.bind(&qh, 1..=1, ()).ok()?;
        let manager: ZwpRelativePointerManagerV1 = globals.bind(&qh, 1..=1, ()).ok()?;
        let pointer = seat.get_pointer(&qh, ());
        let relative = manager.get_relative_pointer(&pointer, &qh, ());
        let lock = Self {
            queue,
            state: State::default(),
            connection,
            constraints,
            pointer,
            surface,
            relative,
            locked: None,
        };
        lock.flush();
        Some(lock)
    }

    /// Holds the pointer still from now on, until `release`. The compositor does it once the
    /// window has the pointer over it.
    pub fn hold(&mut self) {
        if self.locked.is_some() {
            return;
        }
        let qh = self.queue.handle();
        self.locked = Some(self.constraints.lock_pointer(
            &self.surface,
            &self.pointer,
            None,
            Lifetime::Persistent,
            &qh,
            (),
        ));
        self.flush();
    }

    /// Lets the pointer go.
    pub fn release(&mut self) {
        if let Some(locked) = self.locked.take() {
            locked.destroy();
            self.state.locked = false;
            self.flush();
        }
    }

    /// How far the pointer would have moved since this was last called.
    pub fn moved(&mut self) -> (f64, f64) {
        // What GDK read from the connection for this queue is dispatched here; it does not wake
        // anything of ours, so this is asked often.
        let _ = self.queue.dispatch_pending(&mut self.state);
        self.flush();
        std::mem::take(&mut self.state.moved)
    }

    fn flush(&self) {
        let _ = self.connection.flush();
    }
}

impl Drop for PointerLock {
    fn drop(&mut self) {
        self.release();
        self.relative.destroy();
        self.pointer.release();
        self.flush();
    }
}

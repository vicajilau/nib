//! This computer as a display, in the window: the switch that turns it on, the way to pair a
//! computer with it, the computers that may use it, and the window that shows their screen.
//!
//! What listens, pairs and decodes is in `crate::receiver`; this only shows it and asks the user.

use crate::i18n;
use crate::receiver::input::{keysym_of, Held, Input};
use crate::receiver::video::{decoder_name, Picture};
use crate::receiver::{Event, Receiver, Screen};
use crate::settings;
use crate::ui::pointer_lock::PointerLock;
use gtk4::prelude::*;
use gtk4::{gdk, glib};
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::Receiver as Inbox;
use std::time::Duration;

/// How often what the receiver reports is looked at.
const POLL: Duration = Duration::from_millis(30);
/// How long the button to pair stays pressed: the window the receiver opens lasts two minutes.
const PAIRING_SHOWN: Duration = Duration::from_secs(125);

/// Tells the user something, as a toast: the message and an id that replaces an earlier one.
pub type Notify = Rc<dyn Fn(&str, &str)>;

/// A receiver that is running, with what it reports.
struct Running {
    receiver: Receiver,
    events: Inbox<Event>,
    pictures: Inbox<Picture>,
}

/// The window that shows the screen of the computer that is using this one.
struct Viewer {
    window: gtk4::Window,
    picture: gtk4::Picture,
    /// The size of the picture that is shown, to know where in it the pointer is.
    shown: Rc<Cell<(u32, u32)>>,
}

/// Where a point of the widget is in the picture shown in it, as fractions of the picture, which
/// is as big as fits and centred. Nothing if there is no picture yet.
fn place(widget: (f64, f64), picture: (u32, u32), at: (f64, f64)) -> Option<(f32, f32)> {
    let (pw, ph) = (f64::from(picture.0), f64::from(picture.1));
    if pw == 0.0 || ph == 0.0 || widget.0 <= 0.0 || widget.1 <= 0.0 {
        return None;
    }
    let scale = (widget.0 / pw).min(widget.1 / ph);
    let (width, height) = (pw * scale, ph * scale);
    let (left, top) = ((widget.0 - width) / 2.0, (widget.1 - height) / 2.0);
    Some((
        ((at.0 - left) / width).clamp(0.0, 1.0) as f32,
        ((at.1 - top) / height).clamp(0.0, 1.0) as f32,
    ))
}

/// A pointer that cannot be seen. The name `none` is not honoured everywhere, so the pointer is
/// made of one transparent pixel, which is.
fn blank_cursor() -> Option<gdk::Cursor> {
    let pixel = gtk4::glib::Bytes::from_static(&[0, 0, 0, 0]);
    let texture = gdk::MemoryTexture::new(1, 1, gdk::MemoryFormat::R8g8b8a8, &pixel, 4);
    Some(gdk::Cursor::from_texture(&texture, 0, 0, None))
}

/// Whether a gesture is a finger on a touch screen.
fn touched(gesture: &gtk4::GestureClick) -> bool {
    gesture
        .current_event_device()
        .is_some_and(|device| device.source() == gdk::InputSource::Touchscreen)
}

impl Viewer {
    fn new(on_close: impl Fn() + 'static, send: Rc<dyn Fn(Input)>) -> Self {
        let picture = gtk4::Picture::new();
        picture.set_content_fit(gtk4::ContentFit::Contain);
        picture.set_can_shrink(true);
        let window = gtk4::Window::builder()
            .title(i18n::tr("app_title"))
            .default_width(1280)
            .default_height(720)
            .child(&picture)
            .build();
        window.add_css_class("nib-viewer");
        // The pointer is the other computer's, which its video already draws. A second one of
        // this computer's would follow the mouse a little ahead of it and look like a ghost.
        let blank = blank_cursor();
        window.set_cursor(blank.as_ref());
        picture.set_cursor(blank.as_ref());
        window.fullscreen();
        // Black around a picture that does not fill the window, as on a monitor.
        let style = gtk4::CssProvider::new();
        style.load_from_string("window.nib-viewer { background: black; }");
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &style,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        // Escape and F11 leave and enter full screen; closing the window ends the stream. What is
        // typed goes to the other computer as the characters it makes, so that accents, compose
        // sequences and symbols come out whatever its layout is, and the keys that make no text
        // (arrows, Enter, shortcuts) go as keys.
        let lock: Rc<RefCell<Option<PointerLock>>> = Rc::default();
        let relative = Rc::new(Cell::new(false));
        let switch_pointer = {
            let (lock, relative) = (lock.clone(), relative.clone());
            move || {
                if let Some(lock) = lock.borrow_mut().as_mut() {
                    let now = !relative.get();
                    relative.set(now);
                    if now {
                        lock.hold();
                    } else {
                        lock.release();
                    }
                }
            }
        };
        let keys = gtk4::EventControllerKey::new();
        let compose = gtk4::IMContextSimple::new();
        let typed = send.clone();
        compose.connect_commit(move |_, text| {
            for character in text.chars() {
                typed(Input::Typed {
                    keysym: keysym_of(character),
                });
            }
        });
        keys.set_im_context(Some(&compose));
        let held = Rc::new(RefCell::new(Held::default()));
        let target = window.downgrade();
        let pressed = send.clone();
        let pressed_held = held.clone();
        keys.connect_key_pressed(move |_, key, keycode, _| {
            let Some(window) = target.upgrade() else {
                return glib::Propagation::Proceed;
            };
            match key {
                gdk::Key::Escape => window.unfullscreen(),
                gdk::Key::F11 => window.set_fullscreened(!window.is_fullscreen()),
                // Between a pointer that moves as a mouse does and one that points at a place.
                gdk::Key::F8 => switch_pointer(),
                _ => pressed(
                    pressed_held
                        .borrow_mut()
                        .press(keycode, glib::translate::IntoGlib::into_glib(key)),
                ),
            }
            glib::Propagation::Stop
        });
        let released = send.clone();
        keys.connect_key_released(move |_, _, keycode, _| {
            if let Some(input) = held.borrow_mut().release(keycode) {
                released(input);
            }
        });
        window.add_controller(keys);

        // The pointer is where it is in the picture, and the left button touches it.
        let shown = Rc::new(Cell::new((0, 0)));
        let at = {
            let (picture, shown) = (picture.clone(), shown.clone());
            move |x: f64, y: f64| {
                let size = (f64::from(picture.width()), f64::from(picture.height()));
                place(size, shown.get(), (x, y))
            }
        };
        let motion = gtk4::EventControllerMotion::new();
        let (moved, place_moved) = (send.clone(), at.clone());
        let mouse = relative.clone();
        motion.connect_motion(move |_, x, y| {
            if mouse.get() {
                return;
            }
            if let Some((x, y)) = place_moved(x, y) {
                moved(Input::Move { x, y });
            }
        });
        picture.add_controller(motion);
        let click = gtk4::GestureClick::builder().button(0).build();
        let (pressed, place_pressed, mouse) = (send.clone(), at.clone(), relative.clone());
        click.connect_pressed(move |gesture, _, x, y| {
            let button = gesture.current_button();
            if mouse.get() && !touched(gesture) {
                if (1..=3).contains(&button) {
                    pressed(Input::Button {
                        button: button as u8,
                        down: true,
                    });
                }
            } else if button == 1 {
                if let Some((x, y)) = place_pressed(x, y) {
                    pressed(Input::Press { x, y });
                }
            }
        });
        let (lifted, place_lifted, mouse) = (send.clone(), at.clone(), relative.clone());
        click.connect_released(move |gesture, _, x, y| {
            let button = gesture.current_button();
            if mouse.get() && !touched(gesture) {
                if (1..=3).contains(&button) {
                    lifted(Input::Button {
                        button: button as u8,
                        down: false,
                    });
                }
            } else if button == 1 {
                if let Some((x, y)) = place_lifted(x, y) {
                    lifted(Input::Release { x, y });
                }
            }
        });
        picture.add_controller(click);
        // A finger on the screen points at the place it touches, whatever the pointer does for the
        // trackpad: the motion controller does not hear fingers, so a finger that drags is followed
        // here.
        let drag = gtk4::GestureDrag::builder().touch_only(true).build();
        let (dragged, place_dragged) = (send.clone(), at);
        drag.connect_drag_update(move |gesture, dx, dy| {
            if let Some((x, y)) = gesture.start_point() {
                if let Some((x, y)) = place_dragged(x + dx, y + dy) {
                    dragged(Input::Move { x, y });
                }
            }
        });
        picture.add_controller(drag);
        // The wheel and two fingers on the trackpad scroll over there when the pointer is a mouse.
        let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
        let (scrolled, mouse) = (send.clone(), relative.clone());
        scroll.connect_scroll(move |controller, dx, dy| {
            if !mouse.get() {
                return glib::Propagation::Proceed;
            }
            // A notch of a wheel is one, a trackpad reports pixels.
            let unit = if controller.unit() == gdk::ScrollUnit::Wheel {
                15.0
            } else {
                1.0
            };
            scrolled(Input::Scrolled {
                dx: (dx * unit) as f32,
                dy: (dy * unit) as f32,
            });
            glib::Propagation::Stop
        });
        picture.add_controller(scroll);
        // The mouse's motion is asked of the compositor often: what GDK reads for it does not wake
        // anything here.
        let speed = settings::pointer_speed();
        let (tracked, moves, mouse) = (window.downgrade(), send, relative.clone());
        let held_lock = lock.clone();
        glib::timeout_add_local(Duration::from_millis(4), move || {
            if tracked.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            if let Some(lock) = held_lock.borrow_mut().as_mut() {
                let (dx, dy) = lock.moved();
                if mouse.get() && (dx != 0.0 || dy != 0.0) {
                    moves(Input::Moved {
                        dx: (dx * speed) as f32,
                        dy: (dy * speed) as f32,
                    });
                }
            }
            glib::ControlFlow::Continue
        });
        // While the other computer's screen is shown, this one does not blank, lock or suspend
        // for being idle: the mouse and keys that matter go to the other computer, and an idle
        // screen here would hide the picture and, on some desktops, end the session over it.
        let inhibited = gtk4::gio::Application::default().map(|app| {
            let app = app.downcast::<gtk4::Application>().ok()?;
            let cookie = app.inhibit(
                Some(&window),
                gtk4::ApplicationInhibitFlags::IDLE | gtk4::ApplicationInhibitFlags::SUSPEND,
                Some("Showing another computer's screen"),
            );
            (cookie != 0).then_some((app, cookie))
        });
        let inhibited = inhibited.flatten();
        // Closing the window and ending the stream both destroy it.
        window.connect_destroy(move |_| {
            if let Some((app, cookie)) = &inhibited {
                app.uninhibit(*cookie);
            }
        });
        window.connect_close_request(move |_| {
            on_close();
            glib::Propagation::Proceed
        });
        window.present();
        // The pointer is held still, and goes as a mouse does, wherever this desktop allows it.
        let (tracked, relative_now) = (window.downgrade(), relative);
        glib::idle_add_local_once(move || {
            let Some(window) = tracked.upgrade() else {
                return;
            };
            let lock_made = PointerLock::new(&window);
            tracing::info!(
                "Holding the pointer over the viewer is possible: {}",
                lock_made.is_some()
            );
            if let Some(mut held) = lock_made {
                held.hold();
                relative_now.set(true);
                *lock.borrow_mut() = Some(held);
            }
        });
        Self {
            window,
            picture,
            shown,
        }
    }

    fn show(&self, picture: Picture) {
        let (Ok(width), Ok(height)) = (i32::try_from(picture.width), i32::try_from(picture.height))
        else {
            return;
        };
        self.shown.set((picture.width, picture.height));
        let stride = picture.width as usize * 4;
        let bytes = glib::Bytes::from_owned(picture.bgra);
        let texture =
            gdk::MemoryTexture::new(width, height, gdk::MemoryFormat::B8g8r8a8, &bytes, stride);
        self.picture.set_paintable(Some(&texture));
    }

    fn close(&self) {
        self.window.destroy();
    }
}

/// What the window keeps of this: the switch, the pairing, the list, and the receiver while it runs.
pub struct Receiving {
    group: adw::PreferencesGroup,
    switch: adw::SwitchRow,
    pair_row: adw::ActionRow,
    pair_button: gtk4::Button,
    speed_row: adw::SpinRow,
    computers: adw::PreferencesGroup,
    computer_rows: RefCell<Vec<adw::ActionRow>>,
    running: RefCell<Option<Running>>,
    viewer: RefCell<Option<Viewer>>,
    /// The text the other computer copied last, so that putting it here is not copied back.
    shared_text: RefCell<Option<String>>,
    /// What follows this computer's clipboard while a computer streams.
    clipboard_watch: RefCell<Option<glib::SignalHandlerId>>,
    notify: Notify,
}

impl Receiving {
    pub fn new(notify: Notify) -> Rc<Self> {
        let group = adw::PreferencesGroup::new();
        group.set_title(i18n::tr("receive_group_title"));

        let switch = adw::SwitchRow::new();
        switch.set_title(i18n::tr("receive_switch_title"));
        switch.set_subtitle(i18n::tr("receive_switch_subtitle"));
        group.add(&switch);

        let pair_button = gtk4::Button::with_label(i18n::tr("receive_pair_button"));
        pair_button.set_valign(gtk4::Align::Center);
        let pair_row = adw::ActionRow::new();
        pair_row.set_title(i18n::tr("receive_pair_title"));
        pair_row.set_subtitle(i18n::tr("receive_pair_subtitle"));
        pair_row.add_suffix(&pair_button);
        pair_row.set_visible(false);
        group.add(&pair_row);

        let (slowest, fastest) = settings::POINTER_SPEED_RANGE;
        let speed_row = adw::SpinRow::with_range(slowest, fastest, 0.1);
        speed_row.set_digits(1);
        speed_row.set_value(settings::pointer_speed());
        speed_row.set_title(i18n::tr("pointer_speed_title"));
        speed_row.set_subtitle(i18n::tr("pointer_speed_subtitle"));
        speed_row.set_visible(false);
        group.add(&speed_row);

        let computers = adw::PreferencesGroup::new();
        computers.set_title(i18n::tr("receive_computers_title"));
        computers.set_visible(false);

        let this = Rc::new(Self {
            group,
            switch,
            pair_row,
            pair_button,
            speed_row,
            computers,
            computer_rows: RefCell::default(),
            running: RefCell::default(),
            viewer: RefCell::default(),
            shared_text: RefCell::default(),
            clipboard_watch: RefCell::default(),
            notify,
        });
        this.wire();
        if settings::receiving_enabled() {
            this.start();
        }
        this
    }

    /// The widgets to put in the page.
    pub fn widgets(&self) -> [gtk4::Widget; 2] {
        [self.group.clone().upcast(), self.computers.clone().upcast()]
    }

    fn wire(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        self.switch.connect_active_notify(move |switch| {
            let Some(this) = this.upgrade() else { return };
            let on = switch.is_active();
            if on == this.running.borrow().is_some() {
                return;
            }
            if on {
                this.start();
            } else {
                settings::set_receiving_enabled(false);
                this.stop();
            }
        });

        self.speed_row
            .connect_value_notify(|row| settings::set_pointer_speed(row.value()));

        let this = Rc::downgrade(self);
        self.pair_button.connect_clicked(move |_| {
            let Some(this) = this.upgrade() else { return };
            if let Some(running) = this.running.borrow().as_ref() {
                running.receiver.open_pairing_window();
            }
            this.pair_button.set_sensitive(false);
            this.pair_row.set_subtitle(i18n::tr("receive_pair_waiting"));
            let again = Rc::downgrade(&this);
            glib::timeout_add_local_once(PAIRING_SHOWN, move || {
                if let Some(this) = again.upgrade() {
                    this.pairing_over();
                }
            });
        });

        let this = Rc::downgrade(self);
        glib::timeout_add_local(POLL, move || {
            let Some(this) = this.upgrade() else {
                return glib::ControlFlow::Break;
            };
            this.poll();
            glib::ControlFlow::Continue
        });
    }

    /// Turns receiving on: a switch that cannot be honoured goes back off with a reason.
    fn start(self: &Rc<Self>) {
        if decoder_name().is_none() {
            self.fail("receive_needs_decoder");
            return;
        }
        let dir = glib::user_data_dir().join("nib").join("wifi");
        match Receiver::start(&dir, glib::host_name().to_string(), screen_size()) {
            Ok((receiver, events, pictures)) => {
                *self.running.borrow_mut() = Some(Running {
                    receiver,
                    events,
                    pictures,
                });
                settings::set_receiving_enabled(true);
                self.switch.set_active(true);
                self.pair_row.set_visible(true);
                self.speed_row.set_visible(true);
                self.refresh_computers();
            }
            Err(e) => {
                tracing::warn!("This computer cannot be a display: {e}");
                self.fail("receive_unavailable");
            }
        }
    }

    fn fail(&self, message: &str) {
        self.switch.set_active(false);
        (self.notify)(i18n::tr(message), "receive-failed");
    }

    fn stop(&self) {
        if let Some(running) = self.running.borrow_mut().take() {
            running.receiver.end_stream();
        }
        if let Some(viewer) = self.viewer.borrow_mut().take() {
            viewer.close();
        }
        self.pair_row.set_visible(false);
        self.computers.set_visible(false);
        self.pairing_over();
    }

    fn pairing_over(&self) {
        self.pair_button.set_sensitive(true);
        self.pair_row
            .set_subtitle(i18n::tr("receive_pair_subtitle"));
    }

    /// Looks at what the receiver has to say: events, and the newest picture.
    fn poll(self: &Rc<Self>) {
        let mut events = Vec::new();
        let mut newest = None;
        if let Some(running) = self.running.borrow().as_ref() {
            while let Ok(event) = running.events.try_recv() {
                events.push(event);
            }
            while let Ok(picture) = running.pictures.try_recv() {
                newest = Some(picture);
            }
        }
        for event in events {
            self.handle(event);
        }
        if let (Some(picture), Some(viewer)) = (newest, self.viewer.borrow().as_ref()) {
            viewer.show(picture);
        }
    }

    /// Sends the text that is copied here to the computer that streams, which shares it or not as
    /// its user chose. Text only: it is what both ends always have in common.
    fn watch_clipboard(self: &Rc<Self>) {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let this = Rc::downgrade(self);
        let id = display.clipboard().connect_changed(move |clipboard| {
            let (this, clipboard) = (this.clone(), clipboard.clone());
            glib::spawn_future_local(async move {
                let Ok(Some(text)) = clipboard.read_text_future().await else {
                    return;
                };
                let Some(this) = this.upgrade() else {
                    return;
                };
                if this.shared_text.borrow().as_deref() == Some(text.as_str()) {
                    return;
                }
                let clip = nib_core::clipboard::Clip {
                    items: vec![nib_core::clipboard::Item {
                        mime: nib_core::clipboard::TEXT.to_string(),
                        data: text.as_str().as_bytes().to_vec(),
                    }],
                };
                let running = this.running.borrow();
                if let Some(running) = running.as_ref() {
                    running.receiver.copied(clip);
                }
            });
        });
        *self.clipboard_watch.borrow_mut() = Some(id);
    }

    fn handle(self: &Rc<Self>, event: Event) {
        match event {
            Event::PairingCode { code, decide } => {
                let group = self.group.clone();
                glib::spawn_future_local(async move {
                    let agreed = ask_code(&group, &code).await;
                    let _ = decide.send(agreed);
                });
            }
            Event::PairingEnded(paired) => {
                self.pairing_over();
                let message = if paired.is_some() {
                    "pair_done"
                } else {
                    "pair_failed"
                };
                (self.notify)(i18n::tr(message), "receive-pair");
                self.refresh_computers();
            }
            Event::PairedChanged => self.refresh_computers(),
            Event::Copied(clip) => {
                let text = clip
                    .data_of(nib_core::clipboard::TEXT)
                    .and_then(|data| std::str::from_utf8(data).ok());
                if let (Some(text), Some(display)) = (text, gdk::Display::default()) {
                    *self.shared_text.borrow_mut() = Some(text.to_string());
                    display.clipboard().set_text(text);
                }
            }
            Event::Streaming => {
                self.watch_clipboard();
                let this = Rc::downgrade(self);
                let sender = Rc::downgrade(self);
                let viewer = Viewer::new(
                    move || {
                        if let Some(this) = this.upgrade() {
                            if let Some(running) = this.running.borrow().as_ref() {
                                running.receiver.end_stream();
                            }
                        }
                    },
                    Rc::new(move |input| {
                        if let Some(this) = sender.upgrade() {
                            if let Some(running) = this.running.borrow().as_ref() {
                                running.receiver.send(input);
                            }
                        }
                    }),
                );
                *self.viewer.borrow_mut() = Some(viewer);
            }
            Event::StreamEnded => {
                if let (Some(id), Some(display)) = (
                    self.clipboard_watch.borrow_mut().take(),
                    gdk::Display::default(),
                ) {
                    display.clipboard().disconnect(id);
                }
                if let Some(viewer) = self.viewer.borrow_mut().take() {
                    viewer.close();
                }
            }
        }
    }

    /// Lists the computers that may use this one, each with a way to stop trusting it.
    fn refresh_computers(self: &Rc<Self>) {
        for row in self.computer_rows.borrow_mut().drain(..) {
            self.computers.remove(&row);
        }
        let trusted = match self.running.borrow().as_ref() {
            Some(running) => running.receiver.trusted(),
            None => Vec::new(),
        };
        self.computers.set_visible(!trusted.is_empty());
        for computer in trusted {
            let row = adw::ActionRow::new();
            row.set_title(&glib::markup_escape_text(&computer.name));
            row.set_subtitle(&computer.fingerprint.short());
            let forget = gtk4::Button::with_label(i18n::tr("forget_device"));
            forget.set_valign(gtk4::Align::Center);
            let this = Rc::downgrade(self);
            let (name, fingerprint) = (computer.name.clone(), computer.fingerprint);
            forget.connect_clicked(move |button| {
                let this = this.clone();
                let name = name.clone();
                let button = button.clone();
                glib::spawn_future_local(async move {
                    if !confirm_forget(&button, &name).await {
                        return;
                    }
                    let Some(this) = this.upgrade() else { return };
                    if let Some(running) = this.running.borrow().as_ref() {
                        if let Err(e) = running.receiver.forget(&fingerprint) {
                            tracing::warn!("Couldn't forget a computer: {e}");
                        }
                    }
                    this.refresh_computers();
                });
            });
            row.add_suffix(&forget);
            self.computers.add(&row);
            self.computer_rows.borrow_mut().push(row);
        }
    }
}

/// The size of the screen on offer: the main monitor's, in pixels.
fn screen_size() -> Screen {
    let monitor = gdk::Display::default()
        .and_then(|display| display.monitors().item(0))
        .and_then(|monitor| monitor.downcast::<gdk::Monitor>().ok());
    match monitor {
        Some(monitor) => {
            let geometry = monitor.geometry();
            let scale = monitor.scale_factor().max(1);
            Screen {
                width: (geometry.width() * scale).max(1) as u32,
                height: (geometry.height() * scale).max(1) as u32,
            }
        }
        None => Screen {
            width: 1920,
            height: 1080,
        },
    }
}

/// Shows the pairing code and returns whether the user says it is the one the other computer shows.
async fn ask_code(parent: &impl IsA<gtk4::Widget>, code: &str) -> bool {
    let half = code.len() / 2;
    let dialog = adw::AlertDialog::new(
        Some(i18n::tr("receive_code_title")),
        Some(&format!(
            "{}\n\n<span size=\"xx-large\" weight=\"bold\">{} {}</span>",
            i18n::tr("receive_code_body"),
            &code[..half],
            &code[half..]
        )),
    );
    dialog.set_body_use_markup(true);
    dialog.add_responses(&[
        ("differ", i18n::tr("pair_differ")),
        ("match", i18n::tr("pair_match")),
    ]);
    dialog.set_response_appearance("match", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("differ"));
    dialog.set_close_response("differ");
    dialog.choose_future(Some(parent)).await == "match"
}

async fn confirm_forget(parent: &impl IsA<gtk4::Widget>, name: &str) -> bool {
    let dialog = adw::AlertDialog::new(
        Some(&i18n::tr("forget_title").replace("{}", name)),
        Some(i18n::tr("forget_body")),
    );
    dialog.add_responses(&[
        ("cancel", i18n::tr("forget_cancel")),
        ("forget", i18n::tr("forget_device")),
    ]);
    dialog.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(parent)).await == "forget"
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn a_point_is_placed_in_the_picture_and_not_in_the_black_around_it() {
        // A 1600x900 picture in a 1000x1000 widget fills the width and is centred: 562.5 tall.
        let at = |x, y| place((1000.0, 1000.0), (1600, 900), (x, y)).unwrap();
        assert_eq!(at(500.0, 500.0), (0.5, 0.5));
        assert_eq!(at(0.0, 218.75), (0.0, 0.0));
        assert_eq!(at(1000.0, 781.25), (1.0, 1.0));
        // In the black bars it is at the edge of the picture.
        assert_eq!(at(500.0, 0.0), (0.5, 0.0));
        assert_eq!(place((1000.0, 1000.0), (0, 0), (1.0, 1.0)), None);
    }
}

//! The guard that stops one device from being started twice at once.

use super::*;

thread_local! {
    /// Devices whose stream is being started. Only touched from the GTK thread.
    static STARTING: RefCell<std::collections::HashSet<String>> = RefCell::default();
}

/// Marks a device as starting for as long as it lives.
pub(super) struct StartGuard(String);

impl StartGuard {
    /// `None` if that device is already starting.
    pub(super) fn new(serial: &str) -> Option<Self> {
        STARTING
            .with(|s| s.borrow_mut().insert(serial.to_string()))
            .then(|| Self(serial.to_string()))
    }
}

impl Drop for StartGuard {
    fn drop(&mut self) {
        STARTING.with(|s| s.borrow_mut().remove(&self.0));
    }
}

/// A button that shows a spinner and what it is doing in place of its label, and takes no
/// clicks, for as long as it lives; then it goes back to how it was.
pub(super) struct BusyButton {
    button: gtk4::Button,
    child: Option<gtk4::Widget>,
}

impl BusyButton {
    /// `starting` says whether the click starts a stream (or stops one).
    pub(super) fn new(button: &gtk4::Button, starting: bool) -> Self {
        // The spinner and the words take the label's room, so the row doesn't change size.
        button.set_width_request(button.width());
        let child = button.child();
        let spinner = gtk4::Spinner::new();
        spinner.start();
        let label = gtk4::Label::new(Some(i18n::tr(if starting {
            "starting_stream"
        } else {
            "stopping_stream"
        })));
        let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        content.set_halign(gtk4::Align::Center);
        content.append(&spinner);
        content.append(&label);
        button.set_child(Some(&content));
        // Not made insensitive, which would dim it until it can hardly be read; clicks are
        // ignored by the class instead.
        button.add_css_class(BUSY);
        Self {
            button: button.clone(),
            child,
        }
    }

    /// Whether `button` is waiting for something to finish.
    pub(super) fn is_busy(button: &gtk4::Button) -> bool {
        button.has_css_class(BUSY)
    }

    /// Ends the wait with the button already showing what comes next, so it doesn't go back to
    /// the old label until the list of devices catches up.
    pub(super) fn settle(mut self, streaming: bool) {
        let (label, add, remove) = if streaming {
            (
                i18n::tr("stop_stream"),
                "destructive-action",
                "suggested-action",
            )
        } else {
            (
                i18n::tr("start_stream"),
                "suggested-action",
                "destructive-action",
            )
        };
        self.child = Some(gtk4::Label::new(Some(label)).upcast());
        self.button.remove_css_class(remove);
        self.button.add_css_class(add);
    }
}

impl Drop for BusyButton {
    fn drop(&mut self) {
        self.button.set_child(self.child.as_ref());
        self.button.set_width_request(-1);
        self.button.remove_css_class(BUSY);
    }
}

const BUSY: &str = "busy";

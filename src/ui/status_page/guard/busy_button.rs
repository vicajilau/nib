use super::BUSY;
use crate::ui::status_page::*;

/// A button that shows a spinner and what it is doing in place of its label, and takes no
/// clicks, for as long as it lives; then it goes back to how it was.
pub(crate) struct BusyButton {
    button: gtk4::Button,
    child: Option<gtk4::Widget>,
}

impl BusyButton {
    /// `starting` says whether the click starts a stream (or stops one).
    pub(crate) fn new(button: &gtk4::Button, starting: bool) -> Self {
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
    pub(crate) fn is_busy(button: &gtk4::Button) -> bool {
        button.has_css_class(BUSY)
    }

    /// Ends the wait with the button already showing what comes next, so it doesn't go back to
    /// the old label until the list of devices catches up.
    pub(crate) fn settle(mut self, streaming: bool) {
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

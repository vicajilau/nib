//! The dialogs that ask the user something with content of their own, as the options of a device
//! or the report to copy: Cancel on the left of the title bar, the main action on the right, no
//! close button of its own, and room for what is shown. A short question with only buttons is
//! an alert instead.

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// How wide these dialogs are, the same for all so that they look like one family.
const WIDTH: i32 = 560;

/// Shows `content` in a dialog on top of `parent` and says whether the user chose the main
/// action. Cancel, Escape and closing the dialog any other way are a no.
pub async fn ask(
    parent: &impl IsA<gtk4::Widget>,
    title: &str,
    cancel: &str,
    accept: &str,
    content: &impl IsA<gtk4::Widget>,
) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
    let answer = Rc::new(RefCell::new(Some(tx)));
    let reply = {
        let answer = answer.clone();
        move |accepted: bool| {
            if let Some(tx) = answer.borrow_mut().take() {
                let _ = tx.send(accepted);
            }
        }
    };

    let dialog = adw::Dialog::new();
    dialog.set_title(title);
    dialog.set_content_width(WIDTH);

    let cancel = gtk4::Button::with_label(cancel);
    let accept = gtk4::Button::with_label(accept);
    accept.add_css_class("suggested-action");
    // Cancel and the main action are in the title bar, which then has no close button of its
    // own: that would be a second way to do what Cancel does.
    let header = adw::HeaderBar::new();
    header.set_show_start_title_buttons(false);
    header.set_show_end_title_buttons(false);
    header.pack_start(&cancel);
    header.pack_end(&accept);

    let framed = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    for set in [
        gtk4::Widget::set_margin_top,
        gtk4::Widget::set_margin_bottom,
        gtk4::Widget::set_margin_start,
        gtk4::Widget::set_margin_end,
    ] {
        set(framed.upcast_ref(), 18);
    }
    framed.append(content);
    let scrolled = gtk4::ScrolledWindow::new();
    scrolled.set_hscrollbar_policy(gtk4::PolicyType::Never);
    scrolled.set_propagate_natural_height(true);
    scrolled.set_child(Some(&framed));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&scrolled));
    dialog.set_child(Some(&toolbar));
    dialog.set_default_widget(Some(&accept));

    let (on_accept, on_cancel, on_close) = (reply.clone(), reply.clone(), reply);
    let closing = dialog.downgrade();
    accept.connect_clicked(move |_| {
        on_accept(true);
        if let Some(dialog) = closing.upgrade() {
            dialog.close();
        }
    });
    let closing = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        on_cancel(false);
        if let Some(dialog) = closing.upgrade() {
            dialog.close();
        }
    });
    // Closed any other way, as with Escape, it is a cancel.
    dialog.connect_closed(move |_| on_close(false));
    dialog.present(Some(parent));
    rx.await.unwrap_or(false)
}

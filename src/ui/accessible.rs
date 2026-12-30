//! What a screen reader says for a widget, when the text on it is not enough: a row of devices
//! has the same "Forget" button for each, and only the name tells which one it is.

use gtk4::prelude::*;

/// Gives the widget the name a screen reader reads, whatever is drawn on it.
pub fn name(widget: &impl IsA<gtk4::Accessible>, text: &str) {
    widget.update_property(&[gtk4::accessible::Property::Label(text)]);
}

/// Replaces the `{}` of a text from the translations with the name of the device.
pub fn with_device(template: &str, device: &str) -> String {
    template.replace("{}", device)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_goes_where_the_braces_are() {
        assert_eq!(with_device("Forget {}", "Pixel"), "Forget Pixel");
        assert_eq!(with_device("{}を削除", "Pixel"), "Pixelを削除");
    }
}

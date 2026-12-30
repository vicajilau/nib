//! What the pointer does for the other computer, decided from what the window reports: where a
//! point of the window is in the picture, which button press is a mouse button and which is a
//! touch, how far a wheel scrolls. None of it needs the window, so it is tested on its own.

use super::input::Input;

/// How many pixels one notch of a wheel scrolls; a trackpad already reports pixels.
const PIXELS_PER_NOTCH: f64 = 15.0;

/// Where a point of the widget is in the picture shown in it, as fractions of the picture, which
/// is as big as fits and centred. Nothing if there is no picture yet.
pub fn place(widget: (f64, f64), picture: (u32, u32), at: (f64, f64)) -> Option<(f32, f32)> {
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

/// What a button going down or up is. With the pointer working as a mouse, any of the three
/// buttons is a button over there; a finger on a touch screen, or the pointer when it points at a
/// place, only touches with the left one, at the place `at`.
pub fn button(
    as_mouse: bool,
    finger: bool,
    button: u32,
    down: bool,
    at: Option<(f32, f32)>,
) -> Option<Input> {
    if as_mouse && !finger {
        return (1..=3).contains(&button).then_some(Input::Button {
            button: button as u8,
            down,
        });
    }
    if button != 1 {
        return None;
    }
    let (x, y) = at?;
    Some(if down {
        Input::Press { x, y }
    } else {
        Input::Release { x, y }
    })
}

/// A scroll over there, when the pointer works as a mouse. `wheel` says the amounts are notches
/// of a wheel, not pixels.
pub fn scroll(as_mouse: bool, wheel: bool, dx: f64, dy: f64) -> Option<Input> {
    if !as_mouse {
        return None;
    }
    let unit = if wheel { PIXELS_PER_NOTCH } else { 1.0 };
    Some(Input::Scrolled {
        dx: (dx * unit) as f32,
        dy: (dy * unit) as f32,
    })
}

/// A movement of the mouse, made `speed` times as fast. Nothing if it did not move.
pub fn movement(as_mouse: bool, dx: f64, dy: f64, speed: f64) -> Option<Input> {
    if !as_mouse || (dx == 0.0 && dy == 0.0) {
        return None;
    }
    Some(Input::Moved {
        dx: (dx * speed) as f32,
        dy: (dy * speed) as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn as_a_mouse_the_three_buttons_go_as_buttons_and_nothing_else_does() {
        let at = Some((0.5, 0.5));
        for number in 1..=3 {
            assert_eq!(
                button(true, false, number, true, at),
                Some(Input::Button {
                    button: number as u8,
                    down: true
                })
            );
        }
        assert_eq!(button(true, false, 8, true, at), None);
        assert_eq!(button(true, false, 0, false, at), None);
    }

    #[test]
    fn pointing_at_a_place_touches_with_the_left_button_only() {
        let at = Some((0.25, 0.75));
        assert_eq!(
            button(false, false, 1, true, at),
            Some(Input::Press { x: 0.25, y: 0.75 })
        );
        assert_eq!(
            button(false, false, 1, false, at),
            Some(Input::Release { x: 0.25, y: 0.75 })
        );
        assert_eq!(button(false, false, 3, true, at), None);
        // With no picture to point at, there is nothing to touch.
        assert_eq!(button(false, false, 1, true, None), None);
    }

    #[test]
    fn a_finger_touches_even_when_the_pointer_works_as_a_mouse() {
        assert_eq!(
            button(true, true, 1, true, Some((0.1, 0.2))),
            Some(Input::Press { x: 0.1, y: 0.2 })
        );
        assert_eq!(button(true, true, 3, true, Some((0.1, 0.2))), None);
    }

    #[test]
    fn a_notch_of_a_wheel_scrolls_more_than_a_pixel_of_a_trackpad() {
        assert_eq!(
            scroll(true, true, 0.0, 1.0),
            Some(Input::Scrolled { dx: 0.0, dy: 15.0 })
        );
        assert_eq!(
            scroll(true, false, 2.0, -3.0),
            Some(Input::Scrolled { dx: 2.0, dy: -3.0 })
        );
        assert_eq!(scroll(false, true, 0.0, 1.0), None);
    }

    #[test]
    fn a_movement_is_scaled_by_the_speed_and_a_stillness_is_not_sent() {
        assert_eq!(
            movement(true, 4.0, -2.0, 1.5),
            Some(Input::Moved { dx: 6.0, dy: -3.0 })
        );
        assert_eq!(movement(true, 0.0, 0.0, 2.0), None);
        assert_eq!(movement(false, 4.0, 4.0, 1.0), None);
    }
}

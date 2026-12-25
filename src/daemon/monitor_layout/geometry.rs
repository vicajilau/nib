//! Where the extra screen sits, as a place relative to the main screen, and whether a place is
//! one the compositor will take.

/// A rectangle in the desktop's coordinates, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn right(&self) -> i32 {
        self.x + self.w
    }

    fn bottom(&self) -> i32 {
        self.y + self.h
    }

    fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// Whether the two share a stretch of edge, as the compositor needs of neighbouring screens.
    fn adjoins(&self, other: &Rect) -> bool {
        let rows_meet = self.y < other.bottom() && other.y < self.bottom();
        let columns_meet = self.x < other.right() && other.x < self.right();
        (rows_meet && (self.right() == other.x || other.right() == self.x))
            || (columns_meet && (self.bottom() == other.y || other.bottom() == self.y))
    }
}

/// Where `screen`'s corner is from `main`'s corner.
pub fn offset_from(main: &Rect, screen: &Rect) -> (i32, i32) {
    (screen.x - main.x, screen.y - main.y)
}

/// The place at `offset` from `main`, for a screen of `size`.
pub fn place(main: &Rect, offset: (i32, i32), size: (i32, i32)) -> Rect {
    Rect {
        x: main.x + offset.0,
        y: main.y + offset.1,
        w: size.0,
        h: size.1,
    }
}

/// Whether no two screens overlap and every screen can be reached from the first through
/// neighbours, as the compositor needs of a layout before it takes it.
pub fn is_valid_layout(screens: &[Rect]) -> bool {
    if screens.is_empty() {
        return false;
    }
    for (i, a) in screens.iter().enumerate() {
        if screens[i + 1..].iter().any(|b| a.overlaps(b)) {
            return false;
        }
    }
    let mut reached = vec![false; screens.len()];
    let mut pending = vec![0];
    reached[0] = true;
    while let Some(i) = pending.pop() {
        for (j, other) in screens.iter().enumerate() {
            if !reached[j] && screens[i].adjoins(other) {
                reached[j] = true;
                pending.push(j);
            }
        }
    }
    reached.iter().all(|r| *r)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect = Rect {
        x: 0,
        y: 0,
        w: 2560,
        h: 1440,
    };

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_offset_is_measured_from_the_main_screen_and_placing_undoes_it() {
        let main = rect(100, 50, 1920, 1080);
        let screen = rect(-1500, 1130, 1280, 800);
        let offset = offset_from(&main, &screen);
        assert_eq!(offset, (-1600, 1080));
        assert_eq!(place(&main, offset, (1280, 800)), screen);
    }

    #[test]
    fn screens_side_by_side_or_stacked_make_a_valid_layout() {
        assert!(is_valid_layout(&[MAIN, rect(2560, 0, 1280, 800)]));
        assert!(is_valid_layout(&[MAIN, rect(640, 1440, 1280, 800)]));
        assert!(is_valid_layout(&[MAIN, rect(-1280, 300, 1280, 800)]));
    }

    #[test]
    fn a_screen_reached_only_through_another_is_still_connected() {
        let beside = rect(2560, 0, 1280, 800);
        let beyond = rect(3840, 0, 1280, 800);
        assert!(is_valid_layout(&[MAIN, beside, beyond]));
    }

    #[test]
    fn overlapping_screens_are_not_valid() {
        assert!(!is_valid_layout(&[MAIN, rect(2000, 0, 1280, 800)]));
    }

    #[test]
    fn a_screen_that_only_touches_at_a_corner_or_floats_is_not() {
        assert!(!is_valid_layout(&[MAIN, rect(2560, 1440, 1280, 800)]));
        assert!(!is_valid_layout(&[MAIN, rect(3000, 0, 1280, 800)]));
    }

    #[test]
    fn a_group_cut_off_from_the_rest_is_not_valid() {
        let far = rect(10000, 0, 1920, 1080);
        assert!(!is_valid_layout(&[MAIN, rect(2560, 0, 1280, 800), far]));
    }

    #[test]
    fn nothing_to_lay_out_is_not_valid() {
        assert!(!is_valid_layout(&[]));
    }
}

use super::dbus::{Layout, Target};
use super::geometry::is_valid_layout;
use super::Arrangement;

/// What the arrangement is put through: the desktop that takes it.
pub(super) trait Desktop {
    /// Puts every screen as its target says.
    async fn arrange(&self, layout: &Layout, targets: &[Target]) -> Result<(), ashpd::zbus::Error>;
}

impl Desktop for super::DisplayConfig<'_> {
    async fn arrange(&self, layout: &Layout, targets: &[Target]) -> Result<(), ashpd::zbus::Error> {
        super::DisplayConfig::arrange(self, layout, targets).await
    }
}

/// Where an arrangement is kept between one stream and the next, by device.
pub(super) trait Memory {
    fn load(&self, device: &str) -> Option<Arrangement>;
    fn save(&self, device: &str, arrangement: &Arrangement);
}

/// The user's settings file.
pub(super) struct SavedInSettings;

impl Memory for SavedInSettings {
    fn load(&self, device: &str) -> Option<Arrangement> {
        crate::settings::load_arrangement(device)
    }

    fn save(&self, device: &str, arrangement: &Arrangement) {
        crate::settings::save_arrangement(device, arrangement);
    }
}

/// What is known of the arrangement since the extra screen last came.
#[derive(Default)]
pub(super) struct Appearance {
    /// Whether the saved arrangement was already looked at, and put back if it could be.
    seen: bool,
    /// The arrangement as far as anything has been decided about it. A different one is the
    /// user's doing and is what gets remembered.
    baseline: Option<Arrangement>,
}

impl Appearance {
    /// Looks at the layout once: puts the saved arrangement back when the extra screen has just
    /// come, and remembers a new one when the user has changed it since.
    pub(super) async fn react(
        &mut self,
        desktop: &impl Desktop,
        memory: &impl Memory,
        device: &str,
        layout: &Layout,
    ) {
        let Some(current) = layout.arrangement() else {
            *self = Appearance::default();
            return;
        };

        if !self.seen {
            self.seen = true;
            self.baseline = Some(current.clone());
            if let Some(saved) = memory.load(device) {
                if saved != current {
                    self.restore(desktop, layout, saved).await;
                }
            }
            return;
        }

        if self.baseline.as_ref() != Some(&current) {
            memory.save(device, &current);
            self.baseline = Some(current);
        }
    }

    /// Puts the screens as `saved` has them, if they are the same screens and it would fit.
    async fn restore(&mut self, desktop: &impl Desktop, layout: &Layout, saved: Arrangement) {
        let Some(targets) = layout.targets_for(&saved) else {
            tracing::debug!("The screens are not the ones the arrangement was made for");
            return;
        };
        let rects: Vec<_> = targets.iter().map(|t| t.rect).collect();
        if !is_valid_layout(&rects) {
            tracing::debug!("The arrangement that was left would not fit now");
            return;
        }
        match desktop.arrange(layout, &targets).await {
            Ok(()) => {
                tracing::info!("Put the screens back the way they were left");
                self.baseline = Some(saved);
            }
            Err(e) => tracing::warn!("Couldn't arrange the screens: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::dbus::testing::{extra, layout, screen};
    use super::super::Placement;
    use super::*;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashMap};

    const MAIN: (i32, i32, i32, i32) = (0, 0, 1920, 1080);

    /// A desktop that records what it was asked to arrange, and can refuse.
    #[derive(Default)]
    struct FakeDesktop {
        asked: RefCell<Vec<Vec<Target>>>,
        refuses: bool,
    }

    impl Desktop for FakeDesktop {
        async fn arrange(
            &self,
            _layout: &Layout,
            targets: &[Target],
        ) -> Result<(), ashpd::zbus::Error> {
            self.asked.borrow_mut().push(targets.to_vec());
            if self.refuses {
                Err(ashpd::zbus::Error::Failure("refused".into()))
            } else {
                Ok(())
            }
        }
    }

    /// A memory that keeps what it is given, and remembers what it was given.
    #[derive(Default)]
    struct FakeMemory {
        kept: RefCell<HashMap<String, Arrangement>>,
        saves: RefCell<usize>,
    }

    impl FakeMemory {
        fn holding(device: &str, arrangement: Arrangement) -> Self {
            let memory = Self::default();
            memory.kept.borrow_mut().insert(device.into(), arrangement);
            memory
        }
    }

    impl Memory for FakeMemory {
        fn load(&self, device: &str) -> Option<Arrangement> {
            self.kept.borrow().get(device).cloned()
        }

        fn save(&self, device: &str, arrangement: &Arrangement) {
            *self.saves.borrow_mut() += 1;
            self.kept
                .borrow_mut()
                .insert(device.into(), arrangement.clone());
        }
    }

    fn main_screen() -> super::super::dbus::Screen {
        screen("DEL", "A1", MAIN, 1.0, true)
    }

    /// The desktop with the extra screen on the right of the main one.
    fn on_the_right() -> Layout {
        layout(vec![main_screen(), extra((1920, 0, 2560, 1600))])
    }

    /// The desktop with the extra screen below the main one.
    fn below() -> Layout {
        layout(vec![main_screen(), extra((0, 1080, 2560, 1600))])
    }

    fn arrangement_with_extra_at(x: i32, y: i32) -> Arrangement {
        let place = |x, y| Placement { x, y, scale: 1.0 };
        Arrangement {
            main: "DEL product A1".into(),
            places: BTreeMap::from([
                ("DEL product A1".to_string(), place(0, 0)),
                ("virtual".to_string(), place(x, y)),
            ]),
        }
    }

    #[tokio::test]
    async fn with_nothing_saved_the_desktop_is_left_alone() {
        let (desktop, memory) = (FakeDesktop::default(), FakeMemory::default());
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        assert!(desktop.asked.borrow().is_empty());
        assert_eq!(*memory.saves.borrow(), 0);
    }

    #[tokio::test]
    async fn a_saved_arrangement_is_put_back_when_the_extra_screen_comes() {
        let desktop = FakeDesktop::default();
        let memory = FakeMemory::holding("tablet", arrangement_with_extra_at(0, 1080));
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        {
            let asked = desktop.asked.borrow();
            assert_eq!(asked.len(), 1);
            let extra = asked[0].iter().find(|t| t.key == "virtual").unwrap();
            assert_eq!((extra.rect.x, extra.rect.y), (0, 1080));
        }
        // What was put back is not mistaken for a change of the user's.
        state.react(&desktop, &memory, "tablet", &below()).await;
        assert_eq!(*memory.saves.borrow(), 0);
    }

    #[tokio::test]
    async fn what_is_saved_for_another_device_is_not_used() {
        let desktop = FakeDesktop::default();
        let memory = FakeMemory::holding("phone", arrangement_with_extra_at(0, 1080));
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        assert!(desktop.asked.borrow().is_empty());
    }

    #[tokio::test]
    async fn nothing_is_done_when_the_desktop_is_already_as_saved() {
        let desktop = FakeDesktop::default();
        let memory = FakeMemory::holding("tablet", arrangement_with_extra_at(1920, 0));
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        assert!(desktop.asked.borrow().is_empty());
    }

    #[tokio::test]
    async fn an_arrangement_made_for_other_screens_is_not_put_back() {
        let desktop = FakeDesktop::default();
        let memory = FakeMemory::holding("tablet", arrangement_with_extra_at(0, 1080));
        let other_main = layout(vec![
            screen("LG", "Z9", MAIN, 1.0, true),
            extra((1920, 0, 2560, 1600)),
        ]);
        let mut state = Appearance::default();

        state.react(&desktop, &memory, "tablet", &other_main).await;

        assert!(desktop.asked.borrow().is_empty());
    }

    #[tokio::test]
    async fn an_arrangement_the_compositor_would_refuse_is_not_asked_for() {
        let desktop = FakeDesktop::default();
        // On top of the main screen: they would overlap.
        let memory = FakeMemory::holding("tablet", arrangement_with_extra_at(0, 0));
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        assert!(desktop.asked.borrow().is_empty());
    }

    #[tokio::test]
    async fn a_refusal_is_not_tried_again_on_the_next_look() {
        let desktop = FakeDesktop {
            refuses: true,
            ..Default::default()
        };
        let memory = FakeMemory::holding("tablet", arrangement_with_extra_at(0, 1080));
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;
        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        assert_eq!(desktop.asked.borrow().len(), 1);
        // And what the user then has is not taken for something they changed.
        assert_eq!(*memory.saves.borrow(), 0);
    }

    #[tokio::test]
    async fn a_change_the_user_makes_while_it_lasts_is_remembered() {
        let (desktop, memory) = (FakeDesktop::default(), FakeMemory::default());
        let mut state = Appearance::default();

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;
        state.react(&desktop, &memory, "tablet", &below()).await;

        assert_eq!(*memory.saves.borrow(), 1);
        assert_eq!(
            memory.load("tablet"),
            Some(arrangement_with_extra_at(0, 1080))
        );
    }

    #[tokio::test]
    async fn looking_again_at_the_same_layout_saves_nothing() {
        let (desktop, memory) = (FakeDesktop::default(), FakeMemory::default());
        let mut state = Appearance::default();

        for _ in 0..3 {
            state
                .react(&desktop, &memory, "tablet", &on_the_right())
                .await;
        }

        assert_eq!(*memory.saves.borrow(), 0);
    }

    #[tokio::test]
    async fn when_the_extra_screen_goes_the_next_one_starts_afresh() {
        let desktop = FakeDesktop::default();
        let memory = FakeMemory::holding("tablet", arrangement_with_extra_at(0, 1080));
        let mut state = Appearance::default();
        let without = layout(vec![main_screen()]);

        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;
        state.react(&desktop, &memory, "tablet", &without).await;
        state
            .react(&desktop, &memory, "tablet", &on_the_right())
            .await;

        // Put back when it came, and again when it came back.
        assert_eq!(desktop.asked.borrow().len(), 2);
    }
}

use super::*;

/// One physical device and every way it can be reached right now.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupView {
    pub id: String,
    pub members: Vec<DeviceInfo>,
}

/// The device of a row that has only one way of reaching it.
pub(super) fn alone(view: &GroupView) -> Option<&DeviceInfo> {
    match view.members.as_slice() {
        [only] => Some(only),
        _ => None,
    }
}

/// The paired Wi-Fi entries that are probably left over from an earlier installation of the app.
///
/// A device's id comes from the certificate the app makes when it is installed, so a reinstalled
/// app is a new device to the computer, and the old pairing stays behind, never to be reached.
/// That is suspected of an entry that is paired, out of reach and alone in its row, when a device
/// with the same name is on a cable whose id is known and is not the entry's. Two tablets of one
/// model can look the same; that is why the user is asked, not told. Nothing is suspected while
/// either is streaming.
pub(super) fn stale_pairings(
    views: &[GroupView],
    is_paired: impl Fn(&str) -> bool,
) -> HashSet<String> {
    let mut stale = HashSet::new();
    for view in views {
        let Some(old) = alone(view) else { continue };
        if Connection::of(&old.serial) != Connection::Wifi
            || !is_paired(&old.serial)
            || old.available
            || old.is_streaming
            || old.pairing
        {
            continue;
        }
        let replaced = views.iter().any(|other| {
            alone(other).is_some_and(|new| {
                Connection::of(&new.serial) == Connection::Usb
                    && new.available
                    && !new.is_streaming
                    && !other
                        .id
                        .starts_with(crate::daemon::usb_transport::SERIAL_PREFIX)
                    && other.id != view.id
                    && new.name == old.name
            })
        });
        if replaced {
            stale.insert(old.serial.clone());
        }
    }
    stale
}

/// Which way of reaching the device to show: the one already streaming, else the one the user
/// chose if it is still listed, else the first that can be used.
pub(super) fn active_index(members: &[DeviceInfo], preferred: Option<&str>) -> usize {
    members
        .iter()
        .position(|m| m.is_streaming)
        .or_else(|| preferred.and_then(|p| members.iter().position(|m| m.serial == p)))
        .or_else(|| recommended_index(members))
        .unwrap_or(0)
}

/// The way the app suggests: the first, in order of preference, that is ready to be used.
pub(super) fn recommended_index(members: &[DeviceInfo]) -> Option<usize> {
    members.iter().position(|m| m.available && !m.pairing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(serial: &str, available: bool, streaming: bool) -> DeviceInfo {
        DeviceInfo {
            serial: serial.into(),
            name: "Tablet".into(),
            is_tablet: true,
            is_computer: false,
            is_streaming: streaming,
            available,
            pairing: false,
        }
    }

    fn view(id: &str, members: Vec<DeviceInfo>) -> GroupView {
        GroupView {
            id: id.into(),
            members,
        }
    }

    fn named(serial: &str, name: &str, available: bool) -> DeviceInfo {
        DeviceInfo {
            name: name.into(),
            ..member(serial, available, false)
        }
    }

    fn paired(_: &str) -> bool {
        true
    }

    #[test]
    fn a_pairing_left_by_a_reinstalled_app_is_suspected() {
        let views = [
            view("5dfd", vec![named("usb:c10d", "Pad", true)]),
            view("5457", vec![named("wifi:5457", "Pad", false)]),
        ];
        assert_eq!(
            stale_pairings(&views, paired),
            HashSet::from(["wifi:5457".to_string()])
        );
    }

    #[test]
    fn nothing_is_suspected_when_the_cable_and_wifi_are_one_device() {
        let views = [view(
            "5dfd",
            vec![
                named("usb:c10d", "Pad", true),
                named("wifi:5dfd", "Pad", false),
            ],
        )];
        assert!(stale_pairings(&views, paired).is_empty());
    }

    #[test]
    fn nothing_is_suspected_without_a_known_id_for_the_cable() {
        let views = [
            view("usb:c10d", vec![named("usb:c10d", "Pad", true)]),
            view("5457", vec![named("wifi:5457", "Pad", false)]),
        ];
        assert!(stale_pairings(&views, paired).is_empty());
    }

    #[test]
    fn nothing_is_suspected_of_another_name_or_one_in_reach_or_in_use() {
        let usb = view("5dfd", vec![named("usb:c10d", "Pad", true)]);
        let other_name = view("5457", vec![named("wifi:5457", "Other", false)]);
        assert!(stale_pairings(&[usb.clone(), other_name], paired).is_empty());

        let in_reach = view("5457", vec![named("wifi:5457", "Pad", true)]);
        assert!(stale_pairings(&[usb.clone(), in_reach], paired).is_empty());

        let mut streaming = named("wifi:5457", "Pad", false);
        streaming.is_streaming = true;
        assert!(stale_pairings(&[usb.clone(), view("5457", vec![streaming])], paired).is_empty());

        let mut busy = named("usb:c10d", "Pad", true);
        busy.is_streaming = true;
        let wifi = view("5457", vec![named("wifi:5457", "Pad", false)]);
        assert!(stale_pairings(&[view("5dfd", vec![busy]), wifi], paired).is_empty());
    }

    #[test]
    fn an_entry_that_is_not_a_pairing_is_never_suspected() {
        let views = [
            view("5dfd", vec![named("usb:c10d", "Pad", true)]),
            view("5457", vec![named("wifi:5457", "Pad", false)]),
        ];
        assert!(stale_pairings(&views, |_| false).is_empty());
    }

    #[test]
    fn the_first_usable_way_is_suggested() {
        let members = [member("usb:a", false, false), member("wifi:b", true, false)];
        assert_eq!(recommended_index(&members), Some(1));
        assert_eq!(active_index(&members, None), 1);
    }

    #[test]
    fn what_the_user_chose_wins_over_the_suggestion_while_it_is_listed() {
        let members = [member("usb:a", true, false), member("wifi:b", true, false)];
        assert_eq!(active_index(&members, Some("wifi:b")), 1);
        // A choice that is no longer listed (the cable was unplugged) falls back to a default.
        assert_eq!(active_index(&members[..1], Some("wifi:b")), 0);
    }

    #[test]
    fn the_way_that_is_streaming_is_always_the_one_shown() {
        let members = [member("usb:a", true, false), member("wifi:b", true, true)];
        assert_eq!(active_index(&members, Some("usb:a")), 1);
    }
}

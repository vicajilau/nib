//! What to do with the streams, and what to show, when the list of devices has been looked at
//! again. These are the decisions only; acting on them is left to the page.

use super::GroupView;
use crate::daemon::grouping::Group;
use crate::daemon::reconnect::Cause;
use crate::indicator::DeviceInfo;

/// What the page knows of one stream.
pub(super) struct StreamFacts {
    pub serial: String,
    pub is_streaming: bool,
    /// Waiting for a new link, with its display kept.
    pub held: bool,
    /// Whether the portal session the stream runs on is still open.
    pub session_alive: bool,
    /// Whether the end of the session is the link dropping (Wi-Fi, or a cable pulled out), not the
    /// user or the system.
    pub lost_link: bool,
}

/// The streams that ended without the user stopping them, with what ended each: the portal
/// session closed from outside (GNOME's sharing indicator, say) or the link was lost. A stream
/// that is waiting for a new link has not ended.
pub(super) fn ended(streams: &[StreamFacts]) -> Vec<(String, Cause)> {
    streams
        .iter()
        .filter(|s| s.is_streaming && !s.held && !s.session_alive)
        .map(|s| {
            let cause = if s.lost_link {
                Cause::Link
            } else {
                Cause::Portal
            };
            (s.serial.clone(), cause)
        })
        .collect()
}

/// The streams whose device is no longer there, except those waiting for a new link: those are
/// meant to be without their device for a while.
pub(super) fn unplugged(streams: &[StreamFacts], devices: &[String]) -> Vec<String> {
    streams
        .iter()
        .filter(|s| !devices.contains(&s.serial) && !s.held)
        .map(|s| s.serial.clone())
        .collect()
}

/// The devices as the page shows them: one row per group, with the ways of reaching it that are
/// known. A group none of whose ways is known is not shown.
pub(super) fn views(groups: &[Group], infos: &[DeviceInfo]) -> Vec<GroupView> {
    groups
        .iter()
        .map(|g| GroupView {
            id: g.id.clone(),
            members: g
                .keys
                .iter()
                .filter_map(|k| infos.iter().find(|i| &i.serial == k).cloned())
                .collect(),
        })
        .filter(|v| !v.members.is_empty())
        .collect()
}

/// The device a serial belongs to: its group's id, which is what its options are kept under, or
/// nothing if no group lists it.
pub(super) fn group_of(views: &[GroupView], serial: &str) -> Option<String> {
    views
        .iter()
        .find(|v| v.members.iter().any(|m| m.serial == serial))
        .map(|v| v.id.clone())
}

/// Every way of reaching the device of a group.
pub(super) fn serials_of(views: &[GroupView], group: &str) -> Vec<String> {
    views
        .iter()
        .filter(|v| v.id == group)
        .flat_map(|v| v.members.iter().map(|m| m.serial.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(serial: &str) -> StreamFacts {
        StreamFacts {
            serial: serial.into(),
            is_streaming: true,
            held: false,
            session_alive: true,
            lost_link: false,
        }
    }

    fn info(serial: &str) -> DeviceInfo {
        DeviceInfo {
            serial: serial.into(),
            name: serial.into(),
            is_tablet: true,
            is_computer: false,
            is_streaming: false,
            available: true,
            pairing: false,
        }
    }

    fn group(id: &str, keys: &[&str]) -> Group {
        Group {
            id: id.into(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
        }
    }

    #[test]
    fn a_stream_whose_session_is_open_has_not_ended() {
        assert!(ended(&[stream("a")]).is_empty());
    }

    #[test]
    fn a_session_closed_from_outside_is_the_portals_doing() {
        let closed = StreamFacts {
            session_alive: false,
            ..stream("a")
        };
        assert_eq!(ended(&[closed]), vec![("a".to_string(), Cause::Portal)]);
    }

    #[test]
    fn a_session_lost_with_the_link_is_the_links() {
        let lost = StreamFacts {
            session_alive: false,
            lost_link: true,
            ..stream("a")
        };
        assert_eq!(ended(&[lost]), vec![("a".to_string(), Cause::Link)]);
    }

    #[test]
    fn a_pulled_cable_and_a_dropped_wifi_link_are_both_the_links() {
        // What tells them apart, a cable or the air, is not asked: both are `lost_link`.
        let cable = StreamFacts {
            session_alive: false,
            lost_link: true,
            ..stream("usb")
        };
        assert_eq!(ended(&[cable]), vec![("usb".to_string(), Cause::Link)]);
    }

    #[test]
    fn a_stream_waiting_for_a_new_link_or_not_streaming_has_not_ended() {
        let held = StreamFacts {
            held: true,
            session_alive: false,
            ..stream("a")
        };
        let idle = StreamFacts {
            is_streaming: false,
            session_alive: false,
            ..stream("b")
        };
        assert!(ended(&[held, idle]).is_empty());
    }

    #[test]
    fn only_the_streams_that_ended_are_told_apart_from_the_rest() {
        let closed = StreamFacts {
            session_alive: false,
            ..stream("b")
        };
        assert_eq!(
            ended(&[stream("a"), closed, stream("c")]),
            vec![("b".to_string(), Cause::Portal)]
        );
    }

    #[test]
    fn the_stream_of_a_device_that_is_gone_is_to_be_stopped() {
        let here = vec!["a".to_string()];
        assert_eq!(
            unplugged(&[stream("a"), stream("b")], &here),
            vec!["b".to_string()]
        );
    }

    #[test]
    fn a_held_stream_is_kept_while_its_device_is_away() {
        let held = StreamFacts {
            held: true,
            ..stream("b")
        };
        assert!(unplugged(&[held], &[]).is_empty());
    }

    #[test]
    fn every_stream_is_kept_while_all_its_devices_are_there() {
        let here = vec!["a".to_string(), "b".to_string()];
        assert!(unplugged(&[stream("a"), stream("b")], &here).is_empty());
    }

    #[test]
    fn a_group_is_shown_with_the_ways_of_reaching_it_that_are_known() {
        let shown = views(
            &[group("tablet", &["usb:1", "wifi:1"])],
            &[info("usb:1"), info("wifi:1")],
        );
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].id, "tablet");
        let serials: Vec<_> = shown[0].members.iter().map(|m| &m.serial[..]).collect();
        assert_eq!(serials, ["usb:1", "wifi:1"]);
    }

    #[test]
    fn a_way_that_is_not_known_yet_is_left_out_of_its_group() {
        let shown = views(&[group("tablet", &["usb:1", "wifi:1"])], &[info("wifi:1")]);
        assert_eq!(shown[0].members.len(), 1);
    }

    #[test]
    fn a_group_with_no_way_known_is_not_shown() {
        assert!(views(&[group("tablet", &["usb:1"])], &[]).is_empty());
    }

    fn view(id: &str, serials: &[&str]) -> GroupView {
        GroupView {
            id: id.into(),
            members: serials.iter().map(|s| info(s)).collect(),
        }
    }

    #[test]
    fn every_way_of_reaching_a_device_is_the_same_device() {
        let views = [
            view("tablet", &["usb:1", "wifi:a"]),
            view("phone", &["usb:2"]),
        ];
        assert_eq!(group_of(&views, "usb:1").as_deref(), Some("tablet"));
        assert_eq!(group_of(&views, "wifi:a").as_deref(), Some("tablet"));
        assert_eq!(group_of(&views, "usb:2").as_deref(), Some("phone"));
    }

    #[test]
    fn a_serial_no_group_lists_belongs_to_none() {
        assert_eq!(group_of(&[view("tablet", &["usb:1"])], "usb:9"), None);
        assert_eq!(group_of(&[], "usb:9"), None);
    }

    #[test]
    fn the_ways_of_reaching_a_device_are_those_of_its_group_only() {
        let views = [
            view("tablet", &["usb:1", "wifi:a"]),
            view("phone", &["usb:2"]),
        ];
        assert_eq!(serials_of(&views, "tablet"), vec!["usb:1", "wifi:a"]);
        assert_eq!(serials_of(&views, "phone"), vec!["usb:2"]);
        assert!(serials_of(&views, "nobody").is_empty());
    }
}

//! Puts the entries `list_devices` returns into one group per physical device, so the same
//! tablet reachable over a cable and over Wi-Fi is one row with the ways to reach it.

#![allow(
    dead_code,
    reason = "the device list switches to groups in the next step"
)]

use crate::daemon::Connection;

/// One device and every way it can be reached right now, the preferred way first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Stays the same while a way of reaching the device comes and goes: the device id when
    /// known, otherwise the one key it has.
    pub id: String,
    pub keys: Vec<String>,
}

/// Where a way of connecting stands when picking a default: the cable needs the least from the
/// user, then Nib's own Wi-Fi, then ADB.
fn rank(key: &str) -> u8 {
    match Connection::of(key) {
        Connection::Usb => 0,
        Connection::Wifi => 1,
        Connection::AdbUsb => 2,
        Connection::AdbWifi => 3,
    }
}

/// Groups `keys` by the device id `id_of` gives them. A key it knows nothing about stays alone,
/// and so does a device still waiting to be paired, because it is offered something different:
/// to be paired rather than to be streamed to. Groups come out in the order their first key
/// appeared in, so the list doesn't jump around.
pub fn group(keys: &[String], id_of: impl Fn(&str) -> Option<String>) -> Vec<Group> {
    let mut groups: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for key in keys {
        let id = if key.starts_with("wifipair:") {
            None
        } else {
            id_of(key)
        };
        match id
            .as_ref()
            .and_then(|id| groups.iter_mut().find(|(g, _)| g.as_ref() == Some(id)))
        {
            Some((_, members)) => members.push(key.clone()),
            None => groups.push((id, vec![key.clone()])),
        }
    }
    groups
        .into_iter()
        .map(|(id, mut keys)| {
            keys.sort_by_key(|k| rank(k));
            Group {
                id: id.unwrap_or_else(|| keys[0].clone()),
                keys,
            }
        })
        .collect()
}

/// The device id a key stands for: the start of the fingerprint for a paired Wi-Fi device, and
/// for a cable entry what was learned about its serial the last time a stream was opened.
pub fn id_of(key: &str, learned: impl Fn(&str) -> Option<String>) -> Option<String> {
    if let Some(fingerprint) = key.strip_prefix("wifi:") {
        return fingerprint.get(..16).map(str::to_ascii_lowercase);
    }
    match Connection::of(key) {
        Connection::Usb => learned(key.strip_prefix(crate::daemon::usb_transport::SERIAL_PREFIX)?),
        Connection::AdbUsb => learned(key),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef";

    fn wifi() -> String {
        format!("wifi:{ID}{}", "0".repeat(48))
    }

    fn learned(serial: &str) -> Option<String> {
        (serial == "c10dd0800e5c").then(|| ID.to_string())
    }

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn cable_and_wifi_of_one_device_are_one_group_with_the_cable_first() {
        let list = vec![wifi(), "usb:c10dd0800e5c".to_string()];
        let groups = group(&list, |k| id_of(k, learned));
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].keys, vec!["usb:c10dd0800e5c".to_string(), wifi()]);
    }

    #[test]
    fn adb_over_the_cable_joins_the_same_group_after_the_accessory_and_wifi() {
        let list = vec![
            "c10dd0800e5c".to_string(),
            wifi(),
            "usb:c10dd0800e5c".into(),
        ];
        let groups = group(&list, |k| id_of(k, learned));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].keys,
            vec![
                "usb:c10dd0800e5c".to_string(),
                wifi(),
                "c10dd0800e5c".into()
            ]
        );
    }

    #[test]
    fn a_group_is_named_by_the_device_id_or_else_by_its_only_key() {
        let list = vec!["usb:c10dd0800e5c".to_string(), "192.168.1.5:5555".into()];
        let groups = group(&list, |k| id_of(k, learned));
        assert_eq!(groups[0].id, ID);
        assert_eq!(groups[1].id, "192.168.1.5:5555");
    }

    #[test]
    fn devices_nobody_knows_stay_apart() {
        let list = keys(&[
            "usb:other",
            "192.168.1.5:5555",
            "wifipair:Nib._nib._tcp.local.",
        ]);
        let groups = group(&list, |k| id_of(k, learned));
        assert_eq!(groups.len(), 3);
    }

    #[test]
    fn a_device_waiting_to_be_paired_is_not_merged_even_if_its_id_is_known() {
        let list = keys(&["usb:c10dd0800e5c", "wifipair:Nib._nib._tcp.local."]);
        let groups = group(&list, |_| Some(ID.to_string()));
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn groups_keep_the_order_their_first_entry_appeared_in() {
        let list = vec![
            "b".to_string(),
            "usb:c10dd0800e5c".to_string(),
            "a".into(),
            wifi(),
        ];
        let groups = group(&list, |k| id_of(k, learned));
        let firsts: Vec<&str> = groups.iter().map(|g| g.keys[0].as_str()).collect();
        assert_eq!(firsts, vec!["b", "usb:c10dd0800e5c", "a"]);
    }

    #[test]
    fn the_id_is_the_start_of_the_fingerprint_in_lower_case() {
        let key = format!("wifi:{}{}", ID.to_uppercase(), "0".repeat(48));
        assert_eq!(id_of(&key, learned), Some(ID.to_string()));
    }
}

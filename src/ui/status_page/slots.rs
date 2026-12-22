//! Port slots (which TCP port pair each device streams over) and the guard that stops one
//! device from being started twice at once.

use super::*;

/// How many devices can hold a port pair at once. Bounds the port range Nib occupies to
/// 6000..=6019, matching what the client expects.
const MAX_DEVICE_SLOTS: u16 = 10;

/// Maps a slot index to its (video, input) TCP port pair.
fn ports_for_slot(slot: u16) -> (u16, u16) {
    (6000 + slot * 2, 6001 + slot * 2)
}

/// Returns the slot `serial` already holds in `slots`, or claims the lowest free one for it.
/// `None` once all `MAX_DEVICE_SLOTS` slots are taken.
fn claim_slot(slots: &mut HashMap<String, u16>, serial: &str) -> Option<u16> {
    if let Some(slot) = slots.get(serial) {
        return Some(*slot);
    }
    let slot = (0..MAX_DEVICE_SLOTS).find(|candidate| !slots.values().any(|s| s == candidate))?;
    slots.insert(serial.to_string(), slot);
    Some(slot)
}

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

impl ConnectionStatusPage {
    /// Returns the (video, input) TCP port pair reserved for `serial`, claiming the lowest
    /// free slot the first time the device is seen and returning that same pair on every
    /// later call. Returns `None` once all `MAX_DEVICE_SLOTS` slots are taken.
    ///
    /// Deriving the slot from a hash of the serial instead would be simpler, but two
    /// simultaneously connected devices could then land on the same pair - USB serials from
    /// one vendor share a prefix and differ in very few bytes - and the second stream's
    /// `TcpListener::bind` would fail after the session had already been set up. Handing out
    /// slots from a pool makes a collision impossible by construction.
    pub(super) fn ports_for_serial(&self, serial: &str) -> Option<(u16, u16)> {
        let mut slots = self.imp().port_slots.borrow_mut();
        let had_slot = slots.contains_key(serial);
        match claim_slot(&mut slots, serial) {
            Some(slot) => {
                if !had_slot {
                    tracing::info!("Reserved port slot {} for device {}", slot, serial);
                }
                Some(ports_for_slot(slot))
            }
            None => {
                tracing::warn!(
                    "No free port slot left for device {} ({} slots in use)",
                    serial,
                    slots.len()
                );
                None
            }
        }
    }

    /// Releases the port slots of devices that are neither connected nor still owned by a
    /// daemon, so a long-running session doesn't exhaust the pool as devices come and go.
    /// A device that merely blinks out of the device list while a stream is running keeps its
    /// slot, since its daemon still holds the bound ports.
    pub(super) fn release_unused_port_slots(&self, connected: &[String]) {
        let imp = self.imp();
        let streaming: Vec<String> = imp.daemons.borrow().keys().cloned().collect();
        imp.port_slots.borrow_mut().retain(|serial, slot| {
            let keep = connected.contains(serial) || streaming.contains(serial);
            if !keep {
                tracing::info!("Released port slot {} held by device {}", slot, serial);
            }
            keep
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_maps_to_its_port_pair() {
        assert_eq!(ports_for_slot(0), (6000, 6001));
        assert_eq!(ports_for_slot(1), (6002, 6003));
        assert_eq!(ports_for_slot(MAX_DEVICE_SLOTS - 1), (6018, 6019));
    }

    #[test]
    fn same_serial_keeps_its_slot() {
        let mut slots = HashMap::new();
        let first = claim_slot(&mut slots, "ABC123").unwrap();
        assert_eq!(claim_slot(&mut slots, "ABC123"), Some(first));
        assert_eq!(slots.len(), 1);
    }

    #[test]
    fn distinct_serials_never_share_a_slot() {
        // Two pairs of realistic device serials that each collide under the sum-of-bytes hash the
        // old scheme derived slots from: transposing any two characters leaves the sum, and so
        // the slot, unchanged. Both pairs used to be handed the same port pair.
        let serials = ["R58N12ABCDE", "R58N12ABCED", "ZY22GHKLMN", "ZY22GHKLNM"];
        let mut slots = HashMap::new();
        let mut assigned = Vec::new();
        for serial in serials {
            assigned.push(claim_slot(&mut slots, serial).unwrap());
        }
        let mut unique = assigned.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), assigned.len(), "slots handed out twice");
    }

    #[test]
    fn claims_the_lowest_free_slot() {
        let mut slots = HashMap::new();
        for i in 0..3 {
            claim_slot(&mut slots, &format!("device{}", i));
        }
        slots.remove("device1");
        assert_eq!(claim_slot(&mut slots, "newcomer"), Some(1));
    }

    #[test]
    fn pool_exhaustion_reports_none_instead_of_reusing() {
        let mut slots = HashMap::new();
        for i in 0..MAX_DEVICE_SLOTS {
            assert!(claim_slot(&mut slots, &format!("device{}", i)).is_some());
        }
        assert_eq!(claim_slot(&mut slots, "one-too-many"), None);
        assert_eq!(slots.len(), MAX_DEVICE_SLOTS as usize);
    }
}

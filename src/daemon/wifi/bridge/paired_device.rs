use crate::daemon::wifi::identity::Fingerprint;

/// A device that completed pairing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub fingerprint: Fingerprint,
    pub name: String,
}

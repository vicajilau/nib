use crate::daemon::wifi::identity::Fingerprint;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedDevice {
    pub fingerprint: Fingerprint,
    pub capabilities: u32,
    pub name: String,
}

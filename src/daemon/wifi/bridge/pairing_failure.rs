use crate::daemon::wifi::pairing::PairError;
use crate::daemon::DaemonError;

/// Why pairing with a device did not finish.
#[derive(Debug, thiserror::Error)]
pub enum PairingFailure {
    /// The connection to the device or the saving of what was agreed failed.
    #[error(transparent)]
    Daemon(#[from] DaemonError),
    /// The device did not follow the pairing protocol.
    #[error(transparent)]
    Protocol(#[from] PairError),
    /// The codes shown on the two devices were not confirmed on both.
    #[error("pairing was not confirmed on both devices")]
    NotConfirmed,
}

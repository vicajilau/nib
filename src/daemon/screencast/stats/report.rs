/// What happened to the frames during one period.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Report {
    pub seconds: f64,
    pub sent: u32,
    pub dropped: u32,
    pub kbps: u32,
    /// The longest time between two frames that were sent, in milliseconds.
    pub longest_gap_ms: u32,
}

impl Report {
    pub fn fps(&self) -> f64 {
        f64::from(self.sent) / self.seconds
    }
}

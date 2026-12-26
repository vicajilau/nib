use super::Placement;
use std::collections::BTreeMap;

/// Where every screen is relative to the main one, and at what scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrangement {
    /// The main screen, by its key.
    pub main: String,
    /// Each screen, by key.
    pub places: BTreeMap<String, Placement>,
}

use super::Item;
use super::RELAYED;
use super::TEXT;

/// What one copy holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clip {
    pub items: Vec<Item>,
}

impl Clip {
    pub(crate) fn size(&self) -> usize {
        self.items.iter().map(|i| i.data.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The data of the item of this kind, if the copy has one. The portal's plain `text/plain`
    /// is the text.
    pub(crate) fn data_of(&self, mime: &str) -> Option<&[u8]> {
        let mime = if mime == "text/plain" { TEXT } else { mime };
        self.items
            .iter()
            .find(|i| i.mime == mime)
            .map(|i| i.data.as_slice())
    }

    /// The kinds the portal is offered, which for text includes the plain form too.
    pub(crate) fn portal_types(&self) -> Vec<&str> {
        let mut types: Vec<&str> = self.items.iter().map(|i| i.mime.as_str()).collect();
        if types.contains(&TEXT) {
            types.push("text/plain");
        }
        types.push(RELAYED);
        types
    }
}

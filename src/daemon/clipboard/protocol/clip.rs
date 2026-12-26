use super::Item;
use super::RELAYED;
use super::TEXT;
use super::{is_valid, ALLOWED, MAX_CLIP, MAX_ITEMS};
use std::io::{ErrorKind, Read, Write};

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

impl Clip {
    /// Writes one copy.
    pub fn write(&self, out: &mut impl Write) -> std::io::Result<()> {
        let clip = self;
        if clip.is_empty() || clip.items.len() > MAX_ITEMS || clip.size() > MAX_CLIP {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut body = vec![clip.items.len() as u8];
        for item in &clip.items {
            if !ALLOWED.contains(&item.mime.as_str()) {
                return Err(ErrorKind::InvalidInput.into());
            }
            body.push(item.mime.len() as u8);
            body.extend_from_slice(item.mime.as_bytes());
            body.extend_from_slice(&(item.data.len() as u32).to_be_bytes());
            body.extend_from_slice(&item.data);
        }
        let mut message = Vec::with_capacity(4 + body.len());
        message.extend_from_slice(&(body.len() as u32).to_be_bytes());
        message.extend_from_slice(&body);
        out.write_all(&message)
    }

    /// Reads one copy. A message that is too large, that holds a kind that isn't shared or data that
    /// isn't what its kind says, ends the connection: the other side isn't speaking this protocol.
    pub fn read(input: &mut impl Read) -> std::io::Result<Self> {
        let bad = || std::io::Error::from(ErrorKind::InvalidData);
        let mut length = [0u8; 4];
        input.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        if length > MAX_CLIP + 1024 {
            return Err(bad());
        }
        let mut body = vec![0u8; length];
        input.read_exact(&mut body)?;
        let mut rest = body.as_slice();
        let mut take = |n: usize| -> std::io::Result<&[u8]> {
            if rest.len() < n {
                return Err(bad());
            }
            let (head, tail) = rest.split_at(n);
            rest = tail;
            Ok(head)
        };
        let count = take(1)?[0] as usize;
        if count == 0 || count > MAX_ITEMS {
            return Err(bad());
        }
        let mut clip = Clip::default();
        for _ in 0..count {
            let mime_length = take(1)?[0] as usize;
            let mime = std::str::from_utf8(take(mime_length)?)
                .map_err(|_| bad())?
                .to_string();
            let data_length = u32::from_be_bytes(take(4)?.try_into().map_err(|_| bad())?) as usize;
            let data = take(data_length)?.to_vec();
            if !ALLOWED.contains(&mime.as_str())
                || !is_valid(&mime, &data)
                || clip.items.iter().any(|i| i.mime == mime)
            {
                return Err(bad());
            }
            clip.items.push(Item { mime, data });
        }
        if clip.size() > MAX_CLIP {
            return Err(bad());
        }
        Ok(clip)
    }
}

//! What a copy is and how it goes over the wire: the kinds that are shared, the limits, and the
//! messages that carry a copy between the computer and the device.

use std::io::{ErrorKind, Read, Write};

/// The most that is shared in one copy, all its items together. A clipboard holding more than
/// this is not something somebody is moving to a phone, and a link shouldn't be tied up by it.
pub const MAX_CLIP: usize = 16 * 1024 * 1024;

/// Most items in one copy: the same content in a few forms.
const MAX_ITEMS: usize = 4;

/// What the app is told when the computer is sharing the clipboard with it.
pub const SYNCING: u8 = 1;

pub const TEXT: &str = "text/plain;charset=utf-8";
pub const HTML: &str = "text/html";
pub const PNG: &str = "image/png";

/// The kinds of content that are shared.
const ALLOWED: [&str; 3] = [TEXT, HTML, PNG];

/// What a portal offers text as, in order of preference.
/// Offered along with a copy that came from a device, which no content has: it tells the other
/// bridges that the copy is already being passed on, so they don't read it back from the portal.
pub(super) const RELAYED: &str = "application/x-nib-clipboard";

/// One kind of content of a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub mime: String,
    pub data: Vec<u8>,
}

/// What one copy holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clip {
    pub items: Vec<Item>,
}

impl Clip {
    pub(super) fn size(&self) -> usize {
        self.items.iter().map(|i| i.data.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The data of the item of this kind, if the copy has one. The portal's plain `text/plain`
    /// is the text.
    pub(super) fn data_of(&self, mime: &str) -> Option<&[u8]> {
        let mime = if mime == "text/plain" { TEXT } else { mime };
        self.items
            .iter()
            .find(|i| i.mime == mime)
            .map(|i| i.data.as_slice())
    }

    /// The kinds the portal is offered, which for text includes the plain form too.
    pub(super) fn portal_types(&self) -> Vec<&str> {
        let mut types: Vec<&str> = self.items.iter().map(|i| i.mime.as_str()).collect();
        if types.contains(&TEXT) {
            types.push("text/plain");
        }
        types.push(RELAYED);
        types
    }
}

/// Whether `data` is what its kind says it is. Text and HTML must be UTF-8 and a PNG must start
/// like one: what comes from the device is not trusted to be anything in particular.
pub(super) fn is_valid(mime: &str, data: &[u8]) -> bool {
    match mime {
        TEXT | HTML => std::str::from_utf8(data).is_ok(),
        PNG => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        _ => false,
    }
}

/// Writes one copy.
pub fn write_clip(out: &mut impl Write, clip: &Clip) -> std::io::Result<()> {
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
pub fn read_clip(input: &mut impl Read) -> std::io::Result<Clip> {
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_shared_vectors_read_as_their_items_and_write_back_the_same_bytes() {
        use crate::daemon::test_vectors::{of, unhex};
        for v in of("clipboard-ok") {
            let wire = unhex(v[0]);
            let items = v[1]
                .split('|')
                .map(|item| {
                    let (mime, data) = item.rsplit_once('=').unwrap();
                    Item {
                        mime: mime.to_string(),
                        data: unhex(data),
                    }
                })
                .collect();
            let expected = Clip { items };
            assert_eq!(
                read_clip(&mut wire.as_slice()).unwrap(),
                expected,
                "{}",
                v[1]
            );
            let mut written = Vec::new();
            write_clip(&mut written, &expected).unwrap();
            assert_eq!(written, wire, "{}", v[1]);
        }
    }

    #[test]
    fn the_shared_vectors_that_must_be_refused_are() {
        use crate::daemon::test_vectors::{of, unhex};
        for v in of("clipboard-bad") {
            assert!(read_clip(&mut unhex(v[0]).as_slice()).is_err(), "{}", v[1]);
        }
    }

    use super::*;

    const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nrest of the image";

    fn text(s: &str) -> Item {
        Item {
            mime: TEXT.into(),
            data: s.as_bytes().to_vec(),
        }
    }

    fn clip(items: Vec<Item>) -> Clip {
        Clip { items }
    }

    #[test]
    fn a_copy_comes_out_as_it_went_in() {
        let copy = clip(vec![
            text("hello, wörld"),
            Item {
                mime: HTML.into(),
                data: b"<b>hello</b>".to_vec(),
            },
            Item {
                mime: PNG.into(),
                data: PNG_BYTES.to_vec(),
            },
        ]);
        let mut wire = Vec::new();
        write_clip(&mut wire, &copy).unwrap();
        assert_eq!(read_clip(&mut wire.as_slice()).unwrap(), copy);
        let mut empty_text = Vec::new();
        write_clip(&mut empty_text, &clip(vec![text("")])).unwrap();
        assert_eq!(
            read_clip(&mut empty_text.as_slice()).unwrap().items.len(),
            1
        );
    }

    #[test]
    fn nothing_over_the_limit_is_sent_or_accepted() {
        let big = Item {
            mime: TEXT.into(),
            data: vec![b'x'; MAX_CLIP + 1],
        };
        assert!(write_clip(&mut Vec::new(), &clip(vec![big])).is_err());
        let at_the_limit = Item {
            mime: TEXT.into(),
            data: vec![b'x'; MAX_CLIP],
        };
        let mut ok = Vec::new();
        write_clip(&mut ok, &clip(vec![at_the_limit])).unwrap();
        assert_eq!(read_clip(&mut ok.as_slice()).unwrap().size(), MAX_CLIP);
        let huge = ((MAX_CLIP + 4096) as u32).to_be_bytes();
        assert!(read_clip(&mut huge.as_slice()).is_err());
    }

    #[test]
    fn what_is_not_what_it_says_ends_the_conversation() {
        for (mime, data) in [
            (TEXT, vec![0xffu8, 0xfe]),
            (HTML, vec![0xff]),
            (PNG, b"GIF89a".to_vec()),
        ] {
            let mut wire = Vec::new();
            // Built by hand: `write_clip` would not check the data.
            let mut body = vec![1u8, mime.len() as u8];
            body.extend(mime.as_bytes());
            body.extend((data.len() as u32).to_be_bytes());
            body.extend(&data);
            wire.extend((body.len() as u32).to_be_bytes());
            wire.extend(body);
            assert!(read_clip(&mut wire.as_slice()).is_err(), "{mime}");
        }
        assert!(read_clip(&mut [0u8, 0, 0].as_slice()).is_err());
    }

    #[test]
    fn a_kind_that_is_not_shared_is_refused_both_ways() {
        let odd = Item {
            mime: "application/x-evil".into(),
            data: b"x".to_vec(),
        };
        assert!(write_clip(&mut Vec::new(), &clip(vec![odd])).is_err());
        let mime = b"application/x-evil";
        let mut body = vec![1u8, mime.len() as u8];
        body.extend(mime);
        body.extend(1u32.to_be_bytes());
        body.push(b'x');
        let mut wire = (body.len() as u32).to_be_bytes().to_vec();
        wire.extend(body);
        assert!(read_clip(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn a_kind_twice_or_too_many_items_are_refused() {
        let twice = clip(vec![text("a"), text("b")]);
        let mut wire = Vec::new();
        write_clip(&mut wire, &twice).unwrap();
        assert!(read_clip(&mut wire.as_slice()).is_err());
        assert!(write_clip(&mut Vec::new(), &Clip::default()).is_err());
    }

    #[test]
    fn plain_text_is_offered_and_asked_for_under_both_names() {
        let copy = clip(vec![text("hi")]);
        assert_eq!(copy.portal_types(), vec![TEXT, "text/plain", RELAYED]);
        assert_eq!(copy.data_of("text/plain"), Some(b"hi".as_slice()));
        assert_eq!(copy.data_of(TEXT), Some(b"hi".as_slice()));
        assert_eq!(copy.data_of(PNG), None);
    }
}

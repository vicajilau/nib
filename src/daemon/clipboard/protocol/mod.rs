//! What a copy is and how it goes over the wire: the kinds that are shared, the limits, and the
//! messages that carry a copy between the computer and the device.

mod clip;
mod item;
pub use clip::Clip;
pub use item::Item;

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

/// Whether `data` is what its kind says it is. Text and HTML must be UTF-8 and a PNG must start
/// like one: what comes from the device is not trusted to be anything in particular.
pub(super) fn is_valid(mime: &str, data: &[u8]) -> bool {
    match mime {
        TEXT | HTML => std::str::from_utf8(data).is_ok(),
        PNG => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        _ => false,
    }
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
                Clip::read(&mut wire.as_slice()).unwrap(),
                expected,
                "{}",
                v[1]
            );
            let mut written = Vec::new();
            expected.write(&mut written).unwrap();
            assert_eq!(written, wire, "{}", v[1]);
        }
    }

    #[test]
    fn the_shared_vectors_that_must_be_refused_are() {
        use crate::daemon::test_vectors::{of, unhex};
        for v in of("clipboard-bad") {
            assert!(Clip::read(&mut unhex(v[0]).as_slice()).is_err(), "{}", v[1]);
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
        copy.write(&mut wire).unwrap();
        assert_eq!(Clip::read(&mut wire.as_slice()).unwrap(), copy);
        let mut empty_text = Vec::new();
        clip(vec![text("")]).write(&mut empty_text).unwrap();
        assert_eq!(
            Clip::read(&mut empty_text.as_slice()).unwrap().items.len(),
            1
        );
    }

    #[test]
    fn nothing_over_the_limit_is_sent_or_accepted() {
        let big = Item {
            mime: TEXT.into(),
            data: vec![b'x'; MAX_CLIP + 1],
        };
        assert!(clip(vec![big]).write(&mut Vec::new()).is_err());
        let at_the_limit = Item {
            mime: TEXT.into(),
            data: vec![b'x'; MAX_CLIP],
        };
        let mut ok = Vec::new();
        clip(vec![at_the_limit]).write(&mut ok).unwrap();
        assert_eq!(Clip::read(&mut ok.as_slice()).unwrap().size(), MAX_CLIP);
        let huge = ((MAX_CLIP + 4096) as u32).to_be_bytes();
        assert!(Clip::read(&mut huge.as_slice()).is_err());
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
            assert!(Clip::read(&mut wire.as_slice()).is_err(), "{mime}");
        }
        assert!(Clip::read(&mut [0u8, 0, 0].as_slice()).is_err());
    }

    #[test]
    fn a_kind_that_is_not_shared_is_refused_both_ways() {
        let odd = Item {
            mime: "application/x-evil".into(),
            data: b"x".to_vec(),
        };
        assert!(clip(vec![odd]).write(&mut Vec::new()).is_err());
        let mime = b"application/x-evil";
        let mut body = vec![1u8, mime.len() as u8];
        body.extend(mime);
        body.extend(1u32.to_be_bytes());
        body.push(b'x');
        let mut wire = (body.len() as u32).to_be_bytes().to_vec();
        wire.extend(body);
        assert!(Clip::read(&mut wire.as_slice()).is_err());
    }

    #[test]
    fn a_kind_twice_or_too_many_items_are_refused() {
        let twice = clip(vec![text("a"), text("b")]);
        let mut wire = Vec::new();
        twice.write(&mut wire).unwrap();
        assert!(Clip::read(&mut wire.as_slice()).is_err());
        assert!(Clip::default().write(&mut Vec::new()).is_err());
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

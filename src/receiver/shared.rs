//! What this computer shares of its clipboard with the one that streams to it, and what it puts
//! in its own clipboard of what that one copied. Text is what both ends always have in common, so
//! it wins when there is both; a picture is shared when there is no text.

use nib_core::clipboard::{is_valid, Clip, Item, MAX_CLIP, PNG, TEXT};

/// What the clipboard of this computer held when it changed: its text, and its picture as PNG, if
/// it has them.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Held {
    pub text: Option<String>,
    pub png: Option<Vec<u8>>,
}

/// The copy to send to the other computer: the text if there is any, otherwise the picture, as
/// long as it is a PNG that fits. Nothing if there is nothing to share.
pub fn outgoing(held: Held) -> Option<Clip> {
    if let Some(text) = held.text.filter(|text| !text.is_empty()) {
        return Some(one(TEXT, text.into_bytes()));
    }
    held.png
        .filter(|png| is_valid(PNG, png) && png.len() <= MAX_CLIP)
        .map(|png| one(PNG, png))
}

fn one(mime: &str, data: Vec<u8>) -> Clip {
    Clip {
        items: vec![Item {
            mime: mime.to_string(),
            data,
        }],
    }
}

/// What to put in the clipboard of this computer of what the other one copied.
#[derive(Debug, PartialEq)]
pub enum Arrived<'a> {
    Text(&'a str),
    Picture(&'a [u8]),
}

/// The text of a copy if it has some, otherwise its picture. Nothing for a copy that has neither,
/// such as one that only holds formatted text.
pub fn incoming(clip: &Clip) -> Option<Arrived<'_>> {
    let text = clip
        .data_of(TEXT)
        .and_then(|data| std::str::from_utf8(data).ok());
    if let Some(text) = text {
        return Some(Arrived::Text(text));
    }
    clip.data_of(PNG)
        .filter(|png| is_valid(PNG, png))
        .map(Arrived::Picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn png(extra: usize) -> Vec<u8> {
        let mut data = PNG_HEADER.to_vec();
        data.extend(std::iter::repeat_n(0, extra));
        data
    }

    #[test]
    fn text_is_shared_and_wins_over_a_picture() {
        let clip = outgoing(Held {
            text: Some("hello".into()),
            png: Some(png(4)),
        })
        .unwrap();
        assert_eq!(clip.items.len(), 1);
        assert_eq!(clip.data_of(TEXT), Some(&b"hello"[..]));
    }

    #[test]
    fn a_picture_is_shared_when_there_is_no_text() {
        let data = png(10);
        let clip = outgoing(Held {
            text: None,
            png: Some(data.clone()),
        })
        .unwrap();
        assert_eq!(clip.data_of(PNG), Some(data.as_slice()));
        // An empty text is no text.
        let clip = outgoing(Held {
            text: Some(String::new()),
            png: Some(data.clone()),
        })
        .unwrap();
        assert_eq!(clip.data_of(PNG), Some(data.as_slice()));
    }

    #[test]
    fn what_is_not_a_png_or_is_too_big_is_not_shared() {
        assert!(outgoing(Held::default()).is_none());
        let not_png = Held {
            text: None,
            png: Some(b"GIF89a".to_vec()),
        };
        assert!(outgoing(not_png).is_none());
        let too_big = Held {
            text: None,
            png: Some(png(MAX_CLIP)),
        };
        assert!(outgoing(too_big).is_none());
        let just_fits = Held {
            text: None,
            png: Some(png(MAX_CLIP - PNG_HEADER.len())),
        };
        assert!(outgoing(just_fits).is_some());
    }

    #[test]
    fn what_arrives_is_its_text_or_else_its_picture() {
        let text = one(TEXT, b"words".to_vec());
        assert_eq!(incoming(&text), Some(Arrived::Text("words")));

        let data = png(3);
        let picture = one(PNG, data.clone());
        assert_eq!(incoming(&picture), Some(Arrived::Picture(data.as_slice())));

        let both = Clip {
            items: vec![
                Item {
                    mime: PNG.into(),
                    data: data.clone(),
                },
                Item {
                    mime: TEXT.into(),
                    data: b"words".to_vec(),
                },
            ],
        };
        assert_eq!(incoming(&both), Some(Arrived::Text("words")));
    }

    #[test]
    fn what_arrives_but_cannot_be_used_is_ignored() {
        let html_only = one("text/html", b"<b>x</b>".to_vec());
        assert_eq!(incoming(&html_only), None);
        let broken_picture = one(PNG, b"nope".to_vec());
        assert_eq!(incoming(&broken_picture), None);
        let broken_text = one(TEXT, vec![0xff, 0xfe]);
        assert_eq!(incoming(&broken_text), None);
    }
}

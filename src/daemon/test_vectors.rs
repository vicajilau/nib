//! The vectors the host shares with the Kotlin, Swift and Dart tests, in
//! `test-vectors/protocol.txt`: the file says what each line is.

const FILE: &str = include_str!("../../test-vectors/protocol.txt");

/// The fields (after the first) of every vector of `kind`.
pub fn of(kind: &str) -> Vec<Vec<&'static str>> {
    let found: Vec<Vec<&'static str>> = FILE
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .map(|fields| fields[1..].to_vec())
        .collect();
    assert!(!found.is_empty(), "no `{kind}` vectors in the file");
    found
}

pub fn unhex(text: &str) -> Vec<u8> {
    assert_eq!(text.len() % 2, 0, "odd hex: {text}");
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

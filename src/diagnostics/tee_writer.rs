use super::remember;
use super::LOG;
use crate::daemon::sync::lock;
use std::io::{self, Write};

pub struct TeeWriter;

impl Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // A closed terminal must not stop the log being kept.
        let _ = io::stderr().write_all(buf);
        remember(&mut lock(&LOG), &String::from_utf8_lossy(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

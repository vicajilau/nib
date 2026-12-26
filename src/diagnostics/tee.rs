use super::TeeWriter;
use tracing_subscriber::fmt::MakeWriter;

/// The log's writer: it goes to the terminal as before, and the lines are also kept.
pub struct Tee;

impl<'a> MakeWriter<'a> for Tee {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> TeeWriter {
        TeeWriter
    }
}

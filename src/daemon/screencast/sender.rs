//! Sending the encoded frames to the device, as the link allows.

use super::stats::Stats;
use crate::daemon::bitrate::{self, Bitrate};
use crate::daemon::frame_gate::{ask_for_key_frame, FrameGate, Verdict};
use crate::daemon::mux::SharedCongestion;
use gstreamer::prelude::*;
use gstreamer_app::AppSink;
use std::io::Write;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Takes the encoded frames as the pipeline makes them and sends them to the client, as the link
/// allows: it drops frames it can't carry, and tunes the encoder's bitrate to the link.
pub(super) struct FrameSender {
    gate: FrameGate,
    bitrate: Bitrate,
    encoder: Option<gstreamer::Element>,
    /// What the encoder's bitrate property counts, per kbit/s.
    units: u32,
    congestion: SharedCongestion,
    /// Set when the capture starts again after a pause, so the video waits for a key frame.
    resumed: Arc<AtomicBool>,
    client: Arc<Mutex<Option<TcpStream>>>,
    stats: Stats,
}

impl FrameSender {
    /// The video is encoded at what the link can carry, up to the most the app asks for.
    pub(super) fn new(
        pipeline: &gstreamer::Pipeline,
        congestion: SharedCongestion,
        resumed: Arc<AtomicBool>,
        client: Arc<Mutex<Option<TcpStream>>>,
    ) -> Self {
        let encoder = pipeline.by_name("enc");
        let units = encoder
            .as_ref()
            .and_then(|e| e.factory())
            .map_or(1, |f| bitrate::units_per_kbps(f.name().as_str()));
        Self {
            gate: FrameGate::default(),
            bitrate: Bitrate::new(),
            encoder,
            units,
            congestion,
            resumed,
            client,
            stats: Stats::new(std::time::Instant::now()),
        }
    }

    pub(super) fn send_next(
        &mut self,
        appsink: &AppSink,
    ) -> Result<gstreamer::FlowSuccess, gstreamer::FlowError> {
        let sample = appsink
            .pull_sample()
            .map_err(|_| gstreamer::FlowError::Error)?;
        let buffer = sample.buffer().ok_or(gstreamer::FlowError::Error)?;
        // A link that cannot keep up gets fewer frames, not later ones.
        let is_key = !buffer.flags().contains(gstreamer::BufferFlags::DELTA_UNIT);
        let congested = self.congestion.is_congested();
        let now = std::time::Instant::now();
        if self.resumed.swap(false, Ordering::SeqCst) {
            self.gate.wait_for_key(now);
        }
        if let (Some(kbps), Some(encoder)) = (self.bitrate.update(congested, now), &self.encoder) {
            tracing::debug!("Video bitrate now {kbps} kbit/s");
            encoder.set_property_from_str("bitrate", &(kbps * self.units).to_string());
        }
        match self.gate.judge(congested, is_key, now) {
            Verdict::Send => {}
            Verdict::Drop {
                ask_for_key_frame: ask,
            } => {
                if ask {
                    ask_for_key_frame(appsink.upcast_ref());
                }
                self.stats.dropped();
                self.report(now);
                return Ok(gstreamer::FlowSuccess::Ok);
            }
        }
        let map = buffer
            .map_readable()
            .map_err(|_| gstreamer::FlowError::Error)?;
        write_frame(&self.client, map.as_slice());
        self.stats.sent(map.as_slice().len(), now);
        self.report(now);
        Ok(gstreamer::FlowSuccess::Ok)
    }

    /// Says how the video is doing, every few seconds: with `RUST_LOG=nib=debug` it shows whether
    /// a stream that is not smooth is short of frames, dropping them, or waiting for the link.
    fn report(&mut self, now: std::time::Instant) {
        if let Some(r) = self.stats.report(now) {
            let summary = format!(
                "{:.1} fps sent, {} dropped, {} kbit/s, longest gap {} ms, encoder at {} kbit/s{}",
                r.fps(),
                r.dropped,
                r.kbps,
                r.longest_gap_ms,
                self.bitrate.current(),
                if self.congestion.is_congested() {
                    ", link behind"
                } else {
                    ""
                },
            );
            tracing::debug!("Video: {summary}");
            crate::diagnostics::note_video(summary);
        }
    }
}

/// Writes one frame, with its length in front, to the client, if there is one and it is not busy
/// being replaced. A client that can't be written to is let go.
fn write_frame(client: &Mutex<Option<TcpStream>>, frame: &[u8]) {
    let Ok(mut guard) = client.try_lock() else {
        return;
    };
    if let Some(stream) = guard.as_mut() {
        let len_bytes = (frame.len() as u32).to_be_bytes();
        if stream.write_all(&len_bytes).is_err()
            || stream.write_all(frame).is_err()
            || stream.flush().is_err()
        {
            tracing::warn!("Failed to write frame to video TCP stream; client disconnected");
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (far, _) = listener.accept().unwrap();
        (near, far)
    }

    #[test]
    fn a_frame_goes_with_its_length_in_front() {
        let (near, mut far) = pair();
        let client = Mutex::new(Some(near));
        write_frame(&client, b"abc");
        write_frame(&client, b"de");
        let mut got = [0u8; 4 + 3 + 4 + 2];
        far.read_exact(&mut got).unwrap();
        assert_eq!(&got[..4], &3u32.to_be_bytes());
        assert_eq!(&got[4..7], b"abc");
        assert_eq!(&got[7..11], &2u32.to_be_bytes());
        assert_eq!(&got[11..], b"de");
        assert!(client.lock().unwrap().is_some());
    }

    #[test]
    fn with_no_client_the_frame_is_dropped_quietly() {
        let client = Mutex::new(None);
        write_frame(&client, b"abc");
        assert!(client.lock().unwrap().is_none());
    }

    #[test]
    fn a_client_being_replaced_is_not_waited_for() {
        let (near, mut far) = pair();
        let client = Mutex::new(Some(near));
        let busy = client.lock().unwrap();
        write_frame(&client, b"abc");
        drop(busy);
        far.set_nonblocking(true).unwrap();
        let mut got = [0u8; 1];
        assert!(
            far.read(&mut got).is_err(),
            "nothing should have been written"
        );
        assert!(client.lock().unwrap().is_some());
    }

    #[test]
    fn a_client_that_went_away_is_let_go() {
        let (near, far) = pair();
        drop(far);
        let client = Mutex::new(Some(near));
        // The first writes may still be accepted by the system: keep going until it notices.
        for _ in 0..200 {
            write_frame(&client, &[0u8; 64 * 1024]);
            if client.lock().unwrap().is_none() {
                return;
            }
        }
        panic!("the client that went away was never let go");
    }
}

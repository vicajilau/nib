//! Playing the sound a computer sends: raw 16-bit stereo samples at 48 kHz, as they come.

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::AppSrc;

/// The port the computer serves its sound on.
pub const SOUND_PORT: u16 = 6002;

/// The bytes of one sample of both speakers.
const FRAME: usize = 4;

/// A pipeline that plays what it is handed on this computer's speakers.
pub struct Player {
    pipeline: gst::Pipeline,
    source: AppSrc,
    /// The start of a sample that came cut in two, for the rest to complete.
    pending: Vec<u8>,
}

impl Player {
    /// A player to the speakers the system has chosen.
    pub fn new() -> Result<Self, String> {
        Self::to("autoaudiosink")
    }

    fn to(sink: &str) -> Result<Self, String> {
        gst::init().map_err(|e| e.to_string())?;
        let description = format!(
            "appsrc name=source is-live=true format=time do-timestamp=true \
             caps=audio/x-raw,format=S16LE,rate=48000,channels=2,layout=interleaved \
             ! audioconvert ! audioresample ! {sink}"
        );
        let pipeline = gst::parse::launch(&description)
            .map_err(|e| e.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "The player is not a pipeline".to_string())?;
        let source = pipeline
            .by_name("source")
            .ok_or("The player has no source")?
            .downcast::<AppSrc>()
            .map_err(|_| "source is not an appsrc".to_string())?;
        pipeline
            .set_state(gst::State::Playing)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            pipeline,
            source,
            pending: Vec::new(),
        })
    }

    /// Plays these samples.
    pub fn push(&mut self, samples: &[u8]) -> Result<(), String> {
        // A sample is a left and a right of two bytes each; the link may cut one in two.
        self.pending.extend_from_slice(samples);
        let whole = self.pending.len() / FRAME * FRAME;
        if whole == 0 {
            return Ok(());
        }
        let rest = self.pending.split_off(whole);
        let ready = std::mem::replace(&mut self.pending, rest);
        self.source
            .push_buffer(gst::Buffer::from_slice(ready))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_accepted_by_a_player_that_plays_nowhere() {
        let Ok(mut player) = Player::to("fakesink sync=false") else {
            eprintln!("skipped: GStreamer cannot play here");
            return;
        };
        // A tenth of a second of silence, a hundred times.
        for _ in 0..100 {
            player.push(&[0u8; 48_000 / 10 * 4]).unwrap();
        }
        // Cut in the middle of a sample, what is left waits for the rest.
        player.push(&[0u8; 5]).unwrap();
        assert_eq!(player.pending.len(), 1);
        player.push(&[0u8; 3]).unwrap();
        assert!(player.pending.is_empty());
    }
}

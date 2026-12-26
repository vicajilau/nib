use crate::daemon::frame_gate::ask_for_key_frame;
use gstreamer::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// A hold on the running capture, to pause it and start it again from another task.
///
/// Pausing closes a valve right after the capture instead of changing the pipeline's state: the
/// frames are dropped before they are converted and encoded, which is where the cost is, and
/// nothing has to be stopped and started again. Pausing the pipeline itself could not be undone
/// with a live PipeWire source and a hardware encoder: it failed to change its state back.
#[derive(Clone)]
pub struct CaptureHandle {
    pub(crate) valve: gstreamer::Element,
    pub(crate) sink: gstreamer::Element,
    pub(crate) resumed: Arc<AtomicBool>,
}

impl CaptureHandle {
    /// Stops encoding. Nothing is sent until [`CaptureHandle::resume`].
    pub fn pause(&self) {
        self.valve.set_property("drop", true);
    }

    /// Encodes again. The video restarts from a key frame, as the frames before the pause are
    /// no use to the device.
    pub fn resume(&self) {
        self.resumed.store(true, Ordering::SeqCst);
        self.valve.set_property("drop", false);
        ask_for_key_frame(&self.sink);
    }
}

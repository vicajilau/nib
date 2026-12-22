package dev.victorcarreras.nib

import org.junit.Assert.assertEquals
import org.junit.Test

class SpeakerPlayerTest {
    @Test
    fun onlyWholeFramesAreHandedToTheOutput() {
        assertEquals(0, SpeakerPlayer.wholeFrames(3))
        assertEquals(4, SpeakerPlayer.wholeFrames(4))
        assertEquals(4, SpeakerPlayer.wholeFrames(7))
        assertEquals(16384, SpeakerPlayer.wholeFrames(16385))
    }

    @Test
    fun aShortWaitIsLeftAlone() {
        assertEquals(0, SpeakerPlayer.backlogToSkip(0))
        assertEquals(0, SpeakerPlayer.backlogToSkip(SpeakerPlayer.MAX_BACKLOG_BYTES))
    }

    @Test
    fun aLongWaitIsCutDownToWhatIsKeptInWholeFrames() {
        val waiting = SpeakerPlayer.MAX_BACKLOG_BYTES + 3 * 4 + 2
        val skip = SpeakerPlayer.backlogToSkip(waiting)
        assertEquals(0, skip % SpeakerPlayer.FRAME_BYTES)
        assertEquals(true, waiting - skip >= SpeakerPlayer.KEEP_BYTES)
        assertEquals(true, waiting - skip < SpeakerPlayer.KEEP_BYTES + SpeakerPlayer.FRAME_BYTES)
    }

    @Test
    fun theKeptSoundIsAFortiethOfASecondAndTheLimitAFifth() {
        assertEquals(7680, SpeakerPlayer.KEEP_BYTES)
        assertEquals(38400, SpeakerPlayer.MAX_BACKLOG_BYTES)
    }
}

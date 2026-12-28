package dev.victorcarreras.nib

import android.content.Context
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.util.Log
import dev.victorcarreras.nib.CameraProtocol.Mode

/**
 * What the device's cameras can do, for the hello: which of them there are and the ways each can
 * film that this device can also code as H.264, which is what the computer is sent.
 */
object CameraCapabilities {
    private const val TAG = "NibCamera"

    /** The hello's camera lines, or nothing if the device has no camera it can use. */
    fun hello(context: Context): String = try {
        val manager = context.getSystemService(CameraManager::class.java)
        listOf(true to "front", false to "back").joinToString("") { (front, name) ->
            val id = find(manager, front)
            val modes = id?.let { CameraProtocol.offer(modes(manager, it)) }.orEmpty()
            CameraProtocol.helloLine(name, modes)
        }
    } catch (e: Exception) {
        // A device whose cameras can't be listed simply isn't offered as a camera.
        Log.w(TAG, "Couldn't list the cameras: ${e.message}")
        ""
    }

    /** The camera facing the screen's side or the other, or null if there is none. */
    fun find(manager: CameraManager, front: Boolean): String? {
        val wanted = if (front) CameraCharacteristics.LENS_FACING_FRONT else CameraCharacteristics.LENS_FACING_BACK
        return manager.cameraIdList.firstOrNull { id ->
            manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING) == wanted
        }
    }

    /** The ways this camera can film that the H.264 encoder can code. */
    private fun modes(manager: CameraManager, id: String): List<Mode> {
        val characteristics = manager.getCameraCharacteristics(id)
        val map = characteristics.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP) ?: return emptyList()
        val aeMax = characteristics.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)
            ?.maxOfOrNull { it.upper } ?: 30
        val encoder = encoderCapabilities() ?: return emptyList()
        return (map.getOutputSizes(MediaCodec::class.java) ?: emptyArray()).mapNotNull { size ->
            val duration = map.getOutputMinFrameDuration(MediaCodec::class.java, size)
            val cameraFps = if (duration > 0) (1_000_000_000L / duration).toInt() else 30
            val fps = minOf(cameraFps, aeMax, 30)
            if (fps < 1) return@mapNotNull null
            val supported = encoder.areSizeAndRateSupported(size.width, size.height, fps.toDouble())
            if (supported) Mode(size.width, size.height, fps) else null
        }
    }

    private fun encoderCapabilities(): MediaCodecInfo.VideoCapabilities? =
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
            .filter { it.isEncoder && it.supportedTypes.any { type -> type.equals(MediaFormat.MIMETYPE_VIDEO_AVC, true) } }
            .map { it.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).videoCapabilities }
            .firstOrNull()
}

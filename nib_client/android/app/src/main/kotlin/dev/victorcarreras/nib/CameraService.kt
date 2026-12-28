package dev.victorcarreras.nib

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.content.ContextCompat
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Keeps the camera usable while the app is not on the screen, and tells the person it is in use.
 *
 * Android takes the camera from an app that is put away, to keep one from filming without the
 * person knowing. A service in the foreground of the camera type is how an app says it is filming
 * on purpose, and it must show a notification for as long as it lasts. It does nothing itself: the
 * [CameraSender] films, and starts this for as long as it does.
 */
class CameraService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL, getString(R.string.camera_channel_name), NotificationManager.IMPORTANCE_LOW),
            )
        }
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else @Suppress("DEPRECATION") Notification.Builder(this)
        val notification = builder
            .setSmallIcon(android.R.drawable.ic_menu_camera)
            .setContentTitle(getString(R.string.camera_notification_title))
            .setContentText(getString(R.string.camera_notification_text))
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA)
        } else {
            startForeground(ID, notification)
        }
        ready.countDown()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        ready = CountDownLatch(1)
        super.onDestroy()
    }

    companion object {
        private const val TAG = "NibCamera"
        private const val CHANNEL = "camera"
        private const val ID = 6005

        @Volatile private var ready = CountDownLatch(1)

        /**
         * Starts the service. False if Android does not allow it now, as when the app is not on the
         * screen and was not already running one: the camera can't be used then either.
         */
        fun start(context: Context): Boolean {
            ready = CountDownLatch(1)
            return try {
                ContextCompat.startForegroundService(context, Intent(context, CameraService::class.java))
                true
            } catch (e: Exception) {
                Log.w(TAG, "The camera's service could not start: ${e.message}")
                false
            }
        }

        /** Waits until the service is in the foreground, which is when the camera may be opened. */
        fun awaitReady(millis: Long): Boolean = ready.await(millis, TimeUnit.MILLISECONDS)

        fun stop(context: Context) {
            context.stopService(Intent(context, CameraService::class.java))
        }
    }
}

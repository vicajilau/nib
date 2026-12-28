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
import android.os.Handler
import android.os.Looper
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
 * [CameraSender] films, and starts this for as long as it does. When the filming ends it stays a
 * minute more, saying that it waits, so that a link that comes back finds the camera still
 * allowed.
 */
class CameraService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val notification = notification(this, waiting = false)
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA)
        } else {
            startForeground(ID, notification)
        }
        alive = true
        ready.countDown()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        alive = false
        ready = CountDownLatch(1)
        super.onDestroy()
    }

    companion object {
        private const val TAG = "NibCamera"
        private const val CHANNEL = "camera"
        private const val ID = 6005

        /**
         * How long the service stays after the camera stopped, waiting for the link to come back.
         * It is what the computer waits too. While it lives, Android lets the camera be opened
         * again even if the app is not on the screen, which it would not allow to start anew.
         */
        private const val WAIT_MS = 60_000L

        private val main = Handler(Looper.getMainLooper())
        private val giveUp = Runnable { appContext?.let { stop(it) } }
        @Volatile private var appContext: Context? = null

        /** Whether the service is in the foreground now. */
        @Volatile private var alive = false

        @Volatile private var ready = CountDownLatch(1)

        /**
         * Starts the service. False if Android does not allow it now, as when the app is not on the
         * screen and was not already running one: the camera can't be used then either.
         */
        fun start(context: Context): Boolean {
            main.removeCallbacks(giveUp)
            if (alive) {
                // Already in the foreground, as when it waited for a link: it only says again that
                // the camera is in use. Starting it anew is what Android may refuse.
                runCatching {
                    context.getSystemService(NotificationManager::class.java)
                        .notify(ID, notification(context, waiting = false))
                }
                return true
            }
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
            main.removeCallbacks(giveUp)
            alive = false
            context.stopService(Intent(context, CameraService::class.java))
        }

        /**
         * The camera stopped, perhaps because the link dropped: the service stays for a while with a
         * notification that says it is waiting, and not that the camera is in use, and goes if
         * nothing comes back.
         */
        fun waiting(context: Context) {
            if (!alive) return
            appContext = context.applicationContext
            runCatching {
                context.getSystemService(NotificationManager::class.java)
                    .notify(ID, notification(context, waiting = true))
            }
            main.removeCallbacks(giveUp)
            main.postDelayed(giveUp, WAIT_MS)
        }

        private fun notification(context: Context, waiting: Boolean): Notification {
            val manager = context.getSystemService(NotificationManager::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                manager.createNotificationChannel(
                    NotificationChannel(CHANNEL, context.getString(R.string.camera_channel_name), NotificationManager.IMPORTANCE_LOW),
                )
            }
            val open = PendingIntent.getActivity(
                context,
                0,
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val builder = if (Build.VERSION.SDK_INT >= 26) {
                Notification.Builder(context, CHANNEL)
            } else {
                @Suppress("DEPRECATION") Notification.Builder(context)
            }
            return builder
                .setSmallIcon(android.R.drawable.ic_menu_camera)
                .setContentTitle(context.getString(if (waiting) R.string.camera_waiting_title else R.string.camera_notification_title))
                .setContentText(context.getString(if (waiting) R.string.camera_waiting_text else R.string.camera_notification_text))
                .setContentIntent(open)
                .setOngoing(true)
                .build()
        }
    }
}

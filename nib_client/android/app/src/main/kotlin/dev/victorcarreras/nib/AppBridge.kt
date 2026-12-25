package dev.victorcarreras.nib

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Build
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * Answers Dart's questions about the app itself over the `dev.victorcarreras.nib/app` channel,
 * for the update notice: the version, who installed the app, and opening a project address.
 */
class AppBridge(private val activity: Activity, messenger: BinaryMessenger) {
    init {
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            when (call.method) {
                "info" -> result.success(mapOf("version" to appVersion(), "installer" to installerPackage()))
                "openUrl" -> {
                    val url = call.argument<String>("url")
                    // Only this project's own addresses, whatever Dart asks for.
                    if (url == null || !url.startsWith(PROJECT_URL)) {
                        result.error("bad_url", "Not an address of the project", null)
                    } else {
                        try {
                            activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                            result.success(null)
                        } catch (e: ActivityNotFoundException) {
                            result.error("no_browser", "No app can open the address", null)
                        }
                    }
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun appVersion(): String? =
        activity.packageManager.getPackageInfo(activity.packageName, 0).versionName

    /** The package that installed the app, or null when it came from a file or the browser. */
    private fun installerPackage(): String? {
        val packages = activity.packageManager
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            packages.getInstallSourceInfo(activity.packageName).installingPackageName
        } else {
            @Suppress("DEPRECATION")
            packages.getInstallerPackageName(activity.packageName)
        }
    }

    private companion object {
        const val CHANNEL = "dev.victorcarreras.nib/app"
        const val PROJECT_URL = "https://github.com/vicajilau/nib/"
    }
}

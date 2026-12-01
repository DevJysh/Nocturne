package com.nocturne.app

import android.app.NativeActivity
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.os.Bundle
import android.view.WindowManager

/**
 * Host NativeActivity for Nocturne on Android (Slint backend-android-activity-06).
 *
 * Security invariants enforced at launch:
 * - FLAG_SECURE is set before any view renders (blocks screenshots & hides recents preview).
 * - No network permissions exist in the manifest.
 * - Microphone permission is NEVER requested here; only on demand when recording starts.
 */
class MainActivity : NativeActivity() {

    lateinit var platformBridge: NocturnePlatformBridge
        private set

    override fun onCreate(savedInstanceState: Bundle?) {
        // Apply FLAG_SECURE immediately before rendering any UI. Debug builds
        // leave it off only so automated screenshots can be captured.
        val debuggable = (applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        if (!debuggable) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        // Build the bridge before super.onCreate(): NativeActivity starts the
        // Rust android_main thread from there, and it looks the bridge up.
        platformBridge = NocturnePlatformBridge(this)
        platformBridge.ensureNotificationChannels()
        super.onCreate(savedInstanceState)
    }

    @Deprecated("Forwarded to NocturnePlatformBridge for on-demand mic permission")
    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        if (!platformBridge.handlePermissionResult(requestCode, grantResults)) {
            super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        }
    }

    @Deprecated("Forwarded to NocturnePlatformBridge for SAF file picker")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!platformBridge.handleActivityResult(requestCode, resultCode, data)) {
            super.onActivityResult(requestCode, resultCode, data)
        }
    }
}

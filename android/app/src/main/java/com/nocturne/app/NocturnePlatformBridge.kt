package com.nocturne.app

import android.Manifest
import android.app.Activity
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.Looper
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.view.WindowManager
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import java.security.KeyStore
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Thin Kotlin/JNI platform shim for Nocturne's Rust `nocturne-platform` crate.
 * Works directly with `android.app.NativeActivity` (Slint `backend-android-activity-06`).
 */
class NocturnePlatformBridge(private val activity: Activity) {

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"
        private const val CIPHER_TRANSFORMATION = "AES/GCM/NoPadding"
        private const val GCM_TAG_BITS = 128

        const val CHANNEL_EVENTS = "event_reminders"
        const val CHANNEL_BACKUP = "backup_reminders"

        private const val PREFS_NAME = "nocturne_platform_prefs"
        private const val KEY_MIC_REQUESTED = "mic_permission_requested"

        private const val REQ_MIC_PERMISSION = 4101
        private const val REQ_OPEN_DOCUMENT = 4102
        private const val REQ_CREATE_DOCUMENT = 4103
    }

    @Volatile
    private var lastPickedFileName: String? = null

    private val pendingMicLatch = AtomicReference<CountDownLatch?>(null)
    private val pendingMicResult = AtomicInteger(0)

    private val pendingPickLatch = AtomicReference<CountDownLatch?>(null)
    private val pendingPickUri = AtomicReference<Uri?>(null)

    private val pendingSaveLatch = AtomicReference<CountDownLatch?>(null)
    private val pendingSaveUri = AtomicReference<Uri?>(null)

    fun handlePermissionResult(requestCode: Int, grantResults: IntArray): Boolean {
        if (requestCode != REQ_MIC_PERMISSION) return false
        val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
        pendingMicResult.set(if (granted) 1 else 2)
        pendingMicLatch.getAndSet(null)?.countDown()
        return true
    }

    fun handleActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        return when (requestCode) {
            REQ_OPEN_DOCUMENT -> {
                pendingPickUri.set(if (resultCode == Activity.RESULT_OK) data?.data else null)
                pendingPickLatch.getAndSet(null)?.countDown()
                true
            }
            REQ_CREATE_DOCUMENT -> {
                pendingSaveUri.set(if (resultCode == Activity.RESULT_OK) data?.data else null)
                pendingSaveLatch.getAndSet(null)?.countDown()
                true
            }
            else -> false
        }
    }

    // --- Biometrics ---

    /**
     * Returns: 0 = Available, 1 = NotEnrolled, 2 = HardwareUnavailable, 3 = Unsupported
     */
    fun getBiometricStatus(): Int {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val manager = activity.getSystemService(BiometricManager::class.java) ?: return 3
            return when (manager.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG)) {
                BiometricManager.BIOMETRIC_SUCCESS -> 0
                BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED -> 1
                BiometricManager.BIOMETRIC_ERROR_HW_UNAVAILABLE -> 2
                else -> 3
            }
        }
        return if (activity.packageManager.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT)) 0 else 3
    }

    /**
     * Blocks the calling Rust worker thread while presenting platform BiometricPrompt on UI thread.
     * Returns: 0 = Authenticated, 1 = Cancelled, 2 = UseFallbackPin, 3 = Failed, 4 = Lockout
     */
    fun authenticateBiometricBlocking(
        title: String,
        subtitle: String,
        negativeButtonText: String,
        allowDeviceCredential: Boolean,
    ): Int {
        check(Looper.myLooper() != Looper.getMainLooper()) {
            "authenticateBiometricBlocking must not run on the Android UI thread"
        }
        val latch = CountDownLatch(1)
        val outcome = AtomicInteger(3)

        activity.runOnUiThread {
            val executor = ContextCompat.getMainExecutor(activity)
            val builder = BiometricPrompt.Builder(activity)
                .setTitle(title)
            if (subtitle.isNotEmpty()) {
                builder.setSubtitle(subtitle)
            }
            if (allowDeviceCredential && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                builder.setAllowedAuthenticators(
                    BiometricManager.Authenticators.BIOMETRIC_STRONG or
                        BiometricManager.Authenticators.DEVICE_CREDENTIAL
                )
            } else {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    builder.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
                }
                builder.setNegativeButton(negativeButtonText, executor) { _, _ ->
                    outcome.set(2)
                    latch.countDown()
                }
            }

            val prompt = builder.build()
            val cancellation = CancellationSignal()
            prompt.authenticate(
                cancellation,
                executor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        outcome.set(0)
                        latch.countDown()
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        val mapped = when (errorCode) {
                            BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
                            BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> 1
                            BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT,
                            BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT -> 4
                            else -> 3
                        }
                        outcome.set(mapped)
                        latch.countDown()
                    }
                }
            )
        }

        latch.await(120, TimeUnit.SECONDS)
        return outcome.get()
    }

    // --- Android Keystore / StrongBox ---

    fun isStrongBoxAvailable(): Boolean {
        return activity.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)
    }

    private fun getOrCreateKey(alias: String): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = ks.getKey(alias, null) as? SecretKey
        if (existing != null) return existing

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        fun buildSpec(useStrongBox: Boolean): KeyGenParameterSpec {
            val builder = KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setRandomizedEncryptionRequired(true)
                .setUserAuthenticationRequired(true)
                .setInvalidatedByBiometricEnrollment(true)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                builder.setUserAuthenticationParameters(
                    15,
                    KeyProperties.AUTH_BIOMETRIC_STRONG
                )
            } else {
                @Suppress("DEPRECATION")
                builder.setUserAuthenticationValidityDurationSeconds(15)
            }

            if (useStrongBox && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                builder.setIsStrongBoxBacked(true)
            }
            return builder.build()
        }

        if (isStrongBoxAvailable()) {
            try {
                generator.init(buildSpec(useStrongBox = true))
                return generator.generateKey()
            } catch (_: StrongBoxUnavailableException) {
                // Fall back to hardware TEE Keystore if StrongBox rejects the key spec.
            }
        }
        generator.init(buildSpec(useStrongBox = false))
        return generator.generateKey()
    }

    /**
     * Wraps a plaintext key using Android Keystore AES-256-GCM.
     * Packed format: [iv_len (1 byte) | iv | ciphertext].
     */
    fun wrapKey(alias: String, plaintext: ByteArray): ByteArray {
        val key = getOrCreateKey(alias)
        val cipher = Cipher.getInstance(CIPHER_TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key)
        val iv = cipher.iv
        val ciphertext = cipher.doFinal(plaintext)

        val out = ByteArray(1 + iv.size + ciphertext.size)
        out[0] = iv.size.toByte()
        System.arraycopy(iv, 0, out, 1, iv.size)
        System.arraycopy(ciphertext, 0, out, 1 + iv.size, ciphertext.size)
        return out
    }

    fun unwrapKey(alias: String, iv: ByteArray, ciphertext: ByteArray): ByteArray {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val key = ks.getKey(alias, null) as? SecretKey
            ?: throw IllegalStateException("Key alias not found in AndroidKeyStore: $alias")
        val cipher = Cipher.getInstance(CIPHER_TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(GCM_TAG_BITS, iv))
        return cipher.doFinal(ciphertext)
    }

    fun deleteKey(alias: String) {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        if (ks.containsAlias(alias)) {
            ks.deleteEntry(alias)
        }
    }

    // --- FLAG_SECURE ---

    fun setSecureWindow(enabled: Boolean) {
        val debuggable = (activity.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
        activity.runOnUiThread {
            if (enabled && !debuggable) {
                activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            } else {
                activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            }
        }
    }

    // --- Local Notifications (content hidden by default) ---

    fun ensureNotificationChannels() {
        val nm = activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

        val eventChannel = NotificationChannel(
            CHANNEL_EVENTS,
            "Birthday & Anniversary Reminders",
            NotificationManager.IMPORTANCE_DEFAULT
        ).apply {
            description = "Local reminders for birthdays and anniversaries"
            lockscreenVisibility = Notification.VISIBILITY_PRIVATE
        }

        val backupChannel = NotificationChannel(
            CHANNEL_BACKUP,
            "Encrypted Backup Reminders",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "Monthly reminders to back up your encrypted vault"
            lockscreenVisibility = Notification.VISIBILITY_PRIVATE
        }

        nm.createNotificationChannel(eventChannel)
        nm.createNotificationChannel(backupChannel)
    }

    fun scheduleNotification(
        id: String,
        triggerAtEpochMs: Long,
        channelId: String,
        title: String,
        body: String,
        hideContentOnLockscreen: Boolean,
    ) {
        ensureNotificationChannels()
        val alarmManager = activity.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val intent = Intent(activity, NocturneReminderReceiver::class.java).apply {
            putExtra(NocturneReminderReceiver.EXTRA_ID, id)
            putExtra(NocturneReminderReceiver.EXTRA_CHANNEL, channelId)
            putExtra(NocturneReminderReceiver.EXTRA_TITLE, title)
            putExtra(NocturneReminderReceiver.EXTRA_BODY, body)
            putExtra(NocturneReminderReceiver.EXTRA_HIDE_CONTENT, hideContentOnLockscreen)
        }
        val pending = PendingIntent.getBroadcast(
            activity,
            id.hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        alarmManager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAtEpochMs, pending)
    }

    fun cancelNotification(id: String) {
        val alarmManager = activity.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val intent = Intent(activity, NocturneReminderReceiver::class.java)
        val pending = PendingIntent.getBroadcast(
            activity,
            id.hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        alarmManager.cancel(pending)

        val nm = activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.cancel(id.hashCode())
    }

    // --- On-Demand Microphone Permission ---

    /**
     * Returns: 0 = NotRequested, 1 = Granted, 2 = Denied
     */
    fun getMicPermissionStatus(): Int {
        val granted = ContextCompat.checkSelfPermission(
            activity,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        if (granted) return 1

        val prefs = activity.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return if (prefs.getBoolean(KEY_MIC_REQUESTED, false)) 2 else 0
    }

    fun requestMicPermissionBlocking(): Int {
        check(Looper.myLooper() != Looper.getMainLooper()) {
            "requestMicPermissionBlocking must not run on the Android UI thread"
        }
        if (getMicPermissionStatus() == 1) return 1

        val prefs = activity.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit().putBoolean(KEY_MIC_REQUESTED, true).apply()

        val latch = CountDownLatch(1)
        pendingMicLatch.set(latch)
        activity.runOnUiThread {
            ActivityCompat.requestPermissions(
                activity,
                arrayOf(Manifest.permission.RECORD_AUDIO),
                REQ_MIC_PERMISSION
            )
        }
        latch.await(60, TimeUnit.SECONDS)
        return pendingMicResult.get()
    }

    // --- Storage Access Framework (SAF) File Picker ---

    fun pickFileBlocking(mimeTypesCsv: String): ByteArray? {
        check(Looper.myLooper() != Looper.getMainLooper()) {
            "pickFileBlocking must not run on the Android UI thread"
        }
        val mimeTypes = mimeTypesCsv
            .split(",")
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .ifEmpty { listOf("*/*") }
            .toTypedArray()

        val latch = CountDownLatch(1)
        pendingPickUri.set(null)
        pendingPickLatch.set(latch)

        activity.runOnUiThread {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = if (mimeTypes.size == 1) mimeTypes[0] else "*/*"
                if (mimeTypes.size > 1) {
                    putExtra(Intent.EXTRA_MIME_TYPES, mimeTypes)
                }
            }
            @Suppress("DEPRECATION")
            activity.startActivityForResult(intent, REQ_OPEN_DOCUMENT)
        }
        latch.await(300, TimeUnit.SECONDS)

        val uri = pendingPickUri.get() ?: return null
        lastPickedFileName = resolveDisplayName(uri)
        return activity.contentResolver.openInputStream(uri)?.use { it.readBytes() }
    }

    fun getLastPickedFileName(): String? = lastPickedFileName

    fun saveFileBlocking(suggestedName: String, mimeType: String, bytes: ByteArray): String? {
        check(Looper.myLooper() != Looper.getMainLooper()) {
            "saveFileBlocking must not run on the Android UI thread"
        }
        val latch = CountDownLatch(1)
        pendingSaveUri.set(null)
        pendingSaveLatch.set(latch)

        activity.runOnUiThread {
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = mimeType.ifBlank { "*/*" }
                putExtra(Intent.EXTRA_TITLE, suggestedName)
            }
            @Suppress("DEPRECATION")
            activity.startActivityForResult(intent, REQ_CREATE_DOCUMENT)
        }
        latch.await(300, TimeUnit.SECONDS)

        val uri = pendingSaveUri.get() ?: return null
        activity.contentResolver.openOutputStream(uri)?.use { out ->
            out.write(bytes)
            out.flush()
        }
        return uri.toString()
    }

    private fun resolveDisplayName(uri: Uri): String {
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0) return cursor.getString(idx)
                }
            }
        return "attachment"
    }
}

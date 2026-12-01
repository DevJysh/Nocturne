package com.nocturne.app

import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat

/**
 * Fires local reminders scheduled by [NocturnePlatformBridge].
 * Hides sensitive title/body on the lock screen by default using [NotificationCompat.VISIBILITY_PRIVATE]
 * and a generic public version ("Nocturne" / "You have a private reminder").
 */
class NocturneReminderReceiver : BroadcastReceiver() {

    companion object {
        const val EXTRA_ID = "nocturne_notif_id"
        const val EXTRA_CHANNEL = "nocturne_notif_channel"
        const val EXTRA_TITLE = "nocturne_notif_title"
        const val EXTRA_BODY = "nocturne_notif_body"
        const val EXTRA_HIDE_CONTENT = "nocturne_notif_hide_content"
    }

    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getStringExtra(EXTRA_ID) ?: return
        val channel = intent.getStringExtra(EXTRA_CHANNEL) ?: NocturnePlatformBridge.CHANNEL_EVENTS
        val title = intent.getStringExtra(EXTRA_TITLE) ?: "Nocturne"
        val body = intent.getStringExtra(EXTRA_BODY) ?: "Reminder"
        val hideContent = intent.getBooleanExtra(EXTRA_HIDE_CONTENT, true)

        val publicNotification = NotificationCompat.Builder(context, channel)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle("Nocturne")
            .setContentText("You have a private reminder")
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .setAutoCancel(true)
            .build()

        val builder = NotificationCompat.Builder(context, channel)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle(if (hideContent) "Nocturne" else title)
            .setContentText(if (hideContent) "Open Nocturne to view reminder" else body)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .setAutoCancel(true)

        if (hideContent) {
            builder
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setPublicVersion(publicNotification)
        } else {
            builder.setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        }

        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.notify(id.hashCode(), builder.build())
    }
}

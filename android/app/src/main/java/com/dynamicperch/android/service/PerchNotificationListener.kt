package com.dynamicperch.android.service

import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.media.MediaMetadata
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import com.dynamicperch.android.model.IslandStore
import com.dynamicperch.android.model.MediaUi
import com.dynamicperch.android.model.NotifUi
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class PerchNotificationListener : NotificationListenerService() {
    override fun onListenerConnected() {
        super.onListenerConnected()
        BridgeCoordinator.init(this)
        refreshActiveMedia()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        sbn ?: return
        if (sbn.packageName == packageName) return
        val n = sbn.notification ?: return
        val extras = n.extras ?: return

        val appLabel = runCatching {
            val ai = packageManager.getApplicationInfo(sbn.packageName, 0)
            packageManager.getApplicationLabel(ai).toString()
        }.getOrDefault(sbn.packageName)

        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val body = extras.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()

        val actionTitles = (n.actions ?: emptyArray())
            .mapNotNull { it.title?.toString()?.lowercase(Locale.ROOT) }
        val hasAnswerAction = actionTitles.any { "answer" in it || "accept" in it }
        val hasHangupAction = actionTitles.any { "decline" in it || "hang up" in it || "end call" in it || "reject" in it }

        if (n.category == Notification.CATEGORY_CALL || hasAnswerAction) {
            val isRinging = hasAnswerAction || body.contains("incoming", ignoreCase = true)
            val caller = title.ifBlank { body.ifBlank { "Call" } }
            val num = if (body.any { it.isDigit() } && !body.contains("incoming", ignoreCase = true)) body else ""
            IslandStore.upsertCall(
                callerName = caller,
                number = num,
                isRinging = isRinging,
                isActive = !isRinging,
                notifKey = sbn.key,
            )
            BridgeCoordinator.sendCallState(
                context = this,
                state = if (isRinging) "ringing" else "offhook",
                callerName = caller,
                number = num,
                notifId = sbn.key,
            )
            return
        }

        if (n.category == Notification.CATEGORY_TRANSPORT) {
            refreshActiveMedia()
            return
        }

        val timeFmt = SimpleDateFormat("h:mm a", Locale.getDefault()).format(Date(sbn.postTime))
        if (title.isNotBlank() || body.isNotBlank()) {
            IslandStore.pushNotification(
                NotifUi(
                    key = sbn.key,
                    app = appLabel,
                    title = title.ifBlank { appLabel },
                    body = body,
                    timeLabel = timeFmt,
                )
            )
            BridgeCoordinator.sendNotification(this, sbn.key, appLabel, title, body)
        }
        if (hasHangupAction && title.isNotBlank()) {
            IslandStore.upsertCall(callerName = title, number = "", isRinging = false, isActive = true, notifKey = sbn.key)
        }
        refreshActiveMedia()
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?) {
        sbn ?: return
        IslandStore.dismissNotification(sbn.key)
        val hadCallForNotif = IslandStore.state.value.call?.notifKey == sbn.key
        if (hadCallForNotif) {
            IslandStore.clearCallIfNotifMatches(sbn.key)
            BridgeCoordinator.sendCallState(this, "idle", "", "", sbn.key)
        }
        refreshActiveMedia()
    }

    private fun refreshActiveMedia() {
        runCatching {
            val msm = getSystemService(Context.MEDIA_SESSION_SERVICE) as MediaSessionManager
            val comp = ComponentName(this, PerchNotificationListener::class.java)
            val controllers = msm.getActiveSessions(comp)
            val active = controllers.firstOrNull { c ->
                val st = c.playbackState?.state
                st == PlaybackState.STATE_PLAYING || st == PlaybackState.STATE_PAUSED
            } ?: controllers.firstOrNull()

            if (active == null) {
                IslandStore.setMedia(MediaUi())
                return
            }
            val meta = active.metadata
            val title = meta?.getString(MediaMetadata.METADATA_KEY_TITLE).orEmpty()
            val artist = meta?.getString(MediaMetadata.METADATA_KEY_ARTIST).orEmpty()
            val playing = active.playbackState?.state == PlaybackState.STATE_PLAYING
            IslandStore.setMedia(
                MediaUi(
                    app = active.packageName,
                    title = title.ifBlank { "Active Media" },
                    artist = artist.ifBlank { active.packageName },
                    playing = playing,
                )
            )
        }
    }
}

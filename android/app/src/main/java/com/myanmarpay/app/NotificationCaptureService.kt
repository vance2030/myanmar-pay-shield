package com.myanmarpay.app
import android.app.Notification
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification

class NotificationCaptureService : NotificationListenerService() {
    override fun onListenerConnected() {
        super.onListenerConnected()
        EngineCoordinator.appendLog("OS_SERVICE: NotificationListener CONNECTED")
    }

    override fun onListenerDisconnected() {
        super.onListenerDisconnected()
        EngineCoordinator.appendLog("OS_SERVICE: NotificationListener DISCONNECTED")
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null) return
        val pkg = sbn.packageName ?: return
        if (pkg == packageName) return
        val ex = sbn.notification?.extras ?: return

        val title = ex.getCharSequence(Notification.EXTRA_TITLE)?.toString() ?: ""
        val bigText = ex.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()
        val normalText = ex.getCharSequence(Notification.EXTRA_TEXT)?.toString()
        val subText = ex.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString()
        val lines = ex.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)?.joinToString(" | ") { it.toString() }
        val ticker = sbn.notification?.tickerText?.toString()

        val body = listOfNotNull(bigText, normalText, lines, subText, ticker)
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .distinct()
            .joinToString(" | ")

        if (pkg.contains("kbz", true) || pkg.contains("kpay", true) || pkg.contains("wave", true) || pkg.contains("cb", true) || pkg.contains("aya", true)) {
            EngineCoordinator.appendLog("RAW_WALLET_NOTIF[$pkg]: title=$title | body=$body")
        }
        if (body.isBlank()) return
        EngineCoordinator.onNotification(applicationContext, pkg, "user_${sbn.user.hashCode()}", title, body, sbn.postTime / 1000L)
    }
}

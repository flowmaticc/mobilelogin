// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build

object Notifications {
    const val ONGOING_ID = 1
    private const val CH_CONN = "conexion"
    private const val CH_REQ = "solicitudes"

    private fun nm(ctx: Context) = ctx.getSystemService(NotificationManager::class.java)

    fun ensureChannels(ctx: Context) {
        nm(ctx).createNotificationChannel(
            NotificationChannel(CH_CONN, "Conexión con el PC", NotificationManager.IMPORTANCE_MIN).apply {
                description = "Aviso permanente mientras la app espera solicitudes"
                setShowBadge(false)
            },
        )
        nm(ctx).createNotificationChannel(
            NotificationChannel(CH_REQ, "Solicitudes de acceso", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Cuando el PC pide aprobar un inicio de sesión"
                lockscreenVisibility = Notification.VISIBILITY_PRIVATE
            },
        )
    }

    private fun openApp(ctx: Context) = PendingIntent.getActivity(
        ctx, 0, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
    )

    fun ongoing(ctx: Context, text: String): Notification =
        Notification.Builder(ctx, CH_CONN)
            .setSmallIcon(android.R.drawable.ic_lock_lock)
            .setContentTitle("MobileLogin")
            .setContentText(text)
            .setOngoing(true)
            .setContentIntent(openApp(ctx))
            .build()

    fun updateOngoing(ctx: Context, text: String) = nm(ctx).notify(ONGOING_ID, ongoing(ctx, text))

    fun approvalIntent(ctx: Context, requestId: String): Intent =
        Intent(ctx, ApprovalActivity::class.java)
            .putExtra(ApprovalActivity.EXTRA_ID, requestId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_HISTORY)

    fun canFullScreen(ctx: Context): Boolean =
        Build.VERSION.SDK_INT < 34 || nm(ctx).canUseFullScreenIntent()

    fun showRequest(ctx: Context, requestId: String, p: Hub.Pending) {
        val code = requestId.hashCode()
        val approve = PendingIntent.getActivity(
            ctx, code, approvalIntent(ctx, requestId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val deny = PendingIntent.getBroadcast(
            ctx, code,
            Intent(ctx, DenyReceiver::class.java).putExtra(ApprovalActivity.EXTRA_ID, requestId),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val left = (p.challenge.expiresAt - System.currentTimeMillis() / 1000).coerceAtLeast(1)
        val n = Notification.Builder(ctx, CH_REQ)
            .setSmallIcon(android.R.drawable.ic_lock_lock)
            .setContentTitle("Solicitud de acceso · código ${p.code}")
            .setContentText("${p.challenge.user} en ${p.hostName}. Toca para aprobar con tu huella.")
            .setCategory(Notification.CATEGORY_CALL)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(
                Notification.Builder(ctx, CH_REQ)
                    .setSmallIcon(android.R.drawable.ic_lock_lock)
                    .setContentTitle("Solicitud de acceso")
                    .build(),
            )
            .setContentIntent(approve)
            .setAutoCancel(true)
            .setTimeoutAfter(left * 1000)
            .addAction(Notification.Action.Builder(null, "Aprobar con huella", approve).build())
            .addAction(Notification.Action.Builder(null, "Rechazar", deny).build())
        if (canFullScreen(ctx)) n.setFullScreenIntent(approve, true)
        nm(ctx).notify(code, n.build())
    }

    fun cancelRequest(ctx: Context, requestId: String) = nm(ctx).cancel(requestId.hashCode())
}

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
    // Sin PC conectado. El canal antiguo «conexion» se creó en versiones anteriores CON punto sobre el icono (visto en
    // el Pixel 10 con la 0.3.3) y Android no deja cambiarlo: se usa uno nuevo sin punto y se borra el viejo.
    private const val CH_CONN = "espera"
    private const val CH_CONN_OLD = "conexion"
    private const val CH_CONN_OK = "conexion-ok"
    private const val CH_REQ = "solicitudes"
    // Avisos de la app (actualización lista, móvil nuevo…): canal nuevo SIN punto sobre el icono. El antiguo
    // «actualizaciones» tenía el punto activado y Android no deja cambiarlo, así que se borra y se usa este.
    private const val CH_UPD = "avisos-app"
    private const val CH_UPD_OLD = "actualizaciones"
    private const val UPDATE_ID = 2

    private fun nm(ctx: Context) = ctx.getSystemService(NotificationManager::class.java)

    fun ensureChannels(ctx: Context) {
        // Si el servicio en primer plano aún usa un canal viejo, Android no deja borrarlo (se ignora y se borrará al reiniciar).
        runCatching { nm(ctx).deleteNotificationChannel(CH_UPD_OLD) }
        runCatching { nm(ctx).deleteNotificationChannel(CH_CONN_OLD) }
        nm(ctx).createNotificationChannel(
            NotificationChannel(CH_UPD, "Avisos de la app", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Actualizaciones de la app y avisos del PC (por ejemplo, un móvil nuevo vinculado)"
                setShowBadge(false)
            },
        )
        nm(ctx).createNotificationChannel(
            NotificationChannel(CH_CONN, "Conexión con el PC", NotificationManager.IMPORTANCE_MIN).apply {
                description = "Aviso permanente mientras la app espera solicitudes"
                setShowBadge(false)
            },
        )
        // Con un PC conectado: icono en la barra y color verde. Sin ninguno, el canal mínimo de arriba.
        nm(ctx).createNotificationChannel(
            NotificationChannel(CH_CONN_OK, "PC conectado", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Aviso mientras hay un PC conectado"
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

    fun showUpdate(ctx: Context, o: Updater.Offer) {
        nm(ctx).createNotificationChannel(
            NotificationChannel(CH_UPD, "Avisos de la app", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Actualizaciones de la app y avisos del PC (por ejemplo, un móvil nuevo vinculado)"
                setShowBadge(false)
            },
        )
        val open = PendingIntent.getActivity(
            ctx, UPDATE_ID, Intent(ctx, UpdateActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        nm(ctx).notify(
            UPDATE_ID,
            Notification.Builder(ctx, CH_UPD)
                .setSmallIcon(R.drawable.ic_stat_mobilelogin)
                .setContentTitle("Nueva versión de MobileLogin (${o.versionName})")
                .setContentText("Tu PC «${o.hostName}» la trae. Toca para actualizar.")
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
    }

    /** La actualización ya está descargada y Android pide confirmarla. */
    fun showUpdateConfirm(ctx: Context, confirm: Intent) {
        val pi = PendingIntent.getActivity(ctx, UPDATE_ID + 1, confirm, PendingIntent.FLAG_IMMUTABLE)
        nm(ctx).notify(
            UPDATE_ID,
            Notification.Builder(ctx, CH_UPD)
                .setSmallIcon(R.drawable.ic_stat_mobilelogin)
                .setContentTitle("Actualización de MobileLogin lista")
                .setContentText("Toca para terminar de instalarla.")
                .setContentIntent(pi)
                .setAutoCancel(true)
                .build(),
        )
    }

    private fun openApp(ctx: Context) = PendingIntent.getActivity(
        ctx, 0, Intent(ctx, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
    )

    fun ongoing(ctx: Context, text: String, connected: Boolean = false): Notification =
        Notification.Builder(ctx, if (connected) CH_CONN_OK else CH_CONN)
            .setSmallIcon(R.drawable.ic_stat_mobilelogin)
            .apply { if (connected) setColor(0xFF2E9E4F.toInt()) }
            .setContentTitle("MobileLogin")
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setOngoing(true)
            .setContentIntent(openApp(ctx))
            .build()

    fun updateOngoing(ctx: Context, text: String, connected: Boolean = false) =
        nm(ctx).notify(ONGOING_ID, ongoing(ctx, text, connected))

    /**
     * A9: quita los avisos de solicitud que ya no están pendientes (la app se reinició, el aviso quedó
     * en el cajón y mantenía el punto sobre el icono para siempre).
     */
    fun cancelOrphanRequests(ctx: Context) {
        val live = Hub.pending.keys.map { it.hashCode() }.toSet()
        runCatching {
            nm(ctx).activeNotifications
                .filter { it.notification.channelId == CH_REQ && it.id !in live }
                .forEach { nm(ctx).cancel(it.id) }
        }
    }

    fun approvalIntent(ctx: Context, requestId: String): Intent =
        Intent(ctx, ApprovalActivity::class.java)
            .putExtra(ApprovalActivity.EXTRA_ID, requestId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_HISTORY)

    fun canFullScreen(ctx: Context): Boolean =
        Build.VERSION.SDK_INT < 34 || nm(ctx).canUseFullScreenIntent()

    fun showRequest(ctx: Context, requestId: String, p: Hub.Pending, fullScreen: Boolean = true) {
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
        val notMe = PendingIntent.getBroadcast(
            ctx, code + 1,
            Intent(ctx, DenyReceiver::class.java).putExtra(ApprovalActivity.EXTRA_ID, requestId)
                .putExtra(DenyReceiver.EXTRA_NOT_ME, true),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val left = ((p.deadline - android.os.SystemClock.elapsedRealtime()) / 1000).coerceAtLeast(1)
        val n = Notification.Builder(ctx, CH_REQ)
            .setSmallIcon(R.drawable.ic_stat_mobilelogin)
            .setContentTitle("Solicitud de acceso · código ${p.code}")
            .setContentText("${Proto.serviceLabel(p.challenge.service)}: ${p.challenge.user} en ${p.hostName}${p.origin?.let { " · desde $it" } ?: ""}. Toca para aprobar con tu huella.")
            .setCategory(Notification.CATEGORY_CALL)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(
                Notification.Builder(ctx, CH_REQ)
                    .setSmallIcon(R.drawable.ic_stat_mobilelogin)
                    .setContentTitle("Solicitud de acceso")
                    .build(),
            )
            .setContentIntent(approve)
            .setAutoCancel(true)
            .setTimeoutAfter(left * 1000)
            .addAction(Notification.Action.Builder(null, "Aprobar con huella", approve).build())
            .addAction(Notification.Action.Builder(null, "Rechazar", deny).build())
            .addAction(Notification.Action.Builder(null, "No he sido yo", notMe).build())
        if (fullScreen && canFullScreen(ctx)) n.setFullScreenIntent(approve, true)
        nm(ctx).notify(code, n.build())
    }

    /** Aviso del PC al usuario (por ejemplo, que se ha vinculado otro móvil). */
    fun showNotice(ctx: Context, text: String) {
        nm(ctx).notify(
            text.hashCode(),
            Notification.Builder(ctx, CH_UPD)
                .setSmallIcon(R.drawable.ic_stat_mobilelogin)
                .setContentTitle("MobileLogin")
                .setContentText(text)
                .setStyle(Notification.BigTextStyle().bigText(text))
                .setContentIntent(openApp(ctx))
                .setAutoCancel(true)
                .build(),
        )
    }

    fun cancelRequest(ctx: Context, requestId: String) = nm(ctx).cancel(requestId.hashCode())
}

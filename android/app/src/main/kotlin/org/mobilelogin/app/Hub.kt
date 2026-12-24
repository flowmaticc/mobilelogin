// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

/**
 * Estado compartido entre el servicio (que mantiene una conexión por PC) y las pantallas.
 * Todo vive en el proceso de la app: no se guarda nada de las solicitudes en disco.
 */
object Hub {
    /**
     * `deadline`: cuándo vence, en milisegundos de `SystemClock.elapsedRealtime()` (reloj monótono de
     * ESTE móvil). Se calcula al recibirla con los segundos que dice el PC, no con la hora del PC.
     */
    data class Pending(
        val hostId: String,
        val challenge: Challenge,
        val code: String,
        val hostName: String,
        val deadline: Long = 0L,
        /** De dónde viene el intento (p. ej. la IP de quien entra por SSH), si el PC lo dice. */
        val origin: String? = null,
    )

    /** Conexión abierta con cada PC, por host_id. */
    val links = ConcurrentHashMap<String, Link>()

    /** Estado legible de cada PC, por host_id. */
    val statuses = ConcurrentHashMap<String, String>()

    /**
     * Lo pone el servicio de conexión: reintenta YA la conexión con los PC que están caídos. Se llama
     * cuando la app pasa a verse (abrirla) para no esperar al siguiente intento programado.
     */
    @Volatile var retryNow: (() -> Unit)? = null

    @Volatile private var visibleCount = 0

    /**
     * Pantallas de la app visibles ahora mismo (para abrir la aprobación sin notificación). Al pasar
     * de 0 a más de 0 (la app se abre o vuelve a primer plano) se reintenta la conexión al momento.
     */
    var visible: Int
        get() = visibleCount
        set(value) {
            val before = visibleCount
            visibleCount = value
            if (before == 0 && value > 0) retryNow?.invoke()
        }

    val pending = ConcurrentHashMap<String, Pending>()

    /** Red local (Wi-Fi o Ethernet) que usa el servicio; la vinculación la usa también (A6). */
    @Volatile var lan: android.net.Network? = null

    /** Pantallas de aprobación abiertas ahora mismo: una segunda solicitud va a la notificación (A1). */
    @Volatile var approvalsOpen = 0

    /**
     * Código QR escaneado por el asistente, para que la pantalla principal ofrezca vincular.
     * Se pasa en memoria, no en el Intent: un Intent puede enviarlo cualquier app o adb.
     */
    @Volatile var scannedQr: String? = null

    /** Nota de actividad; `hostId` la asocia a un PC (para el menú de ese PC). */
    private data class Line(val text: String, val hostId: String?)

    private val lines = ArrayDeque<Line>()
    private val listeners = mutableSetOf<() -> Unit>()
    private val main = Handler(Looper.getMainLooper())

    /** Actividad que el PC envía de este móvil (texto ya formateado), por host_id. */
    val remoteActivity = ConcurrentHashMap<String, String>()

    /**
     * Mensajes de acciones (reto y resultado) para la pantalla de un PC, si está abierta.
     * Se llama en el hilo principal.
     */
    @Volatile var actionListener: ((hostId: String, msg: JSONObject) -> Unit)? = null

    fun setStatus(hostId: String, s: String) {
        statuses[hostId] = s
        changed()
    }

    fun note(msg: String, hostId: String? = null) {
        val t = SimpleDateFormat("HH:mm:ss", Locale.ROOT).format(Date())
        synchronized(lines) {
            lines.addFirst(Line("$t  $msg", hostId))
            while (lines.size > 200) lines.removeLast()
        }
        changed()
    }

    /** Todas las notas, o solo las de un PC. */
    fun log(hostId: String? = null): String = synchronized(lines) {
        lines.filter { hostId == null || it.hostId == hostId }.joinToString("\n") { it.text }
    }

    fun onAction(hostId: String, msg: JSONObject) = main.post { actionListener?.invoke(hostId, msg) }

    /** Actividad del PC recibida: se guarda formateada para mostrarla. */
    fun setActivity(hostId: String, entries: org.json.JSONArray) {
        val f = SimpleDateFormat("dd/MM HH:mm", Locale.ROOT)
        remoteActivity[hostId] = (0 until entries.length()).joinToString("\n") { i ->
            val e = entries.getJSONObject(i)
            val d = e.optString("detail").takeIf { it.isNotBlank() && it != "null" }?.let { " · $it" } ?: ""
            "${f.format(Date(e.getLong("ts") * 1000))}  ${eventLabel(e.getString("event"))}$d"
        }
        changed()
    }

    /** Nombre legible de un evento del registro del PC. */
    fun eventLabel(ev: String): String = when (ev) {
        "request_created" -> "Solicitud de acceso"
        "request_approved", "approved" -> "Acceso aprobado"
        "request_denied", "denied" -> "Acceso rechazado"
        "request_expired" -> "Solicitud caducada"
        "request_no_device" -> "Solicitud sin móvil conectado"
        "request_cancelled" -> "Solicitud resuelta sin el móvil (contraseña)"
        "token_issued" -> "Pase de entrada emitido para GNOME"
        "device_paired" -> "Móvil vinculado"
        "pairing_started" -> "Código de vinculación creado"
        "pair_failed" -> "Vinculación rechazada"
        "daemon_started" -> "Servicio iniciado"
        "tls_cert_created" -> "Certificado del PC creado"
        "decision_rejected" -> "Respuesta rechazada por seguridad"
        "request_consumed" -> "Entrada con el móvil"
        "device_connected" -> "Móvil conectado"
        "device_revoked" -> "Móvil quitado"
        "login_failed" -> "Conexión rechazada"
        "update_sent" -> "Actualización enviada al móvil"
        "action_requested" -> "Acción pedida"
        "action_rejected" -> "Acción rechazada"
        "action_lock" -> "Pantalla bloqueada desde el móvil"
        "action_logout" -> "Sesión cerrada desde el móvil"
        "action_reboot" -> "Reinicio desde el móvil"
        "action_poweroff" -> "Apagado desde el móvil"
        "action_unpair" -> "Móvil quitado desde el móvil"
        "token_redeemed" -> "Entrada con el móvil"
        else -> ev
    }

    fun listen(l: () -> Unit) = main.post { listeners += l }
    fun unlisten(l: () -> Unit) = main.post { listeners -= l }
    fun changed() = main.post { listeners.toList().forEach { it() } }

    /**
     * Envía la decisión al PC que la pidió. Aprobar exige la firma biométrica ya hecha;
     * rechazar se firma con la clave de conexión (no concede nada, así no hace falta la huella).
     */
    fun reply(ctx: Context, requestId: String, approve: Boolean, authSignature: String? = null, notMe: Boolean = false) {
        val p = pending.remove(requestId) ?: return
        Notifications.cancelRequest(ctx, requestId)
        val signature = if (approve) {
            authSignature ?: return note("Error interno: aprobación sin firma")
        } else {
            val slot = Store.get(ctx, p.hostId)?.slot ?: return note("PC no vinculado: no se pudo rechazar")
            Keys.signWithConn(slot, Proto.signedMessage(p.challenge, false))
        }
        val l = links[p.hostId] ?: return note("Sin conexión con ${p.hostName}: no se pudo enviar la respuesta")
        l.send(
            JSONObject()
                .put("type", "decision")
                .put("request_id", requestId)
                .put("decision", if (approve) "approve" else "deny")
                .put("signature", signature),
        )
        // «No he sido yo»: además del rechazo, se avisa al PC para que lo anote (un PC antiguo lo ignora).
        if (notMe && !approve) l.send(JSONObject().put("type", "report").put("request_id", requestId))
        // A4: esto solo dice que se ENVIÓ; que el PC la aceptó lo anota «decision_result» al llegar.
        note(if (approve) "Aprobación enviada a ${p.hostName} (código ${p.code})" else "Rechazo enviado a ${p.hostName} (código ${p.code})")
    }

    /** El PC ya no necesita la respuesta (se entró con la contraseña u otro móvil respondió). */
    fun cancel(ctx: Context, requestId: String) {
        val p = pending.remove(requestId) ?: return
        Notifications.cancelRequest(ctx, requestId)
        note("Solicitud de ${p.hostName} resuelta sin este móvil")
        changed()
    }

    /** Olvida una solicitud que caducó sin respuesta. */
    fun expire(ctx: Context, requestId: String) {
        if (pending.remove(requestId) != null) {
            Notifications.cancelRequest(ctx, requestId)
            note("Solicitud caducada sin respuesta")
        }
    }
}

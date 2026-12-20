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
    data class Pending(val hostId: String, val challenge: Challenge, val code: String, val hostName: String)

    /** Conexión abierta con cada PC, por host_id. */
    val links = ConcurrentHashMap<String, Link>()

    /** Estado legible de cada PC, por host_id. */
    val statuses = ConcurrentHashMap<String, String>()

    /** Pantallas de la app visibles ahora mismo (para abrir la aprobación sin notificación). */
    @Volatile var visible: Int = 0

    val pending = ConcurrentHashMap<String, Pending>()

    private val lines = ArrayDeque<String>()
    private val listeners = mutableSetOf<() -> Unit>()
    private val main = Handler(Looper.getMainLooper())

    fun setStatus(hostId: String, s: String) {
        statuses[hostId] = s
        changed()
    }

    fun note(msg: String) {
        val t = SimpleDateFormat("HH:mm:ss", Locale.ROOT).format(Date())
        synchronized(lines) {
            lines.addFirst("$t  $msg")
            while (lines.size > 80) lines.removeLast()
        }
        changed()
    }

    fun log(): String = synchronized(lines) { lines.joinToString("\n") }

    fun listen(l: () -> Unit) = main.post { listeners += l }
    fun unlisten(l: () -> Unit) = main.post { listeners -= l }
    fun changed() = main.post { listeners.toList().forEach { it() } }

    /**
     * Envía la decisión al PC que la pidió. Aprobar exige la firma biométrica ya hecha;
     * rechazar se firma con la clave de conexión (no concede nada, así no hace falta la huella).
     */
    fun reply(ctx: Context, requestId: String, approve: Boolean, authSignature: String? = null) {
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
        note(if (approve) "Aprobado en ${p.hostName} (código ${p.code})" else "Rechazado en ${p.hostName} (código ${p.code})")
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

// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject

/**
 * Menú de UN PC vinculado: su estado, su actividad y las acciones sobre él (bloquear la
 * pantalla, cerrar la sesión, reiniciar, apagar y quitarlo). Todas exigen la huella: el
 * PC manda un reto de un solo uso y la app lo firma con la clave que solo firma con huella.
 */
class HostActivity : Activity() {
    private lateinit var hostId: String
    private lateinit var status: TextView
    private lateinit var activityText: TextView
    private lateinit var localText: TextView
    private val buttons = mutableListOf<Button>()
    private var pad = 0
    private val listener: () -> Unit = { render() }
    private val actionL: (String, JSONObject) -> Unit = { h, m -> onActionMessage(h, m) }

    /** Acción en curso (la que se pidió al PC y espera su reto o su resultado). */
    private var pendingAction: String? = null
    private var pendingId: String? = null

    private fun pairing(): Pairing? = Store.get(this, hostId)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        hostId = intent.getStringExtra(EXTRA_HOST) ?: return finish()
        val p = pairing() ?: return finish()
        pad = (16 * resources.displayMetrics.density).toInt()
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            padForSystemBars(pad)
        }
        col.addView(TextView(this).apply {
            text = p.hostName
            textSize = 26f
            setTypeface(typeface, Typeface.BOLD)
        })
        status = TextView(this).apply {
            textSize = 15f
            setPadding(0, pad / 4, 0, pad)
        }
        col.addView(status)

        col.addView(section("Acciones (con tu huella)"))
        for ((action, label) in listOf(
            "lock" to "Bloquear la pantalla (Ctrl+L)",
            "logout" to "Cerrar la sesión",
            "reboot" to "Reiniciar el PC",
            "poweroff" to "Apagar el PC",
        )) {
            col.addView(Button(this).apply {
                text = label
                setOnClickListener { confirm(action) }
                buttons += this
                // Separación propia: algunos fabricantes (Samsung con Android 10) dibujan los
                // botones sin margen y quedan pegados.
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad / 2 })
        }

        col.addView(section("Actividad en este PC"))
        activityText = TextView(this).apply {
            textSize = 12f
            typeface = Typeface.MONOSPACE
        }
        col.addView(card().apply { addView(activityText) })
        col.addView(section("En este móvil"))
        localText = TextView(this).apply {
            textSize = 12f
            typeface = Typeface.MONOSPACE
        }
        col.addView(card().apply { addView(localText) })

        col.addView(Button(this).apply {
            text = "Quitar este PC"
            setTextColor(0xFFD32F2F.toInt())
            setOnClickListener { confirmRemove() }
        }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = pad * 2 })
        setContentView(ScrollView(this).apply { addView(col) }.also { Security.protect(it) })
    }

    override fun onResume() {
        super.onResume()
        Hub.visible++
        Hub.listen(listener)
        Hub.actionListener = actionL
        // Pide la actividad al PC cada vez que se abre el menú.
        Hub.links[hostId]?.send(JSONObject().put("type", "get_activity"))
        render()
    }

    override fun onPause() {
        // El oyente de acciones sigue activo: el diálogo de la huella puede pausar esta
        // pantalla y el resultado del PC tiene que llegar igualmente.
        Hub.unlisten(listener)
        Hub.visible--
        super.onPause()
    }

    override fun onDestroy() {
        if (Hub.actionListener === actionL) Hub.actionListener = null
        super.onDestroy()
    }

    private fun section(t: String) = TextView(this).apply {
        text = t
        textSize = 15f
        alpha = 0.7f
        setPadding(0, pad, 0, pad / 2)
    }

    private fun card(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(pad, pad, pad, pad)
        background = GradientDrawable().apply {
            cornerRadius = pad.toFloat()
            setColor(0x22888888)
        }
    }

    private fun connected() = Hub.links.containsKey(hostId)

    private fun render() {
        val p = pairing() ?: return finish()
        // «Quitar» firmado y enviado, pero la respuesta se perdió al cerrarse la conexión: si el
        // PC ya rechaza este móvil, es que lo quitó. Se completa también aquí.
        if (pendingAction == "unpair" && pendingId != null && !connected() &&
            Hub.statuses[hostId]?.startsWith(LinkService.REJECTED_PREFIX) == true
        ) {
            return removeLocal("Quitado de «${p.hostName}» (también en el PC)")
        }
        val on = connected()
        status.text = "${if (on) "●" else "○"}  Usuario ${p.user} · ${Hub.statuses[hostId] ?: "Esperando"}"
        status.setTextColor(if (on) 0xFF2E7D32.toInt() else 0xFFC62828.toInt())
        val busy = pendingAction != null
        buttons.forEach { it.isEnabled = on && !busy }
        activityText.text = Hub.remoteActivity[hostId]?.ifEmpty { null }
            ?: if (on) "Cargando…" else "Sin conexión con el PC: la actividad se muestra cuando está conectado."
        localText.text = Hub.log(hostId).ifEmpty { "Sin actividad." }
    }

    // ------------------------------------------------------------------ acciones

    private fun label(action: String) = when (action) {
        "lock" -> "bloquear la pantalla"
        "logout" -> "cerrar la sesión"
        "reboot" -> "reiniciar el PC"
        "poweroff" -> "apagar el PC"
        else -> "quitar este PC"
    }

    private fun confirm(action: String) {
        val p = pairing() ?: return
        if (action == "lock") return request(action)
        val warn = when (action) {
            "logout" -> "Se cerrarán las sesiones de ${p.user} en «${p.hostName}». Lo que no esté guardado se perderá."
            else -> "Se va a ${label(action)} «${p.hostName}». Lo que no esté guardado en ese PC se perderá."
        }
        AlertDialog.Builder(this)
            .setTitle("¿${label(action).replaceFirstChar { it.uppercase() }}?")
            .setMessage("$warn\n\nTe pediré la huella.")
            .setPositiveButton("Continuar") { _, _ -> request(action) }
            .setNegativeButton("Cancelar", null)
            .showProtected()
    }

    /** Pide la acción al PC; sigue en onActionMessage cuando llega el reto. */
    private fun request(action: String) {
        val l = Hub.links[hostId] ?: return toast("Sin conexión con el PC")
        pendingAction = action
        pendingId = null
        render()
        l.send(JSONObject().put("type", "action_request").put("action", action))
        // Si el PC no contesta, se libera la pantalla.
        window.decorView.postDelayed({
            if (pendingAction == action && pendingId == null) finishAction("El PC no respondió", false)
        }, 15_000)
    }

    private fun onActionMessage(host: String, m: JSONObject) {
        if (host != hostId) return
        when (m.getString("type")) {
            "action_challenge" -> sign(m.getJSONObject("challenge"))
            "action_result" -> {
                val id = m.optString("action_id")
                // Un rechazo al pedirla llega sin identificador.
                if (pendingAction == null || (id.isNotEmpty() && id != pendingId)) return
                val ok = m.getBoolean("ok")
                if (ok && pendingAction == "unpair") return removeLocal("Quitado de «${pairing()?.hostName}» (también en el PC)")
                finishAction(m.optString("message"), ok)
                Hub.links[hostId]?.send(JSONObject().put("type", "get_activity"))
            }
        }
    }

    private fun sign(c: JSONObject) {
        val p = pairing() ?: return
        val action = pendingAction ?: return
        // El reto tiene que ser exactamente lo que se pidió, para este PC, este móvil y este usuario.
        val ok = c.getString("action") == action && c.getString("host_id") == p.hostId &&
            c.getString("device_id") == p.deviceId && c.getString("user") == p.user
        // El plazo no se mira con el reloj del móvil: el PC es quien decide si el reto vale (con el
        // suyo) y un reloj distinto no debe impedir firmar.
        if (!ok) return finishAction("El reto del PC no corresponde a lo pedido; no se firma", false)
        pendingId = c.getString("action_id")
        val msg = Proto.actionMessage(c)
        val sig = try {
            Keys.authSignature(p.slot)
        } catch (e: Exception) {
            return finishAction("No se pudo usar la clave (¿cambiaron las huellas?): ${e.message}", false)
        }
        biometricSign(
            label(action).replaceFirstChar { it.uppercase() },
            p.hostName,
            "Confirma con tu huella para ${label(action)}.",
            "Cancelar",
            sig,
            onSigned = { s ->
                s.update(msg)
                val signature = Proto.b64(s.sign())
                val l = Hub.links[hostId] ?: return@biometricSign finishAction("Se perdió la conexión con el PC", false)
                l.send(JSONObject().put("type", "action_confirm").put("action_id", pendingId).put("signature", signature))
            },
            onRefused = { why -> finishAction("Cancelado: $why", false) },
        )
    }

    private fun finishAction(msg: String, ok: Boolean) {
        val action = pendingAction
        pendingAction = null
        pendingId = null
        if (action != null) Hub.note("${label(action).replaceFirstChar { it.uppercase() }}: $msg", hostId)
        toast(msg)
        if (!ok && action != null) AlertDialog.Builder(this).setTitle("No se hizo").setMessage(msg).setPositiveButton("Entendido", null).show()
        render()
    }

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_LONG).show()

    // ------------------------------------------------------------------ quitar

    private fun confirmRemove() {
        val p = pairing() ?: return
        AlertDialog.Builder(this)
            .setTitle("¿Quitar «${p.hostName}»?")
            .setMessage(
                "Se borrarán las claves de este móvil para ese PC y ese PC volverá a pedirte la contraseña hasta que lo vincules otra vez." +
                    if (connected()) "\n\nTambién se quitará en el PC." else "\n\nEl PC no está conectado: quítalo también en la app del PC.",
            )
            .setPositiveButton("Quitar") { _, _ -> if (connected()) request("unpair") else removeOffline() }
            .setNegativeButton("Cancelar", null)
            .showProtected()
    }

    /** Sin conexión: la huella se exige igualmente, firmando con la clave de autorización. */
    private fun removeOffline() {
        val p = pairing() ?: return
        val sig = try {
            Keys.authSignature(p.slot)
        } catch (_: Exception) {
            // Claves ya invalidadas (cambio de huellas): no hay nada que proteger.
            return removeLocal("Quitado ${p.hostName} (sus claves ya no eran válidas)")
        }
        biometricSign(
            "Quitar este PC", p.hostName, "Confirma con tu huella para quitar «${p.hostName}» de este móvil.", "Cancelar", sig,
            onSigned = { s ->
                s.update("MOBILELOGIN-UNPAIR-LOCAL\u0000${p.hostId}".toByteArray())
                s.sign()
                removeLocal("Quitado ${p.hostName} solo en este móvil (quítalo también en el PC)")
            },
            onRefused = { why -> toast("Cancelado: $why") },
        )
    }

    private fun removeLocal(msg: String) {
        val p = pairing() ?: return finish()
        pendingAction = null
        Store.remove(this, p.hostId)
        Keys.deleteSlot(p.slot)
        Hub.remoteActivity.remove(p.hostId)
        Hub.note(msg)
        LinkService.sync(this)
        toast(msg)
        finish()
    }

    companion object {
        const val EXTRA_HOST = "host_id"

        fun open(ctx: Context, hostId: String) =
            ctx.startActivity(Intent(ctx, HostActivity::class.java).putExtra(EXTRA_HOST, hostId))
    }
}

// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.os.Bundle
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Pantalla de aprobación. Se abre al tocar la notificación (o sola, a pantalla completa,
 * si el sistema lo permite), también con el móvil bloqueado, y pide la huella al momento.
 */
class ApprovalActivity : Activity() {
    private var asked = false
    private var requestId: String? = null
    private val cancel = android.os.CancellationSignal()
    /** Si el PC cancela la solicitud mientras se muestra, se cierra la pantalla. */
    private val watcher: () -> Unit = {
        val id = requestId
        if (id != null && !Hub.pending.containsKey(id) && !isFinishing) {
            cancel.cancel()
            finish()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        asked = savedInstanceState?.getBoolean("asked") ?: false

        val id = intent.getStringExtra(EXTRA_ID)
        requestId = id
        val p = id?.let { Hub.pending[it] }
        val pad = (24 * resources.displayMetrics.density).toInt()
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            padForSystemBars(pad)
        }
        setContentView(col)
        Security.protect(col)
        if (id == null || p == null) {
            col.addView(TextView(this).apply {
                text = "Esta solicitud ya no está pendiente."
                textSize = 20f
            })
            col.postDelayed({ finish() }, 1500)
            return
        }
        col.addView(TextView(this).apply {
            text = "Solicitud de acceso"
            textSize = 26f
            setTypeface(typeface, Typeface.BOLD)
        })
        col.addView(TextView(this).apply {
            text = "\nUsuario: ${p.challenge.user}\nEquipo: ${p.hostName}\nPara: ${Proto.serviceLabel(p.challenge.service)}\n" +
                if (Proto.isAdmin(p.challenge.service)) "Aprobarlo da permisos de administrador en el PC.\n" else ""
            textSize = 18f
        })
        col.addView(TextView(this).apply {
            text = p.code.chunked(3).joinToString(" ")
            textSize = 44f
            setTypeface(Typeface.MONOSPACE, Typeface.BOLD)
        })
        col.addView(TextView(this).apply {
            text = "\nComprueba que es el mismo código que ves en el PC."
            textSize = 16f
        })
        if (!asked) {
            asked = true
            ask(id, p)
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean("asked", asked)
    }

    override fun onResume() {
        super.onResume()
        Hub.visible++
        Hub.listen(watcher)
    }

    override fun onPause() {
        Hub.unlisten(watcher)
        Hub.visible--
        super.onPause()
    }

    private fun ask(id: String, p: Hub.Pending) {
        val sig = try {
            Keys.authSignature(Store.get(this, p.hostId)?.slot ?: return finish())
        } catch (_: KeyPermanentlyInvalidatedException) {
            Hub.note("Las huellas del móvil cambiaron: vuelve a emparejar")
            Hub.reply(this, id, approve = false)
            return finish()
        }
        biometricSign(
            "Aprobar acceso · ${p.code}",
            "${p.challenge.user} en ${p.hostName}",
            "Código ${p.code} · ${Proto.serviceLabel(p.challenge.service)}",
            "Rechazar",
            sig,
            onSigned = { s ->
                s.update(Proto.signedMessage(p.challenge, true))
                Hub.reply(this, id, approve = true, authSignature = Proto.b64(s.sign()))
                finish()
            },
            onRefused = { why ->
                if (Hub.pending.containsKey(id)) Hub.note("Rechazada: $why")
                Hub.reply(this, id, approve = false)
                finish()
            },
            cancel = cancel,
        )
    }

    companion object {
        const val EXTRA_ID = "request_id"
    }
}

/** Botón «Rechazar» de la notificación: no necesita la huella. */
class DenyReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getStringExtra(ApprovalActivity.EXTRA_ID) ?: return
        Hub.reply(context, id, approve = false)
    }
}

/** Vuelve a conectar tras reiniciar el móvil, si hay un emparejamiento. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // Al arrancar el móvil o tras actualizar la app, se vuelve a conectar.
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        runCatching { LinkService.sync(context) }
    }
}

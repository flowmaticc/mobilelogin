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
    private var prompting = false
    /** La huella se interrumpió (p. ej. la pantalla se apagó): al volver a verse la pantalla se pide otra vez. */
    private var interrupted = false
    private var requestId: String? = null
    private var cancel = android.os.CancellationSignal()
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
        Hub.approvalsOpen++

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
            text = "\nUsuario: ${p.challenge.user}\nEquipo: ${Store.alias(this@ApprovalActivity, p.hostId)?.let { al -> "$al (${p.hostName})" } ?: p.hostName}\nPara: ${Proto.serviceLabel(p.challenge.service)}\n" +
                (p.origin?.let { "Desde: $it\n" } ?: "") +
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
        // S3: si la solicitud no la iniciaste tú, la rechazas y se anota en el PC como «No he sido yo».
        col.addView(android.widget.Button(this).apply {
            text = "No he sido yo"
            setOnClickListener {
                cancel.cancel()
                Hub.reply(this@ApprovalActivity, id, approve = false, notMe = true)
                finish()
            }
        })
        // A3: si se interrumpió la huella, este botón la vuelve a pedir.
        col.addView(android.widget.Button(this).apply {
            text = "Usar la huella"
            setOnClickListener { Hub.pending[id]?.let { ask(id, it) } }
        })
        // A2: se pide la huella cada vez que se crea la pantalla (también al girarla), no solo la primera.
        ask(id, p)
    }

    override fun onDestroy() {
        Hub.approvalsOpen = (Hub.approvalsOpen - 1).coerceAtLeast(0)
        super.onDestroy()
    }

    override fun onResume() {
        super.onResume()
        // Tras apagarse y encenderse la pantalla (la huella se canceló sola), se vuelve a pedir.
        val rid = requestId
        if (interrupted && !prompting && rid != null) {
            Hub.pending[rid]?.let { interrupted = false; ask(rid, it) }
        }
        Hub.visible++
        Hub.listen(watcher)
    }

    override fun onPause() {
        Hub.unlisten(watcher)
        Hub.visible--
        super.onPause()
    }

    private fun ask(id: String, p: Hub.Pending) {
        if (prompting) return
        prompting = true
        cancel = android.os.CancellationSignal()
        val sig = try {
            Keys.authSignature(Store.get(this, p.hostId)?.slot ?: return finish())
        } catch (_: KeyPermanentlyInvalidatedException) {
            Hub.note("Las huellas del móvil cambiaron: vuelve a emparejar")
            prompting = false
            Hub.reply(this, id, approve = false)
            return finish()
        }
        biometricSign(
            "Aprobar acceso · ${p.code}",
            "${p.challenge.user} en ${p.hostName}",
            "Código ${p.code} · ${Proto.serviceLabel(p.challenge.service)}" + (p.origin?.let { " · desde $it" } ?: ""),
            "Rechazar",
            sig,
            onSigned = { s ->
                prompting = false
                s.update(Proto.signedMessage(p.challenge, true))
                Hub.reply(this, id, approve = true, authSignature = Proto.b64(s.sign()))
                finish()
            },
            onRefused = { why ->
                prompting = false
                if (Hub.pending.containsKey(id)) Hub.note("Rechazada: $why")
                Hub.reply(this, id, approve = false)
                finish()
            },
            cancel = cancel,
            // Solo el botón «Rechazar» rechaza. Si la huella se interrumpe (la pantalla se apaga al abrirse
            // la solicitud, tiempo agotado, bloqueo por intentos…), la solicitud sigue pendiente y la
            // notificación vuelve a estar disponible, sin abrir la pantalla otra vez sola (A3).
            onInterrupted = { why ->
                prompting = false
                interrupted = true
                if (Hub.pending.containsKey(id)) {
                    Hub.note("Huella interrumpida ($why): usa «Usar la huella» o toca la notificación")
                    Hub.pending[id]?.let { Notifications.showRequest(this, id, it, fullScreen = false) }
                }
                // La pantalla se queda abierta con «Usar la huella», «No he sido yo» y el código.
            },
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
        Hub.reply(context, id, approve = false, notMe = intent.getBooleanExtra(EXTRA_NOT_ME, false))
    }

    companion object {
        const val EXTRA_NOT_ME = "not_me"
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

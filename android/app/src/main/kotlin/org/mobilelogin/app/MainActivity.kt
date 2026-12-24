// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Pantalla principal: los PC vinculados con su estado, vincular otro PC (escáner propio o
 * asistente) y el menú de cada PC. También hace el emparejamiento.
 */
class MainActivity : Activity() {
    private lateinit var list: LinearLayout
    private lateinit var warning: LinearLayout
    private lateinit var summary: LinearLayout
    private lateinit var pending: LinearLayout
    private lateinit var pages: Map<String, LinearLayout>
    private val tabButtons = linkedMapOf<String, Button>()
    private var currentPage = "resumen"
    private lateinit var log: TextView
    private var pad = 0
    private val listener: () -> Unit = { render() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Notifications.ensureChannels(this)
        pad = (16 * resources.displayMetrics.density).toInt()
        // Cuatro secciones con barra inferior: Resumen, Mis PC, Actividad y Ajustes.
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            padForSystemBars(pad)
        }
        root.addView(TextView(this).apply {
            text = "MobileLogin"
            textSize = 28f
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, 0, 0, pad / 2)
        })
        summary = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        warning = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        pending = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        list = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        log = TextView(this).apply {
            textSize = 12f
            typeface = Typeface.MONOSPACE
        }
        val pcsPage = section(
            list,
            Button(this).apply {
                text = "Vincular un PC"
                setOnClickListener { scan() }
            },
        )
        pages = linkedMapOf(
            "resumen" to section(summary, pending, warning),
            "pcs" to pcsPage,
            "actividad" to section(
                TextView(this).apply {
                    text = "Lo último que ha pasado en este móvil"
                    textSize = 15f
                    alpha = 0.7f
                    setPadding(0, 0, 0, pad / 2)
                },
                log,
            ),
            "ajustes" to section(
                Button(this).apply {
                    text = "Buscar actualización en GitHub"
                    setOnClickListener { checkGithub(this) }
                },
                Button(this).apply {
                    text = "Revisar permisos y ajustes"
                    setOnClickListener {
                        startActivity(Intent(this@MainActivity, WizardActivity::class.java)
                            .putExtra(WizardActivity.EXTRA_START, "BIOMETRIC"))
                    }
                },
                TextView(this).apply {
                    text = "\nVersión ${Updater.versionName(this@MainActivity)}\nLa versión nueva la trae el PC, o se baja de GitHub " +
                        "con la firma del proyecto comprobada."
                    textSize = 13f
                    alpha = 0.7f
                },
            ),
        )
        val host = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            pages.values.forEach { addView(it) }
        }
        root.addView(ScrollView(this).apply { addView(host); Security.protect(this) }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        val bar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        listOf("resumen" to "Resumen", "pcs" to "Mis PC", "actividad" to "Actividad", "ajustes" to "Ajustes").forEach { (key, label) ->
            val b = Button(this).apply {
                text = label
                isAllCaps = false
                textSize = 13f
                setOnClickListener { showPage(key) }
            }
            tabButtons[key] = b
            bar.addView(b, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        }
        root.addView(bar)
        setContentView(root.also { Security.protect(it) })
        showPage(savedInstanceState?.getString("page") ?: "resumen")

        if (savedInstanceState == null) {
            if (!handleIntent(intent) && !Store.wizardDone(this) && Store.all(this).isEmpty()) {
                startActivity(Intent(this, WizardActivity::class.java))
            }
        }
        LinkService.sync(this)
    }

    private fun section(vararg views: android.view.View) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        visibility = android.view.View.GONE
        views.forEach { addView(it, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)) }
    }

    private fun showPage(key: String) {
        currentPage = key
        pages.forEach { (k, v) -> v.visibility = if (k == key) android.view.View.VISIBLE else android.view.View.GONE }
        tabButtons.forEach { (k, b) -> b.alpha = if (k == key) 1f else 0.55f }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString("page", currentPage)
    }

    override fun onResume() {
        super.onResume()
        Hub.visible++
        Hub.listen(listener)
        render()
    }

    override fun onPause() {
        Hub.unlisten(listener)
        Hub.visible--
        super.onPause()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    @Deprecated("Resultado del escáner")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        val qr = data?.getStringExtra(ScanActivity.EXTRA_QR)
        if (requestCode == SCAN && resultCode == RESULT_OK && qr != null) offerPairing(qr)
    }

    private fun scan() {
        @Suppress("DEPRECATION")
        startActivityForResult(Intent(this, ScanActivity::class.java), SCAN)
    }

    // ---------------------------------------------------------------- interfaz

    private fun card(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(pad, pad, pad, pad / 2)
        background = GradientDrawable().apply {
            cornerRadius = pad.toFloat()
            setColor(0x22888888)
        }
    }

    private fun render() {
        warning.removeAllViews()
        if (WizardActivity.missing(this)) {
            warning.addView(card().apply {
                addView(TextView(this@MainActivity).apply {
                    text = "Falta configurar algo para recibir los avisos."
                    textSize = 15f
                })
                addView(Button(this@MainActivity).apply {
                    text = "Revisar"
                    setOnClickListener {
                        startActivity(Intent(this@MainActivity, WizardActivity::class.java)
                            .putExtra(WizardActivity.EXTRA_START, "BIOMETRIC"))
                    }
                })
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad })
        }

        if (Security.adbEnabled(this)) {
            warning.addView(card().apply {
                addView(TextView(this@MainActivity).apply {
                    text = "La depuración USB está activada. Con un cable y el móvil desbloqueado se podría manejar esta app " +
                        "(no aprobar nada: eso exige tu huella). Si no la usas, desactívala en Ajustes › Opciones de desarrollador."
                    textSize = 14f
                })
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad })
        }

        Updater.offer?.let { o ->
            warning.addView(card().apply {
                addView(TextView(this@MainActivity).apply {
                    text = "Hay una versión nueva (${o.versionName}). Tu PC «${o.hostName}» la trae."
                    textSize = 15f
                })
                addView(Button(this@MainActivity).apply {
                    text = "Actualizar"
                    setOnClickListener { startActivity(Intent(this@MainActivity, UpdateActivity::class.java)) }
                })
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad })
        }

        list.removeAllViews()
        pending.removeAllViews()
        renderSummary()
        // «Por aprobar»: solicitudes que esperan tu respuesta ahora mismo (también si la pantalla se cerró).
        val waiting = Hub.pending.entries.sortedBy { it.value.deadline }
        if (waiting.isNotEmpty()) {
            pending.addView(TextView(this).apply {
                text = "Por aprobar"
                textSize = 14f
                alpha = 0.7f
                setPadding(0, 0, 0, pad / 2)
            })
            for ((id, w) in waiting) {
                val pc = Store.get(this, w.hostId)
                val name = pc?.let { Store.label(this, it) } ?: w.hostName
                pending.addView(card().apply {
                    addView(TextView(this@MainActivity).apply {
                        text = "Código ${w.code}"
                        textSize = 19f
                        setTypeface(typeface, Typeface.BOLD)
                    })
                    addView(TextView(this@MainActivity).apply {
                        text = "${w.challenge.user} en $name · ${Proto.serviceLabel(w.challenge.service)}" +
                            (w.origin?.let { " · desde $it" } ?: "")
                        textSize = 14f
                    })
                    addView(Button(this@MainActivity).apply {
                        text = "Revisar y aprobar"
                        setOnClickListener { startActivity(Notifications.approvalIntent(this@MainActivity, id)) }
                    })
                }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad / 2 })
            }
        }
        val pcs = Store.all(this)
        if (pcs.isEmpty()) {
            list.addView(TextView(this).apply {
                text = "Todavía no has vinculado ningún PC. En tu PC abre «Inicio de sesión con el móvil», pulsa «Añadir móvil» y escanea el código."
                textSize = 16f
                setPadding(0, pad / 2, 0, pad / 2)
            })
        }
        for (p in pcs) {
            val on = Hub.links.containsKey(p.hostId)
            list.addView(card().apply {
                addView(TextView(this@MainActivity).apply {
                    text = "${Store.label(this@MainActivity, p)}  ›"
                    textSize = 19f
                    setTypeface(typeface, Typeface.BOLD)
                })
                // Con alias, el nombre real del equipo queda debajo (no se puede editar).
                if (Store.alias(this@MainActivity, p.hostId) != null) {
                    addView(TextView(this@MainActivity).apply {
                        text = p.hostName
                        textSize = 12f
                        alpha = 0.6f
                    })
                }
                addView(TextView(this@MainActivity).apply {
                    text = "${if (on) "●" else "○"}  Usuario ${p.user} · ${Hub.statuses[p.hostId] ?: "Esperando"}"
                    setTextColor(if (on) 0xFF2E7D32.toInt() else 0xFFC62828.toInt())
                    textSize = 14f
                })
                // Sin conexión: qué mirar y un botón para reintentar ya.
                if (!on) {
                    addView(TextView(this@MainActivity).apply {
                        text = "Comprueba que el móvil está en la misma Wi-Fi que el PC, que no hay una VPN activa y que el " +
                            "servicio del PC está en marcha."
                        textSize = 12f
                        alpha = 0.7f
                        setPadding(0, pad / 4, 0, 0)
                    })
                    addView(Button(this@MainActivity).apply {
                        text = "Reintentar"
                        setOnClickListener { Hub.retryNow?.invoke() ?: LinkService.sync(this@MainActivity) }
                    })
                }
                // Cada PC tiene su menú: actividad, acciones y quitar (todo con huella).
                isClickable = true
                setOnClickListener { HostActivity.open(this@MainActivity, p.hostId) }
                // Mantener pulsado: ponerle un alias (solo en este móvil).
                setOnLongClickListener { editAlias(p); true }
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad / 2 })
        }
        log.text = Hub.log().ifEmpty { "Sin actividad." }
    }

    /** Actualización desde GitHub (cuando el PC no se la puede dar): busca, enseña el tamaño y pide confirmar. */
    private fun checkGithub(btn: Button) {
        btn.isEnabled = false
        btn.text = "Buscando…"
        Thread {
            val result = runCatching { GithubUpdate.latest() }
            runOnUiThread {
                btn.isEnabled = true
                btn.text = "Buscar actualización en GitHub"
                val r = result.getOrElse {
                    return@runOnUiThread info("No se pudo buscar", "No se pudo consultar GitHub (${it.message}). Comprueba la conexión a Internet.")
                }
                if (!GithubUpdate.newer(r.version, Updater.versionName(this))) {
                    return@runOnUiThread info("Estás al día", "Tienes la versión ${Updater.versionName(this)}; la última publicada es la ${r.version}.")
                }
                val cm = getSystemService(android.net.ConnectivityManager::class.java)
                val datos = if (cm.isActiveNetworkMetered) "\n\nAhora mismo la conexión es de DATOS MÓVILES: se gastarán." else ""
                AlertDialog.Builder(this)
                    .setTitle("Versión ${r.version} disponible")
                    .setMessage(
                        "Se descargará de GitHub (${r.apkSize / 1024 / 1024} MB) y solo se instala si lleva la firma del proyecto " +
                            "y es de la misma clave que esta app.$datos\n\nSi falla, puedes bajarla con el navegador: ${r.page}",
                    )
                    .setPositiveButton("Actualizar") { _, _ ->
                        Thread {
                            val why = GithubUpdate.apply(this, r)
                            runOnUiThread { if (why != null) info("No se actualizó", why) }
                        }.start()
                    }
                    .setNegativeButton("Ahora no", null)
                    .showProtected()
            }
        }.start()
    }

    /** Tarjeta de la sección «Resumen»: cuántos PC están conectados y qué falta. */
    private fun renderSummary() {
        summary.removeAllViews()
        val pcs = Store.all(this)
        val on = pcs.count { Hub.links.containsKey(it.hostId) }
        val (titulo, texto, color) = when {
            pcs.isEmpty() -> Triple("Falta vincular un PC", "En tu PC abre «Inicio de sesión con el móvil», pulsa «Añadir móvil» y escanea el código.", 0xFFC62828.toInt())
            on > 0 -> Triple("Conectado a $on de ${pcs.size} PC", "Los accesos te llegarán aquí para aprobarlos con la huella.", 0xFF2E7D32.toInt())
            else -> Triple("Sin conexión con ningún PC", "Comprueba que estás en la misma Wi-Fi que el PC y que su servicio está en marcha.", 0xFFC62828.toInt())
        }
        summary.addView(card().apply {
            addView(TextView(this@MainActivity).apply {
                text = titulo
                textSize = 19f
                setTypeface(typeface, Typeface.BOLD)
                setTextColor(color)
            })
            addView(TextView(this@MainActivity).apply {
                this.text = texto
                textSize = 14f
            })
            if (pcs.isEmpty()) {
                addView(Button(this@MainActivity).apply {
                    text = "Vincular un PC"
                    setOnClickListener { scan() }
                })
            } else if (on == 0) {
                addView(Button(this@MainActivity).apply {
                    text = "Reintentar"
                    setOnClickListener { Hub.retryNow?.invoke() ?: LinkService.sync(this@MainActivity) }
                })
            }
        }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = pad })
    }

    private fun editAlias(p: Pairing) {
        val input = android.widget.EditText(this).apply {
            setText(Store.alias(this@MainActivity, p.hostId) ?: "")
            hint = p.hostName
            setSingleLine()
        }
        AlertDialog.Builder(this)
            .setTitle("Alias de «${p.hostName}»")
            .setMessage("Solo se ve en este móvil. El nombre real del equipo no cambia. Déjalo vacío para quitar el alias.")
            .setView(input)
            .setPositiveButton("Guardar") { _, _ ->
                val why = Store.setAlias(this, p.hostId, input.text.toString())
                if (why != null) info("No se pudo guardar", why) else render()
            }
            .setNegativeButton("Cancelar", null)
            .show()
    }

    // ---------------------------------------------------------------- emparejamiento

    /**
     * Códigos de vinculación que llegan de fuera de la app. Solo se acepta el que escaneó el
     * asistente de esta misma app (en memoria). Un Intent con un enlace mobilelogin://pair lo
     * puede enviar cualquier app, una web o adb: en la app publicada se ignora, y solo las
     * compilaciones de depuración lo aceptan (para las pruebas automáticas).
     */
    private fun handleIntent(intent: Intent?): Boolean {
        Hub.scannedQr?.let {
            Hub.scannedQr = null
            offerPairing(it)
            return true
        }
        val data = intent?.data ?: return false
        setIntent(Intent(this, MainActivity::class.java))
        if (!debuggable()) return false
        if (data.scheme != "mobilelogin" || data.host != "pair") return false
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return false
        offerPairing(data.toString())
        return true
    }

    private fun debuggable() = applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0

    private fun offerPairing(text: String) {
        val payload = try {
            PairingPayload.parse(text)
        } catch (e: Exception) {
            return info("Código no válido", "Este código no es un QR de vinculación de MobileLogin.")
        }
        // Un código ya usado no se vuelve a ofrecer; uno cancelado sí. Si el mismo enlace llega
        // otra vez mientras su diálogo está abierto, se ignora.
        if (payload.secret == offering) return
        if (Store.isPairingUsed(this, payload.secret)) {
            return info("Código ya usado", "Este código ya sirvió para vincular el móvil. Si necesitas vincularlo de nuevo, genera un código nuevo en el PC.")
        }
        // Un mismo PC no se vincula dos veces.
        Store.get(this, payload.hostId)?.let {
            return info(
                "Ya está vinculado",
                "Este móvil ya está vinculado con «${it.hostName}». Si quieres volver a vincularlo, quítalo primero de la lista.",
            )
        }
        if (!WizardActivity.biometricReady(this)) {
            return info(
                "Falta una huella",
                "Para vincular un PC, el móvil necesita al menos una huella registrada: con ella se aprueba cada inicio de sesión. Regístrala en Ajustes › Seguridad y vuelve a escanear el código.",
            )
        }
        AlertDialog.Builder(this)
            .setTitle("Vincular «${payload.hostName}»")
            .setMessage(
                "Este móvil podrá aprobar el inicio de sesión en ese PC con tu huella.\n\n" +
                    "Comprobación de seguridad: el PC muestra una huella que debe empezar por\n" +
                    payload.tlsPin.take(16).chunked(4).joinToString(" "),
            )
            .setPositiveButton("Vincular") { _, _ -> pair(payload) }
            .setNegativeButton("Cancelar", null)
            .setOnDismissListener { offering = null }
            .showProtected()
        offering = payload.secret
    }

    private fun info(title: String, msg: String) {
        AlertDialog.Builder(this).setTitle(title).setMessage(msg).setPositiveButton("Entendido", null).show()
    }

    private fun pair(p: PairingPayload) {
        Hub.note("Vinculando ${p.hostName}…")
        // Claves nuevas en un hueco propio de este PC: las de otros PC no se tocan.
        val slot = Keys.newSlot()
        Thread {
            var l: Link? = null
            try {
                // A6: por la Wi-Fi que ya usa el servicio, como la conexión normal; si no hay, la red por defecto.
                l = Link.open(p.addr, p.port, p.tlsPin, Hub.lan)
                val hello = l.read() ?: error("el PC cerró la conexión")
                check(hello.getString("type") == "server_hello") { "saludo inesperado" }
                check(hello.getString("host_id") == p.hostId) { "el equipo no es el del QR" }
                val nonce = hello.getString("nonce")
                val where = Keys.generate(slot, Proto.unb64(nonce))
                val authPub = Keys.authPublicKey(slot)
                val connPub = Keys.connPublicKey(slot)
                val msg = Proto.pairMessage(p.hostId, nonce, p.secret, authPub, connPub)
                val connProof = Keys.signWithConn(slot, msg)
                val link = l
                runOnUiThread {
                    biometricSign(
                        "Vincular ${p.hostName}",
                        "Confirma con tu huella",
                        "Se creará una llave para este PC en el chip seguro del móvil.",
                        "Cancelar",
                        Keys.authSignature(slot),
                        onSigned = { s ->
                            s.update(msg)
                            val authProof = Proto.b64(s.sign())
                            Thread { finishPairing(link, p, slot, authPub, connPub, connProof, authProof, where) }.start()
                        },
                        onRefused = { why ->
                            link.close()
                            Keys.deleteSlot(slot)
                            Hub.note("Vinculación cancelada: $why")
                        },
                    )
                }
            } catch (e: Exception) {
                l?.close()
                Keys.deleteSlot(slot)
                Hub.note("No se pudo vincular: ${e.message}")
                runOnUiThread { info("No se pudo vincular", pairingError(e)) }
            }
        }.start()
    }

    @Suppress("LongParameterList")
    private fun finishPairing(
        l: Link,
        p: PairingPayload,
        slot: String,
        authPub: String,
        connPub: String,
        connProof: String,
        authProof: String,
        where: String,
    ) {
        try {
            l.sendNow(
                JSONObject()
                    .put("type", "pair")
                    .put("v", Proto.VERSION)
                    .put("secret", p.secret)
                    .put("device_name", "${Build.MANUFACTURER} ${Build.MODEL}")
                    .put("auth_pubkey", authPub)
                    .put("conn_pubkey", connPub)
                    .put("attestation", "android-keystore ($where)")
                    .put("conn_proof", connProof)
                    .put("auth_proof", authProof)
                    .put("auth_attestation", JSONArray(Keys.authAttestation(slot)))
                    .put("conn_attestation", JSONArray(Keys.connAttestation(slot))),
            )
            val r = l.read() ?: error("el PC cerró la conexión")
            if (r.getString("type") == "paired") {
                // Solo ahora se da el código por gastado (el PC ya lo ha consumido).
                Store.markPairingUsed(this, p.secret)
                Store.put(
                    this,
                    Pairing(r.getString("device_id"), r.getString("user"), p.hostId, p.hostName, p.addr, p.port, p.tlsPin, slot),
                )
                Hub.note("Vinculado ${p.hostName} (usuario ${r.getString("user")})")
                runOnUiThread {
                    LinkService.sync(this)
                    render()
                    info(
                        "¡Listo!",
                        "«${p.hostName}» ya está vinculado.\n\nPrueba a bloquear la pantalla del PC: te llegará un aviso a este móvil para entrar con tu huella.",
                    )
                }
            } else {
                Keys.deleteSlot(slot)
                val why = r.optString("message")
                Hub.note("El PC rechazó la vinculación: $why")
                runOnUiThread { info("El PC rechazó la vinculación", why) }
            }
        } catch (e: Exception) {
            Keys.deleteSlot(slot)
            Hub.note("No se pudo vincular: ${e.message}")
            runOnUiThread { info("No se pudo vincular", pairingError(e)) }
        } finally {
            l.close()
        }
    }

    /**
     * Explicación de un fallo al vincular. La pista de la Wi-Fi solo se da cuando el fallo es
     * de red; si no, confundiría (por ejemplo, cuando falta la huella).
     */
    private fun pairingError(e: Exception): String = when (e) {
        is java.net.ConnectException, is java.net.NoRouteToHostException, is java.net.UnknownHostException ->
            "No se pudo conectar con el PC (${e.message}).\n\nComprueba que el móvil está en la misma Wi-Fi que el PC y que no hay una VPN activa en el móvil."
        is java.net.SocketTimeoutException ->
            "El PC no respondió a tiempo.\n\nComprueba que el móvil está en la misma Wi-Fi que el PC y vuelve a intentarlo."
        is javax.net.ssl.SSLException, is java.security.cert.CertificateException ->
            "La identidad del PC no coincide con la del código. Genera un código nuevo en el PC y vuelve a escanearlo."
        else -> "Error: ${e.message}"
    }

    /** Secreto del código cuyo diálogo de vinculación está abierto ahora. */
    private var offering: String? = null

    companion object {
        private const val SCAN = 8
    }
}

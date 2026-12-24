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
    private lateinit var recent: LinearLayout
    private lateinit var events: LinearLayout
    private lateinit var pages: Map<String, LinearLayout>
    private lateinit var subtitle: TextView
    private val tabs = linkedMapOf<String, Pair<android.view.View, TextView>>()
    private var currentPage = "resumen"
    private var pad = 0
    private val listener: () -> Unit = { render() }

    private val titles = mapOf(
        "resumen" to "Resumen",
        "pcs" to "Tus equipos",
        "actividad" to "Actividad",
        "ajustes" to "Ajustes",
    )

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Notifications.ensureChannels(this)
        pad = ML.dp(this, 16f)
        // Aspecto del programa de escritorio: cabecera con el logo, cuatro secciones y barra inferior con iconos.
        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(ML.BG) }
        subtitle = ML.text(this, "", 12f, ML.MUTED)
        root.addView(LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            setBackgroundColor(ML.HEADER)
            setPadding(pad, pad, pad, pad)
            addView(android.widget.ImageView(this@MainActivity).apply { setImageResource(R.mipmap.ic_launcher) },
                LinearLayout.LayoutParams(ML.dp(this@MainActivity, 40f), ML.dp(this@MainActivity, 40f)).apply { marginEnd = ML.dp(this@MainActivity, 12f) })
            addView(LinearLayout(this@MainActivity).apply {
                orientation = LinearLayout.VERTICAL
                addView(ML.text(this@MainActivity, "MobileLogin", 18f, ML.TEXT, true))
                addView(subtitle)
            })
        })
        root.addView(android.view.View(this).apply { setBackgroundColor(ML.BORDER) }, LinearLayout.LayoutParams(MATCH_PARENT, 1))

        summary = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        warning = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        pending = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        recent = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        list = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        events = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        pages = linkedMapOf(
            "resumen" to section(summary, pending, recent, warning),
            "pcs" to section(list, ML.primary(this, "Vincular un PC") { scan() }.also { it.tag = "vincular" }),
            "actividad" to section(events),
            "ajustes" to settingsPage(),
        )
        val host = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
            pages.values.forEach { addView(it) }
        }
        root.addView(android.widget.ScrollView(this).apply { addView(host); Security.protect(this) }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        root.addView(android.view.View(this).apply { setBackgroundColor(ML.BORDER) }, LinearLayout.LayoutParams(MATCH_PARENT, 1))
        val bar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; setBackgroundColor(ML.HEADER) }
        listOf(
            Triple("resumen", "Resumen", R.drawable.ml_home),
            Triple("pcs", "Mis PC", R.drawable.ml_pc),
            Triple("actividad", "Actividad", R.drawable.ml_list),
            Triple("ajustes", "Ajustes", R.drawable.ml_sliders),
        ).forEach { (key, label, icon) ->
            val line = android.view.View(this).apply { setBackgroundColor(0) }
            val img = android.widget.ImageView(this).apply { setImageResource(icon) }
            val txt = ML.text(this, label, 11f, ML.MUTED, true).apply { gravity = android.view.Gravity.CENTER }
            val tab = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = android.view.Gravity.CENTER_HORIZONTAL
                isClickable = true
                setOnClickListener { showPage(key) }
                addView(line, LinearLayout.LayoutParams(MATCH_PARENT, ML.dp(this@MainActivity, 3f)))
                addView(img, LinearLayout.LayoutParams(ML.dp(this@MainActivity, 24f), ML.dp(this@MainActivity, 24f)).apply { topMargin = ML.dp(this@MainActivity, 8f) })
                addView(txt, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { bottomMargin = ML.dp(this@MainActivity, 8f); topMargin = ML.dp(this@MainActivity, 2f) })
            }
            tabs[key] = Pair(line, txt)
            tab.tag = img
            bar.addView(tab, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        }
        root.addView(bar)
        // Margen de las barras del sistema solo alrededor del conjunto (el contenido ya tiene el suyo).
        root.padForSystemBars(0)
        setContentView(root.also { Security.protect(it) })
        showPage(savedInstanceState?.getString("page") ?: "resumen")

        if (savedInstanceState == null) {
            if (!handleIntent(intent) && !Store.wizardDone(this) && Store.all(this).isEmpty()) {
                startActivity(Intent(this, WizardActivity::class.java))
            }
        }
        LinkService.sync(this)
    }

    /** Sección «Ajustes»: permisos, qué hacer si no conecta y la actualización. */
    private fun settingsPage(): LinearLayout {
        val ok = !WizardActivity.missing(this)
        val avisos = ML.row(
            this, R.drawable.ml_shield, if (ok) ML.OK else ML.WARN, "Avisos de acceso y huella",
            if (ok) "Permisos listos para recibir solicitudes." else "Falta algún permiso para recibir los avisos.",
            ML.chip(this, if (ok) "Listo" else "Revisar", if (ok) "ok" else "warn"),
        ).apply {
            isClickable = true
            setOnClickListener {
                startActivity(Intent(this@MainActivity, WizardActivity::class.java).putExtra(WizardActivity.EXTRA_START, "BIOMETRIC"))
            }
        }
        val noConecta = ML.card(this).apply {
            addView(ML.text(this@MainActivity, "1. El móvil y el PC, en la misma red Wi-Fi.\n2. Sin una VPN activa en el móvil.\n3. El servicio de MobileLogin en marcha en el PC.", 13f, ML.MUTED))
        }
        val update = ML.card(this).apply {
            addView(ML.text(this@MainActivity, "Versión ${Updater.versionName(this@MainActivity)}", 16f, ML.TEXT, true))
            addView(ML.text(this@MainActivity, "Al pulsar, se pregunta primero a tus PC conectados (por tu Wi-Fi, sin gastar datos). Si ninguno trae una versión nueva, se mira en GitHub, con la firma del proyecto comprobada.", 13f, ML.MUTED).apply { setPadding(0, ML.dp(this@MainActivity, 4f), 0, ML.dp(this@MainActivity, 10f)) })
            addView(ML.secondary(this@MainActivity, "Buscar actualización") { }.also { b -> b.setOnClickListener { checkUpdate(b) } })
        }
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(ML.section(this@MainActivity, "Para recibir avisos"))
            addView(avisos, ML.lp(this@MainActivity))
            addView(ML.section(this@MainActivity, "Si no conecta"))
            addView(noConecta, ML.lp(this@MainActivity))
            addView(ML.section(this@MainActivity, "Actualización"))
            addView(update, ML.lp(this@MainActivity))
        }.let { inner -> section(inner) }
    }

    private fun section(vararg views: android.view.View) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        visibility = android.view.View.GONE
        views.forEach { addView(it, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { if (it.tag == "vincular") topMargin = ML.dp(this@MainActivity, 4f) }) }
    }

    private fun showPage(key: String) {
        currentPage = key
        pages.forEach { (k, v) -> v.visibility = if (k == key) android.view.View.VISIBLE else android.view.View.GONE }
        tabs.forEach { (k, t) ->
            val on = k == key
            t.first.setBackgroundColor(if (on) ML.ACCENT else 0)
            t.second.setTextColor(if (on) ML.ACCENT_TEXT else ML.MUTED)
            ((t.first.parent as android.view.View).tag as? android.widget.ImageView)
                ?.imageTintList = android.content.res.ColorStateList.valueOf(if (on) ML.ACCENT_TEXT else ML.MUTED)
        }
        subtitle.text = when (key) {
            "resumen" -> "Inicio de sesión con el móvil"
            else -> titles[key] ?: ""
        }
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

    private fun render() {
        warning.removeAllViews()
        list.removeAllViews()
        pending.removeAllViews()
        recent.removeAllViews()
        events.removeAllViews()
        renderSummary()

        // «Por aprobar»: solicitudes que esperan tu respuesta ahora mismo (también si la pantalla se cerró).
        val waiting = Hub.pending.entries.sortedBy { it.value.deadline }
        if (waiting.isNotEmpty()) {
            pending.addView(ML.section(this, "Por aprobar"))
            for ((id, w) in waiting) {
                val pc = Store.get(this, w.hostId)
                val name = pc?.let { Store.label(this, it) } ?: w.hostName
                pending.addView(ML.card(this, ML.ACCENT).apply {
                    addView(ML.text(this@MainActivity, "Código ${w.code}", 20f, ML.TEXT, true))
                    addView(ML.text(this@MainActivity, "${w.challenge.user} en $name · ${Proto.serviceLabel(w.challenge.service)}" +
                        (w.origin?.let { " · desde $it" } ?: ""), 13f, ML.MUTED).apply { setPadding(0, ML.dp(this@MainActivity, 2f), 0, ML.dp(this@MainActivity, 10f)) })
                    addView(ML.primary(this@MainActivity, "Revisar y aprobar") {
                        startActivity(Notifications.approvalIntent(this@MainActivity, id))
                    })
                }, ML.lp(this))
            }
        }

        // Avisos (no bloquean): permisos, depuración USB, versión nueva.
        if (WizardActivity.missing(this)) {
            warning.addView(ML.card(this, ML.WARN).apply {
                addView(ML.text(this@MainActivity, "Falta configurar algo para recibir los avisos.", 14f))
                addView(ML.secondary(this@MainActivity, "Revisar") {
                    startActivity(Intent(this@MainActivity, WizardActivity::class.java).putExtra(WizardActivity.EXTRA_START, "BIOMETRIC"))
                }, ML.lp(this@MainActivity, 0f).apply { topMargin = ML.dp(this@MainActivity, 8f) })
            }, ML.lp(this))
        }
        if (Security.adbEnabled(this)) {
            warning.addView(ML.card(this, ML.WARN).apply {
                addView(ML.text(this@MainActivity, "La depuración USB está activada. Con un cable y el móvil desbloqueado se podría manejar esta app " +
                    "(no aprobar nada: eso exige tu huella). Si no la usas, desactívala en Ajustes › Opciones de desarrollador.", 13f, ML.TEXT))
            }, ML.lp(this))
        }
        Updater.offer?.let { o ->
            warning.addView(ML.card(this).apply {
                addView(ML.text(this@MainActivity, "Hay una versión nueva (${o.versionName}). Tu PC «${o.hostName}» la trae.", 14f))
                addView(ML.primary(this@MainActivity, "Actualizar") {
                    startActivity(Intent(this@MainActivity, UpdateActivity::class.java))
                }, ML.lp(this@MainActivity, 0f).apply { topMargin = ML.dp(this@MainActivity, 8f) })
            }, ML.lp(this))
        }

        // «Mis PC»
        val pcs = Store.all(this)
        if (pcs.isEmpty()) {
            list.addView(ML.text(this, "Todavía no has vinculado ningún PC. En tu PC abre «Inicio de sesión con el móvil», pulsa «Añadir móvil» y escanea el código.",
                14f, ML.MUTED).apply { setPadding(0, 0, 0, pad) })
        }
        for (p in pcs) {
            val on = Hub.links.containsKey(p.hostId)
            val estado = Hub.statuses[p.hostId] ?: "Esperando"
            val sub = buildString {
                if (Store.alias(this@MainActivity, p.hostId) != null) append(p.hostName).append(" · ")
                append("Usuario ").append(p.user)
            }
            val card = ML.row(this, R.drawable.ml_pc, if (on) ML.OK else ML.ACCENT_TEXT, Store.label(this, p), sub,
                ML.chip(this, if (on) "Conectado" else "Sin conexión", if (on) "ok" else "bad")).apply {
                // Cada PC tiene su menú: actividad, acciones y quitar (todo con huella).
                isClickable = true
                setOnClickListener { HostActivity.open(this@MainActivity, p.hostId) }
                // Mantener pulsado: ponerle un alias (solo en este móvil).
                setOnLongClickListener { editAlias(p); true }
            }
            list.addView(card, ML.lp(this, if (on) 10f else 4f))
            if (!on) {
                // Sin conexión: el estado y qué mirar, y un botón para reintentar ya.
                list.addView(ML.card(this).apply {
                    addView(ML.text(this@MainActivity, estado, 13f, ML.TEXT, true))
                    addView(ML.text(this@MainActivity, "Comprueba que el móvil está en la misma Wi-Fi que el PC, que no hay una VPN activa y que el servicio del PC está en marcha.", 12f, ML.MUTED)
                        .apply { setPadding(0, ML.dp(this@MainActivity, 2f), 0, ML.dp(this@MainActivity, 8f)) })
                    addView(ML.secondary(this@MainActivity, "Reintentar") { Hub.retryNow?.invoke() ?: LinkService.sync(this@MainActivity) })
                }, ML.lp(this))
            }
        }

        // Actividad: el registro del móvil como filas con un punto de color.
        val lines = Hub.log().lines().filter { it.isNotBlank() }
        fun rowFor(line: String): android.view.View {
            val time = line.take(8)
            val msg = line.drop(8).trim()
            val color = when {
                Regex("rechaz|No he sido yo|Sin conexión|No se pudo|ignorada|caduc", RegexOption.IGNORE_CASE).containsMatchIn(msg) -> ML.BAD
                Regex("aprob|aceptó|Conectado|vinculad|actualizada", RegexOption.IGNORE_CASE).containsMatchIn(msg) -> ML.OK
                else -> ML.MUTED
            }
            return ML.card(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = android.view.Gravity.CENTER_VERTICAL
                addView(ML.dot(this@MainActivity, color))
                addView(LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(ML.text(this@MainActivity, msg, 14f, ML.TEXT))
                    addView(ML.text(this@MainActivity, time, 12f, ML.MUTED))
                }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            }
        }
        if (lines.isEmpty()) {
            events.addView(ML.text(this, "Sin actividad todavía.", 14f, ML.MUTED))
            recent.addView(ML.section(this, "Actividad reciente"))
            recent.addView(ML.text(this, "Sin actividad todavía.", 14f, ML.MUTED), ML.lp(this, 12f))
        } else {
            recent.addView(ML.section(this, "Actividad reciente"))
            lines.take(3).forEach { recent.addView(rowFor(it), ML.lp(this, 8f)) }
            lines.forEach { events.addView(rowFor(it), ML.lp(this, 8f)) }
        }
    }

    /** Tarjeta de estado de la sección «Resumen»: cuántos PC están conectados, qué falta y tres cifras. */
    private fun renderSummary() {
        summary.removeAllViews()
        val pcs = Store.all(this)
        val on = pcs.count { Hub.links.containsKey(it.hostId) }
        val (titulo, texto, color) = when {
            pcs.isEmpty() -> Triple("Falta vincular un PC", "En tu PC abre «Inicio de sesión con el móvil», pulsa «Añadir móvil» y escanea el código.", ML.BAD)
            on > 0 -> Triple("Conectado a $on de ${pcs.size} PC", "Los accesos te llegarán aquí para aprobarlos con la huella.", ML.OK)
            else -> Triple("Sin conexión con ningún PC", "Comprueba que estás en la misma Wi-Fi que el PC y que su servicio está en marcha.", ML.BAD)
        }
        summary.addView(ML.card(this, color).apply {
            addView(ML.text(this@MainActivity, titulo, 19f, color, true))
            addView(ML.text(this@MainActivity, texto, 13f, ML.TEXT).apply { setPadding(0, ML.dp(this@MainActivity, 2f), 0, 0) })
            if (pcs.isEmpty()) {
                addView(ML.primary(this@MainActivity, "Vincular un PC") { scan() }, ML.lp(this@MainActivity, 0f).apply { topMargin = ML.dp(this@MainActivity, 10f) })
            } else if (on == 0) {
                addView(ML.secondary(this@MainActivity, "Reintentar") { Hub.retryNow?.invoke() ?: LinkService.sync(this@MainActivity) },
                    ML.lp(this@MainActivity, 0f).apply { topMargin = ML.dp(this@MainActivity, 10f) })
            }
        }, ML.lp(this))
        fun stat(label: String, value: String, c: Int = ML.TEXT, go: String? = null) = ML.card(this).apply {
            if (go != null) {
                isClickable = true
                isFocusable = true
                contentDescription = "$label: $value. Ir a «${titles[go]}»"
                setOnClickListener { showPage(go) }
            }
            setPadding(ML.dp(this@MainActivity, 12f), ML.dp(this@MainActivity, 10f), ML.dp(this@MainActivity, 12f), ML.dp(this@MainActivity, 10f))
            addView(ML.text(this@MainActivity, label, 12f, ML.MUTED))
            addView(ML.text(this@MainActivity, value, 20f, c, true))
        }
        val cm = getSystemService(android.net.ConnectivityManager::class.java)
        val caps = cm.getNetworkCapabilities(cm.activeNetwork)
        val wifi = caps?.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) == true
        val red = when {
            wifi -> "Wi-Fi"
            caps == null -> "Sin red"
            else -> "Datos"
        }
        summary.addView(LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            val m = ML.dp(this@MainActivity, 4f)
            addView(stat("PC conectados  ›", "$on de ${pcs.size}", if (on > 0) ML.OK else ML.TEXT, go = "pcs"), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = m })
            addView(stat("Por aprobar", "${Hub.pending.size}", if (Hub.pending.isNotEmpty()) ML.ACCENT_TEXT else ML.TEXT), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = m; marginEnd = m })
            addView(stat("Red", red, if (wifi) ML.TEXT else ML.WARN), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = m })
        }, ML.lp(this))
    }

    /**
     * «Buscar actualización»: primero pregunta a los PC conectados si traen una app más nueva (llega por la Wi-Fi,
     * sin datos móviles); si ninguno responde en unos segundos, mira en GitHub.
     */
    private fun checkUpdate(btn: Button) {
        if (Updater.offer != null) return startActivity(Intent(this, UpdateActivity::class.java))
        val code = Updater.versionCode(this)
        val links = Hub.links.values.toList()
        if (links.isEmpty()) return checkGithub(btn)
        btn.isEnabled = false
        btn.text = "Preguntando a tu PC…"
        links.forEach { l -> runCatching { l.send(JSONObject().put("type", "check_update").put("app_version_code", code)) } }
        val t0 = System.currentTimeMillis()
        val poll = object : Runnable {
            override fun run() {
                when {
                    Updater.offer != null -> {
                        btn.isEnabled = true
                        btn.text = "Buscar actualización"
                        startActivity(Intent(this@MainActivity, UpdateActivity::class.java))
                    }
                    System.currentTimeMillis() - t0 > 4000 -> checkGithub(btn)
                    else -> btn.postDelayed(this, 300)
                }
            }
        }
        btn.postDelayed(poll, 300)
    }

    /** Actualización desde GitHub (cuando el PC no se la puede dar): busca, enseña el tamaño y pide confirmar. */
    private fun checkGithub(btn: Button) {
        btn.isEnabled = false
        btn.text = "Buscando…"
        Thread {
            val result = runCatching { GithubUpdate.latest() }
            runOnUiThread {
                btn.isEnabled = true
                btn.text = "Buscar actualización"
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

// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest

/**
 * Actualización de la app desde el PC: el paquete del PC trae la APK de su misma versión
 * y se la envía al móvil por la conexión TLS ya verificada. Android solo la instala si
 * está firmada con la misma clave que la app actual.
 */
object Updater {
    data class Offer(val hostId: String, val hostName: String, val versionName: String, val size: Long, val sha256: String)

    @Volatile var offer: Offer? = null
    @Volatile var received: Long = 0
    @Volatile var state: String = ""
    /** Descarga e instalación en segundo plano, sin intervención (la inicia el servicio). */
    @Volatile var silent = false

    /**
     * Android 12+ permite que una app se actualice a sí misma sin preguntar si fue ella
     * quien instaló la versión actual. La primera actualización desde el PC necesita la
     * confirmación del usuario; desde entonces, las siguientes son silenciosas.
     */
    fun canUpdateSilently(ctx: Context): Boolean =
        Build.VERSION.SDK_INT >= 31 && ctx.packageManager.canRequestPackageInstalls() &&
            runCatching { ctx.packageManager.getInstallSourceInfo(ctx.packageName).installingPackageName }
                .getOrNull() == ctx.packageName
    private var out: FileOutputStream? = null
    private var digest: MessageDigest? = null

    fun file(ctx: Context) = File(ctx.cacheDir, "MobileLogin-update.apk")

    fun versionCode(ctx: Context): Long = ctx.packageManager.getPackageInfo(ctx.packageName, 0).longVersionCode
    fun versionName(ctx: Context): String = ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName ?: "?"

    /**
     * El PC ofrece una versión nueva. Si se puede, se descarga e instala sola; si no, se
     * avisa con una notificación (una vez por versión).
     */
    fun offered(ctx: Context, o: Offer) {
        val already = offer?.versionName == o.versionName
        offer = o
        if (!already) {
            Hub.note("${o.hostName} trae la versión ${o.versionName} de la app")
            if (canUpdateSilently(ctx)) {
                silent = true
                if (!request(ctx)) Notifications.showUpdate(ctx, o)
            } else {
                Notifications.showUpdate(ctx, o)
            }
        }
        Hub.changed()
    }

    /** Pide la APK al PC que la ofreció. */
    fun request(ctx: Context): Boolean {
        val o = offer ?: return false
        val l = Hub.links[o.hostId] ?: return false.also { state = "Sin conexión con ${o.hostName}" }
        synchronized(this) {
            runCatching { out?.close() }
            file(ctx).delete()
            out = FileOutputStream(file(ctx))
            digest = MessageDigest.getInstance("SHA-256")
            received = 0
            state = "Descargando desde ${o.hostName}…"
        }
        l.send(JSONObject().put("type", "get_update"))
        Hub.changed()
        return true
    }

    /** Descarta la descarga en curso con un motivo (nunca queda un fichero a medias). */
    private fun abort(ctx: Context, why: String): Boolean {
        runCatching { out?.close() }
        out = null
        file(ctx).delete()
        state = why
        Hub.changed()
        return false
    }

    /**
     * Trozo recibido del PC (hilo de la conexión). Devuelve true al completar y verificar.
     * Se exige el protocolo exacto, no solo el SHA-256 final: cada trozo empieza justo donde
     * acabó el anterior (ni repetidos, ni desordenados, ni solapados), nada pasa del tamaño
     * anunciado, el último completa ese tamaño exacto y después no se acepta ninguno más.
     */
    fun chunk(ctx: Context, m: JSONObject): Boolean = synchronized(this) {
        val o = offer ?: return false
        // Sin descarga abierta (no pedida, ya terminada o cancelada): se ignora.
        if (out == null) return false
        if (o.size <= 0 || o.size > 200L * 1024 * 1024) return abort(ctx, "Tamaño anunciado no válido; se cancela.")
        val offset = m.optLong("offset", -1)
        if (offset != received) return abort(ctx, "La descarga llegó desordenada o repetida; se cancela.")
        val data = try {
            Proto.unb64(m.getString("data"))
        } catch (_: Exception) {
            return abort(ctx, "Trozo de descarga mal codificado; se cancela.")
        }
        if (data.isEmpty() || received + data.size > o.size) return abort(ctx, "La descarga es más grande de lo anunciado; se cancela.")
        out!!.write(data)
        digest!!.update(data)
        received += data.size
        val last = m.getBoolean("last")
        if (!last) {
            if (received == o.size) return abort(ctx, "La descarga no terminó cuando debía; se cancela.")
            Hub.changed()
            return false
        }
        if (received != o.size) return abort(ctx, "La descarga terminó incompleta; se cancela.")
        out!!.close()
        out = null
        val got = Proto.hex(digest!!.digest())
        if (got != o.sha256) {
            file(ctx).delete()
            state = "La descarga no coincide con la versión anunciada; no se instala."
            Hub.changed()
            return false
        }
        state = "Descargada. Instalando…"
        Hub.changed()
        true
    }

    /** Entrega la APK al instalador de Android (el usuario confirma «Actualizar»). */
    fun install(ctx: Context) {
        val f = file(ctx)
        val pi = ctx.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(ctx.packageName)
            if (Build.VERSION.SDK_INT >= 31) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
        }
        val id = pi.createSession(params)
        pi.openSession(id).use { s ->
            f.inputStream().use { input ->
                s.openWrite("base.apk", 0, f.length()).use { output ->
                    input.copyTo(output)
                    s.fsync(output)
                }
            }
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or
                (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
            val pending = PendingIntent.getBroadcast(ctx, id, Intent(ctx, InstallReceiver::class.java), flags)
            s.commit(pending.intentSender)
        }
    }
}

/** Resultado del instalador de Android. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val confirm = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT)
                } ?: return
                confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                // Con la app a la vista se abre la confirmación; en segundo plano Android no
                // deja abrir pantallas, así que se avisa con una notificación.
                if (Hub.visible > 0) context.startActivity(confirm)
                else Notifications.showUpdateConfirm(context, confirm)
            }
            PackageInstaller.STATUS_SUCCESS -> {
                Updater.state = "Actualizada"
                Hub.note("App actualizada")
            }
            else -> {
                val msg = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "error desconocido"
                Updater.state = "No se pudo instalar: $msg. Si la app se instaló de otra fuente, desinstálala y descarga la versión del PC."
                Hub.note(Updater.state)
                Hub.changed()
            }
        }
    }
}

/** Pantalla de actualización: explica, descarga del PC y lanza el instalador. */
class UpdateActivity : Activity() {
    private lateinit var info: TextView
    private lateinit var status: TextView
    private lateinit var bar: ProgressBar
    private lateinit var button: Button
    private var installing = false
    private val listener: () -> Unit = { render() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pad = (24 * resources.displayMetrics.density).toInt()
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_VERTICAL
            padForSystemBars(pad)
        }
        col.addView(TextView(this).apply {
            text = "Actualizar MobileLogin"
            textSize = 26f
            setTypeface(typeface, Typeface.BOLD)
        })
        info = TextView(this).apply { textSize = 17f; setPadding(0, pad / 2, 0, pad / 2) }
        bar = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply { max = 100 }
        status = TextView(this).apply { textSize = 15f; setPadding(0, pad / 2, 0, pad) }
        button = Button(this).apply { setOnClickListener { start() } }
        col.addView(info)
        col.addView(bar, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        col.addView(status)
        col.addView(button, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        setContentView(col)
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

    private fun render() {
        val o = Updater.offer
        if (o == null) {
            info.text = "Tienes la última versión (${Updater.versionName(this)})."
            button.text = "Cerrar"
            button.setOnClickListener { finish() }
            bar.progress = 0
            status.text = Updater.state
            return
        }
        info.text = "Tu PC «${o.hostName}» trae la versión ${o.versionName} (tienes la ${Updater.versionName(this)}).\n" +
            "Se descarga desde tu PC por la red local, sin Internet (${o.size / 1024} KB)."
        bar.progress = if (o.size > 0) (Updater.received * 100 / o.size).toInt() else 0
        status.text = Updater.state
        button.text = "Actualizar"
        button.isEnabled = !installing
        if (Updater.state.startsWith("Descargada") && !installing && !Updater.silent) {
            installing = true
            runCatching { Updater.install(this) }.onFailure {
                Updater.state = "No se pudo iniciar la instalación: ${it.message}"
                installing = false
                render()
            }
        }
    }

    private fun start() {
        Updater.silent = false
        if (!packageManager.canRequestPackageInstalls()) {
            status.text = "Android pide permiso para que MobileLogin instale su propia actualización. Actívalo y vuelve."
            startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName")))
            return
        }
        if (!Updater.request(this)) render()
    }
}

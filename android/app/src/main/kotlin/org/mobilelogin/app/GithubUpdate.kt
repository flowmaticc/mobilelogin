// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.content.Context
import net.i2p.crypto.eddsa.EdDSAEngine
import net.i2p.crypto.eddsa.EdDSAPublicKey
import net.i2p.crypto.eddsa.spec.EdDSANamedCurveTable
import net.i2p.crypto.eddsa.spec.EdDSAPublicKeySpec
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/**
 * Actualización de la app desde las publicaciones de GitHub, para cuando el PC no se la puede dar o se está fuera de casa.
 * Solo se ejecuta cuando el usuario pulsa «Buscar actualización». Comprobaciones, en este orden y sin saltarse ninguna:
 *  1. todo por HTTPS al repositorio del proyecto;
 *  2. el `SHA256SUMS` lleva una firma Ed25519 válida de la clave del proyecto (la misma que usa el PC: `SIGNING_KEY_HEX`);
 *  3. la suma SHA-256 de la APK descargada es la que dice ese fichero firmado;
 *  4. la APK es de este mismo paquete y de una versión mayor que la instalada.
 * Después se entrega a Android, que además exige que esté firmada con la misma clave que la app instalada.
 */
object GithubUpdate {
    const val REPO = "flowmaticc/mobilelogin"

    /** Clave pública Ed25519 de las versiones (32 bytes). Debe ser la de packaging/clave-actualizaciones.pem. */
    const val SIGNING_KEY_HEX = "c296a1dd3bca647da68739e096746f22c01ab85d3c3f489e39a13099e8332746"

    private const val MAX_APK = 200L * 1024 * 1024
    private const val MAX_SMALL = 1024L * 1024
    private const val APK_NAME = "MobileLogin.apk"

    data class Release(
        val version: String,
        val apkUrl: String,
        val apkSize: Long,
        val sumsUrl: String,
        val sigUrl: String,
        val page: String,
    )

    /** Última publicación (la que GitHub llama «latest»). */
    fun latest(): Release {
        val body = get("https://api.github.com/repos/$REPO/releases/latest", MAX_SMALL)
        val o = JSONObject(String(body, Charsets.UTF_8))
        val tag = o.getString("tag_name").removePrefix("v")
        require(Regex("""\d+\.\d+\.\d+""").matches(tag)) { "versión publicada no reconocida" }
        val assets = o.getJSONArray("assets")
        fun asset(name: String): JSONObject? =
            (0 until assets.length()).map { assets.getJSONObject(it) }.firstOrNull { it.getString("name") == name }
        val apk = asset(APK_NAME) ?: error("la publicación $tag no trae $APK_NAME")
        val sums = asset("SHA256SUMS") ?: error("la publicación $tag no trae SHA256SUMS")
        val sig = asset("SHA256SUMS.sig") ?: error("la publicación $tag no está firmada; no se instala")
        val urls = listOf(apk, sums, sig).map { it.getString("browser_download_url") }
        require(urls.all { it.startsWith("https://github.com/$REPO/") }) { "dirección de descarga inesperada" }
        return Release(tag, urls[0], apk.getLong("size"), urls[1], urls[2], o.optString("html_url"))
    }

    /** ¿`a` es una versión X.Y.Z posterior a `b`? (`b` puede llevar un sufijo, como «0.1.0-dev»). */
    fun newer(a: String, b: String): Boolean {
        fun parts(v: String) = v.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
        val x = parts(a); val y = parts(b)
        for (i in 0 until maxOf(x.size, y.size)) {
            val p = x.getOrElse(i) { 0 }; val q = y.getOrElse(i) { 0 }
            if (p != q) return p > q
        }
        return false
    }

    /** Firma Ed25519 (pura, la de `openssl pkeyutl -sign -rawin`) de [data] con la clave del proyecto. */
    fun verify(data: ByteArray, sig: ByteArray, keyHex: String = SIGNING_KEY_HEX): Boolean {
        if (sig.size != 64) return false
        return runCatching {
            val spec = EdDSANamedCurveTable.getByName(EdDSANamedCurveTable.ED_25519)
            val key = EdDSAPublicKey(EdDSAPublicKeySpec(unhex(keyHex), spec))
            val engine = EdDSAEngine(MessageDigest.getInstance(spec.hashAlgorithm))
            engine.initVerify(key)
            engine.update(data)
            engine.verify(sig)
        }.getOrDefault(false)
    }

    /** Descarga, comprueba todo y entrega la APK a Android. Devuelve el motivo si algo falla, o null si se entregó. */
    fun apply(ctx: Context, r: Release): String? {
        try {
            Updater.state = "Comprobando la firma de la versión ${r.version}…"
            val sums = get(r.sumsUrl, MAX_SMALL)
            val sig = get(r.sigUrl, 128)
            if (!verify(sums, sig)) return "La firma de la versión ${r.version} no es válida; no se instala."
            val expected = String(sums, Charsets.UTF_8).lineSequence()
                .map { it.trim().split(Regex("\\s+")) }
                .firstOrNull { it.size == 2 && it[1].removePrefix("*") == APK_NAME && Regex("[0-9a-f]{64}").matches(it[0]) }
                ?.get(0) ?: return "El fichero de sumas firmado no lista $APK_NAME; no se instala."
            if (r.apkSize <= 0 || r.apkSize > MAX_APK) return "Tamaño de la APK no válido; no se instala."
            Updater.state = "Descargando la versión ${r.version} (${r.apkSize / 1024 / 1024} MB)…"
            val file = Updater.file(ctx)
            file.delete()
            val got = download(r.apkUrl, file, r.apkSize)
            if (got != expected) {
                file.delete()
                return "La descarga no coincide con la suma firmada; no se instala."
            }
            @Suppress("DEPRECATION")
            val info = ctx.packageManager.getPackageArchiveInfo(file.path, 0)
            if (info == null || info.packageName != ctx.packageName) {
                file.delete()
                return "El fichero descargado no es esta app; no se instala."
            }
            if (info.longVersionCode <= Updater.versionCode(ctx)) {
                file.delete()
                return "La versión descargada no es más nueva que la instalada."
            }
            Updater.state = "Descargada. Instalando…"
            Hub.changed()
            Updater.install(ctx)
            return null
        } catch (e: Exception) {
            Updater.file(ctx).delete()
            return "No se pudo actualizar: ${e.message ?: e.javaClass.simpleName}"
        }
    }

    // ---------------------------------------------------------------- red (solo HTTPS)

    private fun open(url: String): HttpURLConnection {
        require(url.startsWith("https://")) { "solo se admite HTTPS" }
        return (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 10_000
            readTimeout = 30_000
            instanceFollowRedirects = true
            setRequestProperty("User-Agent", "MobileLogin-app")
            setRequestProperty("Accept", "application/vnd.github+json, application/octet-stream")
        }
    }

    private fun get(url: String, max: Long): ByteArray {
        val c = open(url)
        try {
            check(c.responseCode == 200) { "GitHub respondió ${c.responseCode}" }
            val out = java.io.ByteArrayOutputStream()
            c.inputStream.use { input ->
                val buf = ByteArray(8192)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    check(out.size() + n <= max) { "respuesta demasiado grande" }
                    out.write(buf, 0, n)
                }
            }
            return out.toByteArray()
        } finally {
            c.disconnect()
        }
    }

    /** Descarga a [dest] sin pasar de [size] bytes y devuelve el SHA-256 en hexadecimal. */
    private fun download(url: String, dest: File, size: Long): String {
        val c = open(url)
        val digest = MessageDigest.getInstance("SHA-256")
        try {
            check(c.responseCode == 200) { "GitHub respondió ${c.responseCode}" }
            var total = 0L
            c.inputStream.use { input ->
                FileOutputStream(dest).use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        total += n
                        check(total <= size) { "la descarga es más grande de lo anunciado" }
                        out.write(buf, 0, n)
                        digest.update(buf, 0, n)
                    }
                }
            }
            check(total == size) { "la descarga terminó incompleta" }
            return Proto.hex(digest.digest())
        } finally {
            c.disconnect()
        }
    }

    private fun unhex(h: String): ByteArray = ByteArray(h.length / 2) { h.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
}

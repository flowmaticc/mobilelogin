// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.util.Base64
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.security.MessageDigest

/**
 * Codificación canónica del protocolo. Debe producir exactamente los mismos bytes que
 * `mobilelogin-proto` en Rust: etiqueta de dominio, campos con longitud u32 big-endian,
 * fechas i64 big-endian y, al final, la decisión (1 = aprobar, 2 = rechazar).
 */
object Proto {
    const val VERSION = 1

    /** Protocolo más antiguo que esta app todavía entiende (N-1); debe coincidir con el del PC. */
    const val MIN_VERSION = 1
    const val ALPN = "mobilelogin/1"

    /** Qué está pidiendo la contraseña en el PC, en palabras del usuario. */
    fun serviceLabel(service: String): String = when {
        service.startsWith("gdm") -> "Iniciar sesión"
        service == "sudo" || service == "sudo-i" -> "Comando de administrador (sudo)"
        service == "polkit-1" -> "Ventana de administrador"
        else -> service
    }

    /** Aprobar sudo o polkit da permisos de administrador: se avisa en la solicitud. */
    fun isAdmin(service: String) = service == "sudo" || service == "sudo-i" || service == "polkit-1"

    private val TAG_AUTH = "MOBILELOGIN-AUTH-V1\u0000".toByteArray(Charsets.US_ASCII)
    private val TAG_CONN = "MOBILELOGIN-CONN-V1\u0000".toByteArray(Charsets.US_ASCII)
    private val TAG_PAIR = "MOBILELOGIN-PAIR-V1\u0000".toByteArray(Charsets.US_ASCII)
    private val TAG_ACTION = "MOBILELOGIN-ACTION-V1\u0000".toByteArray(Charsets.US_ASCII)

    private fun ByteArrayOutputStream.field(s: String) {
        val b = s.toByteArray(Charsets.UTF_8)
        write(ByteBuffer.allocate(4).putInt(b.size).array())
        write(b)
    }

    private fun ByteArrayOutputStream.int64(v: Long) = write(ByteBuffer.allocate(8).putLong(v).array())

    fun sha256(b: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(b)

    fun hex(b: ByteArray): String = b.joinToString("") { "%02x".format(it) }

    fun b64(b: ByteArray): String = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)

    fun unb64(s: String): ByteArray = Base64.decode(s, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)

    private fun authBody(c: Challenge): ByteArray = ByteArrayOutputStream().apply {
        write(TAG_AUTH)
        field(c.requestId)
        field(c.nonce)
        field(c.hostId)
        field(c.user)
        field(c.service)
        int64(c.createdAt)
        int64(c.expiresAt)
    }.toByteArray()

    fun signedMessage(c: Challenge, approve: Boolean): ByteArray =
        authBody(c) + byteArrayOf(if (approve) 1 else 2)

    /** Código de 6 cifras que también muestra el PC. */
    fun displayCode(c: Challenge): String {
        val h = sha256(authBody(c))
        val n = ByteBuffer.wrap(h, 0, 4).int.toLong() and 0xffffffffL
        return "%06d".format(n % 1_000_000)
    }

    /** Lo que se firma con la huella para hacer una acción en el PC (igual que en Rust). */
    fun actionMessage(c: JSONObject): ByteArray = ByteArrayOutputStream().apply {
        write(TAG_ACTION)
        field(c.getString("action_id"))
        field(c.getString("action"))
        field(c.getString("nonce"))
        field(c.getString("host_id"))
        field(c.getString("device_id"))
        field(c.getString("user"))
        int64(c.getLong("expires_at"))
    }.toByteArray()

    fun connMessage(hostId: String, nonce: String): ByteArray = ByteArrayOutputStream().apply {
        write(TAG_CONN)
        field(hostId)
        field(nonce)
    }.toByteArray()

    fun pairMessage(hostId: String, nonce: String, secret: String, authPub: String, connPub: String): ByteArray =
        ByteArrayOutputStream().apply {
            write(TAG_PAIR)
            field(hostId)
            field(nonce)
            field(secret)
            field(authPub)
            field(connPub)
        }.toByteArray()
}

data class Challenge(
    val requestId: String,
    val nonce: String,
    val hostId: String,
    val user: String,
    val service: String,
    val createdAt: Long,
    val expiresAt: Long,
) {
    companion object {
        fun fromJson(o: JSONObject) = Challenge(
            o.getString("request_id"),
            o.getString("nonce"),
            o.getString("host_id"),
            o.getString("user"),
            o.getString("service"),
            o.getLong("created_at"),
            o.getLong("expires_at"),
        )
    }
}

/** Contenido del QR del PC. */
data class PairingPayload(
    val hostId: String,
    val hostName: String,
    val addr: String,
    val port: Int,
    val secret: String,
    val tlsPin: String,
) {
    companion object {
        private const val PREFIX = "mobilelogin://pair?d="

        fun parse(text: String): PairingPayload {
            val t = text.trim()
            val json = if (t.startsWith(PREFIX)) String(Proto.unb64(t.removePrefix(PREFIX)), Charsets.UTF_8) else t
            val o = JSONObject(json)
            require(o.getInt("v") in Proto.MIN_VERSION..Proto.VERSION) { "versión de protocolo no soportada" }
            return PairingPayload(
                o.getString("host_id"),
                o.getString("host_name"),
                o.getString("addr"),
                o.getInt("port"),
                o.getString("secret"),
                o.getString("tls_pin"),
            )
        }
    }
}

// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.net.Socket
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.Executors
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager

/**
 * Conexión TLS 1.3 con el PC. Solo se acepta el certificado cuya huella SHA-256 venía en
 * el QR: no hay autoridades de certificación ni nombres DNS. Mensajes JSON, uno por línea.
 */
class Link private constructor(private val socket: SSLSocket) {
    private val input = BufferedInputStream(socket.inputStream)
    private val writer = OutputStreamWriter(socket.outputStream, Charsets.UTF_8)
    private val sender = Executors.newSingleThreadExecutor()

    /** Bloquea hasta recibir un mensaje. Null si el PC cerró la conexión. */
    fun read(): JSONObject? = readLine(input)?.let { JSONObject(it) }

    /** Envía sin bloquear el hilo que llama (se puede usar desde el hilo principal). */
    fun send(msg: JSONObject) {
        sender.execute {
            runCatching {
                writer.write(msg.toString())
                writer.write("\n")
                writer.flush()
            }
        }
    }

    /** Envío síncrono, solo desde hilos de fondo. */
    fun sendNow(msg: JSONObject) {
        writer.write(msg.toString())
        writer.write("\n")
        writer.flush()
    }

    private var heartbeat: java.util.concurrent.ScheduledExecutorService? = null

    /**
     * Latido: envía un ping cada `periodMs` y da la conexión por muerta si no llega
     * nada en tres periodos (por ejemplo, si el PC cambió de red sin cerrar el socket).
     */
    fun startHeartbeat(periodMs: Long) {
        socket.soTimeout = (periodMs * 3).toInt()
        heartbeat = Executors.newSingleThreadScheduledExecutor().apply {
            scheduleWithFixedDelay(
                { send(JSONObject().put("type", "ping")) },
                periodMs, periodMs, java.util.concurrent.TimeUnit.MILLISECONDS,
            )
        }
    }

    fun close() {
        heartbeat?.shutdownNow()
        sender.shutdownNow()
        runCatching { socket.close() }
    }

    private class PinnedTrust(private val pin: String) : X509TrustManager {
        override fun checkServerTrusted(chain: Array<out X509Certificate>, authType: String) {
            if (chain.isEmpty() || Proto.hex(Proto.sha256(chain[0].encoded)) != pin) {
                throw CertificateException("el certificado del PC no coincide con el emparejado")
            }
        }

        override fun checkClientTrusted(chain: Array<out X509Certificate>, authType: String) =
            throw CertificateException("no se aceptan clientes")

        override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
    }

    companion object {
        /** Tamaño máximo de un mensaje, en bytes (el mismo que usa el PC). */
        const val MAX_LINE = 64 * 1024

        /** Antes de empezar el latido, cada lectura espera como mucho esto. */
        private const val INITIAL_READ_TIMEOUT_MS = 30_000

        /**
         * Lee una línea terminada en '\n' sin pasar nunca de [MAX_LINE] bytes: el límite se
         * aplica mientras se lee, no después. Null si el flujo se cierra antes de empezar una
         * línea; error si se corta a mitad, si es demasiado larga o si no es UTF-8 válido.
         */
        fun readLine(input: InputStream): String? {
            val buf = ByteArrayOutputStream()
            while (true) {
                val b = input.read()
                if (b == -1) {
                    if (buf.size() == 0) return null
                    throw java.io.EOFException("el PC cortó un mensaje a medias")
                }
                if (b == '\n'.code) break
                if (buf.size() >= MAX_LINE) throw java.io.IOException("mensaje demasiado largo")
                buf.write(b)
            }
            val decoder = Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
            return try {
                decoder.decode(ByteBuffer.wrap(buf.toByteArray())).toString()
            } catch (e: CharacterCodingException) {
                throw java.io.IOException("mensaje con texto no válido", e)
            }
        }

        /**
         * Abre la conexión. Llamar desde un hilo de fondo. Si se indica `network`, el socket
         * se ata a esa red (la Wi-Fi): el tráfico nunca sale por los datos móviles.
         */
        fun open(addr: String, port: Int, pin: String, network: android.net.Network? = null): Link {
            val ctx = SSLContext.getInstance("TLSv1.3")
            ctx.init(null, arrayOf(PinnedTrust(pin)), SecureRandom())
            val raw = (network?.socketFactory?.createSocket() ?: Socket()).apply {
                connect(InetSocketAddress(addr, port), 5000)
                // Si el PC no responde, la lectura no se queda colgada (el latido lo cambia luego).
                soTimeout = INITIAL_READ_TIMEOUT_MS
            }
            val tls = ctx.socketFactory.createSocket(raw, addr, port, true) as SSLSocket
            tls.enabledProtocols = arrayOf("TLSv1.3")
            tls.sslParameters = tls.sslParameters.apply { applicationProtocols = arrayOf(Proto.ALPN) }
            tls.startHandshake()
            return Link(tls)
        }
    }
}

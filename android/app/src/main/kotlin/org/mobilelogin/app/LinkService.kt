// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import org.json.JSONObject

/**
 * Servicio en primer plano que mantiene una conexión TLS con CADA PC vinculado aunque la
 * app esté cerrada. Cuando llega una solicitud la muestra como notificación (o abre la
 * pantalla de aprobación si la app está a la vista). Nunca aprueba nada por sí mismo:
 * aprobar exige la huella en ApprovalActivity.
 */
class LinkService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private val workers = mutableMapOf<String, Worker>()
    private var netCallback: ConnectivityManager.NetworkCallback? = null
    private var screenReceiver: BroadcastReceiver? = null

    /** Reintenta ya la conexión con los PC caídos (los conectados no se tocan). */
    private fun retryDown() {
        synchronized(workers) { workers.values.filter { !it.connected }.forEach { it.kick(resetWait = true) } }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    /**
     * Red local disponible (Wi-Fi o Ethernet). El PC solo está en la red local, así que con
     * datos móviles la app no hace NADA de red: ni conexiones, ni búsquedas, ni latidos.
     */
    @Volatile private var lan: Network? = null

    override fun onCreate() {
        super.onCreate()
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                lan = network
                Hub.lan = network
                // Red local nueva: las conexiones anteriores pueden estar muertas; reconectar ya.
                synchronized(workers) { workers.values.forEach { it.kick(resetWait = true) } }
            }

            override fun onLost(network: Network) {
                if (lan == network) { lan = null; Hub.lan = null }
                synchronized(workers) { workers.values.forEach { it.kick() } }
            }
        }
        val req = android.net.NetworkRequest.Builder()
            .addTransportType(android.net.NetworkCapabilities.TRANSPORT_WIFI)
            .addTransportType(android.net.NetworkCapabilities.TRANSPORT_ETHERNET)
            .removeCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        runCatching { getSystemService(ConnectivityManager::class.java).registerNetworkCallback(req, cb) }
            .onSuccess { netCallback = cb }
            .onFailure { Hub.note("No se pueden vigilar los cambios de red: ${it.message}") }

        // Abrir la app, encender la pantalla o desbloquear: si algún PC está caído, se reintenta ya en
        // vez de esperar al siguiente intento (el usuario está a punto de necesitarlo).
        Hub.retryNow = { retryDown() }
        val rcv = object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent?) = retryDown()
        }
        val filter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_USER_PRESENT)
        }
        runCatching { registerReceiver(rcv, filter) }.onSuccess { screenReceiver = rcv }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Notifications.ensureChannels(this)
        val n = Notifications.ongoing(this, "Conectando…")
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(Notifications.ONGOING_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        } else {
            startForeground(Notifications.ONGOING_ID, n)
        }
        sync()
        return START_STICKY
    }

    /** Arranca una conexión por cada PC vinculado y para las de los PC que ya no lo están. */
    private fun sync() {
        val pcs = Store.all(this).associateBy { it.hostId }
        synchronized(workers) {
            (workers.keys - pcs.keys).forEach { id ->
                workers.remove(id)?.stop()
                Hub.statuses.remove(id)
            }
            pcs.forEach { (id, p) ->
                if (id !in workers) workers[id] = Worker(p).also { it.start() }
            }
            if (workers.isEmpty()) stopSelf()
        }
        updateOngoing()
    }

    override fun onDestroy() {
        Hub.retryNow = null
        screenReceiver?.let { runCatching { unregisterReceiver(it) } }
        screenReceiver = null
        watcher?.let { w -> runCatching { getSystemService(android.net.nsd.NsdManager::class.java).stopServiceDiscovery(w) } }
        watcher = null
        netCallback?.let { runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it) } }
        synchronized(workers) {
            workers.values.forEach { it.stop() }
            workers.clear()
        }
        Hub.changed()
        super.onDestroy()
    }

    private fun updateOngoing() {
        val total = synchronized(workers) { workers.size }
        if (total == 0) return
        val connected = Hub.links.size
        Notifications.cancelOrphanRequests(this)
        // El aviso de la VPN es lo único que el usuario puede arreglar: se muestra siempre en
        // la notificación, aunque haya varios PC (si no, solo se vería «0 de N equipos»).
        val text = if (connected < total && Hub.statuses.values.any { it == VPN_HINT }) {
            VPN_HINT
        } else if (total == 1) {
            Store.all(this).firstOrNull()?.let { "${it.hostName}: ${Hub.statuses[it.hostId] ?: "conectando…"}" } ?: "Conectando…"
        } else {
            "Conectado a $connected de $total equipos"
        }
        Notifications.updateOngoing(this, text, connected > 0)
    }

    /** Conexión con un PC: reconecta sola, busca el PC por mDNS si cambia de IP y envía latidos. */
    private inner class Worker(private var p: Pairing) {
        @Volatile private var running = true
        private val wake = Object()

        fun start() {
            Thread({ loop() }, "pc-${p.hostId.take(6)}").apply { isDaemon = true; start() }
        }

        fun stop() {
            running = false
            Hub.links.remove(p.hostId)?.close()
            synchronized(wake) { wake.notifyAll() }
        }

        @Volatile private var resetWait = false

        fun kick(resetWait: Boolean = false) {
            if (resetWait) this.resetWait = true
            Hub.links[p.hostId]?.close()
            synchronized(wake) { wake.notifyAll() }
        }

        @Volatile var connected = false
            private set

        /** Ya se avisó de la VPN en este periodo sin conexión (para no repetir la nota). */
        private var vpnWarned = false

        private fun status(s: String) {
            Hub.setStatus(p.hostId, s)
            main.post { updateOngoing(); updateWatcher() }
        }

        private fun open(): Link {
            try {
                return Link.open(p.addr, p.port, p.tlsPin, lan)
            } catch (first: Exception) {
                // «Conexión rechazada»: el PC está ahí pero su servicio no (se reinicia o acaba de caer). La dirección es buena,
                // así que no se pierden 6 s buscando por mDNS en cada intento (medido en el A7: alargaba cada reintento).
                if (first is java.net.ConnectException && first.message?.contains("ECONNREFUSED") == true) throw first
                status("Buscando en la red local…")
                val found = Discovery.find(this@LinkService, p.hostId, p.tlsPin) ?: throw first
                if (found.first == p.addr && found.second == p.port) throw first
                val l = Link.open(found.first, found.second, p.tlsPin, lan) // el certificado fijado confirma que es el PC
                p = p.copy(addr = found.first, port = found.second)
                Store.put(this@LinkService, p)
                Hub.note("${p.hostName} cambió de dirección: ahora ${p.addr}", p.hostId)
                return l
            }
        }

        private fun loop() {
            var wait = 2000L
            while (running) {
                // Sin Wi-Fi no se hace nada: se espera a que vuelva (sin consumo).
                if (lan == null) {
                    status("En espera de Wi-Fi")
                    try {
                        synchronized(wake) { wake.wait(30 * 60_000L) }
                    } catch (_: InterruptedException) {
                        break
                    }
                    wait = 2000L
                    continue
                }
                try {
                    status("Conectando…")
                    android.util.Log.d("MobileLogin", "[${p.hostName}] intento de conexión")
                    val l = open()
                    Hub.links[p.hostId] = l
                    val hello = l.read() ?: error("el PC cerró la conexión")
                    check(hello.getString("host_id") == p.hostId) { "el equipo no es el vinculado" }
                    val proof = Keys.signWithConn(p.slot, Proto.connMessage(p.hostId, hello.getString("nonce")))
                    l.sendNow(
                        JSONObject().put("type", "login").put("device_id", p.deviceId).put("proof", proof)
                            .put("app_version_code", Updater.versionCode(this@LinkService))
                            .put("app_version_name", Updater.versionName(this@LinkService)),
                    )
                    val r = l.read() ?: error("el PC cerró la conexión")
                    if (r.getString("type") != "logged_in") {
                        val why = r.optString("message")
                        Hub.note("${p.hostName} rechazó este móvil: $why", p.hostId)
                        // A8: solo es definitivo si el PC ya no conoce este móvil o lo revocó. Cualquier otro
                        // rechazo (reloj, prueba no válida, error pasajero) se reintenta con espera.
                        if (why.contains("revocado", true) || why.contains("desconocido", true)) {
                            status("$REJECTED_PREFIX. Quítalo y vuelve a vincularlo.")
                            running = false
                            break
                        }
                        error("el PC rechazó la conexión: $why")
                    }
                    wait = 2000L
                    // Latido cada 2 min: detecta conexiones muertas con un consumo mínimo.
                    l.startHeartbeat(120_000)
                    connected = true
                    status("Conectado")
                    android.util.Log.d("MobileLogin", "[${p.hostName}] conectado")
                    // Actividad de este móvil en el PC, para el menú de ese PC.
                    l.send(JSONObject().put("type", "get_activity"))
                    while (running) {
                        val m = l.read() ?: break
                        when (m.getString("type")) {
                            "auth_request" -> {
                                val current = p
                                main.post { onRequest(current, m) }
                            }
                            "decision_result" -> Hub.note(
                                if (m.getBoolean("accepted")) "${p.hostName} aceptó la respuesta"
                                else "${p.hostName} rechazó la respuesta: ${m.optString("reason")}",
                                p.hostId,
                            )
                            "update_available" -> {
                                val o = Updater.Offer(
                                    p.hostId, p.hostName, m.getString("version_name"),
                                    m.getLong("size"), m.getString("sha256"),
                                )
                                main.post { Updater.offered(this@LinkService, o) }
                            }
                            "update_chunk" -> if (Updater.chunk(this@LinkService, m) && Updater.silent) {
                                main.post {
                                    runCatching { Updater.install(this@LinkService) }
                                        .onFailure { Hub.note("No se pudo instalar la actualización: ${it.message}") }
                                }
                            }
                            "cancel" -> {
                                val id = m.getString("request_id")
                                main.post { Hub.cancel(this@LinkService, id) }
                            }
                            "action_challenge", "action_result" -> Hub.onAction(p.hostId, m)
                            "activity" -> Hub.setActivity(p.hostId, m.getJSONArray("entries"))
                            "error" -> Hub.note("${p.hostName}: ${m.optString("message")}", p.hostId)
                            "notice" -> {
                                val msg = m.optString("message").take(200)
                                if (msg.isNotEmpty()) {
                                    Hub.note("${p.hostName}: $msg", p.hostId)
                                    Notifications.showNotice(this@LinkService, "${p.hostName}: $msg")
                                }
                            }
                        }
                    }
                } catch (e: Exception) {
                    if (running) Hub.note("Sin conexión con ${p.hostName}: ${e.message}", p.hostId)
                }
                Hub.links.remove(p.hostId)?.close()
                connected = false
                if (running) {
                    // Una VPN del móvil (por ejemplo, un bloqueador de anuncios) suele impedir
                    // llegar a la red local: se explica en vez de reintentar sin más.
                    val vpn = vpnActive()
                    if (vpn && !vpnWarned) Hub.note(VPN_HINT, p.hostId)
                    vpnWarned = vpn
                    status(if (vpn) VPN_HINT else "Sin conexión · reintentando")
                    android.util.Log.d("MobileLogin", "[${p.hostName}] sin conexión; espero ${wait.coerceAtMost(maxWaitMs())} ms (a la vista: ${Hub.visible > 0})")
                    try {
                        synchronized(wake) { wake.wait(wait.coerceAtMost(maxWaitMs())) }
                    } catch (_: InterruptedException) {
                        break
                    }
                    if (resetWait) {
                        resetWait = false
                        wait = 2000L
                    }
                    // Los intentos se espacian (2, 4, 8… s) hasta un tope: 5 s con la app a la vista y
                    // 60 s en segundo plano. Un intento fallido cuesta muy poco con wifi, y si el PC
                    // se anuncia en la red el vigía mDNS despierta la conexión al momento.
                    wait = nextWait(wait)
                }
            }
            main.post { updateOngoing() }
        }
    }

    /** La red que usa esta app pasa por una VPN (MobileLogin no está excluida de ella). */
    private fun vpnActive(): Boolean = runCatching {
        val cm = getSystemService(ConnectivityManager::class.java)
        cm.getNetworkCapabilities(cm.activeNetwork)
            ?.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN) == true
    }.getOrDefault(false)

    // ------------------------------------------------------------ vigía de la red local

    private var watcher: android.net.nsd.NsdManager.DiscoveryListener? = null

    /**
     * Mientras algún PC esté desconectado, se escucha la red local: en cuanto un PC de
     * MobileLogin se anuncia (por ejemplo, al encenderlo), se reintenta al momento en vez
     * de esperar al siguiente intento.
     */
    private fun updateWatcher() {
        // Sin red local no se busca nada.
        val anyDown = lan != null && synchronized(workers) { workers.values.any { !it.connected } }
        val nsd = getSystemService(android.net.nsd.NsdManager::class.java)
        if (anyDown && watcher == null) {
            val l = object : android.net.nsd.NsdManager.DiscoveryListener {
                override fun onDiscoveryStarted(serviceType: String) {}
                override fun onDiscoveryStopped(serviceType: String) {}
                override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) { main.post { watcher = null } }
                override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
                override fun onServiceLost(serviceInfo: android.net.nsd.NsdServiceInfo) {}
                override fun onServiceFound(serviceInfo: android.net.nsd.NsdServiceInfo) {
                    synchronized(workers) { workers.values.filter { !it.connected }.forEach { it.kick(resetWait = true) } }
                }
            }
            watcher = l
            runCatching { nsd.discoverServices("_mobilelogin._tcp", android.net.nsd.NsdManager.PROTOCOL_DNS_SD, l) }
                .onFailure { watcher = null }
        } else if (!anyDown && watcher != null) {
            watcher?.let { runCatching { nsd.stopServiceDiscovery(it) } }
            watcher = null
        }
    }

    private fun onRequest(p: Pairing, m: JSONObject) {
        val c = Challenge.fromJson(m.getJSONObject("challenge"))
        val code = m.getString("code")
        if (c.hostId != p.hostId) return Hub.note("Solicitud ignorada: viene de otro equipo")
        if (Proto.displayCode(c) != code) return Hub.note("Solicitud ignorada: el código no corresponde")
        // Plazo: el PC dice cuántos segundos le quedan (`expires_in`); si no (PC antiguo), se usa la
        // duración del desafío. Se cuenta con el reloj de ESTE móvil desde que llega, así que no
        // depende de que el reloj del PC coincida con el del móvil, y un PC no puede dejar una
        // solicitud visible más de MAX_REQUEST_SECONDS. El PC es quien decide si vale (con su reloj).
        val advertised = if (m.has("expires_in")) m.getLong("expires_in") else c.expiresAt - c.createdAt
        val left = advertised.coerceAtMost(MAX_REQUEST_SECONDS)
        if (left <= 0) return Hub.note("Solicitud ignorada: ya había caducado")

        val pending = Hub.Pending(
            p.hostId, c, code, m.optString("host_name", p.hostName),
            deadline = android.os.SystemClock.elapsedRealtime() + left * 1000,
            origin = m.optString("origin").takeIf { it.isNotEmpty() && it.length <= 64 },
        )
        Hub.pending[c.requestId] = pending
        Hub.note("Solicitud de ${pending.hostName}: ${c.user} (${c.service})${pending.origin?.let { " desde $it" } ?: ""}, código $code", p.hostId)
        main.postDelayed({ Hub.expire(this, c.requestId) }, left * 1000)

        // A1: con una pantalla de aprobación ya abierta, la nueva solicitud va a la notificación (no a una
        // segunda pantalla que el sistema no mostraría).
        if (Hub.visible > 0 && Hub.approvalsOpen == 0) {
            startActivity(Notifications.approvalIntent(this, c.requestId))
        } else {
            Notifications.showRequest(this, c.requestId, pending)
        }
    }

    companion object {
        /** Tope de la espera entre intentos con la app en segundo plano. */
        private const val MAX_WAIT_BACKGROUND_MS = 60_000L

        /** Pasos de la espera entre intentos (ver [nextWait]); después, el tope. */
        private val WAIT_STEPS_MS = longArrayOf(2_000, 3_000, 4_000, 6_000, 8_000, 12_000, 18_000, 27_000, 40_000)

        /** Tope con la app a la vista: el usuario está mirando y espera conexión. */
        private const val MAX_WAIT_FOREGROUND_MS = 5_000L

        /**
         * Espera entre intentos: 2, 3, 4, 6, 8, 12, 18, 27, 40 y 60 s. Antes se doblaba (2, 4, 8, 16, 32, 60): si el PC volvía
         * un instante después de un intento fallido, el móvil tardaba hasta 126 s en volver a probar (medido en el A7).
         * Con pasos más cortos al principio, una caída breve del PC se recupera en unos segundos, y un intento fallido
         * contra la red local cuesta muy poco batería.
         */
        private fun nextWait(current: Long): Long =
            WAIT_STEPS_MS.firstOrNull { it > current } ?: MAX_WAIT_BACKGROUND_MS

        private fun maxWaitMs(): Long = if (Hub.visible > 0) MAX_WAIT_FOREGROUND_MS else MAX_WAIT_BACKGROUND_MS

        /** Máximo que se muestra una solicitud: lo que el PC permite como mucho (5 min). */
        private const val MAX_REQUEST_SECONDS = 300L

        /** Estado de un PC que ya no acepta este móvil (por ejemplo, porque lo quitó). */
        const val REJECTED_PREFIX = "Este PC ya no acepta este móvil"

        private const val VPN_HINT =
            "Una VPN del móvil impide llegar al PC. Añade MobileLogin como excepción en esa app de VPN."

        /** Arranca el servicio o le avisa de que la lista de PC ha cambiado. */
        fun sync(ctx: Context) {
            if (Store.all(ctx).isEmpty()) {
                ctx.stopService(Intent(ctx, LinkService::class.java))
            } else {
                ctx.startForegroundService(Intent(ctx, LinkService::class.java))
            }
        }

        fun stop(ctx: Context) {
            ctx.stopService(Intent(ctx, LinkService::class.java))
        }
    }
}

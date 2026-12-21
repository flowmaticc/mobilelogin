// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import java.net.Inet4Address
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * Busca el PC emparejado en la red local (mDNS / DNS-SD, servicio _mobilelogin._tcp).
 * Sirve cuando el router le da otra IP al PC. El anuncio solo dice dónde está: la
 * identidad la confirma después el certificado TLS fijado al emparejar.
 */
object Discovery {
    private const val TYPE = "_mobilelogin._tcp"

    /** Devuelve (ip, puerto) del PC con este identificador, o null. Bloquea hasta timeoutMs. */
    fun find(ctx: Context, hostId: String, pinPrefix: String, timeoutMs: Long = 6000): Pair<String, Int>? {
        val nsd = ctx.getSystemService(NsdManager::class.java)
        val result = AtomicReference<Pair<String, Int>?>(null)
        val done = CountDownLatch(1)
        val finished = AtomicBoolean(false)
        val pool = Executors.newSingleThreadExecutor()
        // Android puede entregar avisos después de terminar la búsqueda. Si el ejecutor ya
        // está cerrado, rechazarlos lanzaría la excepción en un hilo del sistema y cerraría
        // la app: los avisos tardíos simplemente se descartan.
        val exec = Executor { task ->
            try {
                pool.execute(task)
            } catch (_: RejectedExecutionException) {
            }
        }
        // Seguimientos de servicios registrados (Android 14+), para anularlos al terminar.
        val callbacks = CopyOnWriteArrayList<NsdManager.ServiceInfoCallback>()

        fun accept(addr: String, port: Int, attrs: Map<String, ByteArray?>) {
            val id = attrs["id"]?.let { String(it) }
            val pin = attrs["pin"]?.let { String(it) }
            if (id == hostId && (pin == null || pinPrefix.startsWith(pin))) {
                result.compareAndSet(null, addr to port)
                done.countDown()
            }
        }

        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) = done.countDown()
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onServiceLost(serviceInfo: NsdServiceInfo) {}
            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                if (finished.get()) return
                runCatching { resolve(nsd, serviceInfo, exec, callbacks, ::accept) }
            }
        }
        try {
            nsd.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
            done.await(timeoutMs, TimeUnit.MILLISECONDS)
        } finally {
            finished.set(true)
            runCatching { nsd.stopServiceDiscovery(listener) }
            if (Build.VERSION.SDK_INT >= 34) {
                callbacks.forEach { cb -> runCatching { nsd.unregisterServiceInfoCallback(cb) } }
            }
            pool.shutdown()
        }
        return result.get()
    }

    private fun resolve(
        nsd: NsdManager,
        info: NsdServiceInfo,
        exec: Executor,
        callbacks: MutableList<NsdManager.ServiceInfoCallback>,
        cb: (String, Int, Map<String, ByteArray?>) -> Unit,
    ) {
        if (Build.VERSION.SDK_INT >= 34) {
            val callback = object : NsdManager.ServiceInfoCallback {
                override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {}
                override fun onServiceLost() {}
                override fun onServiceInfoCallbackUnregistered() {}
                override fun onServiceUpdated(s: NsdServiceInfo) {
                    val a = s.hostAddresses.firstOrNull { it is Inet4Address } ?: s.hostAddresses.firstOrNull()
                    a?.hostAddress?.let { cb(it, s.port, s.attributes) }
                    if (callbacks.remove(this)) runCatching { nsd.unregisterServiceInfoCallback(this) }
                }
            }
            callbacks.add(callback)
            nsd.registerServiceInfoCallback(info, exec, callback)
        } else {
            @Suppress("DEPRECATION")
            nsd.resolveService(info, object : NsdManager.ResolveListener {
                override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
                override fun onServiceResolved(s: NsdServiceInfo) {
                    @Suppress("DEPRECATION")
                    s.host?.hostAddress?.let { cb(it, s.port, s.attributes) }
                }
            })
        }
    }
}

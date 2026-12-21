// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/**
 * Un PC vinculado. No contiene secretos: las claves viven en Keystore, en el hueco
 * (slot) de este vínculo. Cada PC tiene sus propias claves.
 */
data class Pairing(
    val deviceId: String,
    val user: String,
    val hostId: String,
    val hostName: String,
    val addr: String,
    val port: Int,
    val tlsPin: String,
    val slot: String,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("device_id", deviceId).put("user", user).put("host_id", hostId)
        .put("host_name", hostName).put("addr", addr).put("port", port)
        .put("tls_pin", tlsPin).put("slot", slot)

    companion object {
        fun fromJson(o: JSONObject) = Pairing(
            o.getString("device_id"), o.getString("user"), o.getString("host_id"),
            o.getString("host_name"), o.getString("addr"), o.getInt("port"),
            o.getString("tls_pin"), o.getString("slot"),
        )
    }
}

object Store {
    private fun prefs(ctx: Context) = ctx.getSharedPreferences("mobilelogin-pcs", Context.MODE_PRIVATE)
    private val lock = Any()

    /** Todos los PC vinculados cuyas claves siguen existiendo. */
    fun all(ctx: Context): List<Pairing> = synchronized(lock) {
        migrateLegacy(ctx)
        val arr = JSONArray(prefs(ctx).getString("pairings", "[]"))
        (0 until arr.length()).map { Pairing.fromJson(arr.getJSONObject(it)) }.filter { Keys.exist(it.slot) }
    }

    fun get(ctx: Context, hostId: String): Pairing? = all(ctx).firstOrNull { it.hostId == hostId }

    /** Añade o actualiza (por host_id) un PC vinculado. */
    fun put(ctx: Context, p: Pairing) = synchronized(lock) {
        val list = all(ctx).filter { it.hostId != p.hostId } + p
        prefs(ctx).edit().putString("pairings", JSONArray(list.map { it.toJson() }).toString()).apply()
    }

    fun remove(ctx: Context, hostId: String) = synchronized(lock) {
        val list = all(ctx).filter { it.hostId != hostId }
        prefs(ctx).edit().putString("pairings", JSONArray(list.map { it.toJson() }).toString()).apply()
    }

    fun wizardDone(ctx: Context): Boolean = prefs(ctx).getBoolean("wizard_done", false)
    fun setWizardDone(ctx: Context) = prefs(ctx).edit().putBoolean("wizard_done", true).apply()

    /**
     * Códigos de emparejamiento ya usados con éxito (solo su hash). Un código se marca al
     * completar la vinculación, no al leerlo: si el usuario cancela, puede volver a escanearlo.
     */
    private fun usedPairings(ctx: Context) = ctx.getSharedPreferences("mobilelogin-qr", Context.MODE_PRIVATE)

    private fun pairingHash(secret: String) = Proto.hex(Proto.sha256(secret.toByteArray()))

    fun isPairingUsed(ctx: Context, secret: String): Boolean =
        pairingHash(secret) in usedPairings(ctx).getStringSet("seen", emptySet())!!

    fun markPairingUsed(ctx: Context, secret: String) = synchronized(lock) {
        val p = usedPairings(ctx)
        val seen = p.getStringSet("seen", emptySet())!!
        p.edit().putStringSet("seen", (seen + pairingHash(secret)).toList().takeLast(50).toSet()).apply()
    }

    /** Las versiones anteriores guardaban un único PC en otras preferencias. */
    private fun migrateLegacy(ctx: Context) {
        val old = ctx.getSharedPreferences("mobilelogin", Context.MODE_PRIVATE)
        val id = old.getString("device_id", null) ?: return
        val p = Pairing(
            id, old.getString("user", "")!!, old.getString("host_id", "")!!,
            old.getString("host_name", "")!!, old.getString("addr", "")!!, old.getInt("port", 0),
            old.getString("tls_pin", "")!!, old.getString("key_slot", "")!!,
        )
        val arr = JSONArray(prefs(ctx).getString("pairings", "[]")).put(p.toJson())
        prefs(ctx).edit().putString("pairings", arr.toString()).putBoolean("wizard_done", true).apply()
        old.edit().clear().apply()
    }
}

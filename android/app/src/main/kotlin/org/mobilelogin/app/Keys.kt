// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.SecureRandom
import java.security.Signature
import java.security.spec.ECGenParameterSpec

/**
 * Claves del móvil en Android Keystore. Nunca salen del hardware.
 *  - auth: firma aprobaciones. Exige biometría fuerte en CADA firma y se invalida si
 *    cambian las huellas. Se intenta crear en StrongBox.
 *  - conn: abre la sesión con el PC y firma rechazos. No exige biometría.
 *
 * Cada emparejamiento usa su propio «hueco» (slot): un emparejamiento nuevo crea claves
 * nuevas sin tocar las actuales, y solo las sustituye cuando el PC lo acepta.
 * El hueco "" corresponde a las claves de la primera versión de la app.
 */
object Keys {
    private const val PREFIX = "mobilelogin-"
    private const val ALG = "SHA256withECDSA"

    private fun auth(slot: String) = if (slot.isEmpty()) "${PREFIX}auth" else "${PREFIX}auth-$slot"
    private fun conn(slot: String) = if (slot.isEmpty()) "${PREFIX}conn" else "${PREFIX}conn-$slot"

    private fun ks(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    fun newSlot(): String = ByteArray(6).also { SecureRandom().nextBytes(it) }.let(Proto::hex)

    fun exist(slot: String): Boolean = ks().run { containsAlias(auth(slot)) && containsAlias(conn(slot)) }

    fun deleteSlot(slot: String) {
        ks().run {
            deleteEntry(auth(slot))
            deleteEntry(conn(slot))
        }
    }

    /** Borra todas las claves de la app salvo las del hueco indicado (null = todas). */
    fun deleteAllExcept(keep: String?) {
        val store = ks()
        val keepAliases = keep?.let { setOf(auth(it), conn(it)) } ?: emptySet()
        store.aliases().toList()
            .filter { it.startsWith(PREFIX) && it !in keepAliases }
            .forEach { store.deleteEntry(it) }
    }

    /** Crea las dos claves de un hueco. Devuelve dónde quedó cada una (StrongBox, TEE…). */
    fun generate(slot: String, attestationChallenge: ByteArray): String {
        deleteSlot(slot)
        val authWhere = try {
            gen(auth(slot), withAuth = true, strongBox = true, attestationChallenge)
        } catch (_: StrongBoxUnavailableException) {
            gen(auth(slot), withAuth = true, strongBox = false, attestationChallenge)
        }
        val connWhere = gen(conn(slot), withAuth = false, strongBox = false, attestationChallenge)
        return "clave de autorización en $authWhere; clave de conexión en $connWhere"
    }

    private fun gen(alias: String, withAuth: Boolean, strongBox: Boolean, challenge: ByteArray): String {
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setAttestationChallenge(challenge)
            .setIsStrongBoxBacked(strongBox)
        if (withAuth) {
            spec.setUserAuthenticationRequired(true)
            spec.setInvalidatedByBiometricEnrollment(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                // 0 s = autenticación en cada operación, solo biometría fuerte.
                spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
            } else {
                @Suppress("DEPRECATION")
                spec.setUserAuthenticationValidityDurationSeconds(-1)
            }
        }
        KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").apply {
            initialize(spec.build())
            generateKeyPair()
        }
        return securityLevel(alias)
    }

    private fun privateKey(alias: String): PrivateKey = ks().getKey(alias, null) as PrivateKey

    private fun securityLevel(alias: String): String {
        val key = privateKey(alias)
        val info = KeyFactory.getInstance(key.algorithm, "AndroidKeyStore").getKeySpec(key, KeyInfo::class.java)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            when (info.securityLevel) {
                KeyProperties.SECURITY_LEVEL_STRONGBOX -> "StrongBox"
                KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "TEE"
                KeyProperties.SECURITY_LEVEL_SOFTWARE -> "software"
                else -> "desconocido"
            }
        } else {
            @Suppress("DEPRECATION")
            if (info.isInsideSecureHardware) "hardware" else "software"
        }
    }

    /** Cadena de atestación de Keystore (hoja primero), en base64url, para que el PC la verifique. */
    fun authAttestation(slot: String): List<String> = chain(auth(slot))
    fun connAttestation(slot: String): List<String> = chain(conn(slot))
    private fun chain(alias: String): List<String> =
        ks().getCertificateChain(alias)?.map { Proto.b64(it.encoded) } ?: emptyList()

    fun authPublicKey(slot: String): String = Proto.b64(ks().getCertificate(auth(slot)).publicKey.encoded)
    fun connPublicKey(slot: String): String = Proto.b64(ks().getCertificate(conn(slot)).publicKey.encoded)

    fun signWithConn(slot: String, msg: ByteArray): String = Signature.getInstance(ALG).run {
        initSign(privateKey(conn(slot)))
        update(msg)
        Proto.b64(sign())
    }

    /**
     * Firma preparada para BiometricPrompt. Lanza KeyPermanentlyInvalidatedException si
     * cambiaron las huellas: entonces hay que volver a emparejar.
     */
    fun authSignature(slot: String): Signature = Signature.getInstance(ALG).apply { initSign(privateKey(auth(slot))) }

    fun summary(slot: String): String =
        "autorización: ${securityLevel(auth(slot))}, conexión: ${securityLevel(conn(slot))}"
}

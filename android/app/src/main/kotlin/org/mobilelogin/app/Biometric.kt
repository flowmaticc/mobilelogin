// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.Activity
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import java.security.Signature

/**
 * Pide la huella (biometría fuerte) para desbloquear UNA firma con la clave de Keystore.
 * La clave no firma sin este paso: no hay forma de saltarlo desde la app.
 */
fun Activity.biometricSign(
    title: String,
    subtitle: String,
    description: String,
    negative: String,
    signature: Signature,
    onSigned: (Signature) -> Unit,
    onRefused: (String) -> Unit,
    cancel: CancellationSignal = CancellationSignal(),
    /**
     * La huella se interrumpió sin que el usuario decida nada (pantalla apagada, la app pasó a segundo
     * plano, tiempo agotado, demasiados intentos, tocar fuera). Por defecto se trata como rechazo, como
     * antes; una solicitud de acceso NO debe rechazarse por esto (A3).
     */
    onInterrupted: (String) -> Unit = onRefused,
) {
    val b = BiometricPrompt.Builder(this)
        .setTitle(title)
        .setSubtitle(subtitle)
        .setDescription(description)
        .setConfirmationRequired(true)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        b.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
    }
    b.setNegativeButton(negative, mainExecutor) { _, _ -> onRefused("rechazado por el usuario") }
    b.build().authenticate(
        BiometricPrompt.CryptoObject(signature),
        cancel,
        mainExecutor,
        object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                val s = result.cryptoObject?.signature
                if (s == null) onRefused("sin objeto criptográfico") else onSigned(s)
            }

            override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                onInterrupted(errString.toString())
            }
        },
    )
}

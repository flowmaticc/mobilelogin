// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Typeface
import android.hardware.biometrics.BiometricManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Asistente de primer uso: explica la app y pide, de uno en uno y diciendo para qué,
 * lo que necesita. Los pasos que ya están resueltos se saltan solos. Termina escaneando
 * el QR del PC.
 */
class WizardActivity : Activity() {
    private enum class Step { WELCOME, BIOMETRIC, NOTIFICATIONS, LOCAL_NETWORK, BATTERY, LINK }

    private var step = Step.WELCOME
    private lateinit var title: TextView
    private lateinit var body: TextView
    private lateinit var state: TextView
    private lateinit var primary: Button
    private lateinit var secondary: Button
    private lateinit var dots: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        step = savedInstanceState?.getString("step")?.let { Step.valueOf(it) }
            ?: intent.getStringExtra(EXTRA_START)?.let { Step.valueOf(it) } ?: Step.WELCOME
        val pad = (24 * resources.displayMetrics.density).toInt()
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_VERTICAL
            padForSystemBars(pad)
        }
        dots = TextView(this).apply { textSize = 14f; setTextColor(ML.MUTED) }
        title = TextView(this).apply { textSize = 28f; setTypeface(typeface, Typeface.BOLD); setPadding(0, pad, 0, pad / 2) }
        body = TextView(this).apply { textSize = 17f; setLineSpacing(0f, 1.2f); setTextColor(ML.MUTED) }
        state = TextView(this).apply { textSize = 16f; setTypeface(typeface, Typeface.BOLD); setPadding(0, pad, 0, 0) }
        primary = ML.primary(this, "") {}
        secondary = ML.secondary(this, "") {}.apply { alpha = 0.9f }
        col.addView(dots)
        col.addView(title)
        col.addView(body)
        col.addView(state)
        col.addView(View(this), LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        col.addView(primary, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        col.addView(secondary, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        setContentView(col)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString("step", step.name)
    }

    override fun onResume() {
        super.onResume()
        render()
    }

    @Deprecated("Navegación hacia atrás dentro del asistente")
    override fun onBackPressed() {
        val prev = Step.entries.getOrNull(step.ordinal - 1)
        if (prev == null) {
            @Suppress("DEPRECATION")
            super.onBackPressed()
        } else {
            step = prev
            render()
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (grantResults.all { it == PackageManager.PERMISSION_GRANTED }) next() else render()
    }

    @Deprecated("Resultado del escáner")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        val qr = data?.getStringExtra(ScanActivity.EXTRA_QR)
        if (requestCode == SCAN && resultCode == RESULT_OK && qr != null) {
            finishWizard(qr)
        }
    }

    // ---------------------------------------------------------------- comprobaciones

    private fun has(p: String) = checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED

    private fun done(s: Step): Boolean = when (s) {
        Step.WELCOME, Step.LINK -> false
        Step.BIOMETRIC -> biometricReady(this)
        Step.NOTIFICATIONS -> Build.VERSION.SDK_INT < 33 || has(Manifest.permission.POST_NOTIFICATIONS)
        Step.LOCAL_NETWORK -> Build.VERSION.SDK_INT < 37 || has(LOCAL_NETWORK)
        Step.BATTERY -> getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
    }

    private val askedOnce = mutableSetOf<String>()

    /**
     * A7: pide un permiso; si ya se denegó y Android no volverá a preguntar, abre los ajustes de la app
     * (antes el botón dejaba de hacer nada).
     */
    private fun askPermission(perm: String) {
        if (perm in askedOnce && !shouldShowRequestPermissionRationale(perm)) {
            startActivity(
                Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
                    .setData(android.net.Uri.fromParts("package", packageName, null)),
            )
        } else {
            askedOnce += perm
            requestPermissions(arrayOf(perm), 1)
        }
    }

    private fun next() {
        var s = step
        do {
            s = Step.entries.getOrNull(s.ordinal + 1) ?: return finishWizard(null)
        } while (done(s))
        step = s
        render()
    }

    private fun finishWizard(qr: String?) {
        Store.setWizardDone(this)
        Hub.scannedQr = qr
        startActivity(Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        })
        finish()
    }

    // ---------------------------------------------------------------- pantallas

    private fun page(t: String, b: String, primaryText: String, onPrimary: () -> Unit, secondaryText: String? = null, onSecondary: (() -> Unit)? = null) {
        val visible = Step.entries.filter { it != Step.LOCAL_NETWORK || Build.VERSION.SDK_INT >= 37 }
        dots.text = visible.joinToString("  ") { if (it == step) "●" else "○" }
        title.text = t
        body.text = b
        primary.text = primaryText
        primary.setOnClickListener { onPrimary() }
        secondary.visibility = if (secondaryText == null) View.GONE else View.VISIBLE
        secondary.text = secondaryText ?: ""
        secondary.setOnClickListener { onSecondary?.invoke() }
        state.text = if (done(step)) "✓ Listo" else ""
    }

    private fun render() {
        when (step) {
            Step.WELCOME -> page(
                "Entra en tu PC con la huella",
                "MobileLogin convierte este móvil en la llave de tu ordenador Linux.\n\n" +
                    "• Cuando inicies sesión, el móvil te pedirá la huella.\n" +
                    "• Tu huella nunca sale del móvil y tu contraseña no se guarda en ningún sitio.\n" +
                    "• Sin cuentas ni servidores externos: el móvil habla solo con tu PC.\n" +
                    "• Si el móvil no está, tu contraseña sigue funcionando.",
                "Empezar", { next() },
            )
            Step.BIOMETRIC -> page(
                "Tu huella",
                "MobileLogin usa la huella (o la biometría segura de tu móvil) para firmar cada aprobación. " +
                    "Sin una huella registrada no puede funcionar.",
                if (done(step)) "Continuar" else "Configurar huella",
                {
                    if (done(step)) next()
                    else startActivity(
                        if (Build.VERSION.SDK_INT >= 30) {
                            Intent(Settings.ACTION_BIOMETRIC_ENROLL).putExtra(
                                Settings.EXTRA_BIOMETRIC_AUTHENTICATORS_ALLOWED,
                                BiometricManager.Authenticators.BIOMETRIC_STRONG,
                            )
                        } else {
                            Intent(Settings.ACTION_SECURITY_SETTINGS)
                        },
                    )
                },
            )
            Step.NOTIFICATIONS -> page(
                "Avisos de acceso",
                "Cuando alguien intente entrar en tu PC, te avisaremos con una notificación para que lo apruebes o lo rechaces. " +
                    "Sin este permiso no te enterarías.",
                if (done(step)) "Continuar" else "Permitir avisos",
                { if (done(step)) next() else askPermission(Manifest.permission.POST_NOTIFICATIONS) },
            )
            Step.LOCAL_NETWORK -> page(
                "Tu red Wi-Fi",
                "El móvil habla con tu PC directamente por tu red local, sin pasar por Internet. " +
                    "Android pide permiso para comunicarse con otros dispositivos de tu red.",
                if (done(step)) "Continuar" else "Permitir red local",
                { if (done(step)) next() else askPermission(LOCAL_NETWORK) },
            )
            Step.BATTERY -> page(
                "Siempre preparado",
                "Para recibir los avisos al momento, la app debe poder seguir conectada a tu PC aunque no la uses. " +
                    "Su consumo es muy bajo.",
                if (done(step)) "Continuar" else "Permitir",
                {
                    if (done(step)) next()
                    else {
                        @Suppress("BatteryLife")
                        startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
                    }
                },
                "Ahora no", { next() },
            )
            Step.LINK -> page(
                "Vincula tu PC",
                "1. En tu PC, abre «Inicio de sesión con el móvil».\n" +
                    "2. Pulsa «Añadir móvil»: aparecerá un código QR.\n" +
                    "3. Escanéalo aquí y confirma con tu huella.",
                "Escanear QR",
                {
                    @Suppress("DEPRECATION")
                    startActivityForResult(Intent(this, ScanActivity::class.java), SCAN)
                },
                "Lo haré más tarde", { finishWizard(null) },
            )
        }
    }

    companion object {
        const val EXTRA_START = "start"
        private const val SCAN = 7
        const val LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

        fun biometricReady(ctx: Context): Boolean {
            val bm = ctx.getSystemService(BiometricManager::class.java)
            return if (Build.VERSION.SDK_INT >= 30) {
                bm.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS
            } else {
                @Suppress("DEPRECATION")
                bm.canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS
            }
        }

        /** ¿Falta algo de lo que pide el asistente (sin contar el vínculo)? */
        fun missing(ctx: Context): Boolean {
            fun has(p: String) = ctx.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
            return !biometricReady(ctx) ||
                (Build.VERSION.SDK_INT >= 33 && !has(Manifest.permission.POST_NOTIFICATIONS)) ||
                (Build.VERSION.SDK_INT >= 37 && !has(LOCAL_NETWORK))
        }
    }
}

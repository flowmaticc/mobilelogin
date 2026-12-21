// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.app.AlertDialog
import android.content.Context
import android.provider.Settings
import android.view.View

/**
 * Defensas de la interfaz frente a manipulación desde fuera de la app.
 *  - Toques bajo una ventana ajena: una app con permiso para dibujar encima podría tapar un
 *    botón con otro texto («tapjacking»). Las pantallas y diálogos que deciden algo ignoran
 *    los toques mientras otra ventana las cubre.
 *  - Depuración USB: con adb se pueden enviar toques y abrir pantallas exportadas. No se
 *    puede bloquear desde una app, pero se avisa. Ninguna aprobación ni acción sale sin la
 *    huella, que adb no puede poner.
 */
object Security {
    fun adbEnabled(ctx: Context): Boolean =
        Settings.Global.getInt(ctx.contentResolver, Settings.Global.ADB_ENABLED, 0) == 1

    /** Ignora los toques mientras otra ventana cubre esta vista (y sus hijas). */
    fun protect(v: View) {
        v.filterTouchesWhenObscured = true
    }
}

/** Muestra el diálogo con los toques protegidos (ver [Security.protect]). */
fun AlertDialog.Builder.showProtected(): AlertDialog = show().also { d ->
    d.window?.decorView?.let { Security.protect(it) }
}

// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.view.View
import android.view.WindowInsets

/**
 * Android 15+ dibuja las apps a pantalla completa (edge-to-edge): el contenido queda bajo la
 * barra de estado y la de navegación. Esto añade a `base` el espacio de esas barras.
 */
fun View.padForSystemBars(base: Int) {
    setOnApplyWindowInsetsListener { v, insets ->
        val b = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
        v.setPadding(base + b.left, base + b.top, base + b.right, base + b.bottom)
        insets
    }
    requestApplyInsets()
}

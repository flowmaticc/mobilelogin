// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Aspecto común de la app: el del programa de escritorio (gris cálido y naranja de Ubuntu, tarjetas redondeadas con
 * borde fino, iconos de trazo, píldoras de estado). Los colores son los de `gui/mobilelogin-settings`.
 */
object ML {
    const val BG = 0xFF302D2F.toInt()
    const val HEADER = 0xFF2A272A.toInt()
    const val CARD = 0xFF3B383B.toInt()
    const val BORDER = 0xFF4F4A4E.toInt()
    const val CHIP = 0xFF484447.toInt()
    const val TEXT = 0xFFE5E1E3.toInt()
    const val MUTED = 0xFFA49EA2.toInt()
    const val ACCENT = 0xFFE2602F.toInt()
    const val ACCENT_TEXT = 0xFFEE9A78.toInt()
    const val PRIMARY = 0xFFB04318.toInt()
    const val OK = 0xFF68C39A.toInt()
    const val WARN = 0xFFE5A74D.toInt()
    const val BAD = 0xFFEE7A7A.toInt()

    fun dp(ctx: Context, n: Float): Int = (n * ctx.resources.displayMetrics.density + 0.5f).toInt()

    /** Color con transparencia (alpha 0–255). */
    fun alpha(color: Int, a: Int): Int = (color and 0x00FFFFFF) or (a shl 24)

    fun rounded(ctx: Context, fill: Int, radiusDp: Float, stroke: Int? = null): GradientDrawable = GradientDrawable().apply {
        cornerRadius = dp(ctx, radiusDp).toFloat()
        setColor(fill)
        if (stroke != null) setStroke(dp(ctx, 1f), stroke)
    }

    fun space(ctx: Context, hDp: Float): View = View(ctx).apply {
        layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, dp(ctx, hDp))
    }

    /** Tarjeta: fondo y borde del escritorio; [tint] la tiñe (estado correcto, aviso…). */
    fun card(ctx: Context, tint: Int? = null): LinearLayout = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        val p = dp(ctx, 14f)
        setPadding(p, p, p, p)
        background = if (tint == null) rounded(ctx, CARD, 14f, BORDER) else rounded(ctx, alpha(tint, 38), 14f, BORDER)
    }

    fun text(ctx: Context, s: CharSequence, sizeSp: Float = 14f, color: Int = TEXT, bold: Boolean = false): TextView = TextView(ctx).apply {
        text = s
        textSize = sizeSp
        setTextColor(color)
        if (bold) setTypeface(typeface, Typeface.BOLD)
    }

    /** Título de apartado: pequeño, en mayúsculas y apagado. */
    fun section(ctx: Context, s: String): TextView = text(ctx, s.uppercase(), 12f, MUTED, true).apply {
        letterSpacing = 0.08f
        setPadding(0, dp(ctx, 10f), 0, dp(ctx, 4f))
    }

    fun primary(ctx: Context, label: String, onClick: () -> Unit): Button = Button(ctx).apply {
        text = label
        isAllCaps = false
        textSize = 16f
        setTextColor(0xFFFFFFFF.toInt())
        setTypeface(typeface, Typeface.BOLD)
        stateListAnimator = null
        minHeight = dp(ctx, 52f)
        background = RippleDrawable(ColorStateList.valueOf(0x33FFFFFF), rounded(ctx, PRIMARY, 12f, PRIMARY), null)
        setOnClickListener { onClick() }
    }

    fun secondary(ctx: Context, label: String, onClick: () -> Unit): Button = Button(ctx).apply {
        text = label
        isAllCaps = false
        textSize = 15f
        setTextColor(0xFFFFFFFF.toInt())
        stateListAnimator = null
        minHeight = dp(ctx, 48f)
        background = RippleDrawable(ColorStateList.valueOf(0x33FFFFFF), rounded(ctx, CHIP, 10f, BORDER), null)
        setOnClickListener { onClick() }
    }

    /** Píldora de estado: [kind] «ok», «warn», «bad» o vacío (neutra). */
    fun chip(ctx: Context, label: String, kind: String = ""): TextView {
        val c = when (kind) { "ok" -> OK; "warn" -> WARN; "bad" -> BAD; else -> MUTED }
        return text(ctx, label, 12f, c, true).apply {
            setPadding(dp(ctx, 10f), dp(ctx, 3f), dp(ctx, 10f), dp(ctx, 3f))
            background = rounded(ctx, if (kind.isEmpty()) CHIP else alpha(c, 56), 99f)
        }
    }

    /** Cuadrado redondeado con un icono de trazo, teñido (como el de cada fila del escritorio). */
    fun iconBox(ctx: Context, res: Int, color: Int = ACCENT_TEXT, size: Float = 40f): FrameLayout = FrameLayout(ctx).apply {
        layoutParams = LinearLayout.LayoutParams(dp(ctx, size), dp(ctx, size))
        background = rounded(ctx, alpha(color, 46), 12f)
        addView(ImageView(ctx).apply {
            setImageResource(res)
            imageTintList = ColorStateList.valueOf(color)
        }, FrameLayout.LayoutParams(dp(ctx, size * 0.55f), dp(ctx, size * 0.55f), Gravity.CENTER))
    }

    fun dot(ctx: Context, color: Int, sizeDp: Float = 10f): View = View(ctx).apply {
        layoutParams = LinearLayout.LayoutParams(dp(ctx, sizeDp), dp(ctx, sizeDp)).apply { marginEnd = dp(ctx, 12f) }
        background = GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(color) }
    }

    /** Fila tipo tarjeta: icono, título, subtítulo y algo a la derecha. */
    fun row(ctx: Context, icon: Int?, iconColor: Int, title: CharSequence, sub: CharSequence?, trailing: View?): LinearLayout =
        card(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            if (icon != null) {
                addView(iconBox(ctx, icon, iconColor))
                addView(View(ctx), LinearLayout.LayoutParams(dp(ctx, 12f), 1))
            }
            val col = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                addView(text(ctx, title, 16f, TEXT, true))
                if (!sub.isNullOrEmpty()) addView(text(ctx, sub, 13f, MUTED))
            }
            addView(col, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            if (trailing != null) addView(trailing)
        }

    fun lp(ctx: Context, bottomDp: Float = 10f) = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(ctx, bottomDp) }
}

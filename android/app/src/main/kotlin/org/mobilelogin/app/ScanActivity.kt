// SPDX-License-Identifier: Apache-2.0
package org.mobilelogin.app

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.Gravity
import android.view.Surface
import android.view.TextureView
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader

/**
 * Escáner de QR de MobileLogin. Solo acepta el QR de vinculación que muestra el PC
 * (`mobilelogin://pair?d=…` con un contenido válido); cualquier otro QR se ignora.
 * Devuelve el texto en el extra [EXTRA_QR].
 */
class ScanActivity : Activity() {
    private lateinit var preview: TextureView
    private lateinit var hint: TextView
    private var thread: HandlerThread? = null
    private var handler: Handler? = null
    private var camera: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var reader: ImageReader? = null
    private val qr = QRCodeReader()
    private val hints = mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE))
    @Volatile private var done = false
    private var lastWarning = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pad = (16 * resources.displayMetrics.density).toInt()
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            padForSystemBars(pad)
            setBackgroundColor(Color.BLACK)
        }
        col.addView(TextView(this).apply {
            text = "Escanea el QR del PC"
            textSize = 22f
            setTextColor(Color.WHITE)
        })
        hint = TextView(this).apply {
            text = "En el PC: «Inicio de sesión con el móvil» → «Añadir móvil»."
            textSize = 15f
            setTextColor(Color.LTGRAY)
            setPadding(0, pad / 2, 0, pad)
        }
        col.addView(hint)
        preview = TextureView(this)
        val w = resources.displayMetrics.widthPixels - 2 * pad
        col.addView(preview, LinearLayout.LayoutParams(w, w * 4 / 3).apply { gravity = Gravity.CENTER_HORIZONTAL })
        col.addView(Button(this).apply {
            text = "Cancelar"
            setOnClickListener { finish() }
        }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = pad })
        setContentView(col)
    }

    override fun onResume() {
        super.onResume()
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), 2)
            return
        }
        startCamera()
    }

    override fun onPause() {
        stopCamera()
        super.onPause()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (grantResults.firstOrNull() != PackageManager.PERMISSION_GRANTED) {
            // A5: la cámara del sistema NO sirve (la app del PC lo desaconseja); se ofrece dar el permiso.
            hint.text = "Sin permiso de cámara no se puede escanear el código. Toca aquí para dar el permiso en los ajustes de la app."
            hint.setOnClickListener {
                startActivity(android.content.Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
                    .setData(android.net.Uri.fromParts("package", packageName, null)))
            }
        }
    }

    private fun startCamera() {
        if (preview.isAvailable) openCamera(preview.surfaceTexture!!)
        else preview.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(st: SurfaceTexture, w: Int, h: Int) = openCamera(st)
            override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, w: Int, h: Int) {}
            override fun onSurfaceTextureDestroyed(st: SurfaceTexture) = true
            override fun onSurfaceTextureUpdated(st: SurfaceTexture) {}
        }
    }

    private fun openCamera(st: SurfaceTexture) {
        val cm = getSystemService(CameraManager::class.java)
        val id = cm.cameraIdList.firstOrNull {
            cm.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
        } ?: return run { hint.text = "No hay cámara trasera." }
        thread = HandlerThread("escaner").apply { start() }
        handler = Handler(thread!!.looper)
        st.setDefaultBufferSize(1280, 960)
        val r = ImageReader.newInstance(1280, 960, ImageFormat.YUV_420_888, 2)
        r.setOnImageAvailableListener({ decode(it) }, handler)
        reader = r
        try {
            cm.openCamera(id, mainExecutor, object : CameraDevice.StateCallback() {
                override fun onOpened(device: CameraDevice) {
                    camera = device
                    val surfaces = listOf(Surface(st), r.surface)
                    val req = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
                        surfaces.forEach { addTarget(it) }
                        set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
                    }.build()
                    device.createCaptureSession(
                        SessionConfiguration(
                            SessionConfiguration.SESSION_REGULAR,
                            surfaces.map { OutputConfiguration(it) },
                            mainExecutor,
                            object : CameraCaptureSession.StateCallback() {
                                override fun onConfigured(s: CameraCaptureSession) {
                                    session = s
                                    s.setRepeatingRequest(req, null, handler)
                                }

                                override fun onConfigureFailed(s: CameraCaptureSession) {
                                    hint.text = "No se pudo iniciar la cámara."
                                }
                            },
                        ),
                    )
                }

                override fun onDisconnected(device: CameraDevice) = device.close()
                override fun onError(device: CameraDevice, error: Int) {
                    device.close()
                    hint.text = "Error de cámara ($error)."
                }
            })
        } catch (e: SecurityException) {
            hint.text = "Sin permiso de cámara."
        }
    }

    private fun stopCamera() {
        runCatching { session?.close() }
        runCatching { camera?.close() }
        runCatching { reader?.close() }
        thread?.quitSafely()
        session = null; camera = null; reader = null; thread = null; handler = null
    }

    /** Lee el plano de luminancia de cada fotograma y busca un QR. */
    private fun decode(r: ImageReader) {
        val img = r.acquireLatestImage() ?: return
        try {
            if (done) return
            val plane = img.planes[0]
            val w = img.width
            val h = img.height
            val stride = plane.rowStride
            val buf = plane.buffer
            val y = ByteArray(stride * h)
            buf.get(y, 0, minOf(y.size, buf.remaining()))
            val src = PlanarYUVLuminanceSource(y, stride, h, 0, 0, w, h, false)
            val text = try {
                qr.decode(BinaryBitmap(HybridBinarizer(src)), hints).text
            } catch (_: NotFoundException) {
                return
            } catch (_: Exception) {
                return
            } finally {
                qr.reset()
            }
            val valid = text.startsWith("mobilelogin://pair?d=") && runCatching { PairingPayload.parse(text) }.isSuccess
            if (valid) {
                done = true
                runOnUiThread {
                    setResult(RESULT_OK, Intent().putExtra(EXTRA_QR, text))
                    finish()
                }
            } else if (SystemClock.elapsedRealtime() - lastWarning > 3000) {
                lastWarning = SystemClock.elapsedRealtime()
                runOnUiThread { hint.text = "Este código no es de MobileLogin. Escanea el QR que muestra tu PC." }
            }
        } finally {
            img.close()
        }
    }

    companion object {
        const val EXTRA_QR = "qr"
    }
}

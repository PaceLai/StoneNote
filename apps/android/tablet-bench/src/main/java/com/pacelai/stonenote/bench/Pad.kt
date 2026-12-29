package com.pacelai.stonenote.bench

import android.content.Context
import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.graphics.Typeface
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import kotlin.math.min

const val INK = 0xff1d2540.toInt()
const val MUTED = 0xff606c85.toInt()
const val PRIMARY = 0xff5546d5.toInt()
const val PURPLE_BG = 0xffefedff.toInt()
const val LINE = 0xffe2e5ef.toInt()
const val GREEN = 0xff00785f.toInt()
const val WHITE = 0xffffffff.toInt()

class Pad(context: Context) : View(context) {
    lateinit var capture: Capture
    private val d = resources.displayMetrics.density
    private val pen = Paint(Paint.ANTI_ALIAS_FLAG)
    private val curve = Path()
    private val dash = DashPathEffect(floatArrayOf(6*d, 8*d), 0f)
    private val medium = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    var title = ""
    var hint = ""
    var status = ""
    var statusColor = PRIMARY

    init {
        setAutoHandwritingEnabled(false)
        contentDescription = "手写笔采样区"
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val entry = SystemClock.uptimeNanos()
        capture.touch(event, entry)
        return true
    }

    override fun onHoverEvent(event: MotionEvent): Boolean {
        capture.hover(event)
        return true
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        if (::capture.isInitialized && capture.armed) capture.stop(Stop.INTERRUPTED)
    }

    // Static guide over a separate SurfaceView. Sample arrival never invalidates it.
    override fun onDraw(canvas: Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        val compact = h < 280*d || w < 440*d
        pen.style = Paint.Style.FILL
        pen.color = 0xffdfe3f0.toInt()
        val pitch = 20*d
        var x = (w / 2) % pitch
        while (x < w) {
            var y = (h / 2) % pitch
            while (y < h) {
                if (y > 52*d && y < h - (if (compact) 64 else 104)*d)
                    canvas.drawCircle(x, y, 0.92f*d, pen)
                y += pitch
            }
            x += pitch
        }
        pen.color = statusColor
        pen.typeface = medium
        pen.textAlign = Paint.Align.LEFT
        pen.textSize = 14*d
        canvas.drawCircle(24*d, 26*d, 4*d, pen)
        canvas.drawText(status, 36*d, 31*d, pen)

        val cx = w/2
        val cy = (h - (if (compact) 12 else 48)*d) / 2
        val r = min(w * 0.38f, (h - (if (compact) 108 else 162)*d).coerceAtLeast(0f))
        if (r > 30*d) {
            canvas.save()
            canvas.translate(cx, cy)
            curve.reset()
            curve.moveTo(0f, 0f)
            for (sign in floatArrayOf(1f, -1f)) {
                val a = r * sign
                curve.cubicTo(a*.45f, -a*.48f, a, -a*.56f, a, 0f)
                curve.cubicTo(a, a*.56f, a*.45f, a*.48f, 0f, 0f)
            }
            pen.style = Paint.Style.STROKE
            pen.strokeWidth = 20*d
            pen.color = 0x125546d5
            canvas.drawPath(curve, pen)
            pen.strokeWidth = 2.2f*d
            pen.strokeCap = Paint.Cap.ROUND
            pen.alpha = if (capture.running && capture.worker != null) 80 else 200
            pen.pathEffect = dash
            pen.shader = LinearGradient(-r, 0f, r, 0f, PRIMARY, 0xff358dc9.toInt(), Shader.TileMode.CLAMP)
            canvas.drawPath(curve, pen)
            pen.shader = null
            pen.pathEffect = null
            pen.style = Paint.Style.FILL
            pen.color = PRIMARY
            canvas.drawCircle(0f, 0f, 7*d, pen)
            pen.color = WHITE
            canvas.drawCircle(0f, 0f, 3*d, pen)
            canvas.restore()
        }
        pen.textAlign = Paint.Align.CENTER
        pen.textSize = (if (compact) 16 else 21)*d
        pen.color = INK
        canvas.drawText(title, cx, h - (if (compact) 39 else 68)*d, pen)
        pen.typeface = Typeface.DEFAULT
        pen.color = MUTED
        pen.textSize = (if (compact) 12 else 14)*d
        canvas.drawText(hint, cx, h - (if (compact) 15 else 38)*d, pen)
    }
}

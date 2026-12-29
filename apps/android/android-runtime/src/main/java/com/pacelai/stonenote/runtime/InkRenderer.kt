package com.pacelai.stonenote.runtime

import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.view.Choreographer
import android.view.SurfaceHolder
import android.view.SurfaceView
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch

/** One looper per editing session. Bind and unbind views on the main thread. */
open class InkRenderer(private val changed: () -> Unit) :
    SurfaceHolder.Callback, Choreographer.FrameCallback {
    private val thread = HandlerThread("StoneNote Vulkan").apply { start() }
    protected val handler = Handler(thread.looper)
    protected val ui = Handler(Looper.getMainLooper())
    private val frames by lazy { Choreographer.getInstance() }

    // Only the main looper touches the view and the public status.
    private var view: SurfaceView? = null
    private var closed = false
    private var generation = 0L
    var ready = false
        private set
    var error: String? = null
        private set
    var adapter = ""
        private set

    // Worker state. Keep the generation of the actual surface, even if the
    // main looper has already requested a replacement.
    private var active = 0L
    private var retries = 0
    protected var open = false
        private set
    protected var pending = false
        private set

    fun bind(surface: SurfaceView) {
        check(!closed)
        if (surface === view) return
        view?.let(::unbind)
        view = surface
        surface.holder.addCallback(this)
    }

    fun unbind(surface: SurfaceView) {
        if (surface !== view) return
        surface.holder.removeCallback(this)
        view = null
        stopSurface()
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val target = view ?: return
        if (target.holder !== holder) return
        val id = ++generation
        ready = false
        error = null
        changed()
        val surface = holder.surface
        val density = target.resources.displayMetrics.density.toDouble()
        handler.post {
            release()
            active = id
            if (width <= 0 || height <= 0) return@post
            open = NativeInk.open(surface, width, height, density) > 0
            val info = NativeInk.info()
            if (!open) return@post fail(info)
            android.util.Log.i("StoneNote", "$info · ${width}x$height")
            // Publish readiness only after a successful first present.
            draw(0L)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (holder === view?.holder) stopSurface()
    }

    private fun stopSurface() {
        generation++
        ready = false
        changed()
        val stopped = CountDownLatch(1)
        // Android requires the worker to stop using the Surface before return.
        // The worker never waits for UI callbacks.
        if (handler.post {
            try { release() } finally { stopped.countDown() }
        }) stopped.await()
    }

    fun shutdown() {
        if (closed) return
        closed = true
        view?.let(::unbind)
        thread.quitSafely()
    }

    private var firstFrame = true

    private fun release() {
        if (pending) frames.removeFrameCallback(this)
        pending = false
        retries = 0
        firstFrame = true
        onRelease()
        if (open) {
            NativeInk.close()
            open = false
            onClosed()
        }
    }

    protected fun fail(message: String) {
        val id = active
        onFailure(message)
        release()
        ui.post {
            if (id == generation) {
                error = message
                ready = false
                changed()
            }
        }
    }

    protected fun schedule() {
        if (!pending && open) {
            pending = true
            frames.postFrameCallback(this)
        }
    }

    override fun doFrame(frameTimeNanos: Long) {
        pending = false
        if (open) draw(frameTimeNanos)
    }

    private fun draw(vsync: Long) {
        val begin = SystemClock.uptimeNanos()
        when (NativeInk.draw()) {
            1 -> {
                onPresented(vsync, begin, SystemClock.uptimeNanos())
                retries = 0
                if (firstFrame) {
                    firstFrame = false
                    val id = active
                    val info = NativeInk.info()
                    ui.post {
                        if (id == generation) {
                            adapter = info
                            ready = true
                            changed()
                        }
                    }
                }
            }
            0 -> {
                onSkipped()
                if (++retries < 30) schedule() else fail("Surface 连续不可用")
            }
            else -> fail(NativeInk.info())
        }
    }

    // Single-stroke benchmark API. All hooks execute on the worker looper.
    protected fun resetTrial() {
        if (!open) fail("Renderer closed")
        else if (NativeInk.reset() < 0) fail(NativeInk.info())
        else schedule()
    }

    protected fun pushTrial(buffer: ByteBuffer, count: Int): Int {
        val consumed = NativeInk.push(buffer, count, 0, 1)
        if (consumed < 0) fail(NativeInk.info())
        return consumed
    }

    protected open fun onPresented(vsync: Long, begin: Long, submit: Long) {}
    protected open fun onSkipped() {}
    protected open fun onRelease() {}
    protected open fun onClosed() {}
    protected open fun onFailure(message: String) {}
}

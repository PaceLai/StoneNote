package com.pacelai.stonenote.runtime

import android.os.Handler
import android.os.Looper
import java.io.Closeable
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.ExecutionException
import java.util.concurrent.FutureTask

/** Synchronous API for a serial I/O worker. Only capture, install and
 * acknowledgements cross back to the session. No dependency on a live Surface. */
class NativeDocuments internal constructor(
    private val renderer: Handler,
    private val changed: (installed: Boolean) -> Unit,
) {
    private fun <T> session(block: () -> T): T {
        check(Looper.myLooper() != Looper.getMainLooper() && Looper.myLooper() != renderer.looper)
        val task = FutureTask(block)
        check(renderer.post(task)) { "编辑会话已经结束。" }
        return try { task.get() } catch (e: ExecutionException) { throw e.cause ?: e }
    }

    private fun Int.checked(): Int {
        if (this < 0) throw IOException(NativeInk.info())
        return this
    }

    private fun pathBuffer(file: File): ByteBuffer {
        val path = file.absolutePath.toByteArray()
        return ByteBuffer.allocateDirect(path.size).apply { put(path) }
    }

    private fun transfer(file: File, write: Boolean, arg: Int): Int {
        val buffer = pathBuffer(file)
        return NativeInk.transferFile(write, arg, buffer, buffer.capacity()).checked()
    }

    fun clipboard(mode: Int, x: Double, y: Double, base: File?, image: () -> File,
                  beforeCommit: () -> Unit): Int {
        val key = session { NativeInk.clipBegin(mode, x, y).checked() }
        fun prepare(file: File): Int {
            val buffer = pathBuffer(file)
            return NativeInk.clipPrepare(key, buffer, buffer.capacity()).checked()
        }
        try {
            var flags = base?.let { prepare(it) } ?: 4
            if (flags == 4) {
                val input = image()
                try { flags = prepare(input) } finally { input.delete() }
                if (base != null && mode == 2) flags = flags or 1
            }
            beforeCommit()
            session {
                if (NativeInk.clipCommit(key).checked() != 0) changed(true)
            }
            return flags
        } finally {
            NativeInk.releaseFile(key)
        }
    }

    fun cleanupLog(file: File, retire: Boolean) {
        val buffer = pathBuffer(file)
        NativeInk.cleanupLog(buffer, buffer.capacity(), retire).checked()
    }

    /** A staged original survives dialog edits and surface recreation. */
    inner class Media internal constructor(private val key: Int, val pdfPages: Int) : Closeable {
        fun insert(layout: Long, page: Int, mode: Int, pages: String) {
            val bytes = pages.toByteArray()
            require(bytes.size in 1..4096) { "请输入有效页码。" }
            val buffer = ByteBuffer.allocateDirect(bytes.size).apply { put(bytes) }
            session {
                NativeInk.insertMedia(key, layout, page, mode, buffer, bytes.size,
                    android.os.SystemClock.uptimeNanos()).checked()
                changed(true)
            }
        }

        override fun close() { NativeInk.releaseFile(key) }
    }

    fun readMedia(source: File): Media {
        val key = transfer(source, false, -2)
        try {
            return Media(key, NativeInk.fileKind(key).checked())
        } catch (e: Exception) {
            NativeInk.releaseFile(key)
            throw e
        }
    }

    fun modified(paged: Boolean): Boolean = session {
        NativeInk.history().checked() and (if (paged) 8 else 4) != 0
    }

    fun resetJournal(paged: Boolean) = session { NativeInk.finishFile(paged, 0).checked() }

    /** The acknowledgement is withheld until the provider has accepted the bytes. */
    fun write(paged: Boolean, target: File, journal: Boolean, publish: () -> Unit = {}) {
        var key = session { NativeInk.captureFile(paged, journal).checked() }
        if (key == 0) return
        try {
            key = transfer(target, true, key)
            publish()
            session {
                NativeInk.finishFile(paged, key).checked()
                if (!journal) changed(false)
            }
        } finally {
            NativeInk.releaseFile(key)
        }
    }

    inner class Incoming internal constructor(private val key: Int, flags: Int) : Closeable {
        val paged = flags and 1 != 0
        val incomplete = flags and 2 != 0

        /** False means the existing document of this kind needs confirmation. */
        fun install(replace: Boolean): Boolean {
            val old = session {
                val result = NativeInk.installFile(key, replace).checked()
                if (result != 0) changed(true)
                result
            }
            if (old == 0) return false
            NativeInk.releaseFile(old)
            return true
        }

        override fun close() { NativeInk.releaseFile(key) }
    }

    fun read(source: File, recovery: Boolean? = null): Incoming {
        val key = transfer(source, false, when (recovery) { null -> -1; false -> 0; true -> 1 })
        try {
            return Incoming(key, NativeInk.fileKind(key).checked())
        } catch (e: Exception) {
            NativeInk.releaseFile(key)
            throw e
        }
    }
}

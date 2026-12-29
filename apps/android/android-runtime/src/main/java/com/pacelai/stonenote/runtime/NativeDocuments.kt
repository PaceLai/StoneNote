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

    private fun transfer(file: File, write: Boolean, arg: Int): Int {
        val path = file.absolutePath.toByteArray()
        val buffer = ByteBuffer.allocateDirect(path.size).apply { put(path) }
        return NativeInk.transferFile(write, arg, buffer, path.size).checked()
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

package com.pacelai.stonenote

import android.app.Application
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.pacelai.stonenote.runtime.NativeDocuments
import com.pacelai.stonenote.runtime.PageInfo
import java.io.File
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit

internal fun documentKind(paged: Boolean) = if (paged) "分页文档" else "无限画布"

/** Main-thread state survives Activity recreation. File jobs are ordered with
 * checkpoints, including when a picker closes the Surface temporarily. */
internal class DocumentController(app: Application, native: NativeDocuments, private val layout: () -> Long) {
    private val ui = Handler(Looper.getMainLooper())
    private val store = DocumentStore(app.contentResolver, app.cacheDir,
        File(app.noBackupFilesDir, "recovery"), native)
    private var bindings by mutableStateOf(emptyMap<Boolean, DocumentTarget>())
    private var closed = false
    var busy by mutableStateOf(false)
        private set
    var message by mutableStateOf<String?>(null)
    var error by mutableStateOf<String?>(null)
    var warning by mutableStateOf<String?>(null)
        private set
    var available by mutableStateOf(emptyList<RecoveryEntry>())
        private set
    var replacing by mutableStateOf<Boolean?>(null)
        private set
    var savingAs: Boolean? = null
    var pickingMedia: PageInfo? = null
    data class Import(val target: PageInfo, val pdfPages: Int)
    var importing by mutableStateOf<Import?>(null)
        private set
    // Only the serial document worker owns and releases the native token.
    private var staged: NativeDocuments.Media? = null

    internal val clipboard = ElementClipboard(app, native)

    private data class Paste(val action: ClipAction, val x: Double, val y: Double, val layout: Long)
    private val waitingPastes = ArrayDeque<Paste>()
    private var clipRunning = false

    fun clip(action: ClipAction, x: Double = Double.NaN, y: Double = Double.NaN) {
        if (closed) return
        if (busy) {
            if (clipRunning && (action == ClipAction.Paste || action == ClipAction.Image)) {
                waitingPastes.addLast(Paste(action, x, y, layout()))
            }
            return
        }
        val expected = clipboard.version()
        clipRunning = true
        submit {
            val note = clipboard.run(action, x, y, expected)
            if (note != null) post { message = note }
        }
    }

    fun readMedia(uri: Uri, target: PageInfo) = submit {
        val file = store.readMedia(uri)
        staged?.close()
        staged = file
        post { importing = Import(target, file.pdfPages) }
    }

    fun cancelMedia() {
        if (busy) return
        importing = null
        worker.execute {
            staged?.close()
            staged = null
        }
    }

    fun insertMedia(page: Int, mode: Int, pages: String) {
        val request = importing ?: return
        submit {
            val file = checkNotNull(staged)
            file.insert(request.target.layout, page, mode, pages)
            file.close()
            staged = null
            post {
                importing = null
                if (mode == 0) message = "已选中对象，拖动可移动，拉动角点可缩放。"
            }
        }
    }
    fun bound(paged: Boolean) = bindings[paged]

    private data class Pending(val incoming: NativeDocuments.Incoming,
                               val target: DocumentTarget?, val recovery: RecoveryEntry?)
    // Owned by the I/O worker, including while the user considers a replacement.
    private var pending: Pending? = null
    private val periodic = worker.scheduleWithFixedDelay(::checkpoint, 3, 3, TimeUnit.SECONDS)

    init {
        worker.execute {
            val entries = store.previous()
            post { available = entries }
        }
    }

    private fun post(action: () -> Unit) {
        ui.post { if (!closed) action() }
    }

    private fun submit(block: () -> Unit) {
        if (busy || closed) return
        busy = true
        error = null
        message = null
        worker.execute {
            try {
                block()
            } catch (e: Exception) {
                post { error = e.localizedMessage ?: "文件操作失败。" }
            } finally {
                post {
                    busy = false
                    if (clipRunning) {
                        clipRunning = false
                        if (error != null) waitingPastes.clear()
                        waitingPastes.removeFirstOrNull()?.let {
                            if (it.layout == layout()) clip(it.action, it.x, it.y)
                            else {
                                waitingPastes.clear()
                                error = "目标笔记已改变，请重新粘贴。"
                            }
                        }
                    }
                }
            }
        }
    }

    private fun checkpoint() {
        val failures = mutableListOf<String>()
        for (paged in listOf(false, true)) {
            try { store.checkpoint(paged) }
            catch (e: Exception) {
                failures += "${documentKind(paged)}恢复记录写入失败，请及时手动保存。"
                android.util.Log.w("StoneNote", "Recovery checkpoint failed", e)
            }
        }
        post { warning = failures.takeIf { it.isNotEmpty() }?.joinToString("\n") }
    }

    fun flush() {
        if (!closed) worker.execute(::checkpoint)
    }

    fun save(paged: Boolean, uri: Uri, created: Boolean = false) = submit {
        saveNow(paged, uri, created)
    }

    private fun saveNow(paged: Boolean, uri: Uri, created: Boolean) {
        // A provider can take seconds, or truncate the target before a crash.
        // Preserve any unsaved ink first. A log failure must not block a save.
        checkpoint()
        val target = store.save(paged, uri, created)
        post {
            bindings = bindings + (paged to target)
            message = if (created && !target.name.endsWith(noteFileName.suffix, ignoreCase = true)) {
                "已保存为「${target.name}」。存储服务未保留 ${noteFileName.suffix} 后缀，可在文件管理器中改名。"
            } else "已保存 ${target.name}"
        }
        checkpoint()
    }

    fun open(uri: Uri) = submit {
        val target = store.target(uri)
        accept(Pending(store.read(uri), target, null), false)
    }

    fun recover(entry: RecoveryEntry) = submit {
        accept(Pending(store.recover(entry), null, entry), false)
    }

    private fun accept(job: Pending, replace: Boolean) {
        val incoming = job.incoming
        val paged = incoming.paged
        try {
            store.checkSource(job.recovery)
            if (!incoming.install(replace)) {
                pending = job
                post { replacing = paged }
                return
            }
            val notice = when {
                incoming.incomplete -> "恢复日志尾部不完整，已恢复至最后一条完整记录。请另存为。"
                job.recovery != null -> "已恢复未命名副本，请另存为。"
                else -> "已打开 ${job.target?.name}"
            }
            post {
                bindings = if (job.target == null) bindings - paged else bindings + (paged to job.target)
                if (job.recovery != null) available = available - job.recovery
                if (incoming.incomplete) error = notice else message = notice
            }
            store.bind(paged, job.target, job.recovery)
        } finally {
            if (pending !== job) incoming.close()
        }
    }

    fun confirmReplacement(yes: Boolean) {
        if (busy) return
        replacing = null
        submit {
            val job = checkNotNull(pending)
            pending = null
            if (yes) accept(job, true) else job.incoming.close()
        }
    }

    fun saveBeforeReplacing(paged: Boolean, uri: Uri, created: Boolean = false) {
        if (busy || replacing != paged) return
        replacing = null
        submit {
            val job = checkNotNull(pending)
            pending = null
            try {
                saveNow(paged, uri, created)
            } catch (e: Exception) {
                job.incoming.close()
                throw e
            }
            // Saving to the file being opened makes the staged bytes obsolete.
            if (job.target?.uri == uri) {
                job.incoming.close()
                return@submit
            }
            // Ink added during the save still needs an explicit decision.
            accept(job, false)
        }
    }

    fun remove(entry: RecoveryEntry) = submit {
        store.delete(entry)
        post { available = available - entry }
    }

    fun close(stopRenderer: () -> Unit) {
        closed = true
        periodic.cancel(false)
        worker.execute {
            try {
                staged?.close()
                pending?.incoming?.close()
                checkpoint()
            } finally {
                store.release()
                ui.post(stopRenderer)
            }
        }
    }

    companion object {
        // A new Activity cannot scan a previous editor's logs before its final flush.
        private val worker = ScheduledThreadPoolExecutor(1) { task ->
            Thread(task, "StoneNote documents")
        }.apply { removeOnCancelPolicy = true }
    }
}

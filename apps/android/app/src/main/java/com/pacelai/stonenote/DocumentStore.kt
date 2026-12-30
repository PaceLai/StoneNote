package com.pacelai.stonenote

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import com.pacelai.stonenote.runtime.NativeDocuments
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.UUID

internal data class DocumentTarget(val uri: Uri, val name: String)
internal data class RecoveryEntry(val file: File, val paged: Boolean, val timestamp: Long)

/** All methods run on the serial document worker. Providers need not expose
 * local paths, seekable descriptors, or the ability to rename a sibling. */
internal class DocumentStore(
    private val resolver: ContentResolver,
    private val cache: File,
    private val directory: File,
    private val native: NativeDocuments,
) {
    private val session = UUID.randomUUID().toString()
    private val journals = mutableMapOf<Boolean, File>()
    private val targets = mutableMapOf<Boolean, DocumentTarget>()
    // Editor instances in this process share the same serial I/O worker.
    private companion object {
        val active = mutableSetOf<File>()
        val sidecar = Regex("[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}-(?:pages|canvas)\\.snr\\.assets")
    }

    fun release() {
        active.removeAll(journals.values.toSet())
    }

    fun previous(): List<RecoveryEntry> = directory.listFiles().orEmpty().mapNotNull { file ->
        if (sidecar.matches(file.name)) {
            val log = File(directory, file.name.removeSuffix(".assets"))
            if (log !in active) {
                try { native.cleanupLog(log, retire = false) }
                catch (e: IOException) { android.util.Log.w("StoneNote", "Recovery cleanup failed", e) }
            }
            return@mapNotNull null
        }
        if (file in active || !file.isFile) return@mapNotNull null
        val paged = when {
            file.name.endsWith("-pages.snr") -> true
            file.name.endsWith("-canvas.snr") -> false
            else -> return@mapNotNull null
        }
        RecoveryEntry(file, paged, file.lastModified())
    }.sortedByDescending { it.timestamp }

    private fun journal(paged: Boolean) = journals.getOrPut(paged) {
        File(directory, "$session-${if (paged) "pages" else "canvas"}.snr").also { active.add(it) }
    }

    fun checkpoint(paged: Boolean) {
        if (!native.modified(paged)) {
            retire(paged)
            return
        }
        if (!directory.isDirectory && !directory.mkdirs()) throw IOException("无法创建恢复目录。")
        native.write(paged, journal(paged), true)
    }

    private fun retire(paged: Boolean) {
        val file = journals[paged] ?: return
        // A partial cleanup may have already unlinked the log.
        native.resetJournal(paged)
        removeFile(file)
        active.remove(file)
        journals.remove(paged)
    }

    private fun removeFile(file: File) {
        native.cleanupLog(file, retire = true)
    }

    private fun verifyEntry(entry: RecoveryEntry) {
        check(entry.file !in active && entry.file.lastModified() == entry.timestamp) {
            "这份记录已被处理或正在使用。"
        }
    }

    fun delete(entry: RecoveryEntry) {
        verifyEntry(entry)
        removeFile(entry.file)
    }

    private inline fun <T> temporary(block: (File) -> T): T {
        val file = File.createTempFile("note-", ".tmp", cache)
        return try { block(file) } finally { file.delete() }
    }

    private fun input(uri: Uri): InputStream =
        resolver.openInputStream(uri) ?: throw IOException("无法读取所选文件。")

    fun readMedia(uri: Uri) = temporary { file ->
        copyIn(uri, file, media = true)
        native.readMedia(file)
    }

    private fun copyIn(uri: Uri, target: File, media: Boolean = false) {
        input(uri).use { source ->
            target.outputStream().use { dest ->
                val buffer = ByteArray(64 * 1024)
                var total = 0L
                while (true) {
                    val n = source.read(buffer)
                    if (n < 0) break
                    total += n
                    if (media && total > (128L shl 20)) throw IOException("原件超过 128 MiB，无法插入。")
                    if (total > (1L shl 30)) throw IOException("文档超过 1 GiB。")
                    dest.write(buffer, 0, n)
                }
            }
        }
    }

    private fun copyOut(source: File, uri: Uri) {
        val stream = resolver.openOutputStream(uri, "wt") ?: throw IOException("无法写入所选文件。")
        stream.use { out -> source.inputStream().use { it.copyTo(out, 64 * 1024) } }
    }

    private fun matches(source: File, uri: Uri): Boolean {
        source.inputStream().use { expected ->
            input(uri).use { actual ->
                val left = ByteArray(64 * 1024)
                val right = ByteArray(left.size)
                while (true) {
                    val n = expected.read(left)
                    if (n < 0) return actual.read() < 0
                    if (actual.readNBytes(right, 0, n) != n ||
                        !java.util.Arrays.equals(left, 0, n, right, 0, n)) return false
                }
            }
        }
    }

    private fun displayName(uri: Uri): String? = runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0)?.takeIf(String::isNotBlank) else null
        }
    }.getOrNull()

    fun target(uri: Uri): DocumentTarget {
        val name = displayName(uri) ?: uri.lastPathSegment?.substringAfterLast('/') ?: "笔记"
        return DocumentTarget(uri, name)
    }

    // Only after verifying the bytes of a newly created, initially empty document.
    // A provider may decline rename or replace the URI. Never retry the write
    // at the old URI or move a document opened for ordinary in-place saving.
    private fun createdTarget(uri: Uri): DocumentTarget {
        val actual = displayName(uri) ?: return target(uri)
        if (actual.endsWith(noteFileName.suffix, ignoreCase = true)) return DocumentTarget(uri, actual)
        for (desired in noteFileName.candidates(actual)) {
            val updated = try {
                DocumentsContract.renameDocument(resolver, uri, desired)
            } catch (_: IllegalStateException) {
                // Downloads rejects an occupied name instead of numbering it.
                null
            } catch (_: Exception) {
                break
            }
            if (updated != null) return DocumentTarget(updated, displayName(updated) ?: actual)
            // Retry only when the provider still reports the original document.
            if (displayName(uri) != actual) break
        }
        return target(uri)
    }

    fun read(uri: Uri): NativeDocuments.Incoming = temporary { file ->
        copyIn(uri, file)
        native.read(file)
    }

    fun recover(entry: RecoveryEntry): NativeDocuments.Incoming {
        verifyEntry(entry)
        return native.read(entry.file, entry.paged)
    }

    fun checkSource(recovery: RecoveryEntry?) {
        if (recovery != null) verifyEntry(recovery)
    }

    fun bind(paged: Boolean, target: DocumentTarget?, recovery: RecoveryEntry?) {
        if (target == null) targets.remove(paged) else targets[paged] = target
        val old = journals.remove(paged)
        // Session.install starts a fresh Journal. Keep the old recovery base
        // until its first successful atomic replacement or an explicit save.
        if (recovery != null) {
            journals[paged] = recovery.file
            active.add(recovery.file)
        }
        if (old != null && old != recovery?.file) {
            active.remove(old)
            removeFile(old)
        }
    }

    fun save(paged: Boolean, uri: Uri, created: Boolean): DocumentTarget {
        require(targets[!paged]?.uri != uri) { "另一份文档正在使用此位置，请另存为其他文件。" }
        var emptyAtCreation = false
        temporary { snapshot ->
            native.write(paged, snapshot, false) {
                temporary { original ->
                    // Never truncate an existing destination before both the
                    // complete snapshot and a rollback copy are available.
                    copyIn(uri, original)
                    emptyAtCreation = created && original.length() == 0L
                    try {
                        copyOut(snapshot, uri)
                        if (!matches(snapshot, uri)) throw IOException("写入后的文件校验失败。")
                    } catch (e: Exception) {
                        if (original.length() > 0) {
                            try {
                                if (!runCatching { matches(original, uri) }.getOrDefault(false)) {
                                    copyOut(original, uri)
                                    if (!matches(original, uri)) throw IOException("回写校验失败。")
                                }
                            }
                            catch (rollback: Exception) {
                                throw IOException("写入失败，无法确认原文件是否完整。请立即另存为。", rollback)
                            }
                        }
                        throw IOException("保存失败，请检查文件权限或另存为。", e)
                    }
                }
            }
        }
        val result = if (emptyAtCreation) createdTarget(uri) else target(uri)
        targets[paged] = result
        return result
    }
}

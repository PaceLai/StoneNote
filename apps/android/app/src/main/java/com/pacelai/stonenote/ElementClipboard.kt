package com.pacelai.stonenote

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.net.Uri
import androidx.core.content.FileProvider
import com.pacelai.stonenote.runtime.NativeDocuments
import java.io.File
import java.util.UUID

internal enum class ClipAction(val code: Int) { Copy(0), Cut(1), Paste(2), Image(3) }

internal class ElementClipboard(private val app: Application, private val native: NativeDocuments) {
    private val system = app.getSystemService(ClipboardManager::class.java)!!
    private val root = File(app.cacheDir, "clipboard")
    private val authority = app.packageName + ".clipboard"
    private fun id() = UUID.randomUUID().toString().replace("-", "")

    private fun token(uri: Uri?): String? {
        if (uri?.scheme != "content" || uri.authority != authority) return null
        return Regex("/selection/([a-f0-9]{32})[.]png").matchEntire(uri.path.orEmpty())
            ?.groupValues?.get(1)
    }

    private fun source(): Uri? = system.primaryClip?.let { data ->
        (0 until data.itemCount).firstNotNullOfOrNull { data.getItemAt(it).uri }
    }

    fun editable() = system.primaryClipDescription?.extras?.getBoolean("stonenote.selection") == true
    fun version() = system.primaryClipDescription?.timestamp

    // Runs on the document worker. Do not read another application's URI
    // until paste is explicitly requested. Only grant access to one PNG.
    fun run(action: ClipAction, x: Double, y: Double, expected: Long?): String? {
        fun unchanged() = check(version() == expected) { "剪贴板已变化，请重试。" }
        unchanged()
        val writing = action == ClipAction.Copy || action == ClipAction.Cut
        val uri = if (writing) null else source()
        val key = if (writing) id() else token(uri)
        val flags = native.clipboard(action.code, x, y, key?.let { File(root, it) },
            image = { readImage(requireNotNull(uri) { "剪贴板中没有图片。" }) },
            beforeCommit = {
                unchanged()
                if (!writing) return@clipboard
                val image = FileProvider.getUriForFile(app, authority, File(root, "png/$key.png"))
                val content = ClipData.newUri(app.contentResolver, "StoneNote", image)
                content.description.extras = android.os.PersistableBundle().apply { putBoolean("stonenote.selection", true) }
                system.setPrimaryClip(content)
                check(source() == image) { "未能确认系统剪贴板写入，原内容已保留。" }
            })
        return when {
            flags and 1 != 0 -> "可编辑内容已失效，已粘贴为图片。"
            flags and 2 != 0 -> "笔记将包含整份 PDF 原件，包括未显示的页面。"
            else -> null
        }
    }

    private fun readImage(uri: Uri): File {
        require(uri.scheme == "content") { "剪贴板中没有可读取的图片。" }
        root.mkdirs()
        val input = File(root, id() + ".input")
        try {
            val stream = requireNotNull(app.contentResolver.openInputStream(uri)) { "无法读取剪贴板图片。" }
            stream.use { src ->
                input.outputStream().use { out ->
                    val bytes = ByteArray(64 * 1024)
                    var total = 0L
                    while (true) {
                        val n = src.read(bytes)
                        if (n < 0) break
                        total += n
                        require(total <= 128L * 1024 * 1024) { "图片超过 128 MiB。" }
                        out.write(bytes, 0, n)
                    }
                }
            }
            return input
        } catch (e: Exception) {
            input.delete()
            throw e
        }
    }
}

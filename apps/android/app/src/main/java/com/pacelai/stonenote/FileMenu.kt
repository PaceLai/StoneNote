package com.pacelai.stonenote

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.pacelai.stonenote.runtime.DocumentFormat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

@Composable
internal fun DocumentName(model: CanvasModel, modifier: Modifier) {
    val paged = model.pages.paged
    val name = model.files.bound(paged)?.name ?: "未命名" + documentKind(paged)
    val prefix = if (model.history.modified(paged)) "* " else ""
    Text(prefix + name, modifier, color = Muted, fontSize = 13.sp,
        maxLines = 1, overflow = TextOverflow.Ellipsis)
}

internal class FileActions(val enabled: Boolean, val open: () -> Unit, val save: () -> Unit,
                          val insert: () -> Unit, val saveAs: () -> Unit)
internal val LocalFileActions = staticCompositionLocalOf<FileActions> { error("Missing editor") }

@Composable
internal fun rememberFileActions(model: CanvasModel): FileActions {
    val files = model.files
    val paged = model.pages.paged
    val target = files.bound(paged)
    val enabled = model.status == null && !files.busy && files.replacing == null
    val media = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val targetPage = files.pickingMedia
        files.pickingMedia = null
        if (uri != null && targetPage != null) files.readMedia(uri, targetPage)
    }
    val open = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) files.open(uri)
    }
    val create = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument(DocumentFormat.mimeType)
    ) { uri ->
        val kind = files.savingAs
        files.savingAs = null
        if (uri != null && kind != null) {
            if (files.replacing == kind) files.saveBeforeReplacing(kind, uri, created = true)
            else files.save(kind, uri, created = true)
        }
    }
    fun saveAs(kind: Boolean) {
        files.savingAs = kind
        val name = files.bound(kind)?.name ?: "${DocumentFormat.name}-${documentKind(kind)}"
        try { create.launch(noteFileName.suggested(name)) }
        catch (e: Exception) {
            files.savingAs = null
            files.error = "无法启动系统保存窗口。"
        }
    }

    files.importing?.let { MediaDialog(model, it) }
    files.replacing?.let { kind ->
        val previous = files.bound(kind)
        val name = previous?.name ?: "未命名" + documentKind(kind)
        AlertDialog(
            onDismissRequest = { files.confirmReplacement(false) },
            title = { Text("替换${documentKind(kind)}？") },
            text = { Text("「$name」有未保存的修改。放弃修改也会删除对应的恢复记录。") },
            confirmButton = {
                TextButton({
                    if (previous == null) saveAs(kind) else files.saveBeforeReplacing(kind, previous.uri)
                }, enabled = !files.busy) { Text("先保存") }
            },
            dismissButton = {
                Row {
                    TextButton({ files.confirmReplacement(false) }) { Text("取消") }
                    TextButton({ files.confirmReplacement(true) }, enabled = !files.busy) {
                        Text("放弃修改并打开", color = MaterialTheme.colorScheme.error)
                    }
                }
            },
        )
    }
    return FileActions(enabled, open = {
        try { open.launch(arrayOf("*/*")) }
        catch (e: Exception) { files.error = "无法启动系统文件选择器。" }
    }, save = {
        if (target == null) saveAs(paged) else files.save(paged, target.uri)
    }, insert = {
        files.pickingMedia = model.pages
        try { media.launch(arrayOf("image/png", "image/jpeg", "application/pdf")) }
        catch (e: Exception) {
            files.pickingMedia = null
            files.error = "无法启动系统文件选择器。"
        }
    }, saveAs = { saveAs(paged) })
}

@Composable
internal fun FileMenu(model: CanvasModel, compact: Boolean) {
    val files = model.files
    val actions = LocalFileActions.current
    val enabled = actions.enabled
    var recovery by remember { mutableStateOf(false) }
    if (recovery) RecoveryDialog(files) { recovery = false }
    MenuButton("文件") { close ->
        DocumentName(model, Modifier.widthIn(max = 245.dp).padding(horizontal = 14.dp, vertical = 8.dp))
        HorizontalDivider()
        DropdownMenuItem(text = { Text("打开…") }, enabled = enabled, onClick = {
            close()
            actions.open()
        })
        DropdownMenuItem(text = {
            Column {
                Text("插入图片或 PDF…")
                Text("仅选择可信的 PNG、JPEG 或 PDF 文件", fontSize = 12.sp, color = Muted)
            }
        },
            enabled = enabled && model.pages.layout != 0L, onClick = {
                close()
                actions.insert()
            })
        DropdownMenuItem(text = { Text("保存") }, enabled = enabled, onClick = {
            close()
            actions.save()
        })
        DropdownMenuItem(text = { Text("另存为…") }, enabled = enabled,
            onClick = { close(); actions.saveAs() })
        HorizontalDivider()
        DropdownMenuItem(text = { Text("恢复记录（${files.available.size}）") },
            enabled = enabled && files.available.isNotEmpty(), onClick = { close(); recovery = true })
        files.warning?.let { Text(it, Modifier.padding(12.dp), color = MaterialTheme.colorScheme.error) }
    }

    if (files.busy) {
        CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
    } else if (!compact && files.available.isNotEmpty()) {
        TextButton({ recovery = true }, enabled = enabled, contentPadding = PaddingValues(4.dp)) {
            Text("恢复 ${files.available.size}", color = Accent, fontSize = 13.sp)
        }
    }
}

@Composable
private fun RecoveryDialog(files: DocumentController, close: () -> Unit) {
    var deleting by remember { mutableStateOf<RecoveryEntry?>(null) }
    val formatter = remember { SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.getDefault()) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("恢复未保存的笔记") },
        text = {
            Column {
                Text("恢复后会打开一份未命名副本，不会改动原文件。", color = Muted)
                LazyColumn(Modifier.heightIn(max = 340.dp)) {
                    items(files.available, key = { it.file.name }) { entry ->
                        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text(documentKind(entry.paged), color = Ink)
                                Text(formatter.format(Date(entry.timestamp)), fontSize = 12.sp, color = Muted)
                            }
                            TextButton({ deleting = entry }, enabled = !files.busy) { Text("删除", color = Color(0xFFAF362E)) }
                            TextButton({ close(); files.recover(entry) }, enabled = !files.busy) { Text("恢复") }
                        }
                        HorizontalDivider()
                    }
                }
            }
        },
        confirmButton = { TextButton(close) { Text("稍后处理") } },
    )
    deleting?.let { entry ->
        AlertDialog(onDismissRequest = { deleting = null },
            title = { Text("删除这份恢复记录？") },
            text = { Text("此操作无法撤销。正式文件不受影响。") },
            confirmButton = {
                TextButton({
                    deleting = null
                    if (files.available.size == 1) close()
                    files.remove(entry)
                }) { Text("确认删除") }
            },
            dismissButton = { TextButton({ deleting = null }) { Text("取消") } })
    }
}

@Composable
internal fun FileMessages(model: CanvasModel, host: SnackbarHostState) {
    val files = model.files
    LaunchedEffect(files.message) {
        files.message?.let {
            host.showSnackbar(it)
            files.message = null
        }
    }
    LaunchedEffect(files.warning) {
        files.warning?.let { host.showSnackbar(it, withDismissAction = true) }
    }
    files.error?.let { detail ->
        AlertDialog(
            onDismissRequest = { files.error = null },
            title = { Text("文件提示") },
            text = { Text(detail) },
            confirmButton = { TextButton({ files.error = null }) { Text("知道了") } },
        )
    }
}

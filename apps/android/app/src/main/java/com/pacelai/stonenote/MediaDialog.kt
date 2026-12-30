package com.pacelai.stonenote

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
internal fun MediaDialog(model: CanvasModel, request: DocumentController.Import) {
    val files = model.files
    val target = request.target
    val pdf = request.pdfPages > 0
    var destination by rememberSaveable { mutableStateOf(target.number.toString()) }
    var pages by rememberSaveable { mutableStateOf("1") }
    var mode by rememberSaveable { mutableIntStateOf(0) }
    val number = destination.toIntOrNull()
    val valid = number != null && number in 1..maxOf(1, target.count)
    AlertDialog(
        onDismissRequest = files::cancelMedia,
        title = { Text(if (pdf) "插入 PDF" else "插入图片") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (pdf) {
                    Text("笔记会保存整份原始 PDF。分享笔记时，对方也能获取未显示的页面。",
                        color = MaterialTheme.colorScheme.error)
                }
                if (target.paged) {
                    OutlinedTextField(destination, { destination = it }, singleLine = true, isError = !valid,
                        label = { Text("目标页（共 ${target.count} 页）") })
                }
                if (pdf) {
                    if (target.paged) {
                        val modes = listOf("单页自由对象", "在目标页之前插入背景页", "在目标页之后插入背景页")
                        MenuButton(modes[mode]) { close ->
                            modes.forEachIndexed { i, label ->
                                DropdownMenuItem(text = { Text(label) }, onClick = { mode = i; close() })
                            }
                        }
                    } else Text("在无限画布插入单页自由对象")
                    OutlinedTextField(pages, { if (it.length <= 1024) pages = it }, singleLine = true,
                        label = { Text("PDF 页码（共 ${request.pdfPages} 页）") })
                    if (mode != 0) Text("按输入顺序插入，例如 3,1-2。", color = Muted)
                } else Text("拖动图片可移动，拉动角点可缩放。")
            }
        },
        confirmButton = {
            TextButton({ files.insertMedia(checkNotNull(number) - 1, mode, pages) },
                enabled = !files.busy && model.renderer.ready && valid && pages.isNotBlank()) { Text("插入") }
        },
        dismissButton = { TextButton(files::cancelMedia, enabled = !files.busy) { Text("取消") } },
    )
}

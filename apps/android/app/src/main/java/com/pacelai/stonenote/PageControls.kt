package com.pacelai.stonenote

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.pacelai.stonenote.runtime.PageAction
import com.pacelai.stonenote.runtime.PageInfo
import java.util.Locale

private enum class Prompt { Jump, Move, Paper, Delete }

private fun mm(value: Double) = String.format(Locale.ROOT, "%.6f", value).trimEnd('0').trimEnd('.')

@Composable
internal fun PageControls(model: CanvasModel, modifier: Modifier) {
    val page = model.pages
    var prompt by remember(page) { mutableStateOf<Prompt?>(null) }
    val ready = model.status == null
    val previous = ready && page.index > 0
    val next = ready && page.number < page.count
    fun run(action: PageAction, target: Int = page.index) {
        model.renderer.page(action, page, target)
    }

    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        val expanded = maxWidth >= 480.dp
        val compact = maxWidth < 320.dp
        Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
            if (!compact) IconButton({ run(PageAction.Jump, page.index - 1) }, enabled = previous,
                modifier = Modifier.semantics { contentDescription = "上一页" }) {
                Symbol(Glyph.Previous, size = 19)
            }
            TextButton(onClick = { prompt = Prompt.Jump }, enabled = ready,
                modifier = Modifier.semantics { contentDescription = "跳转到页" }) {
                Text("${page.number} / ${page.count}", color = Accent)
            }
            if (!compact) IconButton({ run(PageAction.Jump, page.index + 1) }, enabled = next,
                modifier = Modifier.semantics { contentDescription = "下一页" }) {
                Symbol(Glyph.Next, size = 19)
            }
            if (!compact) TextButton({ run(PageAction.Add) }, enabled = ready) {
                Symbol(Glyph.Add, Accent, 18)
                Text("新增页", color = Accent)
            }
            if (expanded) {
                TextButton({ run(PageAction.FitWidth) }, enabled = ready) { Text("适应页宽", color = Ink) }
                TextButton({ run(PageAction.FitWhole) }, enabled = ready) { Text("整页", color = Ink) }
            }
            MenuButton("页面设置", iconOnly = compact) { close ->
                if (compact) {
                    DropdownMenuItem(text = { Text("新增页") }, enabled = ready, onClick = { close(); run(PageAction.Add) })
                    DropdownMenuItem(text = { Text("上一页") }, enabled = previous,
                        onClick = { close(); run(PageAction.Jump, page.index - 1) })
                    DropdownMenuItem(text = { Text("下一页") }, enabled = next,
                        onClick = { close(); run(PageAction.Jump, page.index + 1) })
                    HorizontalDivider()
                }
                Text("${mm(page.widthMm)} × ${mm(page.heightMm)} mm",
                    Modifier.padding(horizontal = 14.dp, vertical = 6.dp), color = Muted, fontSize = 13.sp)
                if (!expanded) {
                    DropdownMenuItem(text = { Text("适应页宽") }, enabled = ready,
                        onClick = { close(); run(PageAction.FitWidth) })
                    DropdownMenuItem(text = { Text("整页") }, enabled = ready,
                        onClick = { close(); run(PageAction.FitWhole) })
                }
                DropdownMenuItem(text = { Text("纸张样式") }, enabled = ready && !model.files.busy,
                    onClick = { close(); model.paper.open() })
                DropdownMenuItem(text = { Text("纸张尺寸与插页") }, enabled = ready,
                    onClick = { close(); prompt = Prompt.Paper })
                HorizontalDivider()
                DropdownMenuItem(text = { Text("前移一页") }, enabled = previous,
                    onClick = { close(); run(PageAction.Move, page.index - 1) })
                DropdownMenuItem(text = { Text("后移一页") }, enabled = next,
                    onClick = { close(); run(PageAction.Move, page.index + 1) })
                DropdownMenuItem(text = { Text("移动到…") }, enabled = ready && page.count > 1,
                    onClick = { close(); prompt = Prompt.Move })
                HorizontalDivider()
                DropdownMenuItem(text = { Text("删除本页") }, enabled = ready && page.count > 1,
                    colors = MenuDefaults.itemColors(textColor = Color(0xFFAF362E)),
                    onClick = { close(); prompt = Prompt.Delete })
            }
        }
    }

    val dismiss = { prompt = null }
    when (prompt) {
        Prompt.Jump, Prompt.Move -> NumberDialog(page, prompt == Prompt.Move, dismiss) { number ->
            run(if (prompt == Prompt.Move) PageAction.Move else PageAction.Jump, number - 1)
            dismiss()
        }
        Prompt.Paper -> PaperDialog(page, dismiss) { action, w, h ->
            model.renderer.page(action, page, width = w, height = h)
            dismiss()
        }
        Prompt.Delete -> AlertDialog(
            onDismissRequest = dismiss,
            title = { Text("删除第 ${page.number} 页？") },
            text = { Text("本页、背景、自由对象和笔迹会一起删除。可以撤销此操作。") },
            confirmButton = {
                TextButton({ run(PageAction.Delete); dismiss() }) {
                    Text("删除", color = Color(0xFFAF362E))
                }
            },
            dismissButton = { TextButton(dismiss) { Text("取消") } },
        )
        null -> Unit
    }
}

@Composable
private fun NumberDialog(page: PageInfo, move: Boolean, dismiss: () -> Unit, submit: (Int) -> Unit) {
    var input by remember { mutableStateOf("") }
    val number = input.toIntOrNull() ?: 0
    val valid = number in 1..page.count && (!move || number != page.number)
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(if (move) "移动第 ${page.number} 页" else "跳转到页") },
        text = {
            OutlinedTextField(input, { input = it }, singleLine = true,
                label = { Text("目标页码（1–${page.count}）") },
                isError = input.isNotEmpty() && !valid,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number))
        },
        confirmButton = {
            TextButton({ submit(number) }, enabled = valid) { Text(if (move) "移动" else "跳转") }
        },
        dismissButton = { TextButton(dismiss) { Text("取消") } },
    )
}

private val paperSizes = mapOf(
    "A3" to ("297" to "420"), "A4" to ("210" to "297"), "A5" to ("148" to "210"),
    "B5" to ("176" to "250"), "Letter" to ("215.9" to "279.4"),
)

private fun dimension(text: String) = text.trim().replace(',', '.').toDoubleOrNull()
    ?.takeIf { it in 1.0..10000.0 }

@Composable
private fun PaperDialog(page: PageInfo, dismiss: () -> Unit, submit: (PageAction, Double, Double) -> Unit) {
    var width by remember { mutableStateOf(mm(page.widthMm)) }
    var height by remember { mutableStateOf(mm(page.heightMm)) }
    val w = dimension(width)
    val h = dimension(height)
    val valid = w != null && h != null
    val changed = w != null && h != null &&
        (mm(w) != mm(page.widthMm) || mm(h) != mm(page.heightMm))
    fun apply(action: PageAction) {
        if (w != null && h != null) submit(action, w, h)
    }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("第 ${page.number} 页 · 纸张尺寸") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for ((name, size) in paperSizes) {
                        FilterChip(selected = width == size.first && height == size.second,
                            onClick = { width = size.first; height = size.second },
                            label = { Text(name) })
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(width, { width = it }, Modifier.weight(1f), singleLine = true,
                        isError = w == null, label = { Text("宽 (mm)") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal))
                    TextButton({ val old = width; width = height; height = old }) { Text("互换") }
                    OutlinedTextField(height, { height = it }, Modifier.weight(1f), singleLine = true,
                        isError = h == null, label = { Text("高 (mm)") },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal))
                }
                Text(if (valid) "改变纸边会隐藏越界部分。笔迹和对象的位置、大小和方向保持不变。"
                    else "宽和高需在 1 到 10000 毫米之间。",
                    Modifier.padding(vertical = 12.dp), color = if (valid) Muted else MaterialTheme.colorScheme.error)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton({ apply(PageAction.InsertBefore) }, enabled = valid) { Text("插入到前面") }
                    OutlinedButton({ apply(PageAction.InsertAfter) }, enabled = valid) { Text("插入到后面") }
                }
            }
        },
        confirmButton = {
            Button({ apply(PageAction.Resize) }, enabled = changed) { Text("应用到本页") }
        },
        dismissButton = { TextButton(dismiss) { Text("取消") } },
    )
}

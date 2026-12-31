package com.pacelai.stonenote

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.pacelai.stonenote.runtime.Edit
import com.pacelai.stonenote.runtime.InkTool
import com.pacelai.stonenote.runtime.PageAction
import kotlin.math.roundToInt

internal val Ink = Color(0xFF202D38)
internal val Accent = Color(0xFF006B61)
internal val Highlight = Color(0xFFDCF4EC)
internal val Edge = Color(0xFFE1E7EA)
internal val Muted = Color(0xFF5A6976)

internal enum class Glyph(data: String) {
    Layout("M4 4H20V20H4Z M4 10H20 M9 10V20"),
    More("M4 12h1 M11.5 12h1 M19 12h1"),
    Open("M3 18V5H10L12 8H20V11 M3 19L6 11H22L19 19Z"),
    Save("M4 3H17L21 7V21H4Z M8 3V10H16V3 M8 21V14H17V21"),
    Insert("M20 12V4H3V20H12 M3 16L9 10L14 15L17 12 M18 14V22 M14 18H22"),
    Cut("M10 7A3.5 3.5 0 1 1 3 7A3.5 3.5 0 1 1 10 7 M10 17A3.5 3.5 0 1 1 3 17A3.5 3.5 0 1 1 10 17 M9 9L21 20 M9 15L21 4"),
    Copy("M8 8H20V21H8Z M4 16V3H15"),
    Paste("M8 5H5V21H19V5H16 M8 3H16V7H8Z M9 12H15 M9 16H14"),
    Paper("M4 3H16L20 7V21H4Z M8 10H16 M8 14H16 M8 18H13"),
    FitWidth("M3 5V19 M21 5V19 M6 12H18 M9 9L6 12L9 15 M15 9L18 12L15 15"),
    FitPage("M4 8V4H8 M16 4H20V8 M20 16V20H16 M8 20H4V16 M9 8H15V16H9Z"),
    Palette("M12 3C6 3 2 7 2 12S6 21 11 21C16 21 10 15 16 15H18C24 15 22 3 12 3Z M7 12h.5 M10 8h.5 M15 8h.5 M17 11h.5"),
    Select("M4 3 L20 13 L13 14 L9 21 Z"),
    Pen("M3 21 L6 9 L15 5 L19 9 L15 18 Z M3 21 L10 14 M13 3 L21 11 M12 10 A2 2 0 1 1 11.99 10 Z"),
    Marker("M5 15 L9 11 L8 10 L16 2 L22 8 L14 16 L13 15 L9 19 Z M9 11 L13 15 M6 16 L3 19 L7 19 L8 18 M3 22 H15"),
    Erase("M10 20 L3 13 Q2 12 3 11 L12 2 Q13 1 14 2 L22 10 Q23 11 22 12 L14 20 H10 M7 7 L17 17 M14 20 H22"),
    Undo("M9 5 L3 11 L9 17 M4 11 H14 Q21 11 21 18"),
    Redo("M15 5 L21 11 L15 17 M20 11 H10 Q3 11 3 18"),
    Down("M6 9 L12 15 L18 9"),
    Previous("M15 5 L8 12 L15 19"),
    Next("M9 5 L16 12 L9 19"),
    Add("M5 12 H19 M12 5 V19"),
    Tick("M4 12 L10 18 L20 6");

    val path = PathParser().parsePathString(data).toPath()
}

@Composable
internal fun Symbol(glyph: Glyph, color: Color = LocalContentColor.current, size: Int = 23) {
    androidx.compose.foundation.Canvas(Modifier.size(size.dp)) {
        val unit = this.size.width / 24f
        drawContext.canvas.save()
        drawContext.canvas.scale(unit, unit)
        drawPath(glyph.path, color, style = Stroke(1.85f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        drawContext.canvas.restore()
    }
}

@Composable
internal fun MenuButton(title: String, iconOnly: Boolean = false, content: @Composable (() -> Unit) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        if (iconOnly) Action(title, onClick = { open = true }) { Symbol(Glyph.Down, Muted, 17) }
        else TextButton(onClick = { open = true }) {
            Text(title, color = Ink)
            Spacer(Modifier.width(4.dp))
            Symbol(Glyph.Down, Muted, 16)
        }
        DropdownMenu(open, { open = false }, containerColor = Color.White) {
            content { open = false }
        }
    }
}

@Composable
internal fun DocumentBar(model: CanvasModel) {
    val pages = model.pages
    var clear by remember(pages) { mutableStateOf(false) }
    Surface(color = Color.White, contentColor = Ink) {
        Column {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val wide = maxWidth >= 690.dp
                val showTitle = !pages.paged && maxWidth >= 390.dp || maxWidth >= 930.dp
                Column {
                    Row(Modifier.fillMaxWidth().height(50.dp).padding(horizontal = 6.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()),
                            verticalAlignment = Alignment.CenterVertically) {
                            if (wide) Symbol(Glyph.Pen, Accent, 21)
                            FileMenu(model, compact = !wide)
                            MenuButton("画布") { dismiss ->
                                for ((paged, name) in listOf(false to "无限画布", true to "分页文档")) {
                                    DropdownMenuItem(text = { Text(name) }, enabled = model.status == null,
                                        onClick = {
                                            dismiss()
                                            if (pages.paged != paged) model.renderer.page(PageAction.SwitchCanvas, pages)
                                        },
                                        trailingIcon = { if (pages.paged == paged) Symbol(Glyph.Tick, Accent, 18) })
                                }
                                if (!pages.paged) DropdownMenuItem(text = { Text("纸张样式") },
                                    enabled = model.status == null && !model.files.busy, onClick = { dismiss(); model.paper.open() })
                                HorizontalDivider(color = Edge)
                                DropdownMenuItem(text = { Text(if (pages.paged) "清空本页" else "清空画布", color = Color(0xFFAF362E)) },
                                    enabled = model.status == null, onClick = { dismiss(); clear = true })
                            }
                            if (showTitle) DocumentName(model, Modifier.widthIn(max = if (wide) 180.dp else 106.dp))
                        }
                        if (pages.paged) PageControls(model, if (wide) Modifier.weight(1.55f)
                            else Modifier.width(minOf(120.dp, this@BoxWithConstraints.maxWidth * .32f)))
                        if (wide) Text("手指书写", fontSize = 14.sp)
                        Switch(model.fingerWriting, { model.toggleFingerWriting() },
                            Modifier.scale(.82f).semantics { contentDescription = "手指书写开关" },
                            enabled = model.status == null,
                            colors = SwitchDefaults.colors(checkedTrackColor = Accent))
                        LayoutMenu(model.bars)
                    }
                }
            }
            if (model.bars.layout.showFixed) {
                HorizontalDivider(color = Edge)
                FixedTools(model)
            }
            HorizontalDivider(color = Edge)
        }
    }
    if (clear) AlertDialog(
        onDismissRequest = { clear = false },
        title = { Text(if (pages.paged) "清空第 ${pages.number} 页？" else "清空画布？") },
        text = { Text(if (pages.paged) "将移除本页的笔迹和自由对象，保留背景。可以撤销此操作。"
            else "将移除所有笔迹和自由对象。可以撤销此操作。") },
        confirmButton = {
            TextButton(onClick = {
                if (pages.paged) model.renderer.page(PageAction.ClearPage, pages)
                else model.renderer.perform(Edit.Clear)
                clear = false
            }) { Text("清空") }
        },
        dismissButton = { TextButton(onClick = { clear = false }) { Text("取消") } },
    )
}

private val swatches = listOf(0x171C24, 0x586A7B, 0xC43A3A, 0xE77C19, 0xFFE34D,
    0x129060, 0x009CA9, 0x285DD5, 0x8748CC, 0xF05C9B)

@Composable
private fun Separator() = VerticalDivider(Modifier.padding(horizontal = 4.dp).height(24.dp), color = Edge)

@Composable
internal fun Action(label: String, active: Boolean = false, enabled: Boolean = true,
                    longLabel: String? = null, longClick: (() -> Unit)? = null,
                    onClick: () -> Unit, content: @Composable () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Box(Modifier.size(48.dp).semantics { contentDescription = label; selected = active }
        .combinedClickable(enabled = enabled, role = Role.Button, onClick = onClick,
            onLongClickLabel = longLabel, onLongClick = longClick),
        contentAlignment = Alignment.Center) {
        Box(Modifier.size(40.dp).background(if (active) Highlight else Color.Transparent, shape),
            contentAlignment = Alignment.Center) {
            CompositionLocalProvider(LocalContentColor provides when {
                !enabled -> Color(0xFFB9C4CB)
                active -> Accent
                else -> Ink
            }, content = content)
        }
    }
}

@Composable
internal fun SelectionOptions(model: CanvasModel, close: () -> Unit) {
    val state = model.history
    @Composable fun option(label: String, edit: Edit, checked: Boolean, enabled: Boolean = true) {
        DropdownMenuItem(text = { Text(label) }, enabled = enabled,
            trailingIcon = { if (checked) Symbol(Glyph.Tick, Accent, 18) },
            onClick = { model.renderer.perform(edit); close() })
    }
    option("点选", Edit.Pick, state.shape == 0)
    option("矩形套索", Edit.Rectangle, state.shape == 1)
    option("自由套索", Edit.Lasso, state.shape == 2)
    HorizontalDivider(color = Edge)
    option("替换选择", Edit.Replace, state.operation == 0)
    option("添加选择", Edit.Add, state.operation == 1)
    option("减少选择", Edit.Subtract, state.operation == 2)
    HorizontalDivider(color = Edge)
    option("笔迹", Edit.FilterInk, state.types and 1 != 0, state.types != 1)
    option("图片", Edit.FilterImage, state.types and 2 != 0, state.types != 2)
    option("PDF 对象", Edit.FilterPdf, state.types and 4 != 0, state.types != 4)
    HorizontalDivider()
    DropdownMenuItem(text = { Text("粘贴") }, enabled = !model.files.busy,
        onClick = { close(); model.files.clip(ClipAction.Paste) })
    if (remember { model.files.clipboard.editable() }) {
        DropdownMenuItem(text = { Text("粘贴为图片") }, enabled = !model.files.busy,
            onClick = { close(); model.files.clip(ClipAction.Image) })
    }
}

@Composable
internal fun WidthSetting(model: CanvasModel) {
    val preset = model.current
    val tool = preset.tool
    if (tool != InkTool.Pen) {
        val title = if (tool.eraser) "橡皮直径" else "荧光笔宽度"
        val range = if (tool.eraser) 4f..128f else 1f..32f
        Setting(title, preset.width.toFloat(), range, "dp") {
            model.applyPreset(preset.copy(width = it.roundToInt().toDouble()))
        }
        return
    }
    Setting("最小笔宽", preset.minWidth.toFloat(), 0.1f..32f, "dp", fine = true) {
        val min = (it * 10).roundToInt() / 10.0
        model.applyPreset(preset.copy(minWidth = min, width = maxOf(min, preset.width)))
    }
    Setting("最大笔宽", preset.width.toFloat(), 0.1f..32f, "dp", fine = true) {
        val max = (it * 10).roundToInt() / 10.0
        model.applyPreset(preset.copy(width = max, minWidth = minOf(max, preset.minWidth)))
    }
    val filter = model.bars.filter
    HorizontalDivider(color = Edge)
    DropdownMenuItem(text = { Text("压感过滤") },
        trailingIcon = { Switch(filter.enabled, onCheckedChange = null) },
        onClick = { model.setFilter(filter.copy(enabled = !filter.enabled)) })
    if (filter.enabled) {
        Text("低于或等于死区时暂停出墨，仅影响新笔迹。", color = Muted, fontSize = 12.sp,
            modifier = Modifier.width(260.dp).padding(horizontal = 16.dp))
        Setting("压感死区", filter.perMille / 10f, 0f..50f, "%") {
            val value = (it * 10).roundToInt()
            if (value != filter.perMille) model.setFilter(filter.copy(perMille = value))
        }
        DropdownMenuItem(text = { Text("重新映射有效压力") },
            trailingIcon = { Checkbox(filter.remap, onCheckedChange = null) },
            onClick = { model.setFilter(filter.copy(remap = !filter.remap)) })
    }
    HorizontalDivider(color = Edge)
}

@Composable
private fun Setting(label: String, value: Float, range: ClosedFloatingPointRange<Float>,
                    unit: String, fine: Boolean = false, changed: (Float) -> Unit) {
    Column(Modifier.width(260.dp).padding(horizontal = 16.dp, vertical = if (fine) 0.dp else 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, color = Ink, fontSize = 14.sp)
            Spacer(Modifier.weight(1f))
            if (fine) IconButton({ changed((value - .1f).coerceIn(range)) },
                Modifier.semantics { contentDescription = "减小$label" }, enabled = value > range.start) {
                Text("−", fontSize = 20.sp)
            }
            Text(value.toString().removeSuffix(".0") + " $unit", color = Accent, fontSize = 14.sp)
            if (fine) IconButton({ changed((value + .1f).coerceIn(range)) },
                Modifier.semantics { contentDescription = "增大$label" }, enabled = value < range.endInclusive) {
                Text("+", fontSize = 20.sp)
            }
        }
        Slider(value, changed, modifier = Modifier.semantics { contentDescription = label },
            valueRange = range, colors = SliderDefaults.colors(
            activeTrackColor = Accent, thumbColor = Accent, inactiveTrackColor = Edge))
    }
}

@Composable
internal fun Palette(model: CanvasModel) {
    val preset = model.writingPreset
    val colors = swatches
    for (line in colors.chunked(5)) {
        Row(Modifier.padding(horizontal = 10.dp)) {
            for (rgb in line) {
                val color = Color(rgb or 0xFF000000.toInt())
                Action("色号 ${rgb.toString(16).padStart(6, '0')}", onClick = {
                    model.useColor(rgb)
                }) {
                    Box(Modifier.size(30.dp).background(color, CircleShape), contentAlignment = Alignment.Center) {
                        if (preset.argb and 0xFFFFFF == rgb)
                            Symbol(Glyph.Tick, if (rgb == 0xFFE34D) Ink else Color.White, 19)
                    }
                }
            }
        }
    }
    var custom by remember { mutableStateOf(false) }
    TextButton(onClick = { custom = true }, Modifier.padding(start = 8.dp)) {
        Text("自定义颜色…", color = Accent)
    }
    if (custom) CustomColor(preset.argb, { custom = false }) {
        model.useColor(it)
        custom = false
    }
    if (model.history.selectionCount > 0) return
    Setting("不透明度", ((preset.argb ushr 24) * 100f / 255f).roundToInt().toFloat(), 1f..100f, "%") {
        val alpha = (it * 255f / 100f).roundToInt()
        model.applyPreset(preset.copy(argb = (alpha shl 24) or (preset.argb and 0xFFFFFF)))
    }
}

@Composable
private fun CustomColor(argb: Int, dismiss: () -> Unit, apply: (Int) -> Unit) {
    var draft by remember { mutableStateOf((argb and 0xffffff).toString(16).padStart(6, '0').uppercase()) }
    val rgb = draft.takeIf { it.length == 6 }?.toIntOrNull(16)
    AlertDialog(onDismissRequest = dismiss, title = { Text("自定义颜色") }, text = {
        OutlinedTextField(draft, { input ->
            val hex = input.trim().removePrefix("#")
            if (hex.length <= 6 && hex.all { it in "0123456789abcdefABCDEF" }) draft = hex.uppercase()
        }, label = { Text("十六进制色值") }, singleLine = true, prefix = { Text("#") },
            trailingIcon = {
                if (rgb != null) Box(Modifier.size(26.dp).background(Color(rgb or 0xff000000.toInt()), CircleShape)
                    .border(1.dp, Edge, CircleShape))
            })
    }, confirmButton = {
        TextButton({ rgb?.let(apply) }, enabled = rgb != null) { Text("使用颜色") }
    }, dismissButton = { TextButton(dismiss) { Text("取消") } })
}

@Composable
internal fun SelectionBar(model: CanvasModel, box: com.pacelai.stonenote.runtime.SelectionBox,
                         width: Int, height: Int, mainX: Int, mainY: Int, main: IntSize) {
    if (box.dragging && !box.rotating) return
    val density = androidx.compose.ui.platform.LocalDensity.current.density
    var size by remember { mutableStateOf(IntSize.Zero) }
    fun px(dip: Double) = ((dip - 10) * density).roundToInt()
    if (px(box.right) < 0 || px(box.left) > width || px(box.bottom) < 0 || px(box.top) > height) return
    // A side dock can span nearly the full height. Constrain only the
    // scrollable selection controls, keeping all geometry in canvas space.
    val dock = model.bars.layout.dock
    val left = if (dock == Dock.Left) main.width.coerceAtMost(width) else 0
    val right = if (dock == Dock.Right) (width - main.width).coerceAtLeast(0) else width
    val x = (px((box.left + box.right) / 2) - size.width / 2).coerceIn(left, maxOf(left, right - size.width))
    val gap = (16 * density).roundToInt()
    val maxY = (height - size.height).coerceAtLeast(0)
    val above = px(box.top) - gap - size.height
    val below = px(box.bottom) + gap
    val y = listOf(above, below, mainY + main.height + gap, mainY - size.height - gap, maxY, 0)
        .firstOrNull { it in 0..maxY && (mainX + main.width <= x || x + size.width <= mainX ||
            it + size.height <= mainY || it >= mainY + main.height) } ?: above.coerceIn(0, maxY)
    Surface(modifier = Modifier.absoluteOffset { IntOffset(x, y) }.widthIn(max = ((right - left) / density).dp)
        .onSizeChanged { size = it },
        color = Color.White, contentColor = Accent, shadowElevation = 6.dp,
        border = androidx.compose.foundation.BorderStroke(1.dp, Edge), shape = RoundedCornerShape(16.dp)) {
        if (box.rotating) {
            Text("${box.angle.roundToInt()}°", Modifier.padding(12.dp))
        } else Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            if (model.history.selected) MenuButton("对象") { close ->
                for ((edit, label) in listOf(Edit.Raise to "上移一层", Edit.Lower to "下移一层",
                    Edit.DeleteObject to "删除对象")) {
                    DropdownMenuItem(text = { Text(label) }, onClick = { model.renderer.perform(edit); close() })
                }
            }
            if (box.ink) {
                SelectionSetting(model, false)
                SelectionSetting(model, true)
                Separator()
            }
            TextButton(onClick = { model.files.clip(ClipAction.Copy) }) { Text("复制") }
            TextButton(onClick = { model.files.clip(ClipAction.Cut) }) { Text("剪切") }
            if (box.canGroup) TextButton(onClick = { model.renderer.perform(Edit.Group) }) { Text("组合") }
            if (box.canUngroup) TextButton(onClick = { model.renderer.perform(Edit.Ungroup) }) { Text("解组") }
            TextButton(onClick = { model.renderer.perform(Edit.Rotate) }) { Text("转 90°") }
            MenuButton("选项") { close ->
                @Composable fun option(label: String, enabled: Boolean, edit: Edit) {
                    DropdownMenuItem(text = { Text(label) },
                        trailingIcon = { if (enabled) Symbol(Glyph.Tick, Accent, 18) },
                        onClick = { model.renderer.perform(edit); close() })
                }
                option("旋转吸附", box.snap, Edit.ToggleSnap)
                if (box.ink) option("同步缩放笔宽", box.scaleWidth, Edit.ToggleWidth)
                DropdownMenuItem(text = { Text("取消选择") },
                    onClick = { model.renderer.perform(Edit.Deselect); close() })
            }
            Action("取消选择", onClick = { model.renderer.perform(Edit.Deselect) }) { Text("×", fontSize = 22.sp) }
            TextButton(onClick = { model.renderer.perform(Edit.DeleteObject) }) {
                Text("删除", color = Color(0xFFAB3936))
            }
        }
    }
}

@Composable
private fun SelectionSetting(model: CanvasModel, width: Boolean) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { expanded = true }) { Text(if (width) "粗细" else "颜色") }
        DropdownMenu(expanded, { expanded = false }, containerColor = Color.White) {
            var absolute by remember { mutableStateOf(false) }
            var amount by remember(absolute) { mutableFloatStateOf(if (absolute) 4f else 100f) }
            if (width) {
                Row(Modifier.padding(horizontal = 12.dp)) {
                    for ((value, label) in listOf(false to "按比例", true to "指定笔宽")) {
                        FilterChip(absolute == value, { absolute = value }, label = { Text(label) })
                        Spacer(Modifier.width(8.dp))
                    }
                }
            } else for (line in swatches.chunked(5)) {
                Row(Modifier.padding(horizontal = 10.dp)) {
                    for (rgb in line) Action("选区色号 ${rgb.toString(16).padStart(6, '0')}", onClick = {
                        model.renderer.perform(Edit.Recolor, rgb.toDouble())
                        expanded = false
                    }) {
                        Box(Modifier.size(30.dp).background(Color(rgb or 0xFF000000.toInt()), CircleShape))
                    }
                }
            }
            val label = when {
                !width -> "不透明度"
                absolute -> "笔宽（压感笔最大值）"
                else -> "相对粗细"
            }
            val range = when {
                !width -> 0f..100f
                absolute -> 0.5f..64f
                else -> 10f..400f
            }
            Setting(label, amount, range, if (absolute) "dp" else "%") {
                amount = if (absolute) (it * 2).roundToInt() / 2f else it.roundToInt().toFloat()
            }
            TextButton(onClick = {
                val edit = if (!width) Edit.Opacity else if (absolute) Edit.SetWidth else Edit.ScaleWidth
                model.renderer.perform(edit, if (absolute) amount.toDouble() else amount / 100.0)
                expanded = false
            }, modifier = Modifier.align(Alignment.End).padding(end = 12.dp)) {
                Text(if (width) "应用粗细" else "应用不透明度")
            }
        }
    }
}

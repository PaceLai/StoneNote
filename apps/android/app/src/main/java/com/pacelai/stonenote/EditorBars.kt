package com.pacelai.stonenote

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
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
private val Highlight = Color(0xFFDCF4EC)
private val Edge = Color(0xFFE1E7EA)
internal val Muted = Color(0xFF5A6976)

internal enum class Glyph(data: String) {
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
internal fun MenuButton(title: String, content: @Composable (() -> Unit) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }) {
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
    val width = LocalConfiguration.current.screenWidthDp
    var clear by remember(pages) { mutableStateOf(false) }
    Surface(color = Color.White, contentColor = Ink) {
        Column {
            Row(Modifier.fillMaxWidth().height(50.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Symbol(Glyph.Pen, Accent, 22)
                if (width >= 780 || !pages.paged && width >= 480) {
                    Text("StoneNote", Modifier.padding(start = 7.dp, end = 18.dp),
                        fontSize = 17.sp, fontWeight = FontWeight.Bold)
                } else Spacer(Modifier.width(8.dp))
                VerticalDivider(Modifier.height(20.dp), color = Edge)
                Spacer(Modifier.width(6.dp))
                FileMenu(model)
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
                if (pages.paged && width >= 630) {
                    PageControls(model, Modifier.weight(1f))
                } else Spacer(Modifier.weight(1f))
                if (width >= (if (pages.paged) 1060 else 650)) {
                    DocumentName(model, Modifier.widthIn(max = 170.dp))
                    VerticalDivider(Modifier.padding(horizontal = 18.dp).height(20.dp), color = Edge)
                }
                if (width >= 630 || !pages.paged && width >= 384) Text("手指书写", fontSize = 14.sp)
                Switch(model.fingerWriting, { model.toggleFingerWriting() },
                    Modifier.padding(start = 6.dp).scale(.82f).semantics { contentDescription = "手指书写开关" },
                    enabled = model.status == null,
                    colors = SwitchDefaults.colors(checkedTrackColor = Accent))
            }
            // Keep SurfaceView dimensions stable across document switches.
            if (width < 630) {
                if (pages.paged) PageControls(model, Modifier.fillMaxWidth().height(48.dp))
                else Row(Modifier.fillMaxWidth().height(48.dp).padding(horizontal = 16.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    DocumentName(model, Modifier.weight(1f))
                    TextButton({ model.paper.open() }, enabled = model.status == null && !model.files.busy) {
                        Text("画布背景", color = Accent)
                    }
                }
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

private enum class Panel { Color, Width, Eraser, Selection }

@Composable
internal fun FloatingTools(model: CanvasModel) {
    var fx by rememberSaveable { mutableFloatStateOf(.5f) }
    var fy by rememberSaveable { mutableFloatStateOf(0f) }
    if (model.status != null) return
    var bar by remember { mutableStateOf(IntSize.Zero) }
    BoxWithConstraints(Modifier.fillMaxSize().padding(10.dp)) {
        val available = maxWidth
        val dx = (constraints.maxWidth - bar.width).coerceAtLeast(0)
        val dy = (constraints.maxHeight - bar.height).coerceAtLeast(0)
        val mainX = (dx * fx).roundToInt()
        val mainY = (dy * fy).roundToInt()
        model.history.box?.let { box ->
            SelectionBar(model, box, constraints.maxWidth, constraints.maxHeight,
                mainX, mainY, bar)
        }
        Surface(
            modifier = Modifier.offset { IntOffset(mainX, mainY) }
                .onSizeChanged { bar = it },
            shape = RoundedCornerShape(20.dp), color = Color.White,
            contentColor = Ink, shadowElevation = 7.dp,
            border = androidx.compose.foundation.BorderStroke(1.dp, Edge),
        ) {
            Row(Modifier.padding(4.dp), verticalAlignment = Alignment.CenterVertically) {
                androidx.compose.foundation.Canvas(Modifier.size(40.dp, 48.dp)
                    .semantics { contentDescription = "拖动工具栏" }
                    .pointerInput(dx, dy) {
                        detectDragGestures { change, delta ->
                            change.consume()
                            if (dx > 0) fx = (fx + delta.x / dx).coerceIn(0f, 1f)
                            if (dy > 0) fy = (fy + delta.y / dy).coerceIn(0f, 1f)
                        }
                    }) {
                    for (i in listOf(-1, 1)) for (j in -1..1) {
                        drawCircle(Muted, 1.65.dp.toPx(), center.copy(
                            x = center.x + i * 3.5.dp.toPx(), y = center.y + j * 7.dp.toPx()))
                    }
                }
                if (available < 530.dp) {
                    // Keep the grip movable and undo reachable on portrait phones.
                    FlowRow(Modifier.widthIn(max = minOf(296.dp, available - 64.dp)),
                        itemVerticalAlignment = Alignment.CenterVertically) {
                        ToolButtons(model, compact = true)
                    }
                } else Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
                    ToolButtons(model)
                }
            }
        }
    }
}

@Composable
private fun Separator() = VerticalDivider(Modifier.padding(horizontal = 4.dp).height(24.dp), color = Edge)

@Composable
private fun Action(label: String, active: Boolean = false, enabled: Boolean = true,
                   onClick: () -> Unit, content: @Composable () -> Unit) {
    IconButton(onClick, enabled = enabled,
        modifier = Modifier.size(48.dp).semantics { contentDescription = label },
        colors = IconButtonDefaults.iconButtonColors(
            containerColor = if (active) Highlight else Color.Transparent,
            contentColor = if (active) Accent else Ink,
            disabledContentColor = Color(0xFFB9C4CB)),
        content = content)
}

@Composable
private fun ToolButtons(model: CanvasModel, compact: Boolean = false) {
    val preset = model.current
    val tool = preset.tool
    val selecting = model.history.selecting
    var panel by remember { mutableStateOf<Panel?>(null) }
    Separator()
    Action("选择对象", selecting, onClick = {
        if (selecting) model.choose(tool) else model.renderer.perform(Edit.Select)
    }) { Symbol(Glyph.Select) }
    Box {
        Action("选择方式", onClick = { panel = Panel.Selection }) { Symbol(Glyph.Down, Muted, 16) }
        DropdownMenu(panel == Panel.Selection, { panel = null }, containerColor = Color.White) {
            val state = model.history
            @Composable fun option(label: String, edit: Edit, checked: Boolean, enabled: Boolean = true) {
                DropdownMenuItem(text = { Text(label) }, enabled = enabled,
                    trailingIcon = { if (checked) Symbol(Glyph.Tick, Accent, 18) },
                    onClick = { model.renderer.perform(edit); panel = null })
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
        }
    }
    Action("压感笔", !selecting && tool == InkTool.Pen, onClick = {
        if (!selecting && tool == InkTool.Pen) panel = Panel.Width else model.choose(InkTool.Pen)
    }) { Symbol(Glyph.Pen) }
    Action("荧光笔", !selecting && tool == InkTool.Highlighter, onClick = {
        if (!selecting && tool == InkTool.Highlighter) panel = Panel.Width else model.choose(InkTool.Highlighter)
    }) { Symbol(Glyph.Marker) }
    Box {
        Action("橡皮", !selecting && tool.eraser, onClick = {
            if (!selecting && tool.eraser) panel = Panel.Eraser else model.choose(model.eraser)
        }) {
            Symbol(Glyph.Erase)
            if (tool == InkTool.AreaEraser) Box(Modifier.offset(12.dp, 10.dp).size(6.dp).background(Accent, CircleShape))
        }
        DropdownMenu(panel == Panel.Eraser, { panel = null }, containerColor = Color.White) {
            for ((mode, name) in listOf(InkTool.StrokeEraser to "整笔擦除", InkTool.AreaEraser to "区域擦除")) {
                DropdownMenuItem(text = { Text(name, color = Ink) },
                    trailingIcon = { if (tool == mode) Symbol(Glyph.Tick, Accent, 18) },
                    onClick = { model.choose(mode); panel = null })
            }
        }
    }
    Separator()
    if (selecting) {
        val state = model.history
        val count = state.selectionCount
        val shape = listOf("点选", "矩形套索", "自由套索")[state.shape]
        val prefix = listOf("", "添加 · ", "减少 · ")[state.operation]
        val filter = listOf("", "仅笔迹", "仅图片", "笔迹和图片", "仅 PDF", "笔迹和 PDF", "图片和 PDF", "")[state.types]
        if (!compact) TextButton(onClick = { panel = Panel.Selection }) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(prefix + shape, color = Accent)
                if (filter.isNotEmpty()) Text(filter, color = Muted, fontSize = 11.sp)
            }
        }
        if (!compact && count > 0) Text("已选 $count" + if (count == 32767) "+" else "", fontSize = 13.sp, color = Muted)
        MenuButton(if (state.selected) "对象" else "选区") { close ->
            DropdownMenuItem(text = { Text("粘贴") }, onClick = { close(); model.files.clip(ClipAction.Paste) })
            if (remember { model.files.clipboard.editable() }) {
                DropdownMenuItem(text = { Text("粘贴为图片") }, onClick = { close(); model.files.clip(ClipAction.Image) })
            }
            if (state.selected) for ((action, label) in listOf(Edit.Raise to "上移一层", Edit.Lower to "下移一层",
                Edit.Rotate to "旋转 90°")) {
                DropdownMenuItem(text = { Text(label) },
                    onClick = { close(); model.renderer.perform(action) })
            }
            DropdownMenuItem(text = { Text(if (state.selected) "删除对象" else "删除所选") },
                enabled = count > 0, onClick = { close(); model.renderer.perform(Edit.DeleteObject) })
            DropdownMenuItem(text = { Text("取消选择") }, enabled = count > 0,
                onClick = { close(); model.renderer.perform(Edit.Deselect) })
        }
    } else PenSettings(model, panel) { panel = it }
    Separator()
    Action("撤销", enabled = model.history.canUndo,
        onClick = { model.renderer.perform(Edit.Undo) }) { Symbol(Glyph.Undo) }
    Action("重做", enabled = model.history.canRedo,
        onClick = { model.renderer.perform(Edit.Redo) }) { Symbol(Glyph.Redo) }
}

@Composable
private fun PenSettings(model: CanvasModel, panel: Panel?, onPanel: (Panel?) -> Unit) {
    val preset = model.current
    val tool = preset.tool
    Box {
        Action("颜色和不透明度", enabled = !tool.eraser, onClick = { onPanel(Panel.Color) }) {
            Box(Modifier.size(23.dp).background(if (tool.eraser) Edge else Color(preset.argb or 0xFF000000.toInt()),
                CircleShape).border(1.dp, Color.Black.copy(alpha = .1f), CircleShape))
        }
        DropdownMenu(panel == Panel.Color, { onPanel(null) }, containerColor = Color.White) {
            Palette(model)
        }
    }
    Box {
        Action("粗细", onClick = { onPanel(Panel.Width) }) {
            val width = (preset.width.toFloat() / if (tool.eraser) 6f else 2f).coerceIn(2f, 14f)
            Box(Modifier.size(25.dp, width.dp).background(Ink, CircleShape))
        }
        DropdownMenu(panel == Panel.Width, { onPanel(null) }, containerColor = Color.White) {
            val title = when (tool) {
                InkTool.Pen -> "最大笔宽"
                InkTool.Highlighter -> "荧光笔宽度"
                else -> "橡皮直径"
            }
            val range = if (tool.eraser) 4f..120f else 1f..32f
            Setting(title, preset.width.toFloat(), range, "dp") {
                model.applyPreset(preset.copy(width = it.roundToInt().toDouble()))
            }
        }
    }
}

@Composable
private fun Setting(label: String, value: Float, range: ClosedFloatingPointRange<Float>,
                    unit: String, changed: (Float) -> Unit) {
    Column(Modifier.width(260.dp).padding(horizontal = 16.dp, vertical = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, color = Ink, fontSize = 14.sp)
            Spacer(Modifier.weight(1f))
            Text(value.toString().removeSuffix(".0") + " $unit", color = Accent, fontSize = 14.sp)
        }
        Slider(value, changed, valueRange = range, colors = SliderDefaults.colors(
            activeTrackColor = Accent, thumbColor = Accent, inactiveTrackColor = Edge))
    }
}

@Composable
private fun Palette(model: CanvasModel) {
    val preset = model.current
    val colors = swatches
    for (line in colors.chunked(5)) {
        Row(Modifier.padding(horizontal = 10.dp)) {
            for (rgb in line) {
                val color = Color(rgb or 0xFF000000.toInt())
                Action("色号 ${rgb.toString(16).padStart(6, '0')}", onClick = {
                    model.applyPreset(preset.copy(argb = (preset.argb and 0xFF000000.toInt()) or rgb))
                }) {
                    Box(Modifier.size(30.dp).background(color, CircleShape), contentAlignment = Alignment.Center) {
                        if (preset.argb and 0xFFFFFF == rgb)
                            Symbol(Glyph.Tick, if (rgb == 0xFFE34D) Ink else Color.White, 19)
                    }
                }
            }
        }
    }
    Setting("不透明度", ((preset.argb ushr 24) * 100f / 255f).roundToInt().toFloat(), 1f..100f, "%") {
        val alpha = (it * 255f / 100f).roundToInt()
        model.applyPreset(preset.copy(argb = (alpha shl 24) or (preset.argb and 0xFFFFFF)))
    }
}

@Composable
private fun SelectionBar(model: CanvasModel, box: com.pacelai.stonenote.runtime.SelectionBox,
                         width: Int, height: Int, mainX: Int, mainY: Int, main: IntSize) {
    if (box.dragging && !box.rotating) return
    val density = androidx.compose.ui.platform.LocalDensity.current.density
    var size by remember { mutableStateOf(IntSize.Zero) }
    fun px(dip: Double) = ((dip - 10) * density).roundToInt()
    if (px(box.right) < 0 || px(box.left) > width || px(box.bottom) < 0 || px(box.top) > height) return
    val x = px((box.left + box.right) / 2).coerceIn(size.width / 2, maxOf(size.width / 2, width - size.width / 2)) - size.width / 2
    val gap = (16 * density).roundToInt()
    val maxY = (height - size.height).coerceAtLeast(0)
    val above = px(box.top) - gap - size.height
    val below = px(box.bottom) + gap
    val y = listOf(above, below, mainY + main.height + gap, mainY - size.height - gap, maxY, 0)
        .firstOrNull { it in 0..maxY && (mainX + main.width <= x || x + size.width <= mainX ||
            it + size.height <= mainY || it >= mainY + main.height) } ?: above.coerceIn(0, maxY)
    Surface(modifier = Modifier.offset { IntOffset(x, y) }.onSizeChanged { size = it },
        color = Color.White, contentColor = Accent, shadowElevation = 6.dp,
        border = androidx.compose.foundation.BorderStroke(1.dp, Edge), shape = RoundedCornerShape(16.dp)) {
        if (box.rotating) {
            Text("${box.angle.roundToInt()}°", Modifier.padding(12.dp))
        } else Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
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

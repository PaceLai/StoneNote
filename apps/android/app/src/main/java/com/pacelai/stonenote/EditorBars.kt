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
                    HorizontalDivider(color = Edge)
                    DropdownMenuItem(text = { Text(if (pages.paged) "清空本页" else "清空画布", color = Color(0xFFAF362E)) },
                        enabled = model.status == null, onClick = { dismiss(); clear = true })
                }
                if (pages.paged) {
                    PageControls(model, Modifier.weight(1f))
                } else Spacer(Modifier.weight(1f))
                if (width >= (if (pages.paged) 1060 else 650)) {
                    DocumentName(model, Modifier.widthIn(max = 170.dp))
                    VerticalDivider(Modifier.padding(horizontal = 18.dp).height(20.dp), color = Edge)
                }
                if (width >= 630 || !pages.paged) Text("手指书写", fontSize = 14.sp)
                Switch(model.fingerWriting, { model.toggleFingerWriting() },
                    Modifier.padding(start = 6.dp).scale(.82f).semantics { contentDescription = "手指书写开关" },
                    enabled = model.status == null,
                    colors = SwitchDefaults.colors(checkedTrackColor = Accent))
            }
            HorizontalDivider(color = Edge)
        }
    }
    if (clear) AlertDialog(
        onDismissRequest = { clear = false },
        title = { Text(if (pages.paged) "清空第 ${pages.number} 页？" else "清空画布？") },
        text = { Text(if (pages.paged) "只移除本页的笔迹，保留纸张。可以撤销此操作。"
            else "将移除整张画布上的所有笔迹。可以撤销此操作。") },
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

private enum class Panel { Color, Width, Eraser }

@Composable
internal fun FloatingTools(model: CanvasModel) {
    var fx by rememberSaveable { mutableFloatStateOf(.5f) }
    var fy by rememberSaveable { mutableFloatStateOf(0f) }
    if (model.status != null) return
    var bar by remember { mutableStateOf(IntSize.Zero) }
    BoxWithConstraints(Modifier.fillMaxSize().padding(10.dp)) {
        val dx = (constraints.maxWidth - bar.width).coerceAtLeast(0)
        val dy = (constraints.maxHeight - bar.height).coerceAtLeast(0)
        Surface(
            modifier = Modifier.offset { IntOffset((dx * fx).roundToInt(), (dy * fy).roundToInt()) }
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
                Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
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
private fun ToolButtons(model: CanvasModel) {
    val preset = model.current
    val tool = preset.tool
    var panel by remember { mutableStateOf<Panel?>(null) }
    Separator()
    Action("压感笔", tool == InkTool.Pen, onClick = {
        if (tool == InkTool.Pen) panel = Panel.Width else model.choose(InkTool.Pen)
    }) { Symbol(Glyph.Pen) }
    Action("荧光笔", tool == InkTool.Highlighter, onClick = {
        if (tool == InkTool.Highlighter) panel = Panel.Width else model.choose(InkTool.Highlighter)
    }) { Symbol(Glyph.Marker) }
    Box {
        Action("橡皮", tool.eraser, onClick = {
            if (tool.eraser) panel = Panel.Eraser else model.choose(model.eraser)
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
    Box {
        Action("颜色和不透明度", enabled = !tool.eraser, onClick = { panel = Panel.Color }) {
            Box(Modifier.size(23.dp).background(if (tool.eraser) Edge else Color(preset.argb or 0xFF000000.toInt()),
                CircleShape).border(1.dp, Color.Black.copy(alpha = .1f), CircleShape))
        }
        DropdownMenu(panel == Panel.Color, { panel = null }, containerColor = Color.White) {
            Palette(model)
        }
    }
    Box {
        Action("粗细", onClick = { panel = Panel.Width }) {
            val width = (preset.width.toFloat() / if (tool.eraser) 6f else 2f).coerceIn(2f, 14f)
            Box(Modifier.size(25.dp, width.dp).background(Ink, CircleShape))
        }
        DropdownMenu(panel == Panel.Width, { panel = null }, containerColor = Color.White) {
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
    Separator()
    Action("撤销", enabled = model.history.canUndo,
        onClick = { model.renderer.perform(Edit.Undo) }) { Symbol(Glyph.Undo) }
    Action("重做", enabled = model.history.canRedo,
        onClick = { model.renderer.perform(Edit.Redo) }) { Symbol(Glyph.Redo) }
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
    val colors = listOf(0x171C24, 0x586A7B, 0xC43A3A, 0xE77C19, 0xFFE34D,
        0x129060, 0x009CA9, 0x285DD5, 0x8748CC, 0xF05C9B)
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

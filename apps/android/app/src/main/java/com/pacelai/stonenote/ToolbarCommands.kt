package com.pacelai.stonenote

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.pacelai.stonenote.runtime.Edit
import com.pacelai.stonenote.runtime.InkTool
import com.pacelai.stonenote.runtime.PageAction
import kotlin.math.roundToInt

internal data class Slot(val item: BarItem, val index: Int = 0) {
    val length get() = if (item == BarItem.Divider) 9 else 48
}

internal fun BarLayout.slots(fixedBar: Boolean): List<Slot> =
    (if (fixedBar) fixed else free).flatMap { item ->
        List(when (item) {
            BarItem.Colors -> colorCount
            BarItem.Widths -> 3
            else -> 1
        }) { Slot(item, it) }
    }

// Keep a full touch target for each visible command. Hidden presets retain their indices.
internal fun List<Slot>.visibleCount(available: Int): Int {
    if (sumOf { it.length } <= available) return size
    var room = available - 48
    var count = 0
    for (slot in this) {
        room -= slot.length
        if (room < 0) break
        count++
    }
    while (count > 0 && this[count - 1].item == BarItem.Divider) count--
    return count
}

@Composable
internal fun FixedTools(model: CanvasModel) {
    BoxWithConstraints(Modifier.fillMaxWidth().height(48.dp).background(Color(0xFFF8FAFA))
        .padding(horizontal = 4.dp).testTag("fixed")) {
        val slots = model.bars.layout.slots(true)
        Row(verticalAlignment = Alignment.CenterVertically) {
            CommandStrip(model, slots, this@BoxWithConstraints.maxWidth.value.toInt(), false)
        }
    }
}

@Composable
internal fun CommandStrip(model: CanvasModel, slots: List<Slot>, length: Int, vertical: Boolean) {
    val count = slots.visibleCount(length)
    slots.take(count).forEach { CommandButton(model, it, vertical) }
    if (count == slots.size) return
    var more by remember(slots, count) { mutableStateOf(false) }
    Box {
        Action("更多工具", onClick = { more = true }) { Symbol(Glyph.More) }
        DropdownMenu(more, { more = false }, containerColor = Color.White) {
            for (group in slots.drop(count).filter { it.item != BarItem.Divider }.groupBy { it.item }.values) {
                Row(Modifier.padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (group.size == 1 && group.first().item !in listOf(BarItem.Colors, BarItem.Widths)) {
                        CommandButton(model, group.first(), withLabel = true) { more = false }
                    } else {
                        Column {
                            Text(group.first().item.label, Modifier.padding(start = 10.dp), fontSize = 13.sp, color = Muted)
                            for (line in group.chunked(4)) Row {
                                for (slot in line) CommandButton(model, slot) { more = false }
                            }
                        }
                    }
                }
            }
        }
    }
}

internal fun CanvasModel.activeItem() = if (history.selecting) BarItem.Select else when (current.tool) {
    InkTool.Pen -> BarItem.Pen
    InkTool.Highlighter -> BarItem.Marker
    else -> BarItem.Eraser
}

@Composable
internal fun CommandButton(model: CanvasModel, slot: Slot, vertical: Boolean = false,
                           withLabel: Boolean = false, done: () -> Unit = {}) {
    val item = slot.item
    if (item == BarItem.Divider) {
        val size = if (vertical) Modifier.size(23.dp, 9.dp).padding(vertical = 4.dp)
            else Modifier.size(9.dp, 23.dp).padding(horizontal = 4.dp)
        Box(size.background(Edge))
        return
    }
    if (item == BarItem.Colors || item == BarItem.Widths) {
        PresetButton(model, slot, done)
        return
    }
    val file = LocalFileActions.current
    val state = model.history
    val pages = model.pages
    val selected = state.selectionCount > 0
    val active = item == model.activeItem()
    val enabled = model.status == null && when (item) {
        BarItem.Undo -> state.canUndo
        BarItem.Redo -> state.canRedo
        BarItem.Cut, BarItem.Copy -> selected && !model.files.busy
        BarItem.Paste -> !model.files.busy
        BarItem.Width -> !selected
        BarItem.Palette -> !selected || state.box?.ink == true
        BarItem.AddPage, BarItem.FitPage, BarItem.FitWidth -> pages.paged
        BarItem.Open, BarItem.Save -> file.enabled
        BarItem.Insert -> file.enabled && pages.layout != 0L
        BarItem.Paper -> !model.files.busy
        else -> true
    }
    val tool = when (item) {
        BarItem.Pen -> InkTool.Pen
        BarItem.Marker -> InkTool.Highlighter
        BarItem.Eraser -> model.eraser
        else -> null
    }
    var panel by remember(slot) { mutableStateOf(false) }
    val options = item == BarItem.Select || tool != null
    fun showOptions() {
        if (tool != null && !active) model.choose(tool)
        panel = true
    }
    fun run() {
        when {
            active && options -> return showOptions()
            tool != null -> model.choose(tool)
            else -> when (item) {
                BarItem.Select -> model.renderer.perform(Edit.Select)
                BarItem.SelectionOptions, BarItem.Width, BarItem.Palette -> return showOptions()
                BarItem.Undo -> model.renderer.perform(Edit.Undo)
                BarItem.Redo -> model.renderer.perform(Edit.Redo)
                BarItem.Copy -> model.files.clip(ClipAction.Copy)
                BarItem.Cut -> model.files.clip(ClipAction.Cut)
                BarItem.Paste -> model.files.clip(ClipAction.Paste)
                BarItem.Open -> file.open()
                BarItem.Save -> file.save()
                BarItem.Insert -> file.insert()
                BarItem.Paper -> model.paper.open()
                BarItem.AddPage -> model.renderer.page(PageAction.Add, pages)
                BarItem.FitWidth -> model.renderer.page(PageAction.FitWidth, pages)
                BarItem.FitPage -> model.renderer.page(PageAction.FitWhole, pages)
                else -> return
            }
        }
        done()
    }
    Box {
        if (withLabel) {
            DropdownMenuItem(text = { Text(item.label) }, onClick = ::run, enabled = enabled,
                leadingIcon = { CommandIcon(model, item) })
        } else {
            Action(item.label, active, enabled, if (options) "工具选项" else null,
                if (options) ::showOptions else null, ::run) { CommandIcon(model, item) }
        }
        if (panel) DropdownMenu(true, { panel = false }, containerColor = Color.White) {
            when (item) {
                BarItem.Select, BarItem.SelectionOptions -> SelectionOptions(model) { panel = false; done() }
                BarItem.Eraser -> {
                    for ((mode, name) in listOf(InkTool.StrokeEraser to "整笔擦除", InkTool.AreaEraser to "区域擦除")) {
                        DropdownMenuItem(text = { Text(name, color = Ink) },
                            trailingIcon = { if (model.eraser == mode) Symbol(Glyph.Tick, Accent, 18) },
                            onClick = { model.choose(mode); panel = false; done() })
                    }
                    WidthSetting(model)
                }
                BarItem.Palette -> Palette(model)
                BarItem.Width -> WidthSetting(model)
                BarItem.Pen, BarItem.Marker -> {
                    WidthSetting(model)
                    Palette(model)
                }
                else -> Unit
            }
        }
    }
}

@Composable
private fun CommandIcon(model: CanvasModel, item: BarItem) {
    when (item) {
        BarItem.Palette -> Box {
            Symbol(Glyph.Palette)
            Box(Modifier.offset(15.dp, 15.dp).size(10.dp).background(
                Color(model.writingPreset.argb or 0xff000000.toInt()), CircleShape).border(1.dp, Edge, CircleShape))
        }
        BarItem.Width -> {
            val scale = if (model.current.tool.eraser) 6f else 2f
            val width = (model.current.width.toFloat() / scale).coerceIn(2f, 14f)
            Box(Modifier.size(25.dp, width.dp).background(LocalContentColor.current, CircleShape))
        }
        BarItem.Eraser -> Box {
            Symbol(Glyph.Erase)
            if (model.eraser == InkTool.AreaEraser)
                Box(Modifier.offset(18.dp, 15.dp).size(6.dp).background(Accent, CircleShape))
        }
        else -> Symbol(when (item) {
            BarItem.Pen -> Glyph.Pen
            BarItem.Marker -> Glyph.Marker
            BarItem.Select -> Glyph.Select
            BarItem.SelectionOptions -> Glyph.Down
            BarItem.Undo -> Glyph.Undo
            BarItem.Redo -> Glyph.Redo
            BarItem.Copy -> Glyph.Copy
            BarItem.Cut -> Glyph.Cut
            BarItem.Paste -> Glyph.Paste
            BarItem.Open -> Glyph.Open
            BarItem.Save -> Glyph.Save
            BarItem.Insert -> Glyph.Insert
            BarItem.Paper -> Glyph.Paper
            BarItem.AddPage -> Glyph.Add
            BarItem.FitWidth -> Glyph.FitWidth
            BarItem.FitPage -> Glyph.FitPage
            else -> error("Not an icon")
        }, size = if (item == BarItem.SelectionOptions) 16 else 22)
    }
}

@Composable
private fun PresetButton(model: CanvasModel, slot: Slot, done: () -> Unit) {
    val bars = model.bars
    val color = slot.item == BarItem.Colors
    val preset = if (color) model.writingPreset else model.current
    val i = slot.index
    val selected = model.history.selectionCount > 0
    val enabled = model.status == null && (!selected || color && model.history.box?.ink == true)
    val rgb = if (color) bars.colors(preset.tool)[i] else 0
    val width = if (color) 0.0 else bars.widths(preset.tool)[i]
    val label = if (color) "快捷色 ${i + 1} #${rgb.toString(16).padStart(6, '0')}"
        else (if (preset.tool.eraser) "橡皮直径" else "笔宽") + " $width"
    val current = !selected && if (color) preset.argb and 0xffffff == rgb else preset.width == width
    val pin = if (color) "替换为当前墨色" else "替换为当前粗细"
    var confirm by remember(preset.tool) { mutableStateOf(false) }
    Box {
        Action(label, current, enabled, pin, if (selected) null else ({ confirm = true }), {
            if (color) model.useColor(rgb)
            else if (preset.tool == InkTool.Pen) {
                // Like Windows, quick widths scale the entire pressure range.
                val min = (10 * width * preset.minWidth / preset.width).roundToInt() / 10.0
                model.applyPreset(preset.copy(width = width, minWidth = min.coerceIn(0.1, width)))
            } else model.applyPreset(preset.copy(width = width))
            done()
        }) {
            val size = if (color) 20 else 5 + 4 * i
            val tint = if (color) Color(rgb or 0xff000000.toInt()) else Ink
            Box(Modifier.size(30.dp).then(if (current) Modifier.border(1.dp, Accent, CircleShape) else Modifier),
                contentAlignment = Alignment.Center) {
                Box(Modifier.size(size.dp).background(tint.copy(alpha = if (enabled) 1f else .35f), CircleShape)
                    .then(if (color) Modifier.border(1.dp, Ink.copy(alpha = .12f), CircleShape) else Modifier))
            }
        }
        DropdownMenu(confirm, { confirm = false }, containerColor = Color.White) {
            DropdownMenuItem(text = { Text(pin) }, onClick = {
                if (color) bars.pinColor(preset.tool, i, preset.argb) else bars.pinWidth(preset.tool, i, preset.width)
                confirm = false
                done()
            })
        }
    }
}

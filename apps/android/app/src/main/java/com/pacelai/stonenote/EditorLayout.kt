package com.pacelai.stonenote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import kotlin.math.roundToInt

private val thickness = 56.dp

private fun BarLayout.inset(edge: Dock) = if (showFree && dock == edge) thickness else 0.dp

@Composable
internal fun EditorLayout(model: CanvasModel, modifier: Modifier, canvas: @Composable BoxScope.() -> Unit) {
    val layout = model.bars.layout
    val preview = model.paper.visible
    Column(modifier) {
        if (preview) PaperPreviewHeader(model.paper, layout.showFixed) else DocumentBar(model)
        Box(Modifier.fillMaxSize().background(Color.White)) {
            // Only committed docking changes the native viewport. Input and selection coordinates
            // both start at the actual SurfaceView origin, even when only the dock side changes.
            Box(Modifier.fillMaxSize().absolutePadding(
                left = layout.inset(Dock.Left), right = layout.inset(Dock.Right),
                top = layout.inset(Dock.Top), bottom = layout.inset(Dock.Bottom))) {
                canvas()
                if (!preview && model.status == null && (!layout.showFree || layout.dock != Dock.Free)) {
                    SelectionOverlay(model)
                }
            }
            if (!preview && model.status == null && layout.showFree) FloatingTools(model)
        }
    }
}

@Composable
private fun SelectionOverlay(model: CanvasModel, origin: IntOffset = IntOffset.Zero, size: IntSize = IntSize.Zero) {
    val box = model.history.box ?: return
    BoxWithConstraints(Modifier.fillMaxSize().padding(10.dp)) {
        val margin = with(LocalDensity.current) { 10.dp.roundToPx() }
        SelectionBar(model, box, constraints.maxWidth, constraints.maxHeight,
            origin.x - margin, origin.y - margin, size)
    }
}

private fun nearest(point: Offset, bounds: IntSize, distance: Float): Dock {
    val edges = listOf(Dock.Left to point.x, Dock.Right to bounds.width - point.x,
        Dock.Top to point.y, Dock.Bottom to bounds.height - point.y)
    return edges.minBy { it.second }.takeIf { it.second < distance }?.first ?: Dock.Free
}

private data class Drag(val origin: Offset, val grab: Offset, val dock: Dock = Dock.Free)

@Composable
private fun FloatingTools(model: CanvasModel) {
    val bars = model.bars
    val layout = bars.layout
    val vertical = layout.vertical
    val focused = LocalWindowInfo.current.isWindowFocused
    var menu by remember { mutableStateOf(false) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val bounds = IntSize(constraints.maxWidth, constraints.maxHeight)
        val margin = if (maxWidth < 390.dp) 4.dp else 10.dp
        val inset = with(LocalDensity.current) { margin.roundToPx() }
        val extent = (if (vertical) maxHeight else maxWidth) - margin * 2
        var size by remember { mutableStateOf(IntSize.Zero) }
        var drag by remember(layout, bounds, focused) { mutableStateOf<Drag?>(null) }
        val roomX = (bounds.width - size.width - inset * 2).coerceAtLeast(0)
        val roomY = (bounds.height - size.height - inset * 2).coerceAtLeast(0)
        val defaultY = if (maxWidth >= 600.dp && LocalConfiguration.current.smallestScreenWidthDp >= 600) 0f else 1f
        val x = when (layout.dock) {
            Dock.Left -> 0
            Dock.Right -> bounds.width - size.width
            else -> inset + (roomX * layout.x).roundToInt()
        }
        val y = when (layout.dock) {
            Dock.Top -> 0
            Dock.Bottom -> bounds.height - size.height
            else -> inset + (roomY * (layout.y ?: defaultY)).roundToInt()
        }
        val origin = drag?.origin?.round()?.let { raw ->
            IntOffset(raw.x.coerceIn(0, (bounds.width - size.width).coerceAtLeast(0)),
                raw.y.coerceIn(0, (bounds.height - size.height).coerceAtLeast(0)))
        } ?: IntOffset(x, y)
        if (layout.dock == Dock.Free) SelectionOverlay(model, origin, size)
        drag?.let { DockPreview(it.dock) }
        val limit = if (vertical) Modifier.heightIn(max = extent) else Modifier.widthIn(max = extent)
        Surface(Modifier.absoluteOffset { origin }.then(limit).onSizeChanged { size = it }.testTag("free"),
            shape = RoundedCornerShape(18.dp), color = Color.White, contentColor = Ink,
            border = BorderStroke(1.dp, Edge), shadowElevation = 5.dp) {
            @Composable fun tools() {
                Box {
                    fun fold() = bars.update(layout.copy(folded = !layout.folded))
                    Canvas(Modifier.size(48.dp).semantics {
                        contentDescription = "拖动工具栏"
                        onClick("布局选项") { menu = true; true }
                        onLongClick("布局选项") { menu = true; true }
                    }.pointerInput(layout) {
                        detectTapGestures(onTap = { menu = true }, onDoubleTap = { fold() },
                            onLongPress = { menu = true })
                    }.pointerInput(layout, bounds, size, focused) {
                        if (layout.locked || !focused) return@pointerInput
                        val snap = 24.dp.toPx()
                        detectDragGestures(
                            onDragStart = { down, trigger, overslop ->
                                val grab = down.position + Offset(4.dp.toPx(), 4.dp.toPx())
                                val start = Offset(x.toFloat(), y.toFloat())
                                // The first delta only includes motion beyond touch slop.
                                drag = Drag(start + (trigger.position - down.position) - overslop, grab)
                            },
                            shouldAwaitTouchSlop = { true },
                            orientationLock = null,
                            onDragCancel = { drag = null },
                            onDragEnd = {
                                drag?.let { d ->
                                    val fx = if (roomX == 0) layout.x else ((d.origin.x - inset) / roomX).coerceIn(0f, 1f)
                                    val fy = if (roomY == 0) layout.y else ((d.origin.y - inset) / roomY).coerceIn(0f, 1f)
                                    bars.update(layout.copy(dock = d.dock, x = fx, y = fy))
                                }
                                drag = null
                            }
                        ) { change, delta ->
                            change.consume()
                            val d = drag ?: return@detectDragGestures
                            val raw = d.origin + delta
                            // Clamp only the preview. When the pointer comes back from an edge
                            // it must still be holding the same point on the grip.
                            drag = Drag(raw, d.grab, nearest(raw + d.grab, bounds, snap))
                        }
                    }) {
                        for (i in listOf(-1, 1)) for (j in -1..1) {
                            val point = Offset(i * 3.5.dp.toPx(), j * 7.dp.toPx())
                            drawCircle(if (layout.locked) Accent else Muted, 1.8.dp.toPx(),
                                center + if (vertical) Offset(point.y, point.x) else point)
                        }
                    }
                    LayoutOptions(bars, menu) { menu = false }
                }
                if (layout.folded) CommandButton(model, Slot(model.activeItem()))
                else {
                    val available = (extent - thickness).value.toInt()
                    val slots = layout.slots(false)
                    // Narrow phones still fit pen, eraser, three colours and overflow without separators.
                    val compact = if (available < 6 * 48 + 9) slots.filter { it.item != BarItem.Divider } else slots
                    CommandStrip(model, compact, available, vertical)
                }
            }
            if (vertical) Column(Modifier.padding(4.dp), horizontalAlignment = Alignment.CenterHorizontally) { tools() }
            else Row(Modifier.padding(4.dp), verticalAlignment = Alignment.CenterVertically) { tools() }
        }
    }
}

@Composable
private fun BoxScope.DockPreview(edge: Dock) {
    val side = when (edge) {
        Dock.Free -> return
        Dock.Left -> AbsoluteAlignment.CenterLeft
        Dock.Right -> AbsoluteAlignment.CenterRight
        Dock.Top -> Alignment.TopCenter
        Dock.Bottom -> Alignment.BottomCenter
    }
    val size = if (edge == Dock.Left || edge == Dock.Right) Modifier.fillMaxHeight().width(thickness)
        else Modifier.fillMaxWidth().height(thickness)
    Box(size.align(side).background(Accent.copy(alpha = .18f)))
}

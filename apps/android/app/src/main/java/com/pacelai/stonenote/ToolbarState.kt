package com.pacelai.stonenote

import android.content.Context
import com.pacelai.stonenote.BarItem.*
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.pacelai.stonenote.runtime.InkTool

internal enum class BarItem(val label: String) {
    Undo("撤销"), Redo("重做"), Pen("压感笔"), Marker("荧光笔"), Eraser("橡皮"),
    Select("选择对象"), SelectionOptions("选择方式"), Palette("颜色和不透明度"), Width("粗细"),
    Colors("快捷色"), Widths("三档粗细"), Copy("复制"), Cut("剪切"), Paste("粘贴"),
    Open("打开"), Save("保存"), Insert("插入图片或 PDF"), Paper("纸张样式"),
    AddPage("新增页"), FitWidth("适应页宽"), FitPage("整页"), Divider("分隔线")
}

internal enum class Dock(val label: String) {
    Free("悬浮"), Left("贴靠左侧"), Right("贴靠右侧"), Top("贴靠顶部"), Bottom("贴靠底部")
}

internal val defaultFixed = listOf(Undo, Redo, Divider, Pen, Marker, Eraser, Select, SelectionOptions, Palette,
        Width, Divider, Copy, Cut, Paste, Divider, Insert, Paper)
internal val defaultFree = listOf(Pen, Eraser, Divider, Colors, Divider, Widths, Palette)

internal data class BarLayout(
    val fixed: List<BarItem> = defaultFixed,
    val free: List<BarItem> = defaultFree,
    val showFixed: Boolean = true,
    val showFree: Boolean = true,
    val dock: Dock = Dock.Free,
    val upright: Boolean = false,
    val locked: Boolean = false,
    val folded: Boolean = false,
    val x: Float = .5f,
    // null follows the available window until the first drag.
    val y: Float? = null,
    val colorCount: Int = 6,
) {
    val vertical get() = when (dock) {
        Dock.Left, Dock.Right -> true
        Dock.Top, Dock.Bottom -> false
        Dock.Free -> upright
    }
}

private fun items(raw: String?, fallback: List<BarItem>): List<BarItem> {
    val seen = mutableSetOf<BarItem>()
    return raw?.split(',')?.mapNotNull { id -> BarItem.entries.find { it.name == id } }
        ?.filter { it == BarItem.Divider || seen.add(it) }
        ?.takeIf { seen.isNotEmpty() } ?: fallback
}

internal data class PressureFilter(val enabled: Boolean, val perMille: Int, val remap: Boolean)

internal class ToolbarState(context: Context) {
    private val prefs = context.getSharedPreferences("toolbars-v1", Context.MODE_PRIVATE)
    var filter by mutableStateOf(with(prefs) {
        PressureFilter(getBoolean("filterPressure", false),
            getInt("deadZone", 150).coerceIn(0, 500), getBoolean("remapPressure", true))
    })
        private set

    fun saveFilter(next: PressureFilter) {
        filter = next
        prefs.edit().putBoolean("filterPressure", next.enabled).putInt("deadZone", next.perMille)
            .putBoolean("remapPressure", next.remap).apply()
    }

    var layout by mutableStateOf(with(prefs) {
        BarLayout(
            fixed = items(getString("fixed", null), defaultFixed),
            free = items(getString("free", null), defaultFree),
            showFixed = getBoolean("showFixed", true), showFree = getBoolean("showFree", true),
            dock = Dock.entries.find { it.name == getString("dock", null) } ?: Dock.Free,
            upright = getBoolean("upright", false), locked = getBoolean("locked", false),
            folded = getBoolean("folded", false), x = getFloat("x", .5f).coerceIn(0f, 1f),
            y = getFloat("y", -1f).takeIf { it in 0f..1f },
            colorCount = getInt("count", 6).coerceIn(3, 6)
        )
    })
        private set

    fun update(next: BarLayout) {
        layout = next
        prefs.edit().putString("fixed", next.fixed.joinToString(",") { it.name })
            .putString("free", next.free.joinToString(",") { it.name })
            .putBoolean("showFixed", next.showFixed).putBoolean("showFree", next.showFree)
            .putBoolean("upright", next.upright).putBoolean("locked", next.locked)
            .putBoolean("folded", next.folded).putString("dock", next.dock.name)
            .putFloat("x", next.x).putFloat("y", next.y ?: -1f).putInt("count", next.colorCount)
            .apply()
    }

    private var colors by mutableStateOf(mapOf(
        InkTool.Pen to listOf(0x171C24, 0xD53442, 0x235AD6, 0x008461, 0xEB761D, 0x774ACB),
        InkTool.Highlighter to listOf(0xFFE000, 0x85E465, 0xFF87B3, 0xFFAB45, 0x67CDF8, 0xBC90ED)
    ).mapValues { (tool, values) ->
        values.mapIndexed { i, rgb -> prefs.getInt("color-$tool-$i", rgb) and 0xffffff }
    })
    private var widths by mutableStateOf(InkTool.entries.associateWith { tool ->
        val defaults = when (tool) {
            InkTool.Pen -> listOf(3.0, 6.0, 12.6)
            InkTool.Highlighter -> listOf(8.0, 16.0, 24.0)
            else -> listOf(10.0, 20.0, 40.0)
        }
        defaults.mapIndexed { i, width ->
            prefs.getString("width-$tool-$i", null)?.toDoubleOrNull()
                ?.takeIf {
                    when (tool) {
                        InkTool.Pen -> it in 0.1..32.0
                        InkTool.Highlighter -> it in 1.0..32.0
                        else -> it in 4.0..128.0
                    }
                } ?: width
        }
    })

    fun colors(tool: InkTool) = colors.getValue(tool).take(layout.colorCount)
    fun widths(tool: InkTool) = widths.getValue(tool)

    fun pinColor(tool: InkTool, index: Int, argb: Int) {
        val rgb = argb and 0xffffff
        colors = colors + (tool to colors.getValue(tool).toMutableList().apply { set(index, rgb) })
        prefs.edit().putInt("color-$tool-$index", rgb).apply()
    }

    fun pinWidth(tool: InkTool, index: Int, width: Double) {
        widths = widths + (tool to widths(tool).toMutableList().apply { set(index, width) })
        prefs.edit().putString("width-$tool-$index", width.toString()).apply()
    }
}

package com.pacelai.stonenote.runtime

/** Stable JNI codes, see NativeInk_edit. Width is in logical canvas units. */
enum class InkTool(internal val code: Int) {
    Pen(0), Highlighter(1), StrokeEraser(2), AreaEraser(3);
    val eraser get() = this == StrokeEraser || this == AreaEraser
}

/** The pressure pen uses both endpoints. Other tools only use width. */
data class InkPreset(val tool: InkTool, val argb: Int, val width: Double, val minWidth: Double = 0.6)
enum class Edit(internal val code: Int) { Undo(4), Redo(5), Clear(6), Select(30), Raise(31), Lower(32), Rotate(33), DeleteObject(34),
    Pick(35), Rectangle(36), Lasso(37), Replace(38), Add(39), Subtract(40),
    FilterInk(41), FilterImage(42), FilterPdf(43), Deselect(44),
    Group(45), Ungroup(46), Recolor(47), Opacity(48), ScaleWidth(49), SetWidth(50), ToggleWidth(51), ToggleSnap(52) }

data class SelectionBox(val left: Double, val top: Double, val right: Double, val bottom: Double,
                        val flags: Int, val angle: Double) {
    val ink get() = flags and 1 != 0
    val canGroup get() = flags and 2 != 0
    val canUngroup get() = flags and 4 != 0
    val scaleWidth get() = flags and 8 != 0
    val snap get() = flags and 16 != 0
    val dragging get() = flags and 32 != 0
    val rotating get() = flags and 64 != 0
}

data class History(val canUndo: Boolean = false, val canRedo: Boolean = false, val dirty: Int = 0,
                   val selecting: Boolean = false, val selected: Boolean = false,
                   val selectionOptions: Int = 7 shl 4, val box: SelectionBox? = null) {
    val shape get() = selectionOptions and 3
    val operation get() = selectionOptions shr 2 and 3
    val types get() = selectionOptions shr 4 and 7
    val selectionCount get() = selectionOptions shr 7
    fun modified(paged: Boolean) = dirty and (if (paged) 2 else 1) != 0
}

/** Index and destination are zero-based in the engine and one-based on screen. */
data class PageInfo(
    val layout: Long = 0,
    val index: Int = 0,
    val count: Int = 0,
    val widthMm: Double = 0.0,
    val heightMm: Double = 0.0,
) {
    val paged get() = count > 0
    val number get() = index + 1
}

enum class PageAction(internal val code: Int) {
    SwitchCanvas(15), Jump(16), InsertBefore(17), Delete(18), Move(19),
    Resize(20), FitWidth(21), FitWhole(22), InsertAfter(23), Add(24), ClearPage(25)
}

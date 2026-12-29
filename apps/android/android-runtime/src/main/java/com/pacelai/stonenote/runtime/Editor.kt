package com.pacelai.stonenote.runtime

/** Stable JNI codes, see NativeInk_edit. Width is in logical canvas units. */
enum class InkTool(internal val code: Int) {
    Pen(0), Highlighter(1), StrokeEraser(2), AreaEraser(3);
    val eraser get() = this == StrokeEraser || this == AreaEraser
}

data class InkPreset(val tool: InkTool, val argb: Int, val width: Double)
enum class Edit(internal val code: Int) { Undo(4), Redo(5), Clear(6) }
data class History(val canUndo: Boolean = false, val canRedo: Boolean = false, val dirty: Int = 0) {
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

package com.pacelai.stonenote

import android.app.Application
import android.hardware.input.InputManager
import android.os.Bundle
import android.view.MotionEvent
import android.view.KeyEvent
import android.view.GestureDetector
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.platform.LocalDensity
import android.view.SurfaceView
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.ViewModelProvider
import com.pacelai.stonenote.runtime.PenRenderer
import com.pacelai.stonenote.runtime.History
import com.pacelai.stonenote.runtime.Edit
import com.pacelai.stonenote.runtime.PageInfo
import com.pacelai.stonenote.runtime.InkPreset
import com.pacelai.stonenote.runtime.InkTool
import com.pacelai.stonenote.ui.theme.StoneNoteTheme

// The session follows the editor across Activity recreation. The SurfaceView
// is released with its composition, so the model never owns an old Activity.
class CanvasModel(app: Application) : AndroidViewModel(app) {
    var status by mutableStateOf<String?>("正在加载画布…")
        private set
    var history by mutableStateOf(History())
        private set
    var pages by mutableStateOf(PageInfo())
        private set
    val renderer = PenRenderer(::updateStatus, { pages = it }) { history = it }
    internal val paper = PaperEditor(app,renderer)
    internal val files = DocumentController(app, renderer.documents) { pages.layout }
    init {
        renderer.mediaWarning = { files.message = "部分图片或 PDF 未能完整显示。请检查文件或缩小视图。" }
    }
    internal val bars = ToolbarState(app)
    private val presets = listOf(
        InkPreset(InkTool.Pen, 0xFF171C24.toInt(), 12.6),
        InkPreset(InkTool.Highlighter, 0x80FFE34D.toInt(), 18.0),
        InkPreset(InkTool.StrokeEraser, 0, 24.0),
        InkPreset(InkTool.AreaEraser, 0, 24.0),
    ).associateBy { it.tool }.toMutableMap()
    var current by mutableStateOf(presets.getValue(InkTool.Pen))
        private set
    var writingPreset by mutableStateOf(current)
        private set

    fun useColor(rgb: Int) {
        if (history.selectionCount > 0) {
            if (history.box?.ink == true) renderer.perform(Edit.Recolor, rgb.toDouble())
            return
        }
        val pen = writingPreset
        applyPreset(pen.copy(argb = (pen.argb and 0xff000000.toInt()) or rgb))
    }

    var eraser by mutableStateOf(InkTool.StrokeEraser)
        private set
    var fingerWriting by mutableStateOf(false)
        private set

    fun whitePen() = applyPreset(presets.getValue(InkTool.Pen).copy(argb = -1))

    fun choose(tool: InkTool) = applyPreset(presets.getValue(tool))

    fun applyPreset(preset: InkPreset) {
        if (!renderer.ready) return
        presets[preset.tool] = preset
        if (preset.tool.eraser) eraser = preset.tool else writingPreset = preset
        current = preset
        renderer.select(preset)
    }

    fun toggleFingerWriting() {
        if (!renderer.ready) return
        fingerWriting = !fingerWriting
        renderer.fingerWriting(fingerWriting)
    }

    internal fun setFilter(value: PressureFilter) {
        bars.saveFilter(value)
        applyFilter()
    }

    private fun applyFilter() {
        val filter = bars.filter
        renderer.pressureFilter(if (filter.enabled) filter.perMille else 0, filter.remap)
    }

    private fun updateStatus() {
        if (renderer.ready) applyFilter()
        status = renderer.error?.let { "画布加载失败\n$it" }
            ?: if (renderer.ready) null else "正在加载画布…"
    }

    override fun onCleared() = files.close(renderer::shutdown)
}

class MainActivity : ComponentActivity() {
    internal val editor by lazy { ViewModelProvider(this)[CanvasModel::class.java] }
    private val input by lazy { getSystemService(InputManager::class.java)!! }

    override fun onResume() {
        super.onResume()
        input.registerInputDeviceListener(editor.renderer, null)
    }

    override fun onPause() {
        editor.renderer.cancelInput()
        editor.files.flush()
        input.unregisterInputDeviceListener(editor.renderer)
        super.onPause()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) editor.renderer.cancelInput()
    }

    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean {
        if (!editor.paper.visible && event.isCtrlPressed && !event.isAltPressed && !event.isMetaPressed &&
            currentFocus !is android.widget.EditText && editor.renderer.ready) {
            val action = when (keyCode) {
                KeyEvent.KEYCODE_C -> ClipAction.Copy
                KeyEvent.KEYCODE_X -> ClipAction.Cut
                KeyEvent.KEYCODE_V -> if (event.isShiftPressed) ClipAction.Image else ClipAction.Paste
                else -> return super.onKeyShortcut(keyCode, event)
            }
            if (event.repeatCount == 0) editor.files.clip(action)
            return true
        }
        return super.onKeyShortcut(keyCode, event)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            StoneNoteTheme(darkTheme = false, dynamicColor = false) {
                val notifications = androidx.compose.runtime.remember { androidx.compose.material3.SnackbarHostState() }
                FileMessages(editor, notifications)
                Scaffold(snackbarHost = { androidx.compose.material3.SnackbarHost(notifications) }) { padding ->
                    CompositionLocalProvider(LocalFileActions provides rememberFileActions(editor)) {
                        EditorLayout(editor, Modifier.fillMaxSize().padding(padding)) {
                            var menu by remember { mutableStateOf<Pair<Float, Float>?>(null) }
                            AndroidView(
                                modifier = Modifier.fillMaxSize(),
                                factory = { context ->
                                    object : SurfaceView(context) {
                                        private var held = false
                                        private var eligible = false
                                        private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
                                            override fun onDown(e: MotionEvent) = true
                                            override fun onLongPress(e: MotionEvent) {
                                                if (!eligible || !isAttachedToWindow || !hasWindowFocus()) return
                                                held = true
                                                editor.renderer.cancelInput(e.deviceId)
                                                menu = e.x to e.y
                                            }
                                        })
                                        override fun onTouchEvent(event: MotionEvent): Boolean {
                                            val down = event.actionMasked == MotionEvent.ACTION_DOWN
                                            val finger = event.getToolType(0) == MotionEvent.TOOL_TYPE_FINGER
                                            if (down) {
                                                held = false
                                                eligible = !editor.paper.visible && finger && (!editor.fingerWriting || editor.history.selecting)
                                            }
                                            if (!finger || event.pointerCount > 1) eligible = false
                                            if (finger) gestures.onTouchEvent(event)
                                            if (event.actionMasked == MotionEvent.ACTION_UP ||
                                                event.actionMasked == MotionEvent.ACTION_CANCEL) eligible = false
                                            return (held && finger) || editor.renderer.touch(this, event)
                                        }
                                    }.apply {
                                        setAutoHandwritingEnabled(false)
                                        contentDescription = "StoneNote 画布"
                                        editor.renderer.bind(this)
                                    }
                                },
                                onRelease = editor.renderer::unbind,
                            )
                            menu?.let { (x, y) ->
                                val offset = with(LocalDensity.current) { DpOffset(x.toDp(), y.toDp()) }
                                Box(Modifier.align(Alignment.TopStart)) {
                                    DropdownMenu(true, { menu = null }, offset = offset) {
                                        fun paste(action: ClipAction) {
                                            menu = null
                                            editor.files.clip(action, x.toDouble(), y.toDouble())
                                        }
                                        DropdownMenuItem(text = { Text("粘贴") }, onClick = { paste(ClipAction.Paste) })
                                        if (remember { editor.files.clipboard.editable() }) {
                                            DropdownMenuItem(text = { Text("粘贴为图片") }, onClick = { paste(ClipAction.Image) })
                                        }
                                    }
                                }
                            }
                            if (editor.paper.visible) PaperPanel(editor)
                            editor.status?.let { status ->
                                Surface(
                                    modifier = Modifier.align(Alignment.Center),
                                    shape = MaterialTheme.shapes.medium,
                                ) {
                                    Text(status, Modifier.padding(16.dp))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

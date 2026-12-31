package com.pacelai.stonenote

import android.app.Application
import android.content.Context
import androidx.compose.runtime.*
import com.pacelai.stonenote.runtime.PenRenderer
import org.json.JSONArray

/** The Activity can rotate while the native session keeps its locked page.
 * Only template fields (0..12) leave the editor, never the page or picker ID. */
internal class PaperEditor(app: Application, private val renderer: PenRenderer) {
    private val prefs = app.getSharedPreferences("paper-v1", Context.MODE_PRIVATE)
    val presets = mutableStateMapOf<Int, DoubleArray>()
    val favorites = mutableStateMapOf<String, DoubleArray>()
    var pagedDefault by mutableStateOf(false)
    var canvasDefault by mutableStateOf(false)
    var visible by mutableStateOf(false)
        private set
    var draft by mutableStateOf(DoubleArray(16))
        private set
    var scope by mutableIntStateOf(0)
        private set
    var name by mutableStateOf("")
    var warning by mutableStateOf("")
    var valid by mutableStateOf(false)
    var contrast by mutableStateOf(false)
    var busy by mutableStateOf(false)
    val paged get() = draft[13] > 0
    val kind get() = draft[0].toInt()
    private var version = 0
    private val invalid = mutableSetOf<Int>()
    var generation by mutableIntStateOf(0)
        private set

    init {
        for ((key, value) in prefs.all) {
            val v = runCatching {
                val a = JSONArray(value as String)
                require(a.length() == 13)
                DoubleArray(16) { if (it < 13) a.getDouble(it) else 0.0 }
            }.getOrNull() ?: continue
            when (key) {
                "canvas" -> renderer.paper(5, v) { canvasDefault = it != null }
                "pages" -> renderer.paper(6, v) { pagedDefault = it != null }
                else -> if (key.startsWith("item/")) favorites[key.drop(5)] = v
            }
        }
    }

    fun open() {
        if (visible || busy) return
        busy = true
        if (presets.isEmpty()) for (i in 0..19) {
            renderer.paper(if (i < 8) i + 10 else i + 12, DoubleArray(16)) {
                if (it != null) presets[i] = it
            }
        }
        renderer.paper(0, DoubleArray(16)) {
            busy = false
            if (it != null) {
                draft = it
                scope = 0
                name = ""
                invalid.clear()
                visible = true
                preview()
            }
        }
    }

    fun preview(range: Int = scope) {
        scope = range
        val stamp = ++version
        valid = false
        warning = ""
        if (invalid.isNotEmpty()) {
            warning = "请检查颜色或毫米数值"
            return
        }
        renderer.paper(1, draft, scope) {
            if (version == stamp && visible) {
                valid = it != null
                contrast = it != null && it[14] < 3.0
                if (!valid) warning = "请检查数值，线宽或点径必须小于间距"
            }
        }
    }

    fun finish(op: Int) {
        if (busy || (op != 3 && !valid)) return
        busy = true
        renderer.paper(op, draft, scope) {
            busy = false
            if (op == 3 || it != null) visible = false
            else warning = "请先结束拖动再应用"
        }
    }

    fun use(v: DoubleArray, tint: Boolean = false, favorite: Boolean = false) {
        val next = draft.copyOf()
        val end = if (tint) 5 else if (favorite && paged && v[11] > 0) 13 else 11
        v.copyInto(next, if (tint) 1 else 0, if (tint) 1 else 0, end)
        draft = next
        generation++
        invalid.clear()
        preview()
    }

    fun edit(field: Int, number: Double?) {
        if (number == null || !number.isFinite()) invalid.add(field)
        else {
            invalid.remove(field)
            draft = draft.copyOf().also { it[field] = number }
        }
        preview()
    }

    private fun encode(v: DoubleArray) = JSONArray(v.take(13)).toString()

    fun save(replace: String? = null, rename: String? = null) {
        val key = replace ?: name.trim()
        if (key.isBlank() || (replace == null && key in favorites)) {
            warning = "请先输入未使用的模板名称"
            return
        }
        val values = rename?.let { favorites[it] } ?: draft
        val editor = prefs.edit()
        if (rename != null) {
            favorites.remove(rename)
            editor.remove("item/$rename")
        }
        favorites[key] = values.copyOf()
        editor.putString("item/$key", encode(values)).apply()
        warning = ""
    }

    fun delete(key: String) {
        favorites.remove(key)
        prefs.edit().remove("item/$key").apply()
    }

    fun setDefault(enabled: Boolean) {
        val key = if (paged) "pages" else "canvas"
        if (enabled) prefs.edit().putString(key, encode(draft)).apply()
        else prefs.edit().remove(key).apply()
        if (paged) {
            pagedDefault = enabled
            renderer.paper(if (enabled) 6 else 7, draft)
        } else canvasDefault = enabled
    }
}

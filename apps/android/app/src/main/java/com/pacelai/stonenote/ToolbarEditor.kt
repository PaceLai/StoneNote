package com.pacelai.stonenote

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Composable
internal fun LayoutMenu(bars: ToolbarState) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        Action("工具栏布局", onClick = { expanded = true }) { Symbol(Glyph.Layout) }
        LayoutOptions(bars, expanded) { expanded = false }
    }
}

@Composable
internal fun LayoutOptions(bars: ToolbarState, expanded: Boolean, dismiss: () -> Unit) {
    val layout = bars.layout
    var editing by remember { mutableStateOf(false) }
    DropdownMenu(expanded, dismiss, containerColor = Color.White) {
        @Composable fun option(text: String, next: BarLayout, checked: Boolean = false, enabled: Boolean = true) {
            DropdownMenuItem(text = { Text(text) }, enabled = enabled,
                trailingIcon = { if (checked) Symbol(Glyph.Tick, Accent, 18) },
                onClick = { dismiss(); bars.update(next) })
        }
        DropdownMenuItem(text = { Text("自定义工具栏", color = Accent) },
            onClick = { dismiss(); editing = true })
        option("显示顶部工具栏", layout.copy(showFixed = !layout.showFixed), layout.showFixed)
        option("显示自由工具栏", layout.copy(showFree = !layout.showFree), layout.showFree)
        HorizontalDivider()
        option(if (layout.folded) "展开自由栏" else "折叠自由栏", layout.copy(folded = !layout.folded))
        option(if (layout.locked) "解锁位置" else "锁定位置", layout.copy(locked = !layout.locked))
        option(if (layout.upright) "悬浮时纵排" else "悬浮时横排",
            layout.copy(upright = !layout.upright), checked = true, enabled = !layout.locked)
        HorizontalDivider()
        for (edge in Dock.entries) option(edge.label, layout.copy(dock = edge, showFree = true),
            edge == layout.dock, !layout.locked)
        option("恢复默认位置", layout.copy(dock = Dock.Free, x = .5f, y = null, upright = false,
            folded = false, showFree = true), enabled = !layout.locked)
    }
    if (editing) ToolbarEditor(bars) { editing = false }
}

@Composable
private fun ToolbarEditor(bars: ToolbarState, close: () -> Unit) {
    var fixed by remember { mutableStateOf(true) }
    var draft by remember { mutableStateOf(bars.layout) }
    val list = if (fixed) draft.fixed else draft.free
    fun replace(items: List<BarItem>) {
        draft = if (fixed) draft.copy(fixed = items) else draft.copy(free = items)
    }
    Dialog(onDismissRequest = close, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.padding(12.dp).widthIn(max = 480.dp).heightIn(max = 630.dp),
            shape = MaterialTheme.shapes.extraLarge, color = Color.White, contentColor = Ink) {
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text("自定义工具栏", Modifier.weight(1f), fontSize = 18.sp)
                    TextButton(close) { Text("取消") }
                    Button({ bars.update(draft); close() }) { Text("应用") }
                }
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(fixed, { fixed = true }, label = { Text("顶部工具栏") })
                    FilterChip(!fixed, { fixed = false }, label = { Text("自由工具栏") })
                    TextButton({ replace(if (fixed) defaultFixed else defaultFree) }) { Text("恢复默认") }
                }
                HorizontalDivider(color = Edge)
                key(fixed) {
                    Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                        Row(Modifier.horizontalScroll(rememberScrollState()),
                            verticalAlignment = Alignment.CenterVertically) {
                            Text("快捷色数量", color = Muted, fontSize = 14.sp)
                            for (n in 3..6) TextButton({ draft = draft.copy(colorCount = n) },
                                modifier = Modifier.width(48.dp), contentPadding = PaddingValues(0.dp)) {
                                Text(if (draft.colorCount == n) "✓ $n" else "$n",
                                    color = if (draft.colorCount == n) Accent else Muted)
                            }
                        }
                        HorizontalDivider(color = Edge)
                        for ((i, item) in list.withIndex()) {
                            fun move(to: Int) = replace(list.toMutableList().apply { add(to, removeAt(i)) })
                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Text(item.label, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis,
                                    fontSize = 14.sp, color = if (item == BarItem.Divider) Muted else Ink)
                                @Composable fun change(name: String, sign: String, enabled: Boolean, action: () -> Unit) {
                                    IconButton(action, enabled = enabled,
                                        modifier = Modifier.semantics { contentDescription = name + item.label }) {
                                        Text(sign, fontSize = 20.sp)
                                    }
                                }
                                change("上移", "↑", i > 0) { move(i - 1) }
                                change("下移", "↓", i < list.lastIndex) { move(i + 1) }
                                change("移除", "×", item == BarItem.Divider || list.count { it != BarItem.Divider } > 1) {
                                    replace(list.toMutableList().apply { removeAt(i) })
                                }
                            }
                        }
                    }
                }
                HorizontalDivider(color = Edge)
                Row(Modifier.horizontalScroll(rememberScrollState())) {
                    MenuButton("添加命令") { dismiss ->
                        for (item in BarItem.entries) if (item != BarItem.Divider && item !in list) {
                            DropdownMenuItem(text = { Text(item.label) }, onClick = { replace(list + item); dismiss() })
                        }
                    }
                    TextButton({ replace(list + BarItem.Divider) },
                        enabled = list.last() != BarItem.Divider) { Text("添加分隔线") }
                }
            }
        }
    }
}

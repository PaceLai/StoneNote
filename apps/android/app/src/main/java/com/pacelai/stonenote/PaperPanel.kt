package com.pacelai.stonenote

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlin.math.round

private val names = listOf("空白","中式信笺","美式横线","宽横线","窄横线","网格","网点","康奈尔")
private val tints = listOf("白纸蓝红","白纸石墨","米白朱红","米白棕","鼠尾草绿","雾蓝","浅玫瑰","淡紫","沙色","炭灰","午夜蓝","纯黑")
private val ranges = listOf("当前页","全部普通页","仅后续新增页","全部普通页及后续新增页")
private fun rgb(x: Double) = Color(x.toInt() or 0xff000000.toInt())
private fun fmt(x: Double) = String.format(Locale.ROOT, "%.6f", x).trimEnd('0').trimEnd('.')
private fun sizeText(v: DoubleArray) = "${fmt(v[11])} × ${fmt(v[12])} mm"

@Composable
private fun Sheet(v: DoubleArray) {
    Canvas(Modifier.size(54.dp, 46.dp).background(rgb(v[1])).border(1.dp, Color(0xffd8dfdf))) {
        val kind = v[0].toInt()
        val ink = rgb(v[2]).copy(alpha = (v[4]/255).toFloat())
        val accent = rgb(v[3]).copy(alpha = ink.alpha)
        val step = v[5].toFloat().coerceIn(4f, 14f) / 46
        fun line(x: Float, y: Float, u: Float, w: Float, color: Color = ink) {
            drawLine(color, Offset(x*size.width, y*size.height), Offset(u*size.width,w*size.height), 1.dp.toPx())
        }
        when (kind) {
            0 -> return@Canvas
            2 -> { var x = step; while (x < 1f) { line(x,0f,x,1f); x += step } }
            4 -> { line(.08f,.14f,.92f,.14f,accent); line(.08f,.19f,.92f,.19f,accent) }
            5 -> line(.2f,0f,.2f,1f,accent)
            6 -> { line(.28f,.14f,.28f,.75f,accent); line(.06f,.75f,.94f,.75f,accent); line(.06f,.14f,.94f,.14f,accent) }
        }
        var y = step + if (kind == 4 || kind == 6) .2f else 0f
        while (y < (if (kind == 6) .75f else 1f)) {
            when (kind) {
                3 -> {
                    var x = step
                    while (x < 1f) { drawCircle(ink, 1.dp.toPx(), Offset(x*size.width,y*size.height)); x += step }
                }
                4 -> line(.08f,y,.92f,y)
                6 -> line(.28f,y,.94f,y)
                else -> line(0f,y,1f,y)
            }
            y += step
        }
    }
}

@Composable
internal fun PaperPreviewHeader(p: PaperEditor, fixed: Boolean) {
    val narrow = LocalConfiguration.current.screenWidthDp < 630
    Surface(color = Color.White) {
        Column {
            Row(Modifier.fillMaxWidth().height(50.dp).padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Text(if (p.paged) "第 ${p.draft[13].toInt()} 页 · 预览" else "画布预览", color = Ink, modifier = Modifier.weight(1f))
                if (!fixed && !narrow) Text("预览时暂停书写，可平移和缩放", color = Muted, fontSize = 13.sp)
                TextButton({ p.finish(3) }) { Text("取消") }
                Button({ p.finish(2) }, enabled = p.valid && !p.busy) { Text("应用") }
            }
            if (fixed) HorizontalDivider()
            if (fixed) Box(Modifier.fillMaxWidth().height(48.dp).padding(horizontal = 16.dp),
                contentAlignment = Alignment.CenterStart) {
                Text("预览时暂停书写，可平移和缩放", color = Muted, fontSize = 13.sp)
            }
            HorizontalDivider()
        }
    }
}

@Composable
internal fun BoxScope.PaperPanel(model: CanvasModel) {
    val p = model.paper
    var expanded by remember { mutableStateOf(false) }
    var details by remember { mutableStateOf(false) }
    BackHandler { p.finish(3) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = maxWidth > maxHeight
        val panel = if (wide) Modifier.width(minOf(366.dp, maxWidth*.55f)).fillMaxHeight().align(Alignment.CenterEnd)
            else Modifier.fillMaxWidth().fillMaxHeight(if (expanded) .85f else .55f).align(Alignment.BottomCenter)
        Surface(panel, color = Color.White, shadowElevation = 8.dp) {
            Column(Modifier.padding(horizontal = 12.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text("纸张样式", color = Ink, fontSize = 18.sp, modifier = Modifier.weight(1f).padding(vertical = 10.dp))
                    if (!wide) TextButton({ expanded = !expanded }) { Text(if (expanded) "收起" else "展开") }
                }
                if (p.warning.isNotBlank()) Text(p.warning, color = Color(0xffa73e16), fontSize = 13.sp)
                if (p.contrast) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("笔色对比度低", color = Muted, fontSize = 13.sp)
                        TextButton({ model.whitePen(); p.preview() }) { Text("切换至白色普通笔") }
                    }
                }
                HorizontalDivider()
                Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (p.paged) {
                        MenuButton("应用范围 · ${ranges[p.scope]}") { close ->
                            ranges.forEachIndexed { i, text ->
                                DropdownMenuItem(text = { Text(text) }, onClick = { close(); p.preview(i) })
                            }
                        }
                        Text(when (p.scope) {
                            2 -> "仅预览，当前页不变"
                            1,3 -> "跳过 PDF 背景页，保留各页尺寸"
                            else -> "保留本页尺寸和笔迹"
                        }, fontSize = 12.sp, color = Muted)
                    }
                    Text("预设纸张", color = Ink)
                    val choices = names.indices.filter { p.paged || it !in listOf(1,2,7) }
                    for (group in choices.chunked(4)) {
                        Row(Modifier.fillMaxWidth()) {
                            for (i in group) {
                                val v = p.presets[i] ?: continue
                                val selected = p.kind == v[0].toInt() && (p.kind != 1 || (p.draft[5] >= 7.5) == (i == 3))
                                Column(Modifier.weight(1f).background(if (selected) Color(0xffdeeeea) else Color.Transparent,
                                    RoundedCornerShape(8.dp)).clickable { p.use(v) }.padding(vertical = 6.dp),
                                    horizontalAlignment = Alignment.CenterHorizontally) {
                                    Sheet(v)
                                    Text(names[i], fontSize = 12.sp, color = Ink)
                                }
                            }
                            if (group.size < 4) Spacer(Modifier.weight((4-group.size).toFloat()))
                        }
                    }
                    val tint = tints.indices.firstOrNull { i ->
                        p.presets[i+8]?.let { v -> (1..4).all { v[it] == p.draft[it] } } == true
                    }
                    Text("配色 · " + (tint?.let { tints[it] } ?: "自定义"), color = Ink)
                    for (group in tints.indices.chunked(6)) Row(Modifier.fillMaxWidth()) {
                        for (i in group) {
                            val v = p.presets[i+8] ?: continue
                            Box(Modifier.weight(1f).height(44.dp).semantics { contentDescription = tints[i] }
                                .clickable { p.use(v, tint = true) }, contentAlignment = Alignment.Center) {
                                Box(Modifier.size(35.dp).background(rgb(v[1]), RoundedCornerShape(9.dp))
                                    .border(1.dp, rgb(v[2]), RoundedCornerShape(9.dp)), contentAlignment = Alignment.Center) {
                                    Box(Modifier.size(18.dp, 3.dp).background(rgb(v[2])))
                                }
                            }
                        }
                    }
                    TextButton({ details = !details }) { Text(if (details) "收起详细设置" else "详细设置") }
                    if (details) key(p.generation) { PaperFields(p) }
                    HorizontalDivider()
                    Text("我的收藏" + if (p.paged) " · " + sizeText(p.draft) else "")
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedTextField(p.name, { p.name = it.take(40) }, Modifier.weight(1f),
                            singleLine = true, label = { Text("模板名称") })
                        TextButton({ p.save() }, enabled = p.valid) { Text("另存收藏") }
                    }
                    for ((name,v) in p.favorites.toSortedMap()) {
                        if (!p.paged && v[0] > 3) continue
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            Row(Modifier.weight(1f).clickable { p.name = name; p.use(v, favorite = true) },
                                verticalAlignment = Alignment.CenterVertically) {
                                Sheet(v)
                                Column(Modifier.padding(start = 8.dp)) {
                                    Text(name, color = Ink)
                                    if (v[11] > 0) Text(sizeText(v), fontSize = 12.sp, color = Muted)
                                }
                            }
                            MenuButton("管理") { close ->
                                DropdownMenuItem(text = { Text("使用输入框名称重命名") }, onClick = { close(); p.save(rename = name) })
                                DropdownMenuItem(text = { Text("用当前设置覆盖") }, enabled = p.valid, onClick = { close(); p.save(replace = name) })
                                DropdownMenuItem(text = { Text("删除") }, onClick = { close(); p.delete(name) })
                            }
                        }
                    }
                    if (p.paged) TextButton({ p.finish(4) }, enabled = p.valid && !p.busy) {
                        Text("在本页后插入 · " + sizeText(p.draft))
                    }
                    Row {
                        TextButton({ p.setDefault(true) }, enabled = p.valid) { Text("设为新笔记默认") }
                        TextButton({ p.setDefault(false) }) { Text("恢复白纸默认") }
                    }
                    val custom = if (p.paged) p.pagedDefault else p.canvasDefault
                    Text(if (custom) "已设置自定义默认模板，仅用于新笔记" else "新笔记默认使用白纸", color = Muted, fontSize = 12.sp)
                }
            }
        }
    }
}

@Composable
private fun PaperFields(p: PaperEditor) {
    for (i in 1..10) {
        if (p.kind == 0 && i > 1 || i == 7 && p.kind < 4 || i == 8 && p.kind != 4 && p.kind != 6 || i > 8 && p.kind != 6) continue
        val label = listOf("", "纸色 #", "主线 #", "辅助线 #", "浓度 0–255", "间距 mm",
            if (p.kind == 3) "点径 mm" else "线宽 mm", "边距 mm", "顶部 mm", "提示栏 mm", "总结区 mm")[i]
        val color = i <= 3
        var text by remember(i) { mutableStateOf(if (color) "%06X".format(p.draft[i].toInt()) else fmt(p.draft[i])) }
        Row(verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(text, {
                text = it
                val value = if (color) it.trim().removePrefix("#").takeIf { s -> s.length == 6 }?.toIntOrNull(16)?.toDouble()
                    else it.toDoubleOrNull()
                p.edit(i, value)
            }, Modifier.width(145.dp), singleLine = true, label = { Text(label) },
                keyboardOptions = KeyboardOptions(keyboardType = if (color) KeyboardType.Ascii else KeyboardType.Decimal))
            Spacer(Modifier.width(10.dp))
            if (color) Box(Modifier.size(32.dp).background(rgb(p.draft[i])).border(1.dp, Muted))
            else {
                val range = when(i) { 4 -> 0f..255f; 5 -> .5f..24f; 6 -> .01f..3f; 7 -> (if (p.kind == 5) .1f else 0f)..120f; else -> .1f..120f }
                Slider(p.draft[i].toFloat().coerceIn(range), {
                    val factor = if (i == 4) 1.0 else 100.0
                    val x = round(it * factor) / factor
                    text = fmt(x)
                    p.edit(i,x)
                }, Modifier.weight(1f), valueRange = range)
            }
        }
    }
}

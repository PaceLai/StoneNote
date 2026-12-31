package com.pacelai.stonenote

import android.view.MotionEvent
import android.view.SurfaceView
import androidx.core.view.allViews
import com.pacelai.stonenote.runtime.Edit
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.pacelai.stonenote.runtime.InkTool
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ToolbarTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun pressureFilterBlocksLightContactAndResumesInOneUndo() {
        val model = compose.activity.editor
        compose.waitUntil(20_000) { model.status == null && compose.activity.hasWindowFocus() }
        val saved = model.bars.filter
        try {
            compose.runOnIdle { model.setFilter(PressureFilter(false, 150, true)) }
            compose.onAllNodesWithContentDescription("压感笔").onFirst().performClick()
            compose.onNodeWithText("压感过滤").performScrollTo().performClick()
            compose.onNodeWithText("压感死区").assertExists()
            compose.onNodeWithText("重新映射有效压力").performScrollTo().performClick()
            assertEquals(PressureFilter(true, 150, false), ToolbarState(compose.activity).filter)
            androidx.test.espresso.Espresso.pressBack()
            compose.waitUntil(5_000) { compose.activity.hasWindowFocus() }
            compose.runOnIdle {
                val a = compose.activity
                val pen = CanvasTest.Pen(a, a.window.decorView.allViews.filterIsInstance<SurfaceView>().single())
                pen.send(MotionEvent.ACTION_DOWN, 10, 35, .1f)
                pen.send(MotionEvent.ACTION_UP, 10, 35, 0f)
                pen.send(MotionEvent.ACTION_DOWN, 20, 35, .1f)
                pen.send(MotionEvent.ACTION_MOVE, 35, 35, .5f)
                pen.send(MotionEvent.ACTION_MOVE, 45, 35, .1f)
                pen.send(MotionEvent.ACTION_MOVE, 55, 35, .5f)
                pen.send(MotionEvent.ACTION_UP, 55, 35, 0f)
            }
            compose.waitUntil(5_000) { model.history.canUndo }
            compose.runOnIdle { model.renderer.perform(Edit.Undo) }
            compose.waitUntil(5_000) { !model.history.canUndo && model.history.canRedo }
        } finally {
            compose.runOnIdle { model.setFilter(saved) }
        }
    }

    private fun compactPages() = compose.onAllNodesWithContentDescription("页面设置").fetchSemanticsNodes().isNotEmpty()

    private fun pageSettings() {
        val node = if (compactPages()) compose.onNodeWithContentDescription("页面设置")
            else compose.onNodeWithText("页面设置")
        node.performScrollTo().performClick()
    }

    private fun pageCommand(label: String) {
        if (compactPages()) {
            pageSettings()
            compose.onNodeWithText(label).performClick()
        } else if (label == "新增页") compose.onNodeWithText(label).performClick()
        else compose.onNodeWithContentDescription(label).performClick()
    }

    @Test fun paperPreviewFavoritesAndBatchUndo() {
        val model = compose.activity.editor
        compose.waitUntil(20_000) { model.status == null && compose.activity.hasWindowFocus() }
        fun click(name: String) = compose.onNodeWithText(name).performClick()
        fun scroll(name: String) = compose.onNodeWithText(name).performScrollTo().performClick()
        fun ready() = compose.waitUntil(5_000) { model.paper.visible && model.paper.valid }
        click("画布")
        click("纸张样式")
        ready()
        scroll("网格")
        ready()
        compose.runOnIdle {
            val a = compose.activity
            val pen = CanvasTest.Pen(a, a.window.decorView.allViews.filterIsInstance<SurfaceView>().single())
            pen.send(MotionEvent.ACTION_DOWN, 10, 20)
            pen.send(MotionEvent.ACTION_MOVE, 25, 26)
            pen.send(MotionEvent.ACTION_UP, 25, 26, 0f)
        }
        compose.onNodeWithContentDescription("纯黑").performScrollTo().performClick()
        compose.waitUntil(5_000) { model.paper.contrast }
        click("切换至白色普通笔")
        compose.waitUntil(5_000) { !model.paper.contrast }
        assertEquals(-1, model.current.argb)
        click("取消")
        compose.waitUntil(5_000) { !model.paper.visible && model.status == null }
        assertFalse(model.history.canUndo)
        click("画布")
        click("分页文档")
        compose.waitUntil(5_000) { model.pages.paged }
        pageSettings()
        click("纸张样式")
        ready()
        scroll("康奈尔")
        ready()
        val name = "模板" + System.nanoTime()
        compose.onNode(hasSetTextAction()).performScrollTo().performTextReplacement(name)
        scroll("另存收藏")
        compose.waitUntil(5_000) { name in model.paper.favorites }
        scroll("空白")
        compose.onNode(hasText(name) and !hasSetTextAction()).performScrollTo().performClick()
        assertEquals(6, model.paper.kind)
        compose.runOnIdle { model.paper.delete(name) }
        scroll("应用范围 · 当前页")
        click("全部普通页及后续新增页")
        ready()
        click("应用")
        compose.waitUntil(5_000) { !model.paper.visible && model.history.canUndo }
        compose.runOnIdle { model.renderer.perform(Edit.Undo) }
        compose.waitUntil(5_000) { !model.history.canUndo && model.history.canRedo }
        assertFalse(model.history.modified(true))
    }

    @Test fun clipboardCutAcrossDocumentsLongPressAndImage() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null && compose.activity.hasWindowFocus() }
        val a = compose.activity
        val m = a.editor
        val pen = compose.runOnIdle { CanvasTest.Pen(a, a.window.decorView.allViews.filterIsInstance<SurfaceView>().single()) }
        fun drag(x: Int, y: Int, u: Int, v: Int) = compose.runOnIdle {
            pen.send(MotionEvent.ACTION_DOWN, x, y)
            pen.send(MotionEvent.ACTION_MOVE, u, v)
            pen.send(MotionEvent.ACTION_UP, u, v, 0f)
        }
        fun click(label: String) = compose.onNodeWithText(label).performScrollTo().performClick()
        fun done() {
            compose.waitUntil(8_000) { !m.files.busy }
            assertNull(m.files.error)
        }
        drag(30, 45, 65, 45)
        drag(30, 65, 65, 65)
        compose.runOnIdle { m.renderer.perform(Edit.Rectangle) }
        compose.waitUntil(4_000) { m.history.shape == 1 }
        drag(20, 35, 75, 75)
        compose.waitUntil(4_000) { m.history.box?.canGroup == true }
        click("组合")
        compose.waitUntil(4_000) { m.history.box?.canUngroup == true }
        click("剪切")
        done()
        compose.waitUntil(4_000) { m.history.box == null }
        compose.onNodeWithContentDescription("撤销").performClick()
        compose.waitUntil(4_000) { m.history.canRedo }
        compose.onNodeWithText("画布").performClick()
        compose.onNodeWithText("分页文档").performClick()
        // The dropdown owns window focus until its exit transition completes.
        // Re-read the surface origin after a change in system insets.
        compose.waitUntil(4_000) { m.pages.paged && m.status == null && a.hasWindowFocus() }
        val finger = compose.runOnIdle { CanvasTest.Pen(a, a.window.decorView.allViews.filterIsInstance<SurfaceView>().single()) }
        compose.runOnIdle { finger.send(MotionEvent.ACTION_DOWN, 45, 50, tool = MotionEvent.TOOL_TYPE_FINGER) }
        compose.waitUntil(4_000) { compose.onAllNodesWithText("粘贴为图片").fetchSemanticsNodes().isNotEmpty() }
        compose.runOnIdle { finger.send(MotionEvent.ACTION_UP, 45, 50, 0f, tool = MotionEvent.TOOL_TYPE_FINGER) }
        compose.onNodeWithText("粘贴").performClick()
        done()
        compose.waitUntil(4_000) { m.history.box?.canUngroup == true && m.history.selectionCount == 2 }
        click("复制")
        done()
        // A fast Ctrl+V while a new export is still running must be ordered
        // after that export and must not disappear behind the file busy flag.
        compose.runOnIdle {
            m.files.clip(ClipAction.Copy)
            val key = android.view.KeyEvent.KEYCODE_V
            assertTrue(a.onKeyShortcut(key, android.view.KeyEvent(0, 0, 0, key, 0,
                android.view.KeyEvent.META_CTRL_ON or android.view.KeyEvent.META_SHIFT_ON)))
        }
        done()
        compose.waitUntil(4_000) { m.history.selected && m.history.selectionCount == 1 }
        // Foreign URI without an internal token, like a screenshot provider.
        compose.runOnIdle {
            val system = a.getSystemService(android.content.ClipboardManager::class.java)!!
            val image = java.io.File(a.cacheDir, "clipboard/png/test-image.png")
            a.contentResolver.openInputStream(system.primaryClip!!.getItemAt(0).uri!!)!!.use { stream ->
                image.outputStream().use { stream.copyTo(it) }
            }
            val uri = androidx.core.content.FileProvider.getUriForFile(a, a.packageName + ".clipboard", image)
            system.setPrimaryClip(android.content.ClipData.newUri(a.contentResolver, "image", uri))
            m.renderer.perform(Edit.Deselect)
        }
        compose.waitUntil(4_000) { m.history.box == null }
        compose.runOnIdle { m.files.clip(ClipAction.Paste) }
        done()
        compose.waitUntil(4_000) { m.history.selected && m.history.selectionCount == 1 }
    }

    @Test fun floatingSelectionEditsInkAndRetainsPreset() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null && compose.activity.hasWindowFocus() }
        val model = compose.activity.editor
        val preset = model.current
        fun drag(x: Int, y: Int, u: Int, v: Int, finger: Boolean = false) = compose.runOnIdle {
            val activity = compose.activity
            val tool = if (finger) MotionEvent.TOOL_TYPE_FINGER else MotionEvent.TOOL_TYPE_STYLUS
            with(CanvasTest.Pen(activity, activity.window.decorView.allViews.filterIsInstance<SurfaceView>().single())) {
                send(MotionEvent.ACTION_DOWN, x, y, tool = tool)
                send(MotionEvent.ACTION_MOVE, u, v, tool = tool)
                send(MotionEvent.ACTION_UP, u, v, 0f, tool = tool)
            }
        }
        fun click(label: String) = compose.onNodeWithText(label).performScrollTo().performClick()
        drag(30, 45, 65, 45)
        drag(30, 65, 65, 65)
        compose.runOnIdle { model.renderer.perform(Edit.Rectangle) }
        compose.waitUntil(4_000) { model.history.shape == 1 }
        drag(20, 35, 75, 75)
        compose.waitUntil(4_000) { model.history.box?.canGroup == true }
        val original = model.history.box!!
        compose.onNodeWithContentDescription("快捷色 2 #d53442").performClick()
        compose.waitUntil(4_000) { model.history.box?.canGroup == true }
        assertEquals(2, model.history.selectionCount)
        compose.onNodeWithContentDescription("撤销").performClick()
        compose.waitUntil(4_000) { model.history.canRedo }
        assertEquals(preset, model.current)
        // History replay clears the selection. Both strokes must still be selectable.
        drag(20, 35, 75, 75)
        compose.waitUntil(4_000) { model.history.box?.canGroup == true }
        click("组合")
        compose.waitUntil(4_000) { model.history.box?.canUngroup == true }
        drag(50, 55, 60, 55, finger = true)
        compose.waitUntil(4_000) { (model.history.box?.left ?: 0.0) > original.left + 10 }
        click("选项")
        click("旋转吸附")
        compose.waitUntil(4_000) { model.history.box?.snap == false }
        click("转 90°")
        compose.waitUntil(4_000) { kotlin.math.abs((model.history.box?.angle ?: 0.0) - 90) < 0.01 }
        click("粗细")
        click("指定笔宽")
        click("应用粗细")
        click("颜色")
        compose.onNodeWithContentDescription("选区色号 c43a3a").performClick()
        click("颜色")
        compose.onNode(hasProgressBarRangeInfo(androidx.compose.ui.semantics.ProgressBarRangeInfo(100f, 0f..100f))).performSemanticsAction(
            androidx.compose.ui.semantics.SemanticsActions.SetProgress) { it(50f) }
        click("应用不透明度")
        click("解组")
        compose.waitUntil(4_000) { model.history.box?.canGroup == true }
        assertEquals(preset, model.current)
        click("删除")
        compose.waitUntil(4_000) { model.history.box == null }
        compose.onNodeWithContentDescription("撤销").performClick()
        compose.waitUntil(4_000) { model.history.canRedo }
    }

    @Test fun selectionOptionsReachSharedSessionAndKeepAtLeastOneFilter() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null }
        val model = compose.activity.editor
        fun choose(label: String) {
            compose.onNodeWithContentDescription("选择方式").performClick()
            compose.onNodeWithText(label).performScrollTo().performClick()
        }
        choose("矩形套索")
        compose.waitUntil(4_000) { model.history.selecting && model.history.shape == 1 }
        choose("添加选择")
        compose.waitUntil(4_000) { model.history.operation == 1 }
        choose("自由套索")
        compose.waitUntil(4_000) { model.history.shape == 2 }
        choose("图片")
        compose.waitUntil(4_000) { model.history.types == 5 }
        choose("PDF 对象")
        compose.waitUntil(4_000) { model.history.types == 1 }
        compose.onNodeWithContentDescription("选择方式").performClick()
        compose.onNodeWithText("笔迹").assertIsNotEnabled()
        androidx.test.espresso.Espresso.pressBack()
        compose.onNode(hasContentDescription("压感笔") and hasAnyAncestor(hasTestTag("fixed"))).performClick()
        compose.waitUntil(4_000) { !model.history.selecting }
        assertFalse(model.history.canUndo)
    }

    @Test fun pdfPrivacyPageValidationAndObjectMenu() {
        org.junit.Assume.assumeTrue(androidx.test.platform.app.InstrumentationRegistry
            .getArguments().getString("media") == "true")
        compose.waitUntil(15_000) { compose.activity.editor.status == null }
        val model = compose.activity.editor
        compose.runOnIdle {
            val file = java.io.File(compose.activity.filesDir, "sample.pdf")
            model.files.readMedia(android.net.Uri.fromFile(file), model.pages)
        }
        compose.waitUntil(5_000) { model.files.importing != null && !model.files.busy }
        compose.onNodeWithText("笔记会保存整份原始 PDF。分享笔记时，对方也能获取未显示的页面。").assertIsDisplayed()
        fun click(name: String) = compose.onNodeWithText(name).performClick()
        compose.onNode(hasSetTextAction()).performTextReplacement("1,2")
        click("插入")
        compose.waitUntil(4_000) { model.files.error != null }
        assertFalse(model.history.canUndo)
        click("知道了")
        compose.onNode(hasSetTextAction()).performTextReplacement("2")
        click("插入")
        compose.waitUntil(4_000) { model.history.selected }
        click("对象")
        click("删除对象")
        compose.waitUntil(4_000) { !model.history.selected }
        compose.onNode(hasContentDescription("压感笔") and hasAnyAncestor(hasTestTag("fixed"))).performClick()
        compose.waitUntil(4_000) { !model.history.selecting }
    }

    @Test fun pageNumbersAndCustomDimensionsAreCheckedBeforeCommit() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null }
        fun click(name: String) = compose.onNodeWithText(name).performClick()
        fun waitPage(number: Int) {
            compose.waitUntil(4_000) { compose.activity.editor.pages.number == number }
            compose.waitForIdle()
        }
        click("画布")
        click("分页文档")
        compose.waitUntil(4_000) { compose.activity.editor.pages.paged }
        pageCommand("新增页")
        waitPage(2)
        compose.onNodeWithContentDescription("跳转到页").performClick()
        compose.onNode(hasSetTextAction()).performTextReplacement("3")
        compose.onNodeWithText("跳转").assertIsNotEnabled()
        compose.onNode(hasSetTextAction()).performTextReplacement("1")
        click("跳转")
        waitPage(1)
        pageSettings()
        click("纸张尺寸与插页")
        val fields = compose.onAllNodes(hasSetTextAction())
        fields[0].performTextReplacement("0")
        compose.onNodeWithText("应用到本页").assertIsNotEnabled()
        fields[0].performTextReplacement("215.9")
        fields[1].performTextReplacement("10001")
        compose.onNodeWithText("应用到本页").assertIsNotEnabled()
        fields[1].performTextReplacement("279.4")
        click("应用到本页")
        compose.waitUntil(4_000) { kotlin.math.abs(compose.activity.editor.pages.widthMm - 215.9) < 1e-6 }
        pageSettings()
        compose.onNodeWithText("移动到…").performScrollTo().performClick()
        compose.onNode(hasSetTextAction()).performTextReplacement("2")
        click("移动")
        waitPage(2)
        assertEquals(279.4, compose.activity.editor.pages.heightMm, 1e-6)
    }

    @Test fun pagesMenuChangesPaperNavigatesAndConfirmsRemoval() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null }
        fun click(name: String) = compose.onNodeWithText(name).performClick()
        fun pages(number: Int, count: Int) {
            compose.waitUntil(4_000) {
                val current = compose.activity.editor.pages
                current.number == number && current.count == count
            }
            compose.onNodeWithText("$number / $count").assertExists()
        }
        click("画布")
        click("分页文档")
        pages(1, 1)
        pageSettings()
        compose.onNodeWithText("删除本页").assertIsNotEnabled()
        click("纸张尺寸与插页")
        click("A5")
        click("互换")
        compose.onNodeWithText("插入到后面").performScrollTo().performClick()
        pages(2, 2)
        val paper = compose.runOnIdle { compose.activity.editor.pages }
        assertEquals(210.0, paper.widthMm, 1e-6)
        assertEquals(148.0, paper.heightMm, 1e-6)
        pageCommand("新增页")
        pages(3, 3)
        pageCommand("上一页")
        pages(2, 3)
        pageSettings()
        click("前移一页")
        pages(1, 3)
        pageSettings()
        compose.onNodeWithText("删除本页").performScrollTo().performClick()
        click("取消")
        pages(1, 3)
        pageSettings()
        compose.onNodeWithText("删除本页").performScrollTo().performClick()
        click("删除")
        pages(1, 2)
        compose.onNodeWithContentDescription("撤销").performClick()
        pages(1, 3)
        compose.onNodeWithContentDescription("重做").performClick()
        pages(1, 2)
        click("画布")
        click("无限画布")
        compose.waitUntil(4_000) { !compose.activity.editor.pages.paged }
        compose.onNodeWithText("新增页").assertDoesNotExist()
    }

    @Test fun penCrossingFreeBarStaysOnCanvasAndCustomSwatchPersists() {
        val a = compose.activity
        val m = a.editor
        compose.waitUntil(15_000) { m.status == null && a.hasWindowFocus() }
        val preset = m.current
        val original = m.bars.colors(InkTool.Pen)[0]
        val pen = compose.onNode(hasContentDescription("压感笔") and hasAnyAncestor(hasTestTag("fixed")))
        val eraser = compose.onNode(hasContentDescription("橡皮") and hasAnyAncestor(hasTestTag("free")))
        val target = eraser.fetchSemanticsNode().boundsInWindow.center
        compose.runOnIdle {
            val surface = a.window.decorView.allViews.filterIsInstance<SurfaceView>().single()
            val origin = IntArray(2)
            surface.getLocationInWindow(origin)
            val x = ((target.x - origin[0]) * 100 / surface.width).toInt()
            val y = ((target.y - origin[1]) * 100 / surface.height).toInt()
            with(CanvasTest.Pen(a, surface)) {
                send(MotionEvent.ACTION_DOWN, x, 50)
                send(MotionEvent.ACTION_MOVE, x, y)
                send(MotionEvent.ACTION_UP, x, y, 0f)
            }
        }
        compose.waitUntil(4_000) { m.history.canUndo }
        assertEquals(preset, m.current)
        compose.onNodeWithContentDescription("撤销").performClick()
        compose.waitUntil(4_000) { !m.history.canUndo && m.history.canRedo }
        try {
            pen.performClick()
            compose.onNodeWithText("自定义颜色…").performScrollTo().performClick()
            compose.onNode(hasSetTextAction()).performTextReplacement("#123456")
            compose.onNodeWithText("使用颜色").performClick()
            assertEquals(0x123456, m.current.argb and 0xffffff)
            androidx.test.espresso.Espresso.pressBack()
            compose.onNodeWithContentDescription("快捷色 1 #171c24").performTouchInput { longClick() }
            compose.onNodeWithText("替换为当前墨色").performClick()
            compose.onNodeWithContentDescription("快捷色 1 #123456").assertIsSelected()
            assertEquals(0x123456, ToolbarState(a).colors(InkTool.Pen)[0])
            assertFalse(m.history.canUndo)
            assertTrue(m.history.canRedo)
        } finally {
            compose.runOnIdle { m.bars.pinColor(InkTool.Pen, 0, original) }
        }
    }

    @Test fun bothBarsShareADraftAndLayoutIsNotDocumentHistory() {
        val m = compose.activity.editor
        compose.waitUntil(15_000) { m.status == null && compose.activity.hasWindowFocus() }
        val initial = m.bars.layout
        fun layout(action: String) {
            compose.onNodeWithContentDescription("工具栏布局").performClick()
            compose.onNodeWithText(action).performScrollTo().performClick()
        }
        fun click(label: String) = compose.onNodeWithText(label).performClick()
        fun icon(label: String) = compose.onNodeWithContentDescription(label).performClick()
        try {
            layout("自定义工具栏")
            icon("下移撤销")
            click("自由工具栏")
            icon("下移压感笔")
            click("3")
            click("取消")
            assertEquals(initial, m.bars.layout)
            layout("自定义工具栏")
            icon("下移撤销")
            click("自由工具栏")
            icon("下移压感笔")
            click("3")
            click("应用")
            assertEquals(BarItem.Redo, m.bars.layout.fixed.first())
            assertEquals(BarItem.Eraser, m.bars.layout.free.first())
            assertEquals(3, m.bars.layout.colorCount)
            layout("折叠自由栏")
            layout("锁定位置")
            val handle = compose.onNodeWithContentDescription("拖动工具栏")
            val start = handle.fetchSemanticsNode().positionInRoot
            handle.performTouchInput { swipe(center, center + Offset(90f, -100f)) }
            assertEquals(start, handle.fetchSemanticsNode().positionInRoot)
            layout("显示自由工具栏")
            layout("显示顶部工具栏")
            compose.onNodeWithTag("fixed").assertDoesNotExist()
            compose.onNodeWithTag("free").assertDoesNotExist()
            assertEquals(m.bars.layout, ToolbarState(compose.activity).layout)
            layout("显示顶部工具栏")
            layout("显示自由工具栏")
            compose.waitUntil(5_000) { m.status == null }
            compose.onNodeWithTag("fixed").assertIsDisplayed()
            compose.onNodeWithTag("free").assertIsDisplayed()
            assertFalse(m.history.canUndo)
            assertFalse(m.history.modified(false))
        } finally {
            compose.runOnIdle { m.bars.update(initial) }
        }
    }

    @Test fun penWidthEndpointsAdjustIndependentlyAndFollowThePen() {
        val model = compose.activity.editor
        compose.waitUntil(20_000) { model.status == null && compose.activity.hasWindowFocus() }
        val pen = compose.onNode(hasContentDescription("压感笔") and hasAnyAncestor(hasTestTag("fixed")))
        fun set(label: String, value: Float) {
            compose.onNodeWithContentDescription(label).performScrollTo().performSemanticsAction(
                androidx.compose.ui.semantics.SemanticsActions.SetProgress) { it(value) }
        }
        fun checkWidths(min: Double, max: Double) = compose.runOnIdle {
            assertEquals(min, model.current.minWidth, 0.0001)
            assertEquals(max, model.current.width, 0.0001)
        }
        pen.performClick()
        checkWidths(0.6, 12.6)
        compose.onNodeWithContentDescription("增大最小笔宽").performClick()
        checkWidths(0.7, 12.6)
        set("最大笔宽", 8.5f)
        checkWidths(0.7, 8.5)
        set("最小笔宽", 10f)
        checkWidths(10.0, 10.0)
        set("最大笔宽", 4f)
        checkWidths(4.0, 4.0)
        set("最小笔宽", 2.0f)
        androidx.test.espresso.Espresso.pressBack()
        compose.onNodeWithContentDescription("荧光笔").performClick()
        pen.performClick()
        checkWidths(2.0, 4.0)
        assertFalse(model.history.canUndo)
    }

    @Test fun dockingOverlaysAllEdgesWithoutChangingTheCanvas() {
        val m = compose.activity.editor
        compose.waitUntil(15_000) { m.status == null && compose.activity.hasWindowFocus() }
        val initial = m.bars.layout
        val handle = compose.onNodeWithContentDescription("拖动工具栏")
        val surface = compose.runOnIdle {
            compose.activity.window.decorView.allViews.filterIsInstance<SurfaceView>().single()
        }
        fun bounds() = compose.runOnIdle {
            val origin = IntArray(2)
            surface.getLocationInWindow(origin)
            android.graphics.Rect(origin[0], origin[1], origin[0] + surface.width, origin[1] + surface.height)
        }
        val original = bounds()
        try {
            handle.performTouchInput {
                down(center)
                moveBy(Offset(10f, -170f))
                cancel()
            }
            assertEquals(initial, m.bars.layout)
            for (edge in listOf(Dock.Left, Dock.Right, Dock.Top, Dock.Bottom, Dock.Free)) {
                compose.onNodeWithContentDescription("工具栏布局").performClick()
                compose.onNodeWithText(edge.label).performScrollTo().performClick()
                compose.waitForIdle()
                compose.waitUntil(6_000) { m.status == null && compose.activity.hasWindowFocus() }
                handle.assertIsDisplayed()
                assertEquals(original, bounds())
                val bar = compose.onNodeWithTag("free").fetchSemanticsNode().boundsInWindow
                when (edge) {
                    Dock.Left -> assertEquals(original.left.toFloat(), bar.left, 1f)
                    Dock.Right -> assertEquals(original.right.toFloat(), bar.right, 1f)
                    Dock.Top -> assertEquals(original.top.toFloat(), bar.top, 1f)
                    Dock.Bottom -> assertEquals(original.bottom.toFloat(), bar.bottom, 1f)
                    Dock.Free -> assertTrue(bar.left > original.left && bar.top > original.top)
                }
            }
            assertFalse(m.history.canUndo)
        } finally {
            compose.runOnIdle { m.bars.update(initial) }
        }
    }

    @Test fun toolsStayOffCanvasAndKeepIndependentPresets() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null }
        fun control(name: String) = if (name in listOf("压感笔", "橡皮"))
            compose.onNode(hasContentDescription(name) and hasAnyAncestor(hasTestTag("fixed")))
        else compose.onNodeWithContentDescription(name)
        fun tap(name: String) = control(name).performTouchInput { click() }
        fun preset() = compose.runOnIdle { compose.activity.editor.current }
        val initial = preset()
        tap("荧光笔")
        assertEquals(InkTool.Highlighter, preset().tool)
        tap("荧光笔") // Tap the active tool for its anchored settings.
        tap("色号 285dd5")
        val blue = preset()
        assertEquals(0x285dd5, blue.argb and 0xffffff)
        androidx.test.espresso.Espresso.pressBack()
        tap("压感笔")
        assertEquals(initial, preset())
        tap("荧光笔")
        assertEquals(blue, preset())
        tap("橡皮")
        tap("橡皮")
        compose.onNodeWithText("区域擦除").performClick()
        assertEquals(InkTool.AreaEraser, preset().tool)
        compose.onNode(hasContentDescription("橡皮") and hasAnyAncestor(hasTestTag("free"))).assertIsSelected()
        tap("快捷色 3 #ff87b3")
        assertEquals(InkTool.Highlighter, preset().tool)
        assertEquals(blue.argb ushr 24, preset().argb ushr 24)
        assertEquals(0xff87b3, preset().argb and 0xffffff)
        tap("手指书写开关")
        compose.runOnIdle { assertTrue(compose.activity.editor.fingerWriting) }
        val handle = control("拖动工具栏")
        val start = handle.fetchSemanticsNode().positionInRoot
        val layout = compose.activity.editor.bars.layout
        try {
            val dy = if (start.y > compose.activity.window.decorView.height / 2) -200f else 200f
            handle.performTouchInput { swipe(center, center + Offset(0f, dy)) }
            val end = handle.fetchSemanticsNode().positionInRoot
            assertTrue("handle $start -> $end", (end.y - start.y) * dy > 0)
        } finally {
            compose.runOnIdle { compose.activity.editor.bars.update(layout) }
        }
        control("撤销").assertIsNotEnabled()
        control("重做").assertIsNotEnabled()
    }
}

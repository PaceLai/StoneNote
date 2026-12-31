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
        click("页面设置")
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
        compose.onNodeWithContentDescription("压感笔").performClick()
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
        compose.onNodeWithContentDescription("压感笔").performClick()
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
        click("新增页")
        waitPage(2)
        compose.onNodeWithContentDescription("跳转到页").performClick()
        compose.onNode(hasSetTextAction()).performTextReplacement("3")
        compose.onNodeWithText("跳转").assertIsNotEnabled()
        compose.onNode(hasSetTextAction()).performTextReplacement("1")
        click("跳转")
        waitPage(1)
        click("页面设置")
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
        click("页面设置")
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
        click("页面设置")
        compose.onNodeWithText("删除本页").assertIsNotEnabled()
        click("纸张尺寸与插页")
        click("A5")
        click("互换")
        compose.onNodeWithText("插入到后面").performScrollTo().performClick()
        pages(2, 2)
        val paper = compose.runOnIdle { compose.activity.editor.pages }
        assertEquals(210.0, paper.widthMm, 1e-6)
        assertEquals(148.0, paper.heightMm, 1e-6)
        click("新增页")
        pages(3, 3)
        compose.onNodeWithContentDescription("上一页").performClick()
        pages(2, 3)
        click("页面设置")
        click("前移一页")
        pages(1, 3)
        click("页面设置")
        compose.onNodeWithText("删除本页").performScrollTo().performClick()
        click("取消")
        pages(1, 3)
        click("页面设置")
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

    @Test fun toolsStayOffCanvasAndKeepIndependentPresets() {
        compose.waitUntil(15_000) { compose.activity.editor.status == null }
        fun control(name: String) = compose.onNodeWithContentDescription(name)
        fun tap(name: String) = control(name).performTouchInput { click() }
        fun preset() = compose.runOnIdle { compose.activity.editor.current }
        val initial = preset()
        tap("荧光笔")
        assertEquals(InkTool.Highlighter, preset().tool)
        tap("颜色和不透明度")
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
        tap("手指书写开关")
        compose.runOnIdle { assertTrue(compose.activity.editor.fingerWriting) }
        val handle = control("拖动工具栏")
        val start = handle.fetchSemanticsNode().positionInRoot
        handle.performTouchInput { swipe(center, center + Offset(120f, 160f)) }
        val end = handle.fetchSemanticsNode().positionInRoot
        assertTrue(end.x > start.x && end.y > start.y)
        control("撤销").assertIsNotEnabled()
        control("重做").assertIsNotEnabled()
    }
}

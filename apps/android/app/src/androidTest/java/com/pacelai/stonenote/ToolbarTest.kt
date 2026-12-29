package com.pacelai.stonenote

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

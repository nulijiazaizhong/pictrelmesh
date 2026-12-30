package io.github.nulijiazaizhong.pictrelmesh

import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.text.TextLayoutResult
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.PictrelMeshTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList

class ViewerPagesTest {
    @get:Rule val compose = createComposeRule()
    private val node = ServerProfile("主节点", "one.example", "A".repeat(43) + "=", "https://watch.example")
    private val profiles = Profiles(listOf(node), 0)

    @Test fun inputGroupsDigitsAndRetriesWithRawId() {
        var state by mutableStateOf(ViewerState(profiles = profiles, loading = false))
        var request: String? = null
        compose.setContent {
            PictrelMeshTheme {
                WatchScreen(state, { state = state.copy(input = it) }, {}, {}, {}, {}, { request = state.input })
            }
        }
        compose.onNodeWithText("请求观看").assertIsNotEnabled()
        val hint = compose.onNodeWithText("允许访问本地网络", substring = true)
        hint.assertDoesNotExist()
        val field = compose.onNode(hasSetTextAction())
        field.performTextInput("012345678")
        if (android.os.Build.VERSION.SDK_INT >= 37) hint.assertExists() else hint.assertDoesNotExist()
        val layouts = mutableListOf<TextLayoutResult>()
        field.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        assertEquals("012 345 678", layouts.single().layoutInput.text.text)
        compose.runOnIdle { state = state.copy(error = "请求超时") }
        compose.onNodeWithText("请求超时").assertExists()
        compose.onNodeWithText("重新请求").performScrollTo().performClick()
        assertEquals("012345678", request)
    }

    @Test fun linkShowsOriginAndOnlyMatchingChoicesBeforeConfirmation() {
        val other = node.copy(name = "另一站点", webOrigin = null)
        val second = node.copy(name = "备用节点", host = "two.example")
        val room = Room("012345678", "https://watch.example")
        val state = ViewerState(profiles = Profiles(listOf(other, node, second), 0),
            loading = false, input = room.id, link = room)
        var selected = -1
        var dismissed = false
        compose.setContent {
            PictrelMeshTheme(true) {
                WatchScreen(state, {}, {}, {}, { selected = it }, { dismissed = true }, { error("未确认") })
            }
        }
        compose.onNodeWithText("https://watch.example").assertExists()
        compose.onNodeWithText("另一站点").assertDoesNotExist()
        compose.onNodeWithText("请求观看").assertIsNotEnabled()
        compose.onNodeWithText("备用节点").performScrollTo().performClick()
        assertEquals(2, selected)
        compose.onNodeWithText("取消").performScrollTo().performClick()
        assertTrue(dismissed)
    }

    @Test fun firstLaunchOffersServerSetup() {
        var adding = false
        compose.setContent {
            PictrelMeshTheme {
                WatchScreen(ViewerState(loading = false), {}, {}, { adding = true }, {}, {}, {})
            }
        }
        compose.onNodeWithText("添加服务器").performClick()
        assertTrue(adding)
    }

    @Test fun editorSwitchesLegacyWebProfileToP2p() {
        val legacy = Profiles(listOf(node.copy(preferP2p = false)), 0)
        var saved: ServerProfile? = null
        compose.setContent {
            PictrelMeshTheme {
                ServerEditor(ViewerState(profiles = legacy), 0, { saved = it }, {}, {})
            }
        }
        compose.onNodeWithText("优先 P2P 直连").performScrollTo().assertIsOff().performClick().assertIsOn()
        compose.onNodeWithText("保存").performScrollTo().performClick()
        assertEquals(node, saved)
    }

    @Test fun editorRejectsHttpAndNormalizesBeforeSaving() {
        var saved: ServerProfile? = null
        compose.setContent {
            PictrelMeshTheme {
                ServerEditor(ViewerState(profiles = profiles, loading = false), 0, { saved = it }, {}, {})
            }
        }
        val site = compose.onNodeWithTag("webOrigin")
        site.performScrollTo().performTextReplacement("http://watch.example")
        compose.onNodeWithText("保存").performScrollTo().performClick()
        compose.onNodeWithText("请输入 HTTPS 站点地址").assertExists()
        assertNull(saved)
        site.performScrollTo().performTextReplacement("https://WATCH.example:443/")
        compose.onNodeWithText("保存").performScrollTo().performClick()
        assertEquals(node, saved)
    }

    @Test fun waitingTracksRemainingTimeAndAllowsCancellation() {
        var state by mutableStateOf(ViewerState(profiles = profiles, loading = false,
            phase = Phase.Waiting, seconds = 18, input = "012345678"))
        var cancelled = false
        compose.setContent { PictrelMeshTheme { WaitingScreen(state) { cancelled = true } } }
        compose.onNodeWithText("012 345 678").assertExists()
        compose.onNodeWithText("剩余 18 秒").assertExists()
        compose.runOnIdle { state = state.copy(seconds = 17) }
        compose.onNodeWithText("剩余 17 秒").assertExists()
        compose.onNodeWithText("取消请求").performClick()
        assertTrue(cancelled)
    }

    @Test fun videoKeepsSurfaceThroughPauseAndReleasesOnExit() {
        var phase by mutableStateOf(Phase.Negotiating)
        val surfaces = CopyOnWriteArrayList<Surface?>()
        compose.setContent {
            if (phase != Phase.Home) {
                VideoScreen(ViewerState(profiles = profiles, loading = false, phase = phase),
                    { surfaces.add(it) }, { phase = Phase.Home })
            }
        }
        compose.waitUntil(5000) { surfaces.firstOrNull()?.isValid == true }
        for (next in listOf(Phase.Receiving, Phase.Viewing, Phase.Blank, Phase.Recovering, Phase.Viewing)) {
            compose.runOnIdle { phase = next }
            val cover = compose.onNodeWithTag("videoCover")
            if (next == Phase.Viewing) cover.assertDoesNotExist() else cover.assertIsDisplayed()
            compose.onNodeWithText("退出观看").assertIsDisplayed()
        }
        assertTrue(surfaces.all { it === surfaces.first() })
        compose.onNodeWithText("退出观看").performClick()
        compose.waitUntil(5000) { surfaces.last() == null }
    }
}

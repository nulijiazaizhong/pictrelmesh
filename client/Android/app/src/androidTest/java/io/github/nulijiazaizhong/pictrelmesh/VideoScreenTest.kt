package io.github.nulijiazaizhong.pictrelmesh

import android.view.Surface
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList

class VideoScreenTest {
    @get:Rule val compose = createComposeRule()
    private val screens = listOf(SharedScreen(3, 1920, 1080, true), SharedScreen(7, 1280, 720, false))

    private fun openSettingsIfNeeded() {
        if (compose.onAllNodesWithTag("videoSettings").fetchSemanticsNodes().isNotEmpty()) {
            compose.onNodeWithTag("videoSettings").performClick()
        }
    }

    private val home = ServerProfile("原节点", "a.example", "A".repeat(43) + "=")
    private val watching = ViewerState(phase = Phase.Viewing, stats = StreamStats(route = StreamRoute.Relay),
        profiles = Profiles(listOf(home.copy(name = "备用", host = "b.example"), home), 1),
        network = NetworkStatus.parse("3 2 1 0 -1 0"))

    @Test fun networkSettingsSwitchBackAndShowProgressFailureAndPause() {
        var state by mutableStateOf(watching)
        var mode = -1
        var target = -1
        compose.setContent {
            VideoScreen(state, {}, {}, route = { mode = it }, switchNode = { target = it })
        }
        openSettingsIfNeeded()
        val route = compose.onNodeWithTag("videoRoute")
        val node = compose.onNodeWithTag("videoNode")
        route.performScrollTo().performClick()
        compose.onNodeWithText("直连").performScrollTo().performClick()
        compose.runOnIdle { assertEquals(1, mode) }
        node.performScrollTo().assertTextContains("备用", substring = true).performClick()
        compose.onNodeWithText("原节点").performScrollTo().performClick()
        compose.runOnIdle {
            assertEquals(1, target)
            state = watching.copy(network = NetworkStatus.parse("3 2 1 0 1 7"))
        }
        route.assertIsNotEnabled()
        node.assertIsNotEnabled()
        compose.onNodeWithText("正在试播", substring = true).performScrollTo().assertIsDisplayed()
        compose.runOnIdle { state = watching.copy(network = NetworkStatus.parse("3 2 1 0 -1 0 新节点试播失败")) }
        compose.onNodeWithText("新节点试播失败", substring = true).performScrollTo().assertIsDisplayed()
        node.assertIsEnabled()
        compose.runOnIdle { state = watching.copy(phase = Phase.Blank) }
        route.assertIsNotEnabled()
        node.assertIsNotEnabled()
        compose.runOnIdle { state = watching.copy(stats = StreamStats(route = StreamRoute.Web), network = NetworkStatus()) }
        route.assertDoesNotExist()
        node.assertDoesNotExist()
    }

    @Test fun disconnectedRelayHasNoSelectionAndCanReconnectTheOnlyNode() {
        val state = watching.copy(profiles = Profiles(listOf(home), 0), stats = StreamStats(route = StreamRoute.Direct),
            network = NetworkStatus.parse("1 0 1 -1 -1 0"))
        var target = -1
        compose.setContent { VideoScreen(state, {}, {}, switchNode = { target = it }) }
        openSettingsIfNeeded()
        compose.onNodeWithTag("videoNode").performScrollTo().assertTextContains("未连接").assertIsEnabled().performClick()
        compose.onNodeWithText("原节点").performScrollTo().assertIsNotSelected().performClick()
        compose.runOnIdle { assertEquals(0, target) }
    }

    @Test fun statsShowTrialTargetOnlyAfterRegistration() {
        var state by mutableStateOf(watching.copy(network = NetworkStatus.parse("3 2 1 -1 0 0")))
        compose.setContent {
            if (state.fullscreen) VideoScreen(state, {}, {}) else VideoStats(state)
        }
        compose.onNodeWithText("中转 · 原节点").assertIsDisplayed()
        compose.runOnIdle { state = state.copy(phase = Phase.Receiving, network = NetworkStatus.parse("3 2 1 -1 0 7")) }
        compose.onNodeWithText("试播中 · 备用").assertIsDisplayed()
        compose.runOnIdle { state = state.copy(phase = Phase.Viewing, fullscreen = true) }
        compose.onNodeWithText("试播中 · 备用").assertIsDisplayed()
    }

    @Test fun wideToolbarOffersNetworkAlongsideQuality() {
        compose.setContent {
            Box(Modifier.requiredWidth(820.dp).height(300.dp)) { VideoScreen(watching, {}, {}) }
        }
        compose.onNodeWithTag("videoQuality").assertExists()
        compose.onNodeWithTag("videoSettings").performClick()
        compose.onNodeWithTag("videoRoute").performScrollTo().assertIsDisplayed()
        compose.onNodeWithTag("videoNode").performScrollTo().assertIsDisplayed()
    }

    @Test fun latencyColorsIncludeBothWarningBoundaries() {
        val colors = io.github.nulijiazaizhong.pictrelmesh.ui.theme.DarkColors
        assertEquals(colors.onSurfaceVariant, colors.rttColor(null))
        assertEquals(colors.primary, colors.rttColor(79))
        assertEquals(colors.tertiary, colors.rttColor(80))
        assertEquals(colors.tertiary, colors.rttColor(180))
        assertEquals(colors.error, colors.rttColor(181))
    }

    @Test fun backgroundTimeDoesNotTriggerRenderFallback() {
        val owner = object : androidx.lifecycle.LifecycleOwner {
            override val lifecycle = androidx.lifecycle.LifecycleRegistry(this)
        }
        val surfaces = CopyOnWriteArrayList<Surface?>()
        var state by mutableStateOf(watching.copy(presentationNs = 200L))
        compose.runOnIdle { owner.lifecycle.currentState = androidx.lifecycle.Lifecycle.State.STARTED }
        compose.setContent {
            androidx.compose.runtime.CompositionLocalProvider(androidx.lifecycle.compose.LocalLifecycleOwner provides owner) {
                VideoScreen(state, { surfaces.add(it) }, {})
            }
        }
        compose.waitUntil(5000) { surfaces.firstOrNull()?.isValid == true }
        compose.runOnIdle { owner.lifecycle.currentState = androidx.lifecycle.Lifecycle.State.CREATED }
        compose.mainClock.advanceTimeBy(2500)
        compose.runOnIdle {
            owner.lifecycle.currentState = androidx.lifecycle.Lifecycle.State.STARTED
            state = state.copy(stats = state.stats.copy(renderedNs = 200L))
        }
        compose.onNodeWithTag("videoCover").assertDoesNotExist()
        assertEquals(1, surfaces.size)
    }

    @Test fun directLayerWaitsForCurrentFrameAndFallsBackWhenCallbacksAreMissing() {
        var state by mutableStateOf(watching.copy(presentationNs = 200L))
        val surfaces = CopyOnWriteArrayList<Surface?>()
        val restore = androidx.compose.ui.test.junit4.StateRestorationTester(compose)
        restore.setContent { VideoScreen(state, { surfaces.add(it) }, {}) }
        compose.waitUntil(5000) { surfaces.firstOrNull()?.isValid == true }
        val cover = compose.onNodeWithTag("videoCover")
        compose.runOnIdle { state = state.copy(stats = state.stats.copy(renderedNs = 199L)) }
        cover.assertIsDisplayed()
        compose.runOnIdle { state = state.copy(stats = state.stats.copy(renderedNs = 200L)) }
        cover.assertDoesNotExist()
        compose.runOnIdle { state = state.copy(presentationNs = 300L) }
        cover.assertIsDisplayed()
        compose.mainClock.advanceTimeBy(2500)
        compose.waitUntil(5000) { surfaces.size >= 3 && surfaces.last()?.isValid == true }
        assertTrue(surfaces[1] == null)
        cover.assertIsDisplayed()
        restore.emulateSavedInstanceStateRestore()
        compose.waitUntil(5000) { surfaces.size >= 5 && surfaces.last()?.isValid == true }
        compose.mainClock.advanceTimeBy(2500)
        compose.waitForIdle()
        assertEquals(5, surfaces.size)
        cover.assertIsDisplayed()
    }

    @Test fun zoomedLayerStaysInsideStageAndIsCoveredOnPause() {
        val surfaces = CopyOnWriteArrayList<Surface?>()
        var state by mutableStateOf(watching)
        lateinit var root: android.view.View
        compose.setContent {
            root = androidx.compose.ui.platform.LocalView.current
            VideoScreen(state, { surfaces.add(it) }, {})
        }
        compose.waitUntil(5000) { surfaces.firstOrNull()?.isValid == true }
        val surface = surfaces.first()!!
        val canvas = surface.lockCanvas(null)
        canvas.drawColor(android.graphics.Color.RED)
        canvas.drawRect(canvas.width / 2f, 0f, canvas.width.toFloat(), canvas.height.toFloat(),
            android.graphics.Paint().apply { color = android.graphics.Color.BLUE })
        surface.unlockCanvasAndPost(canvas)
        val stage = compose.onNodeWithTag("videoStage")
        val bounds = stage.fetchSemanticsNode().boundsInRoot
        val origin = IntArray(2)
        compose.runOnIdle { root.getLocationOnScreen(origin) }
        fun checkPixels(paused: Boolean) {
            compose.waitForIdle()
            val automation = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation
            compose.waitUntil(3000) {
                val screen = automation.takeScreenshot() ?: return@waitUntil false
                try {
                    val y = origin[1] + bounds.center.y.toInt()
                    val left = origin[0] + (bounds.left + bounds.width * .25f).toInt()
                    val right = origin[0] + (bounds.left + bounds.width * .75f).toInt()
                    val below = origin[1] + bounds.bottom.toInt() + 8
                    val red = android.graphics.Color.red(screen.getPixel(left, y))
                    val blue = android.graphics.Color.blue(screen.getPixel(right, y))
                    val clipped = below >= screen.height || android.graphics.Color.red(screen.getPixel(left, below)) < 160
                    clipped && if (paused) red < 100 && blue < 100 else red > 200 && blue > 200
                } finally {
                    screen.recycle()
                }
            }
        }
        checkPixels(false)
        stage.performTouchInput {
            pinch(percentOffset(.45f, .5f), percentOffset(.25f, .5f),
                percentOffset(.55f, .5f), percentOffset(.75f, .5f))
        }
        compose.onNodeWithText("重置缩放").assertExists()
        checkPixels(false)
        compose.runOnIdle { state = state.copy(phase = Phase.Blank) }
        checkPixels(true)
    }

    @Test fun aNewPresentationKeepsTheCoverUntilTheTextureUpdates() {
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing, presentationNs = 1L))
        val surfaces = CopyOnWriteArrayList<Surface?>()
        compose.setContent { VideoScreen(state, { surfaces.add(it) }, {}, preferSurface = false) }
        compose.waitUntil(5000) { surfaces.firstOrNull()?.isValid == true }
        val surface = surfaces.first()!!
        val cover = compose.onNodeWithTag("videoCover")
        cover.assertIsDisplayed()
        val key = local.nativebridge.TestVideo.encodeKeyFrame()
        fun postFrame() {
            var rendered = false
            local.nativebridge.AvcDecoder(surface, { _, _ -> rendered = true }, {}).use { decoder ->
                val start = android.os.SystemClock.elapsedRealtime()
                while (android.os.SystemClock.elapsedRealtime() - start < 8000) {
                    if (rendered && compose.onAllNodesWithTag("videoCover").fetchSemanticsNodes().isEmpty()) break
                    decoder.submit(key.asReadOnlyBuffer(), System.nanoTime() / 1000)
                    android.os.SystemClock.sleep(40)
                    decoder.tick()
                }
                assertTrue(rendered)
                compose.waitUntil(5000) { compose.onAllNodesWithTag("videoCover").fetchSemanticsNodes().isEmpty() }
            }
        }
        postFrame()
        compose.runOnIdle { state = state.copy(phase = Phase.Blank) }
        cover.assertIsDisplayed()
        compose.runOnIdle { state = state.copy(phase = Phase.Viewing, presentationNs = System.nanoTime()) }
        cover.assertIsDisplayed()
        postFrame()
    }

    @Test fun selectionsUseTheAuthorizedIdQualityIndexAndActualFps() {
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing, screens = screens))
        compose.setContent { VideoScreen(state, {}, {}, { state = state.copy(options = it) }) }
        openSettingsIfNeeded()
        fun select(tag: String, label: String) {
            val field = compose.onNodeWithTag(tag)
            if (hasAnyAncestor(hasScrollAction()).matches(field.fetchSemanticsNode())) field.performScrollTo()
            field.performClick()
            compose.onNodeWithText(label, substring = true).performScrollTo().performClick()
        }
        select("videoScreen", "屏幕 7")
        select("videoQuality", "720p")
        select("videoFps", "24 FPS")
        compose.runOnIdle { assertEquals(StreamOptions(1, 24, 7), state.options) }
        select("videoScreen", "全部屏幕")
        compose.runOnIdle {
            assertEquals(StreamOptions(1, 24, 0), state.options)
            state = state.copy(screens = screens.take(1))
        }
        compose.onNodeWithTag("videoScreen").assertDoesNotExist()
    }

    @Test fun bothStatsPanelsFollowTheActiveRoute() {
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing,
            stats = StreamStats(route = StreamRoute.Direct)))
        compose.setContent {
            if (state.fullscreen) FloatingVideoStats(state, VideoPanelState(), false)
            else VideoStats(state)
        }
        for (fullscreen in listOf(false, true)) {
            for ((route, label) in listOf(StreamRoute.Direct to "直连", StreamRoute.Relay to "中转",
                StreamRoute.Web to "网页中转")) {
                compose.runOnIdle { state = state.copy(fullscreen = fullscreen, stats = state.stats.copy(route = route)) }
                compose.onNodeWithText(label, substring = true).assertIsDisplayed()
            }
        }
    }

    @Test fun bothPanelsShowCaptureToRenderEstimateOnlyWithMeasurements() {
        var state by mutableStateOf(watching)
        compose.setContent {
            if (state.fullscreen) FloatingVideoStats(state, VideoPanelState(), true) else VideoStats(state)
        }
        for (full in listOf(false, true)) {
            compose.runOnIdle { state = watching.copy(fullscreen = full, stats = StreamStats(rttMs = 8)) }
            compose.onNodeWithText("端到端", substring = true).assertExists()
            compose.onNodeWithText("约 8 ms", substring = true).assertDoesNotExist()
            compose.runOnIdle { state = state.copy(stats = state.stats.copy(endToEndMs = 49)) }
            compose.onNodeWithText("约 49 ms", substring = true).assertExists()
        }
    }

    @Test fun pauseMasksMeasurementsAndLocksSettings() {
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing, screens = screens,
            stats = StreamStats(1920, 1080, 37, 3.2, 2.1, true, 18, 90, renderFps = 33)))
        compose.setContent { Box(Modifier.width(320.dp).height(280.dp)) { VideoScreen(state, {}, {}) } }
        compose.onNodeWithContentDescription("展开统计").performClick()
        for (value in listOf("37 FPS", "33 FPS", "3.2 Mbps", "硬解 · 2.1 ms", "18 ms", "90 FPS")) {
            compose.onNodeWithText(value, substring = true).assertExists()
        }
        compose.runOnIdle { state = state.copy(phase = Phase.Blank) }
        compose.onNodeWithTag("videoCover").assertIsDisplayed()
        compose.onNodeWithText("37 FPS").assertDoesNotExist()
        openSettingsIfNeeded()
        for (tag in listOf("videoScreen", "videoQuality", "videoFps")) compose.onNodeWithTag(tag).assertIsNotEnabled()
    }

    @Test fun fullscreenTogglesControlsAndKeepsTheSurface() {
        val surfaces = CopyOnWriteArrayList<Surface?>()
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing))
        compose.setContent {
            VideoScreen(state, { surfaces.add(it) }, {}, fullscreen = { state = state.copy(fullscreen = it) })
        }
        compose.waitUntil(5000) { surfaces.firstOrNull()?.isValid == true }
        compose.onNodeWithContentDescription("全屏").performClick()
        val video = compose.onNodeWithTag("videoStage")
        video.performTouchInput { click(percentOffset(.8f, .55f)) }
        compose.onNodeWithText("退出观看").assertDoesNotExist()
        compose.onNodeWithContentDescription("显示工具栏").assertIsDisplayed()
        video.performTouchInput { click(percentOffset(.8f, .55f)) }
        compose.onNodeWithText("退出观看").assertIsDisplayed()
        compose.onNodeWithContentDescription("退出全屏").performClick()
        compose.onNodeWithContentDescription("全屏").assertIsDisplayed()
        assertTrue(surfaces.all { it === surfaces.first() })
    }

    @Test fun pinchCanBeResetManuallyAndChangingScreensRestoresFit() {
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing, screens = screens))
        compose.setContent { VideoScreen(state, {}, {}) }
        fun zoom() {
            compose.onNodeWithTag("videoStage").performTouchInput {
                pinch(percentOffset(.45f, .45f), percentOffset(.35f, .45f),
                    percentOffset(.65f, .45f), percentOffset(.85f, .45f))
            }
            compose.onNodeWithText("重置缩放").assertIsDisplayed()
        }
        zoom()
        compose.onNodeWithText("重置缩放").performClick()
        compose.onNodeWithText("重置缩放").assertDoesNotExist()
        zoom()
        compose.runOnIdle { state = state.copy(options = state.options.copy(screen = 7)) }
        compose.onNodeWithText("重置缩放").assertDoesNotExist()
    }

    @Test fun narrowZoomKeepsResetSettingsFullscreenAndExitReachable() {
        compose.setContent {
            Box(Modifier.width(320.dp).height(280.dp)) { VideoScreen(ViewerState(phase = Phase.Viewing), {}, {}) }
        }
        compose.onNodeWithTag("videoStage").performTouchInput {
            pinch(percentOffset(.45f, .5f), percentOffset(.25f, .5f),
                percentOffset(.55f, .5f), percentOffset(.75f, .5f))
        }
        compose.onNodeWithTag("videoSettings").assertIsDisplayed()
        compose.onNodeWithContentDescription("退出观看").assertIsDisplayed()
        compose.onNodeWithContentDescription("全屏").assertIsDisplayed()
        compose.onNodeWithText("重置缩放").performClick()
        compose.onNodeWithText("退出观看").assertIsDisplayed()
    }

    @Test fun compactStatsRetainPositionAndExpansionAcrossHidingAndReconfiguration() {
        var state by mutableStateOf(ViewerState(phase = Phase.Viewing, fullscreen = true))
        compose.setContent { Box(Modifier.height(280.dp)) { VideoScreen(state, {}, {}) } }
        val handle = compose.onNodeWithTag("videoPanelHandle")
        compose.onNodeWithText("解码帧率").assertDoesNotExist()
        compose.onNodeWithContentDescription("展开统计").performClick()
        val before = handle.fetchSemanticsNode().boundsInRoot.left
        handle.performTouchInput { swipe(center, center + Offset(100f, 0f)) }
        val moved = handle.fetchSemanticsNode().boundsInRoot.left
        assertTrue(moved > before)
        compose.onNodeWithTag("videoStage").performTouchInput { click(percentOffset(.02f, .50f)) }
        handle.assertDoesNotExist()
        compose.onNodeWithContentDescription("显示工具栏").performClick()
        compose.onNodeWithText("解码帧率").assertExists()
        assertEquals(moved, handle.fetchSemanticsNode().boundsInRoot.left, 1f)
        compose.runOnIdle { state = state.copy(phase = Phase.Receiving, options = StreamOptions(quality = 3)) }
        handle.assertDoesNotExist()
        compose.runOnIdle { state = state.copy(phase = Phase.Viewing) }
        assertEquals(moved, handle.fetchSemanticsNode().boundsInRoot.left, 1f)
        compose.onNodeWithContentDescription("收起统计").performClick()
        compose.onNodeWithText("解码帧率").assertDoesNotExist()
    }
}

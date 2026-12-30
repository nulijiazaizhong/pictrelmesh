package io.github.nulijiazaizhong.pictrelmesh

import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import android.view.TextureView
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.MeshIcons
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.PictrelMeshTheme

@Composable
internal fun VideoScreen(
    state: ViewerState, surfaceChanged: (Surface?) -> Unit, leave: () -> Unit,
    configure: (StreamOptions) -> Unit = {}, fullscreen: (Boolean) -> Unit = {},
    route: (Int) -> Unit = {}, switchNode: (Int) -> Unit = {}, preferSurface: Boolean = true,
    textureChanged: (Surface?) -> Unit = surfaceChanged
) {
    PictrelMeshTheme(darkTheme = true) {
        val colors = MaterialTheme.colorScheme
        Surface(Modifier.fillMaxSize(), color = colors.background) {
            BoxWithConstraints(Modifier.safeDrawingPadding()) {
                val compact = state.fullscreen || maxWidth > maxHeight || maxHeight < 470.dp
                var controls by remember(state.fullscreen, compact, state.phase == Phase.Blank) { mutableStateOf(true) }
                val panel = remember { VideoPanelState() }
                val expanded = panel.expanded ?: (maxWidth >= 640.dp && maxHeight >= 380.dp)
                var direct by rememberSaveable { mutableStateOf(preferSurface) }
                val frames = remember { VideoPresentation() }
                var textured by remember(state.presentationNs) { mutableStateOf(frames.ready(state.presentationNs)) }
                val presented = if (direct) state.stats.renderedNs >= state.presentationNs else textured
                val viewing = state.phase == Phase.Viewing && presented
                if (direct && state.phase == Phase.Viewing && !presented) {
                    val lifecycle = LocalLifecycleOwner.current.lifecycle
                    LaunchedEffect(state.presentationNs, lifecycle) {
                        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                            delay(1500)
                            direct = false
                        }
                    }
                }
                var viewport by remember { mutableStateOf(IntSize.Zero) }
                var transform by remember(viewport, state.options.screen, state.aspect) { mutableStateOf(VideoTransform()) }
                val reset = { transform = VideoTransform() }
                val toggle = { fullscreen(!state.fullscreen) }
                val zoomed = transform.scale > 1f
                Column(Modifier.fillMaxSize()) {
                    if (!compact) {
                        Row(Modifier.fillMaxWidth().background(colors.surface).heightIn(min = 56.dp)
                            .padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(if (state.phase == Phase.Viewing) "正在观看" else "观看屏幕",
                                Modifier.weight(1f), style = MaterialTheme.typography.titleLarge,
                                maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (zoomed) ResetVideo(reset) else Text(state.input.chunked(3).joinToString(" "),
                                style = MaterialTheme.typography.labelLarge, color = colors.onSurfaceVariant)
                            FullscreenButton(false, toggle)
                        }
                    }
                    val stage = if (compact) Modifier.weight(1f) else Modifier.aspectRatio(16f / 9)
                    Box(Modifier.fillMaxWidth().then(stage).clipToBounds().onSizeChanged { viewport = it }) {
                        if (direct) {
                            VideoLayer(viewport, state.aspect, transform, surfaceChanged, state.options.fps,
                                state.stats.hostFps, state.phase == Phase.Viewing)
                        } else {
                            VideoTexture(viewport, state.aspect, transform, textureChanged) { timestamp ->
                                frames.timestamp = timestamp
                                textured = frames.ready(state.presentationNs)
                            }
                        }
                        if (!viewing) VideoCover(state.phase)
                        val gestures = if (viewing) {
                            Modifier.pointerInput(viewport, state.aspect, state.options.screen) {
                                detectTransformGestures { focus, pan, zoom, _ ->
                                    transform = transform.gesture(size.width, size.height, state.aspect,
                                        focus.x, focus.y, pan.x, pan.y, zoom)
                                }
                            }
                        } else Modifier
                        val tap = if (compact) Modifier.clickable(interactionSource = null, indication = null,
                            onClickLabel = if (controls) "隐藏工具栏" else "显示工具栏") { controls = !controls } else Modifier
                        Box(Modifier.matchParentSize().testTag("videoStage").then(gestures).then(tap))
                        if (compact && controls) {
                            Column(Modifier.fillMaxSize()) {
                                Box(Modifier.weight(1f).fillMaxWidth().padding(12.dp)) {
                                    if (viewing) FloatingVideoStats(state, panel, expanded)
                                }
                                VideoToolbar(state, configure, zoomed, reset, toggle, leave, route, switchNode)
                            }
                        } else if (compact) {
                            FilledTonalIconButton({ controls = true }, Modifier.align(Alignment.TopEnd).padding(8.dp)) {
                                Icon(MeshIcons.Watch, "显示工具栏", Modifier.size(20.dp))
                            }
                        }
                    }
                    if (!compact) {
                        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            VideoStats(state)
                            Panel { VideoSettings(state, configure, route, switchNode) }
                            Text("仅供观看 · 双指缩放，放大后可拖动画面", color = colors.onSurfaceVariant,
                                style = MaterialTheme.typography.bodySmall)
                        }
                        LeaveVideo(leave, Modifier.padding(horizontal = 16.dp, vertical = 12.dp)
                            .fillMaxWidth().heightIn(min = 52.dp))
                    }
                }
            }
        }
    }
}

@Composable
private fun VideoLayer(viewport: IntSize, aspect: Float, transform: VideoTransform,
    surfaceChanged: (Surface?) -> Unit, target: Int, host: Int?, playing: Boolean) {
    val publish by rememberUpdatedState(surfaceChanged)
    var output by remember { mutableStateOf<Surface?>(null) }
    val display = LocalView.current.display
    val maximum = remember(display) {
        val current = display?.mode
        display?.supportedModes?.filter {
            it.physicalWidth == current?.physicalWidth && it.physicalHeight == current.physicalHeight
        }?.maxOfOrNull { it.refreshRate } ?: 0f
    }
    val rate = if (playing) videoRate(target, host, maximum) else 0f
    LaunchedEffect(output, rate) {
        val surface = output ?: return@LaunchedEffect
        if (surface.isValid) try {
            surface.setFrameRate(rate, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS)
        } catch (_: RuntimeException) {
            // 部分设备拒绝刷新率提示，继续使用系统选定的模式。
        }
    }
    AndroidView(modifier = Modifier.fillMaxSize(), factory = { context ->
        SurfaceView(context).apply {
            keepScreenOn = true
            holder.addCallback(object : SurfaceHolder.Callback {
                override fun surfaceCreated(holder: SurfaceHolder) {
                    output = holder.surface
                    publish(holder.surface)
                }
                override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit
                override fun surfaceDestroyed(holder: SurfaceHolder) {
                    output = null
                    publish(null)
                }
            })
        }
    }, update = { view ->
        val (width, height) = viewport
        if (width > 0 && height > 0) {
            view.scaleX = transform.contentWidth(width, height, aspect) / width
            view.scaleY = transform.contentHeight(width, height, aspect) / height
            view.translationX = transform.x
            view.translationY = transform.y
        }
    })
}

@Composable
private fun VideoTexture(viewport: IntSize, aspect: Float, transform: VideoTransform,
    surfaceChanged: (Surface?) -> Unit, frameChanged: (Long) -> Unit) {
    val publish by rememberUpdatedState(surfaceChanged)
    val frame by rememberUpdatedState(frameChanged)
    AndroidView(modifier = Modifier.fillMaxSize(), factory = { context ->
        TextureView(context).apply {
            keepScreenOn = true
            isOpaque = false
            surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                private var surface: Surface? = null
                override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                    frame(0L)
                    surface = Surface(texture)
                    publish(surface)
                }
                override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) = Unit
                override fun onSurfaceTextureUpdated(texture: SurfaceTexture) = frame(texture.timestamp)
                override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                    frame(0L)
                    publish(null)
                    surface?.release()
                    surface = null
                    return true
                }
            }
        }
    }, update = { view ->
        val (width, height) = viewport
        if (width > 0 && height > 0) {
            view.setTransform(Matrix().apply {
                setScale(transform.contentWidth(width, height, aspect) / width,
                    transform.contentHeight(width, height, aspect) / height, width / 2f, height / 2f)
                postTranslate(transform.x, transform.y)
            })
        }
    })
}

@Composable
private fun VideoCover(phase: Phase) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().background(Color.Black).testTag("videoCover")
        .semantics { liveRegion = LiveRegionMode.Polite },
        verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally) {
        if (phase == Phase.Blank) {
            Icon(MeshIcons.Pause, null, tint = colors.tertiary)
            Text("对方已暂停分享", style = MaterialTheme.typography.titleMedium)
            Text("分享继续后会自动恢复画面", color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        } else {
            CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp)
            Text(when (phase) {
                Phase.Negotiating -> "正在协商加密通道"
                Phase.Recovering -> "正在恢复画面"
                else -> "正在接收首帧"
            }, style = MaterialTheme.typography.titleMedium)
        }
    }
}

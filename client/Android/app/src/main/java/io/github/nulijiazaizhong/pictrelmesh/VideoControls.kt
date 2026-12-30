package io.github.nulijiazaizhong.pictrelmesh

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.MeshIcons

internal object VideoIcons {
    private fun icon(name: String, path: String) = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        .addPath(pathData = PathParser().parsePathString(path).toNodes(),
            stroke = SolidColor(Color.Black), strokeLineWidth = 1.8f,
            strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round).build()

    val Full = icon("full", "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5")
    val Restore = icon("restore", "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5")
    val Up = icon("up", "M6 15l6-6 6 6")
    val Down = icon("down", "M6 9l6 6 6-6")
    val Drag = icon("drag", "M9 5h.2M15 5h.2M9 12h.2M15 12h.2M9 19h.2M15 19h.2")
}

@Composable
internal fun FullscreenButton(full: Boolean, toggle: () -> Unit) {
    IconButton(toggle, Modifier.size(48.dp)) {
        Icon(if (full) VideoIcons.Restore else VideoIcons.Full, if (full) "退出全屏" else "全屏")
    }
}

@Composable
internal fun ResetVideo(reset: () -> Unit) {
    TextButton(reset, Modifier.heightIn(min = 48.dp)) { Text("重置缩放", style = MaterialTheme.typography.labelMedium) }
}

@Composable
internal fun LeaveVideo(leave: () -> Unit, modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    Button(leave, modifier.heightIn(min = 48.dp), shape = MaterialTheme.shapes.medium,
        contentPadding = PaddingValues(horizontal = 12.dp),
        colors = ButtonDefaults.buttonColors(containerColor = colors.errorContainer, contentColor = colors.error)) {
        Icon(MeshIcons.Exit, null, Modifier.size(18.dp))
        Spacer(Modifier.width(6.dp))
        Text("退出观看")
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun VideoToolbar(state: ViewerState, configure: (StreamOptions) -> Unit, zoomed: Boolean,
    reset: () -> Unit, toggle: () -> Unit, leave: () -> Unit, route: (Int) -> Unit, switchNode: (Int) -> Unit) {
    val colors = MaterialTheme.colorScheme
    BoxWithConstraints(Modifier.fillMaxWidth().background(colors.surface.copy(alpha = .95f)).padding(8.dp)) {
        val narrow = maxWidth < (if (state.hasRoutes) 760.dp else 650.dp)
        val tight = maxWidth < 360.dp
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(if (tight) 2.dp else 6.dp)) {
            if (!narrow) {
                if (state.screens.size > 1) ScreenField(state, configure, Modifier.width(126.dp), true)
                QualityField(state, configure, Modifier.width(104.dp), true)
                FpsField(state, configure, Modifier.width(116.dp), true)
            }
            if (narrow || state.hasRoutes) {
                var open by remember { mutableStateOf(false) }
                TextButton({ open = true }, Modifier.testTag("videoSettings").heightIn(min = 48.dp),
                    contentPadding = PaddingValues(horizontal = if (tight) 4.dp else 12.dp)) {
                    Text(if (narrow) "设置" else "线路与节点")
                }
                if (open) {
                    ModalBottomSheet(onDismissRequest = { open = false },
                        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
                        containerColor = colors.surface) {
                        Column(Modifier.verticalScroll(rememberScrollState()).padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            if (narrow) VideoSettings(state, configure, route, switchNode)
                            else NetworkSettings(state, route, switchNode)
                        }
                    }
                }
            }
            Spacer(Modifier.weight(1f))
            if (zoomed) ResetVideo(reset)
            FullscreenButton(state.fullscreen, toggle)
            if (tight && zoomed) {
                FilledIconButton(leave, Modifier.size(48.dp), colors = IconButtonDefaults.filledIconButtonColors(
                    containerColor = colors.errorContainer, contentColor = colors.error)) {
                    Icon(MeshIcons.Exit, "退出观看")
                }
            } else LeaveVideo(leave)
        }
    }
}

@Composable
internal fun VideoSettings(state: ViewerState, configure: (StreamOptions) -> Unit,
    route: (Int) -> Unit, switchNode: (Int) -> Unit) {
    if (state.hasRoutes) NetworkSettings(state, route, switchNode)
    if (state.screens.size > 1) ScreenField(state, configure, Modifier.fillMaxWidth(), false)
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        QualityField(state, configure, Modifier.weight(1f), false)
        FpsField(state, configure, Modifier.weight(1f), false)
    }
    val limit = if (state.phase == Phase.Viewing) state.stats.limit else "—"
    Text("分享端帧率上限  $limit", style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun NetworkSettings(state: ViewerState, route: (Int) -> Unit, switchNode: (Int) -> Unit) {
    val network = state.network
    val colors = MaterialTheme.colorScheme
    val routes = listOf(0 to "自动（优先直连）", 1 to "直连", 2 to "中转").filter { network.available(it.first) }
    VideoField("线路", "videoRoute", routes, network.mode, routes.any { state.canRoute(it.first) },
        Modifier.fillMaxWidth(), false, route)
    val targets = remember(state.profiles, network, state.phase, state.stats.route) { state.nodeTargets }
    val nodes = (listOf(state.relayIndex) + targets).mapNotNull { index ->
        state.profiles.items.getOrNull(index)?.let { index to it.name }
    }
    VideoField("中转节点", "videoNode", nodes, state.relayIndex, targets.isNotEmpty(),
        Modifier.fillMaxWidth(), false, switchNode)
    val target = state.profiles.items.getOrNull(network.pending)?.name.orEmpty()
    val hint = when {
        network.pending >= 0 -> if (network.trial > 0) "正在试播 · $target" else "正在连接 · $target"
        network.error.isNotEmpty() -> network.error
        !network.supported -> "分享端暂不支持切换节点"
        state.phase == Phase.Viewing && targets.isEmpty() -> "请先为其他服务器启用“优先 P2P 直连”"
        else -> "仅本次观看生效，双方需保存相同节点"
    }
    Text(hint, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = MaterialTheme.typography.bodySmall,
        color = if (network.error.isNotEmpty()) colors.error else colors.onSurfaceVariant)
}

@Composable
private fun ScreenField(state: ViewerState, configure: (StreamOptions) -> Unit, modifier: Modifier, compact: Boolean) {
    val choices = listOf(0 to "全部屏幕") + state.screens.map {
        val primary = if (it.primary) " · 主屏" else ""
        it.id to "屏幕 ${it.id}$primary · ${it.width} × ${it.height}"
    }
    VideoField("观看屏幕", "videoScreen", choices, state.options.screen, state.phase == Phase.Viewing,
        modifier, compact) { configure(state.options.copy(screen = it)) }
}

@Composable
private fun QualityField(state: ViewerState, configure: (StreamOptions) -> Unit, modifier: Modifier, compact: Boolean) {
    VideoField("画质", "videoQuality", StreamOptions.qualities.mapIndexed { index, name -> index to name },
        state.options.quality, state.phase == Phase.Viewing, modifier, compact) {
        configure(state.options.copy(quality = it))
    }
}

@Composable
private fun FpsField(state: ViewerState, configure: (StreamOptions) -> Unit, modifier: Modifier, compact: Boolean) {
    VideoField("目标帧率", "videoFps", StreamOptions.rates.map { it to "$it FPS" },
        state.options.fps, state.phase == Phase.Viewing, modifier, compact) { configure(state.options.copy(fps = it)) }
}

@Composable
private fun VideoField(label: String, tag: String, choices: List<Pair<Int, String>>, current: Int, enabled: Boolean,
    modifier: Modifier, compact: Boolean, select: (Int) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val value = choices.firstOrNull { it.first == current }?.second ?: if (current == -1) "未连接" else "—"
    var open by remember(enabled, choices) { mutableStateOf(false) }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        if (!compact) Text(label, style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant)
        Box {
            OutlinedButton({ open = true }, Modifier.testTag(tag).fillMaxWidth().heightIn(min = 48.dp),
                enabled = enabled, shape = MaterialTheme.shapes.small, contentPadding = PaddingValues(horizontal = 12.dp),
                colors = ButtonDefaults.outlinedButtonColors(contentColor = colors.onSurface)) {
                Text(if (compact) value.substringBefore(" · ") else value, Modifier.weight(1f),
                    maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelLarge)
                Icon(VideoIcons.Down, label, Modifier.size(16.dp))
            }
            DropdownMenu(open, { open = false }) {
                for ((id, text) in choices) {
                    DropdownMenuItem(text = { Text(text) }, onClick = {
                        open = false
                        if (enabled && id != current) select(id)
                    }, modifier = Modifier.widthIn(min = 168.dp).semantics { selected = id == current },
                        trailingIcon = { if (id == current) Icon(MeshIcons.Check, null, tint = colors.primary) })
                }
            }
        }
    }
}

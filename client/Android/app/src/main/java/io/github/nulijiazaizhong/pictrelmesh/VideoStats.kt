package io.github.nulijiazaizhong.pictrelmesh

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.MeshIcons
import java.util.Locale
import kotlin.math.roundToInt

internal fun ColorScheme.rttColor(ms: Int?) = when {
    ms == null -> onSurfaceVariant
    ms < 80 -> primary
    ms <= 180 -> tertiary
    else -> error
}

private val StreamStats.rtt get() = rttMs?.let { "$it ms" } ?: "—"
internal val StreamStats.limit get() = hostFps?.let { "$it FPS" } ?: "—"
private val StreamStats.resolution get() = if (width > 0 && height > 0) "$width × $height" else "—"
private val StreamStats.frameRate get() = fps?.let { "$it FPS" } ?: "—"
private val StreamStats.latency get() = endToEndMs?.let { "约 $it ms" } ?: "—"
private val StreamStats.bitrate get() = mbps?.let { String.format(Locale.ROOT, "%.1f Mbps", it) } ?: "—"
private val StreamStats.decoder: String get() {
    val type = when (hardware) { true -> "硬解"; false -> "软解"; null -> "—" }
    val time = decodeMs?.let { String.format(Locale.ROOT, "%.1f ms", it) } ?: "—"
    return if (hardware == null && decodeMs == null) "—" else "$type · $time"
}

private val ViewerState.statsTitle: String get() {
    val route = if (network.trial > 0) "试播中" else stats.route?.label ?: "—"
    return "$route · ${actualNode?.name.orEmpty()}"
}

@Composable
internal fun VideoStats(state: ViewerState) {
    val colors = MaterialTheme.colorScheme
    val stats = if (state.phase == Phase.Viewing) state.stats else StreamStats()
    Panel(padding = 12.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(MeshIcons.Server, null, Modifier.size(18.dp), tint = colors.primary)
            Text(state.statsTitle, Modifier.weight(1f),
                maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            Text("RTT  ${stats.rtt}", style = MaterialTheme.typography.labelLarge, color = colors.rttColor(stats.rttMs))
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text("端到端 · 采集到渲染", style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
            Text(stats.latency, style = MaterialTheme.typography.labelLarge)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Metric("分辨率", stats.resolution)
            Metric("解码 / 渲染 FPS", "${stats.fps ?: "—"} / ${stats.renderFps ?: "—"}")
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Metric("码率", stats.bitrate)
            Metric("解码", stats.decoder)
        }
    }
}

@Composable
private fun RowScope.Metric(label: String, value: String) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.weight(1f).background(colors.surfaceContainerHighest, MaterialTheme.shapes.small)
        .semantics(mergeDescendants = true) {}.padding(horizontal = 12.dp, vertical = 8.dp)) {
        Text(value, style = MaterialTheme.typography.titleMedium)
        Text(label, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
    }
}

internal class VideoPanelState {
    var expanded by mutableStateOf<Boolean?>(null)
    var position by mutableStateOf(Offset.Zero)
}

@Composable
internal fun FloatingVideoStats(viewer: ViewerState, state: VideoPanelState, expanded: Boolean) {
    val stats = viewer.stats
    val node = viewer.actualNode?.name
    val colors = MaterialTheme.colorScheme
    var panel by remember { mutableStateOf(IntSize.Zero) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val right = (constraints.maxWidth - panel.width).coerceAtLeast(0).toFloat()
        val bottom = (constraints.maxHeight - panel.height).coerceAtLeast(0).toFloat()
        fun bounded(p: Offset) = Offset(p.x.coerceIn(0f, right), p.y.coerceIn(0f, bottom))
        Surface(Modifier.offset {
            val p = bounded(state.position)
            IntOffset(p.x.roundToInt(), p.y.roundToInt())
        }.width(if (expanded) 232.dp else 184.dp).onSizeChanged { panel = it },
            color = colors.surface.copy(alpha = .92f), contentColor = colors.onSurface,
            shape = MaterialTheme.shapes.medium) {
            Column {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Row(Modifier.weight(1f).heightIn(min = 48.dp).testTag("videoPanelHandle")
                        .pointerInput(right, bottom) {
                            detectDragGestures { change, delta ->
                                change.consume()
                                state.position = bounded(bounded(state.position) + delta)
                            }
                        }.padding(start = 8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Icon(VideoIcons.Drag, null, Modifier.size(16.dp), tint = colors.onSurfaceVariant)
                        Text(if (viewer.network.trial > 0) viewer.statsTitle else stats.route?.label ?: "—",
                            Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.labelMedium)
                        Text(stats.rtt, color = colors.rttColor(stats.rttMs), style = MaterialTheme.typography.labelMedium)
                    }
                    IconButton({ state.expanded = !expanded }) {
                        Icon(if (expanded) VideoIcons.Up else VideoIcons.Down,
                            if (expanded) "收起统计" else "展开统计", Modifier.size(18.dp))
                    }
                }
                if (expanded) {
                    HorizontalDivider()
                    Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        if (node != null) Text("节点  $node", maxLines = 1, overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.labelMedium)
                        StatLine("端到端", stats.latency)
                        StatLine("分辨率", stats.resolution)
                        StatLine("解码帧率", stats.frameRate)
                        StatLine("渲染帧率", stats.renderFps?.let { "$it FPS" } ?: "—")
                        StatLine("码率", stats.bitrate)
                        StatLine("解码", stats.decoder)
                        StatLine("分享端上限", stats.limit)
                    }
                }
            }
        }
    }
}

@Composable
private fun StatLine(label: String, value: String) {
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(label, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall)
        Text(value, style = MaterialTheme.typography.labelMedium)
    }
}

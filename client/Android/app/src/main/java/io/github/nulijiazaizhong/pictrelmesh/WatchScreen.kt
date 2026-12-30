package io.github.nulijiazaizhong.pictrelmesh

import android.content.ClipboardManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.MeshIcons
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.PictrelMeshTheme

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ViewerApp(state: ViewerState, model: ViewerModel) {
    val localNetwork = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        model.onLocalNetworkResult()
    }
    if (state.phase !in listOf(Phase.Home, Phase.Connecting, Phase.Waiting)) {
        VideoScreen(state, { model.surfaceChanged(it) }, model::leave, model::configure, model::fullscreen,
            model::route, model::switchNode, textureChanged = { model.surfaceChanged(it, true) })
        return
    }
    var editor by rememberSaveable(state.link, state.profiles) { mutableStateOf<Int?>(null) }
    val add = { editor = -1 }
    val keyboard = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val ready = state.phase == Phase.Home && !state.loading && !state.saving
    PictrelMeshTheme(state.dark ?: isSystemInDarkTheme()) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Column(Modifier.safeDrawingPadding()) {
                if (!keyboard) AppBar(state.servers, state.dark, model::theme)
                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
                    when {
                        state.loading -> CircularProgressIndicator(Modifier.align(Alignment.Center))
                        state.phase != Phase.Home -> WaitingScreen(state, model::leave)
                        state.servers -> ServerScreen(state, model::select, { editor = it }, add, model::dismissLink)
                        else -> WatchScreen(state, model::input, { model.showServers(true) }, add,
                            model::select, model::dismissLink) { model.requestWatch(state, localNetwork::launch) }
                    }
                }
                if (!keyboard) {
                    HorizontalDivider()
                    NavigationBar(containerColor = MaterialTheme.colorScheme.surface,
                        windowInsets = WindowInsets(0, 0, 0, 0)) {
                        for (servers in listOf(false, true)) {
                            NavigationBarItem(
                                selected = state.servers == servers, enabled = ready,
                                onClick = { model.showServers(servers) },
                                icon = { Icon(if (servers) MeshIcons.Server else MeshIcons.Watch, null) },
                                label = { Text(if (servers) "服务器" else "观看") },
                                colors = NavigationBarItemDefaults.colors(
                                    selectedIconColor = MaterialTheme.colorScheme.primary,
                                    selectedTextColor = MaterialTheme.colorScheme.primary
                                )
                            )
                        }
                    }
                }
            }
        }
        editor?.let { position ->
            val index = position.takeIf { it >= 0 }
            val close = { if (!state.saving) editor = null }
            ModalBottomSheet(onDismissRequest = close,
                sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
                containerColor = MaterialTheme.colorScheme.surface) {
                ServerEditor(state, index, { profile ->
                    if (index != null && state.profiles.items[index] == profile) close()
                    else model.save(profile, index)
                }, { model.delete(position) }, close)
            }
        }
    }
}

@Composable
private fun AppBar(servers: Boolean, dark: Boolean?, theme: (Boolean?) -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(Modifier.fillMaxWidth().background(colors.surface).heightIn(min = 64.dp).padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_launcher_foreground), null,
            Modifier.size(30.dp).background(colors.primary, MaterialTheme.shapes.small), tint = colors.onPrimary)
        Text(if (servers) "服务器" else "PictrelMesh", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
        Box {
            var expanded by remember { mutableStateOf(false) }
            OutlinedIconButton({ expanded = true }, Modifier.size(48.dp), shape = MaterialTheme.shapes.medium) {
                Icon(MeshIcons.Sun, "切换主题", Modifier.size(20.dp))
            }
            DropdownMenu(expanded, { expanded = false }) {
                for ((choice, label) in listOf(null to "跟随系统", false to "浅色", true to "深色")) {
                    DropdownMenuItem(text = { Text(label) }, onClick = { expanded = false; theme(choice) },
                        modifier = Modifier.widthIn(min = 200.dp).semantics { selected = dark == choice },
                        leadingIcon = { if (dark == choice) Icon(MeshIcons.Check, null, tint = colors.primary) })
                }
            }
        }
    }
}

@Composable
internal fun Panel(
    color: Color = MaterialTheme.colorScheme.surface,
    padding: Dp = 16.dp,
    content: @Composable ColumnScope.() -> Unit
) {
    Surface(Modifier.fillMaxWidth(), shape = MaterialTheme.shapes.large, color = color) {
        Column(Modifier.padding(padding), verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
    }
}

@Composable
internal fun InlineError(message: String) {
    if (message.isNotEmpty()) Text(message, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
}

@Composable
internal fun WatchScreen(
    state: ViewerState, input: (String) -> Unit, servers: () -> Unit, add: () -> Unit,
    select: (Int) -> Unit, dismiss: () -> Unit, join: () -> Unit
) {
    val colors = MaterialTheme.colorScheme
    val link = state.link
    val current = state.profiles.current
    val empty = current == null && link == null
    val focus = LocalFocusManager.current
    Column(Modifier.widthIn(max = 620.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)) {
        if (empty) {
            EmptyServers(add)
            InlineError(state.error)
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(if (link == null) "输入分享 ID" else "确认观看请求", style = MaterialTheme.typography.headlineSmall)
                Text(if (link == null) "输入对方发来的 9 位数字，或粘贴房间链接。" else "请核对房间号和服务器，再向分享者发送请求。",
                    color = colors.onSurfaceVariant)
            }
            Panel {
                if (link == null) {
                    IdField(state.input, input)
                } else {
                    RoomTarget(link, dismiss)
                    val matches = state.profiles.items.indices.filter {
                        link.origin == null || state.profiles.items[it].origin() == link.origin
                    }
                    if (matches.isEmpty()) {
                        Text("还没有匹配的服务器。请向分享者索取服务器地址和公钥。", color = colors.onSurfaceVariant)
                        AddServerButton(add)
                    } else {
                        Text(if (state.canJoin) "观看服务器" else "请选择观看服务器", style = MaterialTheme.typography.labelMedium)
                        for (index in matches) {
                            ServerRow(state.profiles.items[index], state.canJoin && index == state.profiles.selected,
                                !state.saving, { select(index) })
                        }
                    }
                }
                InlineError(state.error)
                if (link == null || state.profiles.items.any { link.origin == null || it.origin() == link.origin }) {
                    if (Build.VERSION.SDK_INT >= 37 && current?.preferP2p == true && state.canJoin) {
                        Text("允许访问本地网络可在局域网内直连。拒绝后仍可尝试公网直连或中转。",
                            style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                    }
                    Button({ focus.clearFocus(); join() }, Modifier.fillMaxWidth().heightIn(min = 52.dp),
                        enabled = state.canJoin, shape = MaterialTheme.shapes.medium) {
                        Text(if (state.error.isNotEmpty() && state.canJoin) "重新请求" else "请求观看")
                    }
                }
            }
            if (current != null && link == null) {
                Panel(colors.surfaceContainerHighest) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(MeshIcons.Server, null, Modifier.size(18.dp), tint = colors.primary)
                        Text(current.name, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
                        TextButton(servers, Modifier.heightIn(min = 48.dp), enabled = !state.saving) { Text("切换") }
                    }
                    ServerAddress(current)
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(MeshIcons.Lock, null, Modifier.size(18.dp), tint = colors.onSurfaceVariant)
            Text("无需登录，仅供观看。键盘和鼠标由分享者操作。", style = MaterialTheme.typography.bodySmall,
                color = colors.onSurfaceVariant)
        }
    }
}

@Composable
internal fun RoomTarget(room: Room, dismiss: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(room.id.chunked(3).joinToString(" "), Modifier.weight(1f), style = MaterialTheme.typography.displaySmall)
        TextButton(dismiss, Modifier.heightIn(min = 48.dp)) { Text("取消") }
    }
    Text(if (room.origin == null) "分享 ID 未指定站点，请核对所选服务器。" else "链接站点",
        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    room.origin?.let { Text(it, fontFamily = FontFamily.Monospace) }
}

private val groupedId = VisualTransformation { value ->
    val text = value.text.chunked(3).joinToString(" ")
    TransformedText(AnnotatedString(text), object : OffsetMapping {
        override fun originalToTransformed(offset: Int) = (offset + offset / 3).coerceAtMost(text.length)
        override fun transformedToOriginal(offset: Int) = offset - offset / 4
    })
}

@Composable
private fun IdField(value: String, input: (String) -> Unit) {
    val focus = LocalFocusManager.current
    val clipboard = LocalContext.current.getSystemService(ClipboardManager::class.java)
    var pasteError by remember(value) { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("分享 ID", Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium)
        TextButton({
            val clip = clipboard?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
            val text = clip?.text?.toString() ?: clip?.uri?.toString()
            pasteError = text.isNullOrBlank()
            if (!text.isNullOrBlank()) { focus.clearFocus(); input(text) }
        }, Modifier.heightIn(min = 48.dp)) { Text("粘贴") }
    }
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val size = with(LocalDensity.current) { ((maxWidth - 36.dp) / 7.2f).toSp().value.coerceIn(12f, 34f).sp }
        OutlinedTextField(value, input,
            Modifier.fillMaxWidth().heightIn(min = 72.dp).semantics { contentDescription = "分享 ID" },
            textStyle = MaterialTheme.typography.displaySmall.copy(fontSize = size, lineHeight = size * 1.2f,
                textAlign = TextAlign.Center, letterSpacing = 0.sp),
            placeholder = {
                Text("123 456 789", Modifier.fillMaxWidth(), textAlign = TextAlign.Center,
                    fontSize = size, fontFamily = FontFamily.Monospace, color = MaterialTheme.colorScheme.onSurfaceVariant)
            },
            singleLine = true, visualTransformation = groupedId, shape = MaterialTheme.shapes.medium,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }))
    }
    if (pasteError) InlineError("剪贴板中没有文字，请先复制分享 ID 或房间链接。")
}

@Composable
internal fun WaitingScreen(state: ViewerState, leave: () -> Unit) {
    val waiting = state.phase == Phase.Waiting
    val colors = MaterialTheme.colorScheme
    val progress = (state.seconds / 30f).coerceIn(0f, 1f)
    Column(Modifier.widthIn(max = 620.dp).fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Panel {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                    Text(if (waiting) "等待分享者确认" else "正在连接服务器", style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                }
                if (waiting) LinearProgressIndicator({ progress }, Modifier.fillMaxWidth(), trackColor = colors.outlineVariant)
                else LinearProgressIndicator(Modifier.fillMaxWidth())
                Column {
                    WaitStep(if (waiting) MeshIcons.Check else MeshIcons.Server,
                        (if (waiting) "已连接节点 " else "连接节点 ") + state.profiles.current?.name.orEmpty(), true)
                    HorizontalDivider()
                    Row(Modifier.heightIn(min = 52.dp), horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        if (waiting) CircularProgressIndicator({ progress }, Modifier.size(18.dp), color = colors.tertiary,
                            strokeWidth = 2.dp, trackColor = colors.outlineVariant)
                        else Icon(MeshIcons.Watch, null, Modifier.size(18.dp), tint = colors.onSurfaceVariant)
                        Text("等待分享者允许观看", Modifier.weight(1f), color = if (waiting) colors.onSurface else colors.onSurfaceVariant)
                        if (waiting) Text("剩余 ${state.seconds} 秒", style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontFamily.Monospace, color = colors.tertiary)
                    }
                    HorizontalDivider()
                    WaitStep(MeshIcons.Lock, "协商加密通道", false)
                }
            }
            Panel(colors.surfaceContainerHighest) {
                Text("房间号", style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                Text(state.input.chunked(3).joinToString(" "), style = MaterialTheme.typography.displaySmall)
                Text("如果分享者拒绝或请求超时，可以用这个房间号重新请求。",
                    style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
            }
        }
        OutlinedButton(leave, Modifier.fillMaxWidth().heightIn(min = 52.dp), shape = MaterialTheme.shapes.medium,
            border = BorderStroke(1.dp, colors.outline), colors = ButtonDefaults.outlinedButtonColors(
                containerColor = colors.surface, contentColor = colors.onSurface)) { Text("取消请求") }
    }
}

@Composable
private fun WaitStep(icon: ImageVector, label: String, active: Boolean) {
    val colors = MaterialTheme.colorScheme
    Row(Modifier.heightIn(min = 52.dp), horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, null, Modifier.size(18.dp), tint = if (active) colors.primary else colors.onSurfaceVariant)
        Text(label, color = if (active) colors.onSurface else colors.onSurfaceVariant)
    }
}

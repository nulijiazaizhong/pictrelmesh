package io.github.nulijiazaizhong.pictrelmesh

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.nulijiazaizhong.pictrelmesh.ui.theme.MeshIcons

private const val siteVerification = "直连和节点中转使用公钥验证服务器。网页中转使用 HTTPS 证书验证站点。"

@Composable
internal fun ServerScreen(
    state: ViewerState, select: (Int) -> Unit, edit: (Int) -> Unit, add: () -> Unit, dismiss: () -> Unit
) {
    val colors = MaterialTheme.colorScheme
    val items = state.profiles.items
    Box(Modifier.widthIn(max = 620.dp).fillMaxSize()) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            state.link?.let { room -> Panel { RoomTarget(room, dismiss) } }
            InlineError(state.error)
            if (items.isEmpty()) {
                EmptyServers(add)
            } else {
                Text(if (state.link?.origin == null) "请选择与分享者相同的服务器。" else "请选择与链接站点匹配的服务器。",
                    color = colors.onSurfaceVariant)
                Panel(padding = 8.dp) {
                    Column(Modifier.selectableGroup()) {
                        items.forEachIndexed { index, server ->
                            if (index > 0) HorizontalDivider()
                            val matches = state.link?.origin?.let { it == server.origin() } ?: true
                            ServerRow(server, index == state.profiles.selected, !state.saving && matches,
                                { select(index) }, { edit(index) }, !state.saving)
                        }
                    }
                }
            }
            Panel(colors.surfaceContainerHighest) {
                Icon(MeshIcons.Lock, null, Modifier.size(18.dp).align(Alignment.CenterHorizontally), tint = colors.primary)
                Text(siteVerification, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
            }
            Spacer(Modifier.height(64.dp))
        }
        if (items.isNotEmpty() && !state.saving) {
            FloatingActionButton(add, Modifier.align(Alignment.BottomEnd).padding(16.dp),
                containerColor = colors.primary, contentColor = colors.onPrimary) {
                Icon(MeshIcons.Add, "添加服务器")
            }
        }
    }
}

@Composable
internal fun EmptyServers(add: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("先添加服务器", style = MaterialTheme.typography.headlineSmall)
        Text("请向分享者索取服务器地址和公钥。使用同一台服务器，才能通过分享 ID 或房间链接观看。",
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    AddServerButton(add)
}

@Composable
internal fun AddServerButton(add: () -> Unit) {
    Button(add, Modifier.fillMaxWidth().heightIn(min = 52.dp), shape = MaterialTheme.shapes.medium) {
        Icon(MeshIcons.Add, null, Modifier.size(20.dp))
        Spacer(Modifier.width(8.dp))
        Text("添加服务器")
    }
}

@Composable
internal fun ServerAddress(server: ServerProfile) {
    val host = if (':' in server.host) server.host else "${server.host}:${server.port}"
    Text(if (server.preferP2p) "优先 P2P 直连" else "网页中转", style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    Text(if (server.webOrigin == null && server.preferP2p) host else "$host\n${server.origin()}",
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace)
}

@Composable
internal fun ServerRow(
    server: ServerProfile, selected: Boolean, enabled: Boolean, select: () -> Unit,
    edit: (() -> Unit)? = null, editable: Boolean = true
) {
    val colors = MaterialTheme.colorScheme
    val shape = MaterialTheme.shapes.medium
    Row(Modifier.fillMaxWidth().clip(shape).then(if (selected) Modifier.background(colors.primary.copy(alpha = 0.08f)) else Modifier),
        verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).selectable(selected, enabled, Role.RadioButton, onClick = select)
            .heightIn(min = 72.dp).padding(10.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Icon(if (selected) MeshIcons.Check else MeshIcons.Server, null, Modifier.size(20.dp),
                tint = if (selected) colors.primary else colors.onSurfaceVariant)
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(server.name, style = MaterialTheme.typography.titleMedium)
                ServerAddress(server)
            }
        }
        if (edit != null) {
            OutlinedIconButton(edit, Modifier.padding(end = 8.dp).size(48.dp), enabled = editable, shape = shape) {
                Icon(MeshIcons.Edit, "编辑${server.name}", Modifier.size(18.dp))
            }
        }
    }
}

@Composable
internal fun ServerEditor(
    state: ViewerState, index: Int?, save: (ServerProfile) -> Unit, delete: () -> Unit, dismiss: () -> Unit
) {
    val original = index?.let(state.profiles.items::getOrNull)
    var name by rememberSaveable { mutableStateOf(original?.name.orEmpty()) }
    var host by rememberSaveable { mutableStateOf(original?.host.orEmpty()) }
    var site by rememberSaveable { mutableStateOf(if (index == null) state.link?.origin.orEmpty() else original?.webOrigin.orEmpty()) }
    var key by rememberSaveable { mutableStateOf(original?.key.orEmpty()) }
    var preferP2p by rememberSaveable { mutableStateOf(original?.preferP2p ?: true) }
    var submitted by rememberSaveable { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val enabled = !state.saving
    val address = host.trim()
    val node = httpsUri("https://$address")
    val profile = ServerProfile(name, address, key, site, preferP2p)
    val normalized = profile.normalized()
    val nameError = when {
        name.isBlank() -> "请输入服务器名称"
        state.profiles.items.withIndex().any { (i, p) -> i != index && p.name.equals(name.trim(), true) } -> "服务器名称已存在"
        else -> null
    }
    val hostError = if (node == null || node.rawAuthority != address || node.port == 65535)
        "请填写域名或 IPv4 地址，可附端口 1–65534" else null
    val siteError = if (site.isNotBlank() && profile.originOrNull() == null) "请输入 HTTPS 站点地址" else null
    val keyError = when {
        key.isBlank() -> "请输入节点公钥"
        normalized == null && hostError == null && siteError == null && name.isNotBlank() -> "请输入 32 字节公钥的 Base64 文本"
        else -> null
    }
    Column(Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(if (index == null) "添加服务器" else "编辑服务器", style = MaterialTheme.typography.titleLarge)
        ServerField("服务器名称", name, "便于识别的名称", enabled, nameError.takeIf { submitted }) { name = it }
        ServerField("服务器地址", host, "域名或 IPv4，默认端口 21116", enabled, hostError.takeIf { submitted },
            type = KeyboardType.Uri) { host = it }
        ServerField("节点公钥", key, "粘贴服务器提供的公钥", enabled, keyError.takeIf { submitted },
            type = KeyboardType.Ascii) { key = it }
        ServerField("网页地址（可选）", site, "默认使用服务器域名和 443 端口", enabled, siteError.takeIf { submitted },
            Modifier.testTag("webOrigin"), KeyboardType.Uri) { site = it }
        Row(Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium)
            .toggleable(preferP2p, enabled, Role.Switch) { preferP2p = it }.heightIn(min = 52.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("优先 P2P 直连", style = MaterialTheme.typography.titleMedium)
                Text(if (preferP2p) "用公钥验证节点，无法直连时尝试中转。"
                    else "网页中转通过 HTTPS 证书验证站点，使用 WebSocket 观看。",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Switch(checked = preferP2p, onCheckedChange = null, enabled = enabled)
        }
        if (submitted) InlineError(state.error)
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            OutlinedButton(dismiss, Modifier.weight(1f).heightIn(min = 52.dp), enabled = enabled,
                shape = MaterialTheme.shapes.medium) { Text("取消") }
            Button({
                submitted = true
                if (normalized != null && nameError == null) save(normalized)
            }, Modifier.weight(1f).heightIn(min = 52.dp), enabled = enabled,
                shape = MaterialTheme.shapes.medium) { Text(if (enabled) "保存" else "正在保存") }
        }
        if (original != null) {
            TextButton({ deleting = true }, Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = enabled) {
                Text("删除服务器", color = MaterialTheme.colorScheme.error)
            }
        }
    }
    if (deleting && original != null) {
        AlertDialog(onDismissRequest = { deleting = false }, title = { Text("删除服务器？") },
            text = { Text("将从本机移除「${original.name}」的配置。") },
            confirmButton = {
                TextButton({ deleting = false; submitted = true; delete() }, Modifier.heightIn(min = 48.dp)) {
                    Text("删除", color = MaterialTheme.colorScheme.error)
                }
            }, dismissButton = { TextButton({ deleting = false }, Modifier.heightIn(min = 48.dp)) { Text("取消") } })
    }
}

@Composable
private fun ServerField(
    label: String, value: String, hint: String, enabled: Boolean, error: String?,
    modifier: Modifier = Modifier, type: KeyboardType = KeyboardType.Text, change: (String) -> Unit
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedTextField(value, change, modifier.fillMaxWidth().semantics { contentDescription = label },
            enabled = enabled, singleLine = true, isError = error != null, shape = MaterialTheme.shapes.medium,
            placeholder = { Text(hint, style = MaterialTheme.typography.bodySmall) },
            keyboardOptions = KeyboardOptions(keyboardType = type))
        InlineError(error.orEmpty())
    }
}

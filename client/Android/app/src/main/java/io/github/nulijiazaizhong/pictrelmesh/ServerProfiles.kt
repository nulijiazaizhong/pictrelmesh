package io.github.nulijiazaizhong.pictrelmesh

import android.content.Context
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.util.Base64

data class ServerProfile(
    val name: String,
    val host: String,
    val key: String,
    val webOrigin: String? = null,
    val preferP2p: Boolean = true
) {
    internal val nodeHost get() = if (preferP2p) host else ""
    internal val nodeKey get() = if (preferP2p) key else ""
    val port: Int get() = host.trim().substringAfter(':', "21116").toInt()

    fun origin(): String = requireNotNull(originOrNull())

    internal fun originOrNull(): String? {
        val address = webOrigin.orEmpty().trim().ifEmpty { host.trim().substringBefore(':') }
        val uri = httpsUri(if ("://" in address) address else "https://$address") ?: return null
        if (uri.rawPath !in listOf("", "/") || uri.rawQuery != null || uri.rawFragment != null) return null
        return uri.origin()
    }

    fun normalized(): ServerProfile? {
        if (name.isBlank()) return null
        val node = httpsUri("https://${host.trim()}") ?: return null
        if (node.rawAuthority != host.trim() || node.port == 65535) return null
        val site = originOrNull() ?: return null
        val decoded = try {
            Base64.getDecoder().decode(key.trim().replace('-', '+').replace('_', '/'))
        } catch (_: IllegalArgumentException) {
            return null
        }
        if (decoded.size != 32) return null
        return copy(
            name = name.trim(), host = host.trim(), key = Base64.getEncoder().encodeToString(decoded),
            webOrigin = site.takeUnless { webOrigin.isNullOrBlank() }
        )
    }
}

data class Profiles(val items: List<ServerProfile> = emptyList(), val selected: Int = -1) {
    val current: ServerProfile? get() = items.getOrNull(selected)

    fun retainedRoom(next: Profiles, room: Room?): Room? =
        room?.takeIf { current != null && current == next.current }

    fun normalized(): Profiles? {
        if (items.isEmpty()) return takeIf { selected == -1 }
        if (selected !in items.indices) return null
        val names = mutableSetOf<String>()
        val clean = items.map {
            val item = it.normalized() ?: return null
            if (!names.add(item.name.lowercase())) return null
            item
        }
        return Profiles(clean, selected)
    }
}

class ServerProfiles(context: Context) {
    private val file = context.noBackupFilesDir.resolve("profiles.json")

    fun load(): Profiles = try {
        val json = JSONObject(file.readText())
        val rows = json.getJSONArray("profiles")
        val items = List(rows.length()) { index ->
            val row = rows.getJSONObject(index)
            ServerProfile(
                row.getString("name"), row.getString("host"), row.getString("key"),
                row.optString("webOrigin").ifBlank { null }, row.optBoolean("preferP2p", false)
            )
        }
        Profiles(items, json.getInt("selected")).normalized() ?: Profiles()
    } catch (_: IOException) {
        Profiles()
    } catch (_: JSONException) {
        Profiles()
    }

    fun save(profiles: Profiles): Boolean {
        val clean = profiles.normalized() ?: return false
        val rows = JSONArray()
        for (item in clean.items) {
            rows.put(JSONObject().put("name", item.name).put("host", item.host)
                .put("key", item.key).put("webOrigin", item.webOrigin).put("preferP2p", item.preferP2p))
        }
        val json = JSONObject().put("profiles", rows).put("selected", clean.selected)
        return synchronized(ServerProfiles::class.java) {
            val temp = file.resolveSibling("profiles.json.tmp")
            try {
                temp.outputStream().use {
                    it.write(json.toString().toByteArray())
                    it.fd.sync()
                }
                Files.move(temp.toPath(), file.toPath(), ATOMIC_MOVE)
                true
            } catch (_: IOException) {
                if (temp.isFile) temp.delete()
                false
            }
        }
    }
}

package io.github.nulijiazaizhong.pictrelmesh

import java.net.URI
import java.net.URISyntaxException

data class Room(val id: String, val origin: String?) {
    fun requiresSelection(profiles: Profiles): Boolean {
        val current = profiles.current ?: return true
        if (origin == null) return false
        return current.originOrNull() != origin || profiles.items.count { it.originOrNull() == origin } != 1
    }
}

private val shareId = Regex("[0-9]{9}")
private val roomPath = Regex("/room/([0-9]{9})/?")
private val domainLabel = Regex("[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?")

fun parseRoom(input: String): Room? {
    val text = input.trim()
    val id = text.replace(" ", "")
    if (shareId.matches(id)) return Room(id, null)
    val uri = httpsUri(text) ?: return null
    val match = roomPath.matchEntire(uri.rawPath) ?: return null
    return Room(match.groupValues[1], uri.origin())
}

internal fun httpsUri(text: String): URI? {
    val uri = try {
        URI(text)
    } catch (_: URISyntaxException) {
        return null
    }
    if (!uri.scheme.equals("https", ignoreCase = true)) return null
    val host = uri.host ?: return null
    val authority = uri.rawAuthority ?: return null
    if (authority.substringBefore(':') != host || host.length > 253) return null
    if (':' in authority) {
        val port = authority.substringAfter(':')
        if (port.any { it !in '0'..'9' } || port.toIntOrNull() !in 1..65535) return null
    }
    val labels = host.split('.')
    if (!labels.all(domainLabel::matches)) return null
    if (labels.last().all { it in '0'..'9' }) {
        if (labels.size != 4) return null
        for (label in labels) {
            val octet = label.toIntOrNull() ?: return null
            if (octet !in 0..255 || octet.toString() != label) return null
        }
    }
    return uri
}

internal fun URI.origin(): String = "https://${host.lowercase()}" +
    if (port == -1 || port == 443) "" else ":$port"

package io.github.nulijiazaizhong.pictrelmesh

data class NetworkStatus(
    val mask: Int = 0, val mode: Int = 0, val supported: Boolean = false,
    val active: Int = -1, val pending: Int = -1, val trial: Long = 0L, val error: String = ""
) {
    fun available(mode: Int) = mask != 0 && mode in 0..2 && mask and mode == mode

    internal fun updated(next: NetworkStatus, accepted: Boolean? = null): NetworkStatus {
        if (accepted == true || next.pending >= 0 || next.error.isNotEmpty()) return next
        val rejected = "当前线路或节点不可用，请重试"
        if (accepted == false) return next.copy(error = rejected)
        return if (error == rejected && copy(error = "") == next) this else next
    }

    companion object {
        fun parse(value: String): NetworkStatus {
            val fields = value.trim().split(' ', limit = 7)
            if (fields.size < 6) return NetworkStatus()
            val (mask, mode, supported, active, pending) = fields.take(5).map { it.toIntOrNull() ?: return NetworkStatus() }
            val trial = fields[5].toLongOrNull() ?: return NetworkStatus()
            if (mask !in 0..3 || mode !in 0..2 || supported !in 0..1 || active < -1 || pending < -1 ||
                trial !in 0L..Int.MAX_VALUE.toLong() || trial > 0 && pending == -1) return NetworkStatus()
            return NetworkStatus(mask, mode, supported == 1, active, pending, trial, fields.getOrNull(6).orEmpty())
        }
    }
}

internal val ViewerState.hasRoutes get() = network.mask != 0 && stats.route != StreamRoute.Web &&
    profiles.current?.preferP2p == true
internal val ViewerState.relayIndex get() = when {
    !network.available(2) -> -1
    network.active == -1 -> profiles.selected
    else -> network.active
}
internal val ViewerState.actualNode get() = when {
    network.trial > 0 -> profiles.items.getOrNull(network.pending)
    stats.route == StreamRoute.Relay -> profiles.items.getOrNull(relayIndex)
    else -> profiles.current
}
private val ViewerState.canSwitch get() = hasRoutes && phase == Phase.Viewing && network.pending == -1
internal fun ViewerState.canRoute(mode: Int) = canSwitch && mode != network.mode && network.available(mode)

private val ServerProfile.nodeId get() = Triple(host.substringBefore(':').lowercase(), port, key)

internal val ViewerState.nodeTargets: List<Int> get() {
    if (!canSwitch || !network.supported) return emptyList()
    val initial = profiles.current?.normalized() ?: return emptyList()
    val active = profiles.items.getOrNull(relayIndex)?.normalized()
    val seen = mutableSetOf<Triple<String, Int, String>>()
    if (active != null) seen.add(active.nodeId)
    return profiles.items.indices.filter { index ->
        val node = profiles.items[index].takeIf { it.preferP2p }?.normalized() ?: return@filter false
        val id = node.nodeId
        (index == profiles.selected || id != initial.nodeId) && seen.add(id)
    }
}

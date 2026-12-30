package io.github.nulijiazaizhong.pictrelmesh

import android.Manifest
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import android.view.Surface
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class Phase { Home, Connecting, Waiting, Negotiating, Receiving, Viewing, Blank, Recovering }

data class ViewerState(
    val profiles: Profiles = Profiles(),
    val loading: Boolean = false,
    val saving: Boolean = false,
    val servers: Boolean = false,
    val input: String = "",
    val link: Room? = null,
    val error: String = "",
    val phase: Phase = Phase.Home,
    val dark: Boolean? = null,
    val seconds: Int = 30,
    val aspect: Float = 16f / 9,
    val confirmed: ServerProfile? = null,
    val options: StreamOptions = StreamOptions(),
    val screens: List<SharedScreen> = emptyList(),
    val stats: StreamStats = StreamStats(),
    val network: NetworkStatus = NetworkStatus(),
    val fullscreen: Boolean = false,
    val presentationNs: Long = 0L
) {
    fun withProfiles(next: Profiles, select: Boolean): ViewerState {
        val keep = link?.origin != null || profiles.current == next.current
        return copy(profiles = next, saving = false, servers = servers && !select,
            input = if (keep) input else "", link = if (keep) link else null,
            confirmed = if (select) next.current else null)
    }

    internal fun needsLocalNetworkPermission(sdk: Int, granted: Boolean) =
        sdk >= 37 && !granted && canJoin && profiles.current?.preferP2p == true

    val canJoin: Boolean get() {
        val profile = profiles.current ?: return false
        if (loading || saving || phase != Phase.Home || input.length != 9 || input.any { it !in '0'..'9' }) return false
        val room = link ?: return true
        return room.id == input && (!room.requiresSelection(profiles) ||
            (profile == confirmed && room.origin == profile.origin()))
    }
}

internal class PendingWatch {
    private var requested: ViewerState? = null

    fun request(state: ViewerState): Boolean {
        if (requested != null) return false
        requested = state
        return true
    }

    fun cancel() { requested = null }

    fun consume(current: ViewerState): Boolean {
        val matches = requested === current
        cancel()
        return matches
    }
}

internal class WatchRecovery {
    private val pending = PendingWatch()
    private var resuming = false

    fun background(phase: Phase) {
        resuming = phase != Phase.Home && phase != Phase.Connecting && phase != Phase.Waiting
    }

    fun foregroundUpdate(phase: Phase) {
        if (phase == Phase.Viewing || phase == Phase.Blank) resuming = false
    }

    fun ended(home: ViewerState, disconnected: Boolean) {
        pending.cancel()
        if (resuming && disconnected && home.canJoin) pending.request(home)
        resuming = false
    }

    fun consume(current: ViewerState) = pending.consume(current)
}

class ViewerModel(app: Application) : AndroidViewModel(app) {
    private val pendingWatch = PendingWatch()
    private val recovery = WatchRecovery()
    private val store = ServerProfiles(app)
    private val settings = app.getSharedPreferences("appearance", Context.MODE_PRIVATE)
    private val mutable = MutableStateFlow(ViewerState(loading = true,
        dark = if (settings.contains("dark")) settings.getBoolean("dark", false) else null))
    val state = mutable.asStateFlow()
    private var player: Playback? = null
    private var active = false
    private var countdown: Job? = null
    private var generation = 0L

    init {
        viewModelScope.launch {
            val saved = withContext(Dispatchers.IO) { store.load() }
            mutable.update { it.copy(loading = false, profiles = saved) }
        }
    }

    fun theme(dark: Boolean?) {
        settings.edit { if (dark == null) remove("dark") else putBoolean("dark", dark) }
        mutable.update { it.copy(dark = dark) }
    }

    fun showServers(show: Boolean) {
        if (player == null && !state.value.saving) mutable.update { it.copy(servers = show, error = "") }
    }

    fun input(value: String) {
        if (player != null) return
        val digits = value.replace(" ", "")
        when {
            digits.length <= 9 && digits.all { it in '0'..'9' } -> mutable.update {
                it.copy(input = digits, link = null, confirmed = null, error = "")
            }
            else -> parseRoom(value)?.let(::receive) ?: mutable.update {
                it.copy(input = "", link = null, confirmed = null, error = "请输入 9 位数字或完整的 HTTPS 房间链接")
            }
        }
    }

    fun receive(room: Room) {
        if (player != null) return
        mutable.update { it.copy(input = room.id, link = room, error = "", servers = false, confirmed = null) }
    }

    fun dismissLink() = input("")

    fun save(profile: ServerProfile, index: Int?) {
        val old = state.value.profiles
        if (index != null && index !in old.items.indices) return
        val items = old.items.toMutableList()
        if (index == null) items.add(profile) else items[index] = profile
        persist(Profiles(items, if (index == null) items.lastIndex else old.selected), index == null)
    }

    fun delete(index: Int) {
        val old = state.value.profiles
        if (index !in old.items.indices) return
        val items = old.items.toMutableList().apply { removeAt(index) }
        val selected = if (items.isEmpty()) -1 else items.indexOf(old.current).coerceAtLeast(0)
        persist(Profiles(items, selected), false)
    }

    fun select(index: Int) {
        val profiles = state.value.profiles
        if (index in profiles.items.indices) persist(profiles.copy(selected = index), true)
    }

    private fun persist(profiles: Profiles, select: Boolean) {
        if (player != null || state.value.saving || state.value.loading) return
        val valid = profiles.normalized()
        if (valid == null) {
            mutable.update { it.copy(error = "请检查服务器名称、地址和公钥，名称不能重复") }
            return
        }
        mutable.update { it.copy(saving = true, error = "") }
        viewModelScope.launch {
            val saved = withContext(Dispatchers.IO) { store.save(valid) }
            mutable.update { old ->
                if (!saved) old.copy(saving = false, error = "保存失败，请检查设备存储空间后重试")
                else old.withProfiles(valid, select)
            }
        }
    }

    internal fun requestWatch(rendered: ViewerState, ask: (String) -> Unit) {
        val current = state.value
        if (current != rendered || !active || !current.canJoin || current.servers) return
        if (Build.VERSION.SDK_INT >= 37) {
            val permission = Manifest.permission.ACCESS_LOCAL_NETWORK
            val granted = getApplication<Application>().checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
            if (current.needsLocalNetworkPermission(Build.VERSION.SDK_INT, granted)) {
                if (pendingWatch.request(current)) ask(permission)
                return
            }
        }
        join(current)
    }

    internal fun onLocalNetworkResult() {
        val current = state.value
        if (pendingWatch.consume(current) && active) join(current)
    }

    private fun join(current: ViewerState) {
        val profile = current.profiles.current ?: return
        val session = ++generation
        mutable.update { it.copy(phase = Phase.Connecting, error = "", seconds = 30, servers = false) }
        player = Playback(profile, current.input, active, { stats, screens, options, network ->
            viewModelScope.launch {
                if (session == generation) mutable.update {
                    it.copy(stats = stats, screens = screens, options = options, network = network)
                }
            }
        }) { phase, aspect, error, presentationNs ->
            viewModelScope.launch {
                if (session != generation) return@launch
                if (error != null) {
                    end(error.message, error.disconnected)
                    return@launch
                }
                if (active) recovery.foregroundUpdate(phase)
                mutable.update { it.copy(phase = phase, aspect = aspect, presentationNs = presentationNs) }
                if (phase == Phase.Waiting) startCountdown() else countdown?.cancel()
            }
        }
    }

    private fun startCountdown() {
        val start = SystemClock.elapsedRealtime()
        countdown?.cancel()
        countdown = viewModelScope.launch {
            while (state.value.phase == Phase.Waiting) {
                val remaining = (30 - (SystemClock.elapsedRealtime() - start) / 1000).coerceAtLeast(0).toInt()
                mutable.update { it.copy(seconds = remaining) }
                if (remaining == 0) break
                delay(250)
            }
        }
    }

    fun foreground(value: Boolean) {
        if (active == value) return
        active = value
        if (!active) recovery.background(state.value.phase)
        player?.foreground(value)
        resumeWatch()
    }

    private fun resumeWatch() {
        val current = state.value
        if (active && recovery.consume(current)) join(current)
    }

    fun configure(options: StreamOptions) {
        val current = state.value
        if (current.phase != Phase.Blank && options.validFor(current.screens)) player?.configure(options)
    }

    fun route(mode: Int) {
        if (active && state.value.canRoute(mode)) player?.route(mode)
    }

    fun switchNode(index: Int) {
        val current = state.value
        if (active && index in current.nodeTargets) player?.switchNode(index, current.profiles.items[index])
    }

    fun fullscreen(enabled: Boolean) {
        if (player != null) mutable.update { it.copy(fullscreen = enabled) }
    }

    fun surfaceChanged(surface: Surface?, texture: Boolean = false) { player?.surfaceChanged(surface, texture) }
    fun leave() = end("")

    private fun end(message: String, disconnected: Boolean = false) {
        pendingWatch.cancel()
        generation++
        countdown?.cancel()
        player?.close()
        player = null
        mutable.update {
            it.copy(phase = Phase.Home, aspect = 16f / 9, error = message, fullscreen = false, presentationNs = 0L,
                options = StreamOptions(), stats = StreamStats(), screens = emptyList(), network = NetworkStatus())
        }
        recovery.ended(state.value, disconnected)
        resumeWatch()
    }

    override fun onCleared() { leave() }
}

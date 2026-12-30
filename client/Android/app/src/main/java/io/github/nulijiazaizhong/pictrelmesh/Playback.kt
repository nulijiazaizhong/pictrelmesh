package io.github.nulijiazaizhong.pictrelmesh

import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.view.Surface
import local.nativebridge.AvcDecoder
import local.nativebridge.NativeSession
import local.nativebridge.NativeSession.Result
import java.util.concurrent.CountDownLatch

internal class FrameDeadline {
    private var deadline = 0L
    fun arm(now: Long, delay: Long) { deadline = now + delay }
    fun expired(now: Long) = deadline != 0L && now >= deadline
    fun output(now: Long) = arm(now, 6000)
    fun clear() { deadline = 0L }
}

internal class Playback(
    profile: ServerProfile,
    room: String,
    private var active: Boolean,
    private val metrics: (StreamStats, List<SharedScreen>, StreamOptions, NetworkStatus) -> Unit,
    private val update: (Phase, Float, Result.Error?, Long) -> Unit
) : AutoCloseable {
    private val worker = HandlerThread("PictrelMesh video", android.os.Process.THREAD_PRIORITY_DISPLAY).apply { start() }
    private val handler = Handler(worker.looper)
    private lateinit var session: NativeSession
    private var surface: Surface? = null
    private var texture = false
    private var decoder: AvcDecoder? = null
    private var phase = Phase.Connecting
    private var aspect = 16f / 9
    private var pulling = false
    private var negotiated = false
    private val firstFrameDeadline = FrameDeadline()
    private var retried = false
    private var options = StreamOptions()
    private var relay = RelayStatus()
    private var network = NetworkStatus()
    private var awaitingLayout = false
    private val meter = StreamMeter()
    private var nextStatus = 0L
    @Volatile private var closed = false

    init {
        handler.post {
            try {
                if (closed) return@post
                session = NativeSession.start(profile.origin(), room, profile.nodeHost, profile.nodeKey)
                session.command(1)
                pump()
            } catch (_: LinkageError) {
                finish("加载原生库失败，请重新安装应用")
            } catch (_: Exception) {
                finish("无法初始化观看服务，请重新申请")
            }
        }
    }

    private fun display(next: Phase, ratio: Float = aspect) {
        if (closed || next == phase && ratio == aspect) return
        phase = next
        aspect = ratio
        val stamp = if (next == Phase.Viewing) decoder?.presentationNs ?: 0L else 0L
        update(next, aspect, null, stamp)
    }

    private fun pump() {
        if (closed) return
        try {
            val timeoutMs = if (pulling) decoder?.receiveTimeoutMs() ?: 10 else 40
            when (val event = session.next(timeoutMs)) {
                Result.Waiting -> display(Phase.Waiting)
                Result.Negotiating -> {
                    negotiated = true
                    display(Phase.Negotiating)
                    syncSurface()
                }
                Result.Layout -> {
                    awaitingLayout = false
                    readStatus(layoutEvent = true)
                }
                Result.Blank -> {
                    display(Phase.Blank)
                    readStatus()
                    releaseDecoder()
                }
                Result.Ended -> return finish("分享已结束")
                is Result.Error -> return finish(event.message.ifEmpty { "连接失败，请重新申请" }, event.disconnected)
                is Result.Frame -> if (pulling && !awaitingLayout) {
                    if (decoder == null) readStatus()
                    val target = surface
                    if (target != null && target.isValid) {
                        if (decoder == null) {
                            display(Phase.Receiving)
                            decoder = AvcDecoder(target, { width, height ->
                                val now = SystemClock.elapsedRealtime()
                                firstFrameDeadline.output(now)
                                val codec = checkNotNull(decoder)
                                val previous = meter.stats
                                meter.output(now, width, height, codec.hardware, codec.decodeMs)
                                if (previous != meter.stats) {
                                    publishStats()
                                    session.report(width, height, 65535)
                                }
                                display(Phase.Viewing, width.toFloat() / height)
                                retried = false
                            }, ::refresh, event.trial, session::decoded, onRendered = { ptsNs, timeNs ->
                                if (!closed && phase == Phase.Viewing && meter.rendered(ptsNs, timeNs)) publishStats()
                            }, renderHandler = handler, onReconfigure = {
                                meter.clear()
                                display(Phase.Receiving)
                                publishStats()
                            }, frameRate = { if (texture) 0 else minOf(options.fps, relay.hostFps ?: options.fps) })
                        }
                        meter.received(event.data.remaining())
                        val ptsUs = System.nanoTime() / 1000
                        decoder?.submit(event.data, ptsUs)
                        meter.submitted(ptsUs * 1000, event.ageUs, event.deliveredNs)
                    }
                }
                Result.Timeout -> decoder?.tick()
            }
            val now = SystemClock.elapsedRealtime()
            if (pulling && now >= nextStatus) readStatus()
            if (phase == Phase.Viewing && meter.sample(now)) {
                val stats = meter.stats
                publishStats()
                session.report(stats.width, stats.height, stats.fps ?: 65535)
            }
            if (firstFrameDeadline.expired(now)) {
                if (retried) {
                    if (!failTrial()) return finish("未收到可播放画面，请检查分享端并重试")
                } else {
                    retried = true
                    releaseDecoder()
                    refresh()
                }
            }
        } catch (error: Exception) {
            if (surface?.isValid == false) {
                surface = null
                syncSurface()
            } else if (!failTrial()) {
                return finish("画面解码失败，请重新申请观看")
            }
        }
        if (!closed) handler.post(::pump)
    }

    private fun failTrial(): Boolean {
        if (decoder?.failTrial() != true) return false
        awaitingLayout = true
        releaseDecoder()
        display(Phase.Recovering)
        return true
    }

    private fun readStatus(layoutEvent: Boolean = false, accepted: Boolean? = null) {
        nextStatus = SystemClock.elapsedRealtime() + 250
        val status = RelayStatus.parse(session.status())
        val next = network.updated(NetworkStatus.parse(session.network()), accepted)
        // 取出旧帧后可能先读到新线路，仍需在 Layout 处释放旧解码器。
        if (status == relay && next == network && !layoutEvent) return
        val changed = status.requiresRestart(relay, options.screen, layoutEvent)
        relay = status
        network = next
        options = options.copy(screen = status.screen)
        if (changed && pulling && phase != Phase.Blank && !awaitingLayout) restartVideo() else publishStats()
    }

    private fun publishStats() {
        val sample = meter.stats
        val stats = if (sample.width == 0) StreamStats(route = relay.route)
            else sample.copy(rttMs = relay.rttMs, hostFps = relay.hostFps, route = relay.route)
        metrics(stats, relay.screens, options, network)
    }

    fun route(mode: Int) = changeNetwork { session.route(mode) }

    fun switchNode(index: Int, profile: ServerProfile) = changeNetwork {
        session.switchNode(index, profile.nodeHost, profile.nodeKey)
    }

    private fun changeNetwork(change: () -> Boolean) {
        handler.post {
            if (closed || !pulling || phase != Phase.Viewing || network.pending != -1) return@post
            readStatus(accepted = change())
        }
    }

    fun configure(next: StreamOptions) {
        handler.post {
            if (closed || !pulling || phase == Phase.Blank || options == next) return@post
            if (session.configure(next.quality, next.fps, next.screen)) {
                options = next
                restartVideo()
            }
        }
    }

    private fun restartVideo() {
        display(Phase.Receiving)
        releaseDecoder()
        retried = false
        nextStatus = 0
        firstFrameDeadline.arm(SystemClock.elapsedRealtime(), 10000)
    }

    private fun refresh() {
        meter.clear()
        publishStats()
        display(Phase.Recovering)
        firstFrameDeadline.arm(SystemClock.elapsedRealtime(), 6000)
        session.command(3)
    }

    private fun releaseDecoder() {
        firstFrameDeadline.clear()
        meter.clear()
        if (!closed) publishStats()
        val previous = decoder
        decoder = null
        previous?.close()
    }

    private fun syncSurface() {
        if (closed || !negotiated) return
        val ready = active && surface?.isValid == true
        if (pulling == ready) return
        pulling = ready
        if (ready) {
            retried = false
            firstFrameDeadline.arm(SystemClock.elapsedRealtime(), 10000)
            display(Phase.Receiving)
            session.command(2)
        } else {
            session.command(1)
            releaseDecoder()
            display(Phase.Recovering)
        }
    }

    fun foreground(value: Boolean) {
        handler.post { active = value; syncSurface() }
    }

    fun surfaceChanged(next: Surface?, isTexture: Boolean) {
        if (closed) return
        val detached = CountDownLatch(1)
        val queued = handler.post {
            try {
                if (surface !== next) {
                    surface = null
                    syncSurface()
                    surface = next
                    texture = isTexture
                    syncSurface()
                }
            } finally {
                detached.countDown()
            }
        }
        if (queued && next == null) detached.await()
    }

    private fun finish(message: String, disconnected: Boolean = false) {
        if (!closed) update(Phase.Home, aspect, Result.Error(message, disconnected), 0L)
    }

    override fun close() {
        if (closed) return
        closed = true
        handler.post {
            try {
                if (::session.isInitialized) session.close()
                releaseDecoder()
                surface = null
            } finally {
                worker.quitSafely()
            }
        }
        worker.join()
    }
}

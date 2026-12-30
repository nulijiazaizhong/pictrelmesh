package io.github.nulijiazaizhong.pictrelmesh

import kotlin.math.roundToInt

data class StreamOptions(val quality: Int = 2, val fps: Int = 60, val screen: Int = 0) {
    fun validFor(screens: List<SharedScreen>) = quality in 0..4 && fps in rates &&
        (screen == 0 || screens.any { it.id == screen })

    companion object {
        val rates = listOf(15, 24, 30, 60, 90, 120, 144)
        val qualities = listOf("540p", "720p", "1080p", "1440p", "4K")
    }
}

data class SharedScreen(val id: Int, val width: Int, val height: Int, val primary: Boolean)

enum class StreamRoute(val label: String) { Direct("直连"), Relay("中转"), Web("网页中转") }

data class StreamStats(
    val width: Int = 0, val height: Int = 0, val fps: Int? = null, val mbps: Double? = null,
    val decodeMs: Double? = null, val hardware: Boolean? = null, val rttMs: Int? = null,
    val hostFps: Int? = null, val route: StreamRoute? = null,
    val renderedNs: Long = 0L, val renderFps: Int? = null, val endToEndMs: Int? = null
)

internal data class RelayStatus(
    val rttMs: Int? = null, val hostFps: Int? = null, val screens: List<SharedScreen> = emptyList(),
    val screen: Int = 0, val revision: Long = 0L, val route: StreamRoute? = null
) {
    fun requiresRestart(previous: RelayStatus, selected: Int, layoutEvent: Boolean = false) =
        layoutEvent || revision != previous.revision || screen != selected ||
            (previous.route != null && route != previous.route)

    companion object {
        fun parse(value: String): RelayStatus {
            val lines = value.trimEnd().lines()
            val fields = lines.first().split(' ')
            val rtt = fields.firstOrNull()?.toIntOrNull()?.takeIf { it in 0..65534 }
            val cap = fields.getOrNull(1)?.toIntOrNull()?.takeIf { it in StreamOptions.rates }
            val selected = fields.getOrNull(2)?.toIntOrNull() ?: 0
            val route = when (fields.getOrNull(4)) {
                "direct" -> StreamRoute.Direct
                "relay" -> StreamRoute.Relay
                "web" -> StreamRoute.Web
                else -> null
            }
            val status = RelayStatus(rtt, cap, revision = fields.getOrNull(3)?.toLongOrNull() ?: 0L, route = route)
            if (lines.size !in 2..256) return status
            val ids = mutableSetOf<Int>()
            val screens = lines.drop(1).map { line ->
                val row = line.split(' ').map { it.toIntOrNull() ?: return status }
                if (row.size != 4 || row[0] !in 1..255 || !ids.add(row[0]) || row[1] <= 0 ||
                    row[2] <= 0 || row[3] !in 0..1) return status
                SharedScreen(row[0], row[1], row[2], row[3] == 1)
            }
            return status.copy(screens = screens, screen = if (selected in ids) selected else 0)
        }
    }
}

internal class StreamMeter {
    var stats = StreamStats()
        private set
    private var start = 0L
    private var frames = 0
    private var bytes = 0L
    private var decodeTotal = 0.0
    private var timed = 0
    private var renderedFrames = 0
    private var latestPtsNs = 0L
    private var latestRenderNs = 0L
    private val submittedPts = LongArray(64)
    private val captureNs = LongArray(submittedPts.size)
    private var cursor = 0
    private var latencyTotalNs = 0L
    private var matched = 0

    fun submitted(ptsNs: Long, ageUs: Long, deliveredNs: Long = ptsNs) {
        if (ageUs !in 0L..8_000_000L) return
        submittedPts[cursor] = ptsNs
        captureNs[cursor] = deliveredNs - ageUs * 1000L
        cursor = (cursor + 1) % submittedPts.size
    }

    fun rendered(ptsNs: Long, timeNs: Long): Boolean {
        if (stats.width == 0 || ptsNs <= latestPtsNs || timeNs <= latestRenderNs) return false
        latestPtsNs = ptsNs
        latestRenderNs = timeNs
        renderedFrames++
        val index = submittedPts.indexOf(ptsNs)
        if (index >= 0 && timeNs >= ptsNs) {
            val elapsed = timeNs - captureNs[index]
            if (elapsed in 0L..8_000_000_000L) {
                latencyTotalNs += elapsed
                matched++
            }
        }
        if (stats.renderedNs != 0L) return false
        stats = stats.copy(renderedNs = ptsNs)
        return true
    }

    private fun reset(now: Long) {
        start = now
        renderedFrames = 0
        frames = 0
        bytes = 0
        decodeTotal = 0.0
        timed = 0
        matched = 0
        latencyTotalNs = 0L
    }

    fun clear() {
        reset(0)
        submittedPts.fill(0L)
        latestPtsNs = 0L
        latestRenderNs = 0L
        stats = StreamStats()
    }

    fun received(count: Int) { bytes += count }

    fun output(now: Long, width: Int, height: Int, hardware: Boolean, decodeMs: Double?) {
        if (stats.width != width || stats.height != height || stats.hardware != hardware) {
            if (stats.width != 0) clear()
            reset(now)
            stats = StreamStats(width, height, hardware = hardware)
            return
        }
        frames++
        if (decodeMs != null) {
            decodeTotal += decodeMs
            timed++
        }
    }

    fun sample(now: Long): Boolean {
        val elapsed = now - start
        if (stats.width == 0 || elapsed < 1000) return false
        stats = stats.copy(fps = (frames * 1000.0 / elapsed).roundToInt(),
            renderFps = if (latestRenderNs == 0L) null else (renderedFrames * 1000.0 / elapsed).roundToInt(),
            endToEndMs = if (matched == 0) null else (latencyTotalNs / 1_000_000.0 / matched).roundToInt(),
            mbps = bytes * 8.0 / elapsed / 1000,
            decodeMs = if (timed == 0) null else decodeTotal / timed)
        reset(now)
        return true
    }
}

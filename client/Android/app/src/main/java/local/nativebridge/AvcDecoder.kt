package local.nativebridge

import android.media.MediaCodec
import android.media.MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Handler
import android.os.SystemClock
import android.view.Surface
import java.nio.ByteBuffer

internal interface AvcCodec : AutoCloseable {
    val outputPtsUs: Long? get() = null
    fun setOnFrameRenderedListener(listener: (ptsUs: Long, timeNs: Long) -> Unit)
    fun queue(data: ByteBuffer, ptsUs: Long, decodedOutput: (VideoSize) -> Unit)
    fun poll(timeoutUs: Long = 0): VideoSize?
}

class AvcDecoder internal constructor(
    private val open: (software: Boolean, headers: AnnexB) -> AvcCodec,
    private val nowMs: () -> Long,
    private val onOutput: (width: Int, height: Int) -> Unit,
    private val onRefresh: () -> Unit,
    private var trial: Long,
    private val onDecoded: (Long, Boolean) -> Unit,
    private val onRendered: ((Long, Long) -> Unit)? = null,
    private val onReconfigure: () -> Unit = {},
) : AutoCloseable {
    constructor(
        surface: Surface,
        onOutput: (width: Int, height: Int) -> Unit,
        onRefresh: () -> Unit,
        trial: Long = 0L,
        onDecoded: (Long, Boolean) -> Unit = { _, _ -> },
        onRendered: ((Long, Long) -> Unit)? = null,
        renderHandler: Handler? = null,
        onReconfigure: () -> Unit = {},
        frameRate: () -> Int = { 0 },
    ) : this(
        { software, headers -> SurfaceCodec(surface, software, headers, renderHandler, frameRate) },
        SystemClock::elapsedRealtime, onOutput, onRefresh, trial, onDecoded, onRendered, onReconfigure,
    )

    private val headers = AnnexB()
    private var codec: AvcCodec? = null
    private var software = false
    val hardware: Boolean get() = !software
    val presentationNs: Long get() = (codec?.outputPtsUs ?: 0L) * 1000L
    val decodeMs: Double? get() = codec?.outputPtsUs?.let { pts ->
        (System.nanoTime() / 1000 - pts).takeIf { it >= 0 }?.div(1000.0)
    }
    private var closed = false
    private var waitingSince: Long? = null
    private var latestPtsUs = 0L
    private var latestQueuedMs = 0L

    fun submit(data: ByteBuffer, ptsUs: Long) {
        check(!closed)
        val sps = headers.sps
        val pps = headers.pps
        val slice = headers.read(data)
        if (codec != null && (sps !== headers.sps || pps !== headers.pps)) {
            reset()
            onReconfigure()
        }
        if (!slice || headers.sps == null || headers.pps == null) return
        if (codec == null && !headers.idr) return
        try {
            val decoder = codec ?: open(software, headers).also { current ->
                codec = current
                listenForRenderedFrames(current)
            }
            decoder.queue(data, ptsUs) { if (codec === decoder) decodedOutput(it) }
            latestPtsUs = ptsUs
            latestQueuedMs = nowMs()
            if (waitingSince == null) waitingSince = latestQueuedMs
        } catch (failure: Exception) {
            recover(failure)
            return
        }
        drain(4_000)
    }

    private fun listenForRenderedFrames(decoder: AvcCodec) {
        val notify = onRendered ?: return
        try {
            decoder.setOnFrameRenderedListener { ptsUs, timeNs ->
                if (codec === decoder) notify(ptsUs * 1000L, timeNs)
            }
        } catch (_: RuntimeException) {
            // 监听不可用时继续解码，由播放界面决定是否切回 TextureView。
        }
    }

    internal fun receiveTimeoutMs(): Int {
        val since = waitingSince ?: return 10
        return if (nowMs() - since < 20) 1 else 10
    }

    fun tick() = drain(0)

    private fun drain(firstWaitUs: Long) {
        val decoder = codec ?: return
        var waitUs = firstWaitUs
        while (true) {
            val size = try {
                decoder.poll(waitUs)
            } catch (failure: Exception) {
                recover(failure)
                return
            } ?: break
            waitUs = 0
            decodedOutput(size)
        }
        val since = waitingSince ?: return
        if (nowMs() - since >= 3000) recover(IllegalStateException("解码超时"))
    }

    private fun decodedOutput(size: VideoSize) {
        val pts = codec?.outputPtsUs
        waitingSince = if (waitingSince != null && pts != null && pts < latestPtsUs) latestQueuedMs else null
        completeTrial(true)
        onOutput(size.width, size.height)
    }

    internal fun failTrial() = completeTrial(false)

    private fun completeTrial(ok: Boolean): Boolean {
        if (trial == 0L) return false
        val id = trial
        trial = 0L
        onDecoded(id, ok)
        return true
    }

    private fun recover(failure: Exception) {
        reset()
        if (software) {
            closed = true
            throw IllegalStateException("视频解码失败，请重试", failure)
        }
        software = true
        onRefresh()
    }

    private fun reset() {
        val previous = codec
        codec = null
        waitingSince = null
        previous?.close()
    }

    override fun close() {
        closed = true
        reset()
    }
}

internal fun <T> openDecoder(tryTuned: Boolean, create: (Boolean) -> T): T {
    if (!tryTuned) return create(false)
    return try {
        create(true)
    } catch (_: Exception) {
        create(false)
    }
}

internal class RenderClock(rate: Int) {
    private var last = 0L
    private var early = false
    var rate = rate
        set(value) {
            if (field != value) {
                last = 0L
                early = false
            }
            field = value
        }

    fun next(now: Long): Long {
        if (rate <= 0) return now
        val interval = 1_000_000_000L / rate
        val limit = minOf(interval * 3 / 2, 20_000_000L)
        val predicted = last + interval
        val ahead = predicted > now + limit
        // 60 Hz 下保留一次早到帧的节奏，连续早到再校正，避免挤掉下一次刷新。
        last = when {
            last == 0L || predicted < now - interval / 2 -> now + minOf(interval, limit)
            rate != 60 -> predicted.coerceIn(now, now + limit)
            ahead && early -> maxOf(last.coerceAtMost(now + limit), now + interval)
            else -> minOf(predicted, now + limit + interval / 2)
        }
        early = ahead
        return last.coerceIn(now, now + limit)
    }
}

private class SurfaceCodec(
    surface: Surface, private val software: Boolean, headers: AnnexB, private val renderHandler: Handler?,
    private val frameRate: () -> Int,
) : AvcCodec {
    private val clock = RenderClock(frameRate())
    private val codec: MediaCodec
    private val info = MediaCodec.BufferInfo()
    override val outputPtsUs: Long get() = info.presentationTimeUs
    private var size = checkNotNull(headers.size)

    init {
        val mime = MediaFormat.MIMETYPE_VIDEO_AVC
        val decoder = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.firstOrNull {
            !it.isEncoder && mime in it.supportedTypes &&
                (if (software) it.isSoftwareOnly else it.isHardwareAccelerated)
        } ?: error("没有可用的 H.264 解码器")
        val supported = !software && try {
            decoder.getCapabilitiesForType(mime).isFeatureSupported(FEATURE_LowLatency)
        } catch (_: RuntimeException) {
            false
        }
        codec = openDecoder(!software) { tuned ->
            val format = MediaFormat.createVideoFormat(mime, size.width, size.height).apply {
                setByteBuffer("csd-0", checkNotNull(headers.sps).duplicate())
                setByteBuffer("csd-1", checkNotNull(headers.pps).duplicate())
                if (tuned) {
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                    if (clock.rate > 0) setInteger(MediaFormat.KEY_OPERATING_RATE, clock.rate)
                    if (supported) setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                }
            }
            val instance = MediaCodec.createByCodecName(decoder.name)
            try {
                instance.configure(format, surface, null, 0)
                instance.start()
                instance
            } catch (failure: Exception) {
                instance.release()
                throw failure
            }
        }
    }

    override fun setOnFrameRenderedListener(listener: (Long, Long) -> Unit) {
        val handler = renderHandler ?: return
        codec.setOnFrameRenderedListener({ _, ptsUs, timeNs -> listener(ptsUs, timeNs) }, handler)
    }

    override fun queue(data: ByteBuffer, ptsUs: Long, decodedOutput: (VideoSize) -> Unit) {
        val rate = frameRate()
        if (clock.rate != rate) {
            clock.rate = rate
            if (!software && rate > 0) try {
                codec.setParameters(android.os.Bundle().apply { putFloat(MediaFormat.KEY_OPERATING_RATE, rate.toFloat()) })
            } catch (_: RuntimeException) {
                // 部分硬解只允许在初始化时设置运行速率。
            }
        }
        val deadline = SystemClock.elapsedRealtime() + 400
        var index = codec.dequeueInputBuffer(10_000)
        while (index == MediaCodec.INFO_TRY_AGAIN_LATER && SystemClock.elapsedRealtime() < deadline) {
            poll()?.let(decodedOutput)
            index = codec.dequeueInputBuffer(10_000)
        }
        check(index >= 0) { "无法取得视频输入缓冲区" }
        val input = checkNotNull(codec.getInputBuffer(index))
        input.clear()
        check(data.remaining() <= input.remaining()) { "视频帧过大" }
        input.put(data.duplicate())
        codec.queueInputBuffer(index, 0, data.remaining(), ptsUs, 0)
    }

    override fun poll(timeoutUs: Long): VideoSize? {
        var waitUs = timeoutUs
        while (true) {
            val index = codec.dequeueOutputBuffer(info, waitUs)
            waitUs = 0
            when {
                index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    val format = codec.outputFormat
                    val width = format.getInteger(MediaFormat.KEY_WIDTH)
                    val height = format.getInteger(MediaFormat.KEY_HEIGHT)
                    size = VideoSize(
                        format.getInteger(MediaFormat.KEY_CROP_RIGHT, width - 1) + 1 -
                            format.getInteger(MediaFormat.KEY_CROP_LEFT, 0),
                        format.getInteger(MediaFormat.KEY_CROP_BOTTOM, height - 1) + 1 -
                            format.getInteger(MediaFormat.KEY_CROP_TOP, 0),
                    )
                }
                index < 0 -> return null
                else -> {
                    val render = info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0
                    if (render) {
                        val deadline = if (clock.rate > 0) clock.next(System.nanoTime()) else info.presentationTimeUs * 1000L
                        codec.releaseOutputBuffer(index, deadline)
                        return size
                    }
                    codec.releaseOutputBuffer(index, false)
                }
            }
        }
    }

    override fun close() = codec.release()
}

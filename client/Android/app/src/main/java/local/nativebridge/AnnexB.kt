package local.nativebridge

import java.nio.ByteBuffer

internal data class VideoSize(val width: Int, val height: Int)

internal class AnnexB {
    var sps: ByteBuffer? = null
        private set
    var pps: ByteBuffer? = null
        private set
    var size: VideoSize? = null
        private set
    var idr = false
        private set

    // The JNI buffer is reused. Keep only the parameter sets preceding the first slice.
    fun read(data: ByteBuffer): Boolean {
        idr = false
        var start = -1
        var zeros = 0
        for (i in data.position() until data.limit()) {
            when (data.get(i).toInt()) {
                0 -> {
                    zeros++
                    continue
                }
                1 -> if (zeros >= 2) {
                    if (start >= 0) header(data, start, i - zeros)
                    start = i + 1
                    if (start + 1 >= data.limit()) return false
                    val type = data.get(start).toInt() and 31
                    if (type in 1..5) {
                        idr = type == 5
                        return true
                    }
                }
            }
            zeros = 0
        }
        if (start >= 0) header(data, start, data.limit() - zeros)
        return false
    }

    private fun header(data: ByteBuffer, start: Int, end: Int) {
        if (end <= start + 1) return
        val type = data.get(start).toInt() and 31
        if (type != 7 && type != 8) return
        require(end - start <= 65535) { "H.264 参数集过长" }
        val unit = data.duplicate().apply { position(start); limit(end) }
        val cached = if (type == 7) sps else pps
        if (cached != null && cached.duplicate().apply { position(4) } == unit) return
        val csd = ByteBuffer.allocate(unit.remaining() + 4).apply {
            putInt(1)
            put(unit)
            flip()
        }
        if (type == 7) {
            size = SpsBits(csd).dimensions()
            sps = csd
        } else {
            pps = csd
        }
    }
}

private class SpsBits(private val csd: ByteBuffer) {
    private var offset = 5 // Four-byte start code and NAL header.
    private var zeros = 0
    private var byte = 0
    private var remaining = 0

    private fun bit(): Int {
        if (remaining == 0) {
            if (zeros == 2 && offset < csd.limit() && csd.get(offset).toInt() == 3) {
                offset++
                zeros = 0
            }
            require(offset < csd.limit()) { "H.264 SPS 不完整" }
            byte = csd.get(offset++).toInt() and 255
            zeros = if (byte == 0) zeros + 1 else 0
            remaining = 8
        }
        return (byte shr --remaining) and 1
    }

    private fun bits(count: Int): Int {
        var value = 0
        repeat(count) { value = (value shl 1) or bit() }
        return value
    }

    private fun ue(max: Int = Int.MAX_VALUE): Int {
        var count = 0
        while (bit() == 0) require(++count <= 30) { "H.264 SPS 编码无效" }
        val value = (1 shl count) - 1 + bits(count)
        require(value <= max) { "H.264 SPS 参数超出范围" }
        return value
    }

    private fun scalingList(length: Int) {
        var scale = 8
        repeat(length) {
            val code = ue(255)
            val delta = if (code and 1 == 0) -(code / 2) else (code + 1) / 2
            scale = (scale + delta) and 255
            if (scale == 0) return
        }
    }

    fun dimensions(): VideoSize {
        val profile = bits(8)
        bits(16)
        ue(31)
        var chroma = 1
        var separate = false
        when (profile) {
            44, 83, 86, 100, 110, 118, 122, 128, 134, 135, 138, 139, 144, 244 -> {
                chroma = ue(3)
                separate = chroma == 3 && bit() == 1
                ue(6)
                ue(6)
                bit()
                if (bit() == 1) repeat(if (chroma == 3) 12 else 8) {
                    if (bit() == 1) scalingList(if (it < 6) 16 else 64)
                }
            }
        }
        ue(12)
        when (ue(2)) {
            0 -> ue(12)
            1 -> {
                bit()
                ue()
                ue()
                repeat(ue(255)) { ue() }
            }
        }
        ue()
        bit()
        var width = (ue(1023) + 1) * 16
        val rows = ue(1023) + 1
        val fields = 2 - bit()
        var height = rows * 16 * fields
        if (fields == 2) bit()
        bit()
        if (bit() == 1) {
            if (separate) chroma = 0
            val unitX = if (chroma == 1 || chroma == 2) 2 else 1
            val unitY = if (chroma == 1) 2 else 1
            width -= (ue(16384) + ue(16384)) * unitX
            height -= (ue(16384) + ue(16384)) * unitY * fields
        }
        require(width in 1..3840 && height in 1..2160) { "H.264 画面尺寸无效" }
        return VideoSize(width, height)
    }
}

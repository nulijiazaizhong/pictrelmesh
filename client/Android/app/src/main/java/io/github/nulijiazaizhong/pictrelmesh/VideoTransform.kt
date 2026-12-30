package io.github.nulijiazaizhong.pictrelmesh

internal fun videoRate(target: Int, host: Int?, displayMax: Float): Float {
    val rate = minOf(target, host ?: target).toFloat()
    return if (displayMax > 0f) minOf(rate, displayMax) else rate
}

internal class VideoPresentation {
    var timestamp = 0L
    fun ready(threshold: Long) = threshold == 0L || timestamp >= threshold
}

internal data class VideoTransform(val scale: Float = 1f, val x: Float = 0f, val y: Float = 0f) {
    fun contentWidth(width: Int, height: Int, aspect: Float) = minOf(width.toFloat(), height * aspect) * scale
    fun contentHeight(width: Int, height: Int, aspect: Float) = minOf(height.toFloat(), width / aspect) * scale

    fun gesture(width: Int, height: Int, aspect: Float, focusX: Float, focusY: Float,
        panX: Float, panY: Float, zoom: Float): VideoTransform {
        val next = VideoTransform((scale * zoom).coerceIn(1f, 6f))
        if (next.scale == 1f) return next
        val ratio = next.scale / scale
        fun move(previous: Float, focus: Float, pan: Float, viewport: Int, content: Float): Float {
            if (content <= viewport) return 0f
            val edge = (content - viewport) / 2f
            val offset = previous * ratio + (focus - viewport / 2f) * (1f - ratio) + pan
            return offset.coerceIn(-edge, edge)
        }
        return next.copy(
            x = move(x, focusX, panX, width, next.contentWidth(width, height, aspect)),
            y = move(y, focusY, panY, height, next.contentHeight(width, height, aspect))
        )
    }
}

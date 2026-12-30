package io.github.nulijiazaizhong.pictrelmesh

import org.junit.Assert.assertEquals
import org.junit.Test

class VideoTransformTest {
    @Test fun onlyTheCurrentPresentationCanUncoverVideo() {
        val frames = VideoPresentation()
        assertEquals(true, frames.ready(0L))
        assertEquals(false, frames.ready(100L))
        frames.timestamp = 99L
        assertEquals(false, frames.ready(100L))
        frames.timestamp = 100L
        assertEquals(true, frames.ready(100L))
        assertEquals(false, frames.ready(200L))
        frames.timestamp = 201L
        assertEquals(true, frames.ready(200L))
        frames.timestamp = 0L
        assertEquals(false, frames.ready(200L))
    }

    @Test fun rateHintFollowsSourceAndPanelLimits() {
        assertEquals(60f, videoRate(90, 60, 90f), 0f)
        assertEquals(90f, videoRate(144, null, 90f), 0f)
        assertEquals(24f, videoRate(24, 60, 120f), 0f)
        assertEquals(60f, videoRate(60, null, 0f), 0f)
    }

    @Test fun pinchKeepsThePointUnderMovingFingers() {
        val first = VideoTransform().gesture(400, 200, 2f, 300f, 75f, 20f, -5f, 2f)
        assertEquals(VideoTransform(2f, -80f, 20f), first)
        val next = first.gesture(400, 200, 2f, 320f, 70f, 0f, 0f, 1.5f)
        assertEquals(VideoTransform(3f, -180f, 45f), next)
    }

    @Test fun panStopsAtContentEdgesIncludingLetterboxing() {
        val wide = VideoTransform().gesture(400, 400, 2f, 200f, 200f, 500f, -500f, 2f)
        assertEquals(VideoTransform(2f, 200f, 0f), wide)
        val tall = VideoTransform().gesture(400, 400, .5f, 200f, 200f, -500f, 500f, 3f)
        assertEquals(VideoTransform(3f, -100f, 400f), tall)
        assertEquals(VideoTransform(3f, 100f, -400f), tall.gesture(400, 400, .5f, 0f, 0f, 900f, -900f, 1f))
    }

    @Test fun overshootClampsScaleAndUsesTheClampedZoomForThePivot() {
        val zoom = VideoTransform().gesture(100, 100, 1f, 40f, 50f, 0f, 0f, 12f)
        assertEquals(VideoTransform(6f, 50f, 0f), zoom)
        assertEquals(VideoTransform(), zoom.gesture(100, 100, 1f, 40f, 50f, 10f, 50f, .1f))
    }
}

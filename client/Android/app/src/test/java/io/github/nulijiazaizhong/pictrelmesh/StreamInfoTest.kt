package io.github.nulijiazaizhong.pictrelmesh

import org.junit.Assert.*
import org.junit.Test

class StreamInfoTest {
    @Test fun reportsDecodedFramesAndCompressedInputOverElapsedTime() {
        val meter = StreamMeter()
        meter.output(1000, 1920, 1080, true, 1.0)
        assertEquals(StreamStats(width = 1920, height = 1080, hardware = true), meter.stats)
        repeat(60) { i ->
            meter.received(12500)
            meter.output(1001 + 20L * i, 1920, 1080, true, if (i % 2 == 0) 3.0 else 5.0)
        }
        assertFalse(meter.sample(1999))
        assertTrue(meter.sample(2200))
        assertEquals(50, meter.stats.fps)
        assertEquals(5.0, meter.stats.mbps!!, 0.0001)
        assertEquals(4.0, meter.stats.decodeMs!!, 0.0001)
        assertTrue(meter.sample(3200))
        assertEquals(0, meter.stats.fps)
        assertNull(meter.stats.decodeMs)
    }

    @Test fun renderRateCountsDistinctCurrentFramesAndResetsOnRestart() {
        val meter = StreamMeter()
        meter.output(1000, 1920, 1080, true, 1.0)
        assertTrue(meter.rendered(100L, 1000L))
        assertEquals(100L, meter.stats.renderedNs)
        assertFalse(meter.rendered(100L, 1010L))
        assertFalse(meter.rendered(99L, 1020L))
        meter.rendered(120L, 1030L)
        meter.rendered(130L, 1030L)
        repeat(3) { meter.output(1500, 1920, 1080, true, 1.0) }
        assertTrue(meter.sample(2000))
        assertEquals(3, meter.stats.fps)
        assertEquals(2, meter.stats.renderFps)
        assertTrue(meter.sample(3000))
        assertEquals(0, meter.stats.renderFps)
        meter.clear()
        assertFalse(meter.rendered(150L, 1100L))
        assertEquals(StreamStats(), meter.stats)
        meter.output(4000, 1280, 720, true, 1.0)
        assertTrue(meter.rendered(200L, 1200L))
        meter.output(4500, 1920, 1080, true, 1.0)
        assertEquals(0L, meter.stats.renderedNs)
        assertTrue(meter.sample(5500))
        assertNull(meter.stats.renderFps)
    }

    @Test fun latencyUsesOnlyMatchedRenderedFramesAndExpiresOnPause() {
        val meter = StreamMeter()
        meter.output(1000, 1920, 1080, true, 1.0)
        meter.submitted(100_000_000L, 35_000L)
        meter.submitted(120_000_000L, 12_000L)
        meter.submitted(140_000_000L, 28_000L)
        meter.rendered(120_000_000L, 140_000_000L)
        meter.rendered(120_000_000L, 145_000_000L)
        meter.rendered(140_000_000L, 160_000_000L)
        meter.rendered(150_000_000L, 180_000_000L)
        assertTrue(meter.sample(2000))
        assertEquals(40, meter.stats.endToEndMs)
        assertTrue(meter.sample(3000))
        assertNull(meter.stats.endToEndMs)
        meter.submitted(200_000_000L, 25_000L)
        meter.clear()
        meter.output(4000, 1920, 1080, true, 1.0)
        meter.rendered(200_000_000L, 230_000_000L)
        meter.submitted(300_000_000L, -1)
        meter.rendered(300_000_000L, 350_000_000L)
        meter.sample(5000)
        assertNull(meter.stats.endToEndMs)
    }

    @Test fun asynchronousFirstOutputKeepsAlreadySubmittedFrames() {
        val meter = StreamMeter()
        meter.submitted(100_000_000L, 15_000L, deliveredNs = 85_000_000L)
        meter.submitted(116_000_000L, 40_000L)
        meter.output(1000, 1920, 1080, true, 1.0)
        meter.rendered(100_000_000L, 140_000_000L)
        meter.rendered(116_000_000L, 156_000_000L)
        assertTrue(meter.sample(2000))
        assertEquals(75, meter.stats.endToEndMs)
    }

    @Test fun changingSizeAndPauseResetMeasurements() {
        val meter = StreamMeter()
        meter.output(200, 1920, 1080, true, 2.0)
        meter.received(160000)
        meter.output(1100, 960, 540, false, 4.0)
        assertFalse(meter.sample(1200))
        assertNull(meter.stats.fps)
        assertEquals(false, meter.stats.hardware)
        meter.clear()
        assertEquals(StreamStats(), meter.stats)
        assertFalse(meter.sample(10000))
    }

    @Test fun routeChangesInvalidateDecoderEvenWithTheSameLayout() {
        val direct = RelayStatus.parse("8 24 0 1 direct\n1 1920 1080 1")
        val relay = RelayStatus.parse("-1 -1 0 1 relay\n1 1920 1080 1")
        assertEquals(StreamRoute.Direct, direct.route)
        assertEquals(StreamRoute.Relay, relay.route)
        assertEquals(StreamRoute.Web, RelayStatus.parse("8 24 0 0 web").route)
        assertNull(RelayStatus.parse("8 24 0 0").route)
        assertNull(RelayStatus.parse("8 24 0 0 unknown").route)
        assertTrue(relay.requiresRestart(direct, 0))
        assertTrue(relay.requiresRestart(relay, 0, layoutEvent = true))
        assertFalse(relay.requiresRestart(relay, 0))
        assertFalse(direct.copy(rttMs = 30, hostFps = 60).requiresRestart(direct, 0))
        assertFalse(direct.copy(revision = 0).requiresRestart(RelayStatus(), 0))
        assertTrue(direct.copy(revision = 2).requiresRestart(direct, 0))
        assertTrue(direct.requiresRestart(direct, 1))
        assertEquals(direct.screens, relay.screens)
        assertNull(relay.rttMs)
    }

    @Test fun parsesOnlyCurrentLayoutAndSeparatesCapFromTarget() {
        val status = RelayStatus.parse("8 24 0 1\n1 1920 1080 1\n2 1280 720 0\n")
        assertEquals(8, status.rttMs)
        assertEquals(24, status.hostFps)
        assertEquals(SharedScreen(2, 1280, 720, false), status.screens.last())
        assertEquals(RelayStatus(), RelayStatus.parse("-1 -1"))
        val nonSequential = RelayStatus.parse("30 60 7 5\n3 1920 1080 0\n7 800 600 1")
        assertEquals(7, nonSequential.screen)
        assertEquals(5L, nonSequential.revision)
        assertEquals(listOf(3, 7), nonSequential.screens.map { it.id })
        assertTrue(nonSequential.screens.last().primary)
        assertTrue(RelayStatus.parse("30 60 0 5\n3 1920 1080 1\n3 800 600 0").screens.isEmpty())
        assertTrue(RelayStatus.parse("30 60\n1 1920 1080 1\n2 -1 600 0").screens.isEmpty())
        val options = StreamOptions(4, 144, 2)
        assertTrue(options.validFor(status.screens))
        assertFalse(options.copy(quality = 5).validFor(status.screens))
        assertFalse(options.copy(fps = 45).validFor(status.screens))
        assertFalse(options.validFor(emptyList()))
        assertTrue(StreamOptions().validFor(emptyList()))
    }
}

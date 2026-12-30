package local.nativebridge

import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class AnnexBTest {
    private val sps = "6742001ef405017fca80"
    private val pps = "68ce3c80"
    private val key = "000001${sps}00000001${pps}00000165bc"

    private fun frame(hex: String): ByteBuffer = ByteBuffer.allocateDirect(hex.length / 2).apply {
        hex.chunked(2).forEach { put(it.toInt(16).toByte()) }
        flip()
    }

    @Test fun annexBThreeAndFourBytePrefixes() {
        val headers = AnnexB()
        val source = frame("ff00000109f0${key}aaaa")
        source.position(1).limit(source.limit() - 2)
        assertTrue(headers.read(source.asReadOnlyBuffer()))
        assertTrue(headers.idr)
        source.put(10, 0)
        assertEquals(frame("00000001$sps"), headers.sps)
        assertEquals(frame("00000001$pps"), headers.pps)
        assertEquals(VideoSize(640, 360), headers.size)
    }

    @Test fun highProfileCropsMacroblocksTo1080() {
        val headers = AnnexB()
        assertTrue(headers.read(frame("0000000167640028ace80780227e54000001${pps}00000165bc")))
        assertEquals(VideoSize(1920, 1080), headers.size)
    }

    @Test fun rejectsTruncatedSps() {
        assertThrows(IllegalArgumentException::class.java) {
            AnnexB().read(frame("0000016742001e000001${pps}00000165bc"))
        }
    }

    private var time = 0L
    private var refreshes = 0
    private val attempts = mutableListOf<Boolean>()
    private val outputs = mutableListOf<VideoSize>()
    private var releases = 0
    private var inputs = 0
    private var ready: VideoSize? = null
    private var duringQueue: VideoSize? = null
    private var outputCallback: ((VideoSize) -> Unit)? = null
    private var renderCallback: ((Long, Long) -> Unit)? = null
    private val renders = mutableListOf<Pair<Long, Long>>()
    private var failRegistration = false
    private var failOpen = false
    private var failDrain = false
    private val waits = mutableListOf<Long>()
    private var outputTime: Long? = null
    private val decoded = mutableListOf<Pair<Long, Boolean>>()
    private var restarts = 0
    private val decoder = newDecoder(0)
    private fun newDecoder(trial: Long) = AvcDecoder(
        trial = trial, onDecoded = { id, ok -> decoded.add(id to ok) },
        onRendered = { ptsNs, timeNs -> renders.add(ptsNs to timeNs) },
        onReconfigure = { restarts++ },
        open = { software, _ ->
            attempts.add(software)
            check(!failOpen)
            object : AvcCodec {
                override val outputPtsUs get() = outputTime
                override fun setOnFrameRenderedListener(listener: (Long, Long) -> Unit) {
                    check(!failRegistration)
                    renderCallback = listener
                }
                override fun queue(data: ByteBuffer, ptsUs: Long, decodedOutput: (VideoSize) -> Unit) {
                    inputs++
                    outputCallback = decodedOutput
                    duringQueue?.let(decodedOutput)
                }
                override fun poll(timeoutUs: Long): VideoSize? {
                    waits.add(timeoutUs)
                    check(!failDrain)
                    return ready.also { ready = null }
                }
                override fun close() { releases++ }
            }
        },
        nowMs = { time },
        onOutput = { width, height -> outputs.add(VideoSize(width, height)) },
        onRefresh = { refreshes++ },
    )

    @Test fun changedPpsInvalidatesPresentationEvenAtSameSize() {
        ready = VideoSize(640, 360)
        decoder.submit(frame(key), 1)
        decoder.submit(frame(key), 2)
        assertEquals(0, restarts)
        decoder.submit(frame(key.replace(pps, "68ce3c81")), 3)
        assertEquals(1, restarts)
        assertEquals(1, releases)
    }

    @Test fun rejectedLowLatencyRetriesDefaultBeforeSoftware() {
        val flags = mutableListOf<Boolean>()
        val result = openDecoder(true) { lowLatency ->
            flags.add(lowLatency)
            check(!lowLatency)
            "hardware"
        }
        assertEquals("hardware", result)
        assertEquals(listOf(true, false), flags)
        flags.clear()
        openDecoder(true) { tuned -> flags.add(tuned) }
        assertEquals(listOf(true), flags)
        flags.clear()
        assertThrows(IllegalStateException::class.java) {
            openDecoder(false) { flags.add(it); error("unavailable") }
        }
        assertEquals(listOf(false), flags)
    }

    @Test fun renderDeadlinesSmoothJitterWithoutQueuingAfterStalls() {
        val clock = RenderClock(60)
        val now = 100_000_000L
        val first = clock.next(now)
        assertTrue(first in now..now + 20_000_000L)
        assertEquals(first + 16_666_666L, clock.next(now + 15_000_000L))
        assertEquals(first + 33_333_332L, clock.next(now + 39_000_000L))
        assertTrue(clock.next(now + 40_000_000L) <= now + 60_000_000L)
        val late = clock.next(now + 200_000_000L)
        assertEquals(first + 200_000_000L, late)
        assertEquals(now, RenderClock(0).next(now))
    }

    @Test fun sixtyFpsAbsorbsJitterWithoutMovingTheWholeCadence() {
        val clock = RenderClock(60)
        val first = clock.next(100_000_000L)
        val early = clock.next(110_000_000L)
        assertTrue(early <= 130_000_000L)
        assertEquals(first + 33_333_332L, clock.next(134_000_000L))
        assertEquals(first + 49_999_998L, clock.next(150_000_000L))
    }

    @Test fun sustainedEarlyFramesRecoverSteadyDeadlinesWithinTheQueueBudget() {
        val clock = RenderClock(60)
        val start = 100_000_000L
        clock.next(start)
        var previous = 0L
        repeat(40) { n ->
            val now = start + 8_000_000L + n * 16_666_666L + if (n % 2 == 0) 0L else 2_000_000L
            val deadline = clock.next(now)
            assertTrue(deadline in now..now + 20_000_000L)
            if (n >= 32) assertTrue(deadline - previous in 16_300_000L..17_000_000L)
            previous = deadline
        }
        assertTrue(previous - (start + 8_000_000L + 39 * 16_666_666L) < 19_000_000L)
    }

    @Test fun burstDeadlinesNeverGoBackwards() {
        val clock = RenderClock(60)
        var previous = 0L
        for (now in listOf(100L, 101L, 102L, 102L, 103L, 104L, 140L)) {
            val deadline = clock.next(now * 1_000_000L)
            assertTrue(deadline >= previous)
            assertTrue(deadline in now * 1_000_000L..(now + 20) * 1_000_000L)
            previous = deadline
        }
    }

    @Test fun renderClockReanchorsWhenHostChangesTheLimit() {
        val clock = RenderClock(90)
        clock.next(100_000_000L)
        clock.rate = 60
        assertEquals(126_666_666L, clock.next(110_000_000L))
        clock.rate = 60
        assertEquals(143_333_332L, clock.next(127_000_000L))
        clock.rate = 90
        assertEquals(155_111_111L, clock.next(144_000_000L))
    }

    @Test fun onlyFirstPollAfterInputMayWaitForOutput() {
        ready = VideoSize(640, 360)
        decoder.submit(frame(key), 1)
        assertEquals(listOf(4000L, 0L), waits)
        waits.clear()
        decoder.tick()
        assertEquals(listOf(0L), waits)
    }

    @Test fun delayedOutputDrainsPromptlyPastTenMilliseconds() {
        assertEquals(10, decoder.receiveTimeoutMs())
        decoder.submit(frame(key), 1)
        time = 11
        time += decoder.receiveTimeoutMs()
        ready = VideoSize(640, 360)
        decoder.tick()
        assertEquals(listOf(VideoSize(640, 360)), outputs)
        assertTrue("Output drained at $time ms", time in 12..13)
        assertEquals(10, decoder.receiveTimeoutMs())
        decoder.submit(frame("00000141bc"), 2)
        assertEquals(1, decoder.receiveTimeoutMs())
        decoder.close()
        assertEquals(10, decoder.receiveTimeoutMs())
    }

    @Test fun moreInputCannotExtendFastPollingWithoutOutput() {
        decoder.submit(frame(key), 1)
        time = 40
        assertEquals(10, decoder.receiveTimeoutMs())
        decoder.submit(frame("00000141bc"), 2)
        assertEquals(10, decoder.receiveTimeoutMs())
    }

    @Test fun previousOutputKeepsNewestFramePendingUntilItArrivesOrTimesOut() {
        decoder.submit(frame(key), 1)
        time = 12
        ready = VideoSize(640, 360)
        outputTime = 1
        decoder.submit(frame("00000141bc"), 2)
        assertEquals(1, decoder.receiveTimeoutMs())
        ready = VideoSize(640, 360)
        outputTime = 2
        decoder.tick()
        assertEquals(10, decoder.receiveTimeoutMs())
        decoder.submit(frame("00000141bc"), 3)
        time += 12
        ready = VideoSize(640, 360)
        outputTime = 3
        decoder.submit(frame("00000141bc"), 4)
        time += 3000
        decoder.tick()
        assertEquals(1, refreshes)
    }

    @Test fun onlyRealOutputConfirmsItsOwnTrialOnce() {
        decoder.submit(frame(key), 1)
        ready = VideoSize(640, 360)
        decoder.tick()
        decoder.close()
        newDecoder(6).use { it.submit(frame(key), 2) }
        newDecoder(7).use { trial ->
            trial.submit(frame(key), 3)
            assertTrue(decoded.isEmpty())
            duringQueue = VideoSize(640, 360)
            trial.submit(frame("00000141bc"), 4)
            ready = duringQueue
            trial.tick()
            assertFalse(trial.failTrial())
            assertEquals(listOf(7L to true), decoded)
        }
    }

    @Test fun retiredDecoderCannotPublishAnOutputForTheNextLayout() {
        newDecoder(4).use { it.submit(frame(key), 1) }
        val stale = checkNotNull(outputCallback)
        newDecoder(5).use { trial ->
            trial.submit(frame(key), 2)
            stale(VideoSize(640, 360))
            assertTrue(decoded.isEmpty())
            assertTrue(outputs.isEmpty())
            ready = VideoSize(640, 360)
            trial.tick()
            assertEquals(listOf(5L to true), decoded)
        }
    }

    @Test fun onlyCurrentCodecReportsRenderTimesAndConfirmsTrialOnOutput() {
        val trial = newDecoder(9)
        trial.submit(frame(key), 1)
        val oldRender = checkNotNull(renderCallback)
        val oldOutput = checkNotNull(outputCallback)
        trial.submit(frame(key.replace(sps, "6742001ef40a0fc8")), 2)
        oldRender(1, 3456)
        oldOutput(VideoSize(640, 360))
        assertTrue(renders.isEmpty())
        assertTrue(outputs.isEmpty())
        val current = checkNotNull(renderCallback)
        current(2, 4567)
        assertEquals(listOf(2000L to 4567L), renders)
        assertTrue(decoded.isEmpty())
        ready = VideoSize(320, 240)
        trial.tick()
        assertEquals(listOf(9L to true), decoded)
        trial.close()
        current(2, 5678)
        assertEquals(listOf(2000L to 4567L), renders)
    }

    @Test fun listenerRegistrationFailureKeepsHardwarePlayback() {
        failRegistration = true
        ready = VideoSize(640, 360)
        newDecoder(10).use { trial ->
            trial.submit(frame(key), 1)
            assertTrue(trial.hardware)
            assertEquals(0, refreshes)
            assertEquals(listOf(VideoSize(640, 360)), outputs)
            assertEquals(listOf(10L to true), decoded)
        }
    }

    @Test fun trialReportsFailureOnlyAfterSoftwareRetryFails() {
        newDecoder(8).use { trial ->
            failOpen = true
            trial.submit(frame(key), 1)
            assertTrue(decoded.isEmpty())
            assertThrows(IllegalStateException::class.java) { trial.submit(frame(key), 2) }
            assertTrue(trial.failTrial())
            assertFalse(trial.failTrial())
            assertEquals(listOf(8L to false), decoded)
            assertEquals(listOf(false, true), attempts)
        }
    }

    @Test fun waitsForBothHeadersAndIdr() {
        decoder.submit(frame("00000165bc"), 1)
        decoder.submit(frame("000001${sps}00000165bc"), 2)
        decoder.submit(frame("000001${pps}00000141bc"), 3)
        assertTrue(attempts.isEmpty())
        decoder.submit(frame("00000165bc"), 4)
        assertEquals(1, inputs)
        assertTrue(outputs.isEmpty())
        ready = VideoSize(638, 358)
        decoder.tick()
        assertEquals(listOf(VideoSize(638, 358)), outputs)
        time = 6000
        decoder.tick()
        assertEquals(0, refreshes)
        decoder.close()
        decoder.close()
        assertEquals(1, releases)
    }

    @Test fun reportsOutputWhenWaitingForAnInputBuffer() {
        duringQueue = VideoSize(640, 360)
        decoder.submit(frame(key), 1)
        assertEquals(listOf(duringQueue), outputs)
    }

    @Test fun hardwareFailureUsesSystemSoftware() {
        failOpen = true
        decoder.submit(frame(key), 1)
        assertEquals(1, refreshes)
        failOpen = false
        decoder.submit(frame("00000141bc"), 2)
        assertEquals(0, inputs)
        decoder.submit(frame(key), 3)
        assertEquals(listOf(false, true), attempts)
        assertFalse(decoder.hardware)
        failDrain = true
        assertThrows(Exception::class.java) { decoder.tick() }
        assertEquals(1, releases)
        assertEquals(1, refreshes)
    }

    @Test fun noOutputTimesOut() {
        time = 9000
        decoder.tick()
        decoder.submit(frame(key), 1)
        time += 2999
        decoder.submit(frame(key), 2)
        decoder.tick()
        assertEquals(0, refreshes)
        time++
        decoder.tick()
        assertEquals(1, releases)
        assertEquals(1, refreshes)
        time += 5000
        decoder.tick()
        decoder.submit(frame(key), 3)
        time += 3000
        assertThrows(Exception::class.java) { decoder.tick() }
        assertEquals(listOf(false, true), attempts)
        assertEquals(2, releases)
        assertEquals(1, refreshes)
    }

    @Test fun resolutionChangeReopensOnIdrOnly() {
        decoder.submit(frame(key), 1)
        decoder.submit(frame(key), 2)
        assertEquals(0, releases)
        decoder.submit(frame(key.replace(sps, "6742001ef40a0fc8")), 3)
        assertEquals(1, releases)
        assertFalse(attempts.last())
        assertEquals(3, inputs)
    }
}

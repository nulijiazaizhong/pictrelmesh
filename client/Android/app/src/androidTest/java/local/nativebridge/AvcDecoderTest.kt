package local.nativebridge

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.PixelCopy
import android.view.Surface
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AvcDecoderTest {
    private val width = 320
    private val height = 180

    @Test fun rendersRedAndBlueAtEncodedAspectRatio() {
        val key = TestVideo.encodeKeyFrame(width, height)
        val texture = SurfaceTexture(false).apply { setDefaultBufferSize(width, height) }
        val surface = Surface(texture)
        var output: Pair<Int, Int>? = null
        val decoder = AvcDecoder(surface, { w, h -> output = w to h }, {})
        try {
            val start = SystemClock.elapsedRealtime()
            var next = 0L
            while (output == null && SystemClock.elapsedRealtime() - start < 8000) {
                val elapsed = SystemClock.elapsedRealtime() - start
                if (elapsed >= next) {
                    decoder.submit(key.asReadOnlyBuffer(), elapsed * 1000)
                    next = elapsed + 80
                }
                decoder.tick()
                SystemClock.sleep(10)
            }
            assertEquals(width to height, output)
            val pixels = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            val copied = CountDownLatch(1)
            var result = -1
            PixelCopy.request(surface, pixels, {
                result = it
                copied.countDown()
            }, Handler(Looper.getMainLooper()))
            assertTrue(copied.await(3, TimeUnit.SECONDS))
            assertEquals(PixelCopy.SUCCESS, result)
            val left = pixels.getPixel(width / 4, height / 2)
            val right = pixels.getPixel(width * 3 / 4, height / 2)
            assertTrue(Color.red(left) > 180 && Color.blue(left) < 70)
            assertTrue(Color.blue(right) > 180 && Color.red(right) < 70)
        } finally {
            decoder.close()
            decoder.close()
            surface.release()
            texture.release()
        }
    }
}

internal object TestVideo {
    fun encodeKeyFrame(width: Int = 320, height: Int = 180): ByteBuffer {
        val mime = MediaFormat.MIMETYPE_VIDEO_AVC
        val encoder = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.first {
            it.isEncoder && it.isSoftwareOnly && mime in it.supportedTypes
        }
        val codec = MediaCodec.createByCodecName(encoder.name)
        try {
            val format = MediaFormat.createVideoFormat(mime, width, height).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
                setInteger(MediaFormat.KEY_BIT_RATE, 500_000)
                setInteger(MediaFormat.KEY_FRAME_RATE, 30)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
            }
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            codec.start()
            val index = codec.dequeueInputBuffer(2_000_000)
            check(index >= 0)
            val image = checkNotNull(codec.getInputImage(index))
            val red = intArrayOf(81, 90, 240)
            val blue = intArrayOf(41, 240, 110)
            image.planes.forEachIndexed { i, plane ->
                val scale = if (i == 0) 1 else 2
                val buffer = plane.buffer
                for (y in 0 until height / scale) for (x in 0 until width / scale) {
                    val value = if (x < width / (2 * scale)) red[i] else blue[i]
                    buffer.put(y * plane.rowStride + x * plane.pixelStride, value.toByte())
                }
            }
            codec.queueInputBuffer(index, 0, width * height * 3 / 2, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
            val info = MediaCodec.BufferInfo()
            val frame = ByteBuffer.allocateDirect(width * height * 3)
            repeat(50) {
                val out = codec.dequeueOutputBuffer(info, 100_000)
                if (out >= 0) {
                    frame.put(checkNotNull(codec.getOutputBuffer(out)))
                    codec.releaseOutputBuffer(out, false)
                    if (info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0) return frame.apply { flip() }
                }
            }
            error("AVC encoder produced no IDR")
        } finally {
            codec.release()
        }
    }
}

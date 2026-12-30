package local.nativebridge

import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test

class NativeFrameTest {
    @Test fun unpackFrameKeepsTrialSeparateFromBufferLength() {
        val buffer = ByteBuffer.allocateDirect(32)
        buffer.order(java.nio.ByteOrder.LITTLE_ENDIAN).putLong(24, 25800L)
        val frame = NativeSession.Result.Frame(buffer, 0x7fffffff00000005L, 1_000_000L)
        assertEquals(1_000_000L, frame.deliveredNs)
        assertEquals(25800L, frame.ageUs)
        buffer.putLong(24, -1L)
        assertEquals(25800L, frame.ageUs)
        assertEquals(2147483647L, frame.trial)
        assertEquals(5, frame.data.remaining())
        assertTrue(frame.data.isReadOnly)
        val ordinary = NativeSession.Result.Frame(buffer, 17L)
        assertEquals(0L, ordinary.trial)
        assertEquals(17, ordinary.data.remaining())
    }
}

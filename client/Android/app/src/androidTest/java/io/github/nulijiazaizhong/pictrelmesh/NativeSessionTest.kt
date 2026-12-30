package io.github.nulijiazaizhong.pictrelmesh

import local.nativebridge.NativeSession
import org.junit.Assert.*
import org.junit.Test

class NativeSessionTest {
    @Test fun invalidNodeKeyFailsWithoutTryingWeb() {
        NativeSession.start("https://127.0.0.1:1", "012345678", "127.0.0.1:1", "!").use { session ->
            var result: NativeSession.Result = NativeSession.Result.Timeout
            repeat(40) { if (result == NativeSession.Result.Timeout) result = session.next(50) }
            assertTrue((result as NativeSession.Result.Error).message.contains("公钥"))
        }
    }

    @Test fun startCloseTwice() {
        val session = NativeSession.start("https://127.0.0.1:1", "12345")
        assertTrue(session.handle > 0)
        try {
            assertEquals("-1 -1 0 0", session.status())
            assertEquals("0 0 0 -1 -1 0", session.network())
            assertFalse(session.route(2))
            assertFalse(session.switchNode(1, "localhost", "A".repeat(43) + "="))
            session.decoded(1L, true)
            assertFalse(session.configure(2, 60, 1))
            session.report(1280, 720, 65535)
            var result: NativeSession.Result = NativeSession.Result.Timeout
            repeat(40) { if (result == NativeSession.Result.Timeout) result = session.next(50) }
            assertTrue((result as NativeSession.Result.Error).message.contains("9 位"))
        } finally {
            session.close()
            session.close()
        }
        assertEquals("0 0 0 -1 -1 0", session.network())
        assertEquals(NativeSession.Result.Ended, session.next(1))
    }
}

package local.nativebridge

import java.nio.ByteBuffer

class NativeSession private constructor(val handle: Long) : AutoCloseable {
    private val buffer = ByteBuffer.allocateDirect(16 * 1024 * 1024 + Long.SIZE_BYTES)
        .order(java.nio.ByteOrder.LITTLE_ENDIAN)
    @Volatile private var closed = false

    init { check(handle > 0) { "无法初始化观看服务" } }

    @Synchronized fun next(timeoutMs: Int): Result {
        if (closed) return Result.Ended
        buffer.clear()
        val packed = nativeNext(handle, buffer, timeoutMs)
        return when (packed) {
            0L -> Result.Timeout
            -1L -> Result.Waiting
            -2L -> Result.Negotiating
            -3L -> Result.Blank
            -4L -> Result.Ended
            -5L -> Result.Error(nativeError(handle))
            -6L -> Result.Layout
            -7L -> Result.Error(nativeError(handle), disconnected = true)
            else -> Result.Frame(buffer, packed)
        }
    }

    fun network(): String = if (closed) "0 0 0 -1 -1 0" else nativeNetwork(handle)
    fun route(mode: Int): Boolean = !closed && nativeRoute(handle, mode)
    fun switchNode(index: Int, host: String, key: String): Boolean =
        !closed && nativeSwitchNode(handle, index, host, key)
    fun decoded(trial: Long, ok: Boolean) { if (!closed) nativeDecoded(handle, trial, ok) }

    @Synchronized fun configure(quality: Int, fps: Int, screen: Int): Boolean =
        !closed && nativeConfigure(handle, quality, fps, screen)

    fun report(width: Int, height: Int, fps: Int) {
        if (!closed) nativeReport(handle, width, height, fps)
    }

    fun status(): String = if (closed) "-1 -1 0 0" else nativeStatus(handle)

    fun command(code: Int) { if (!closed) nativeCommand(handle, code) }
    override fun close() { if (!closed) { closed = true; nativeClose(handle) } }

    sealed interface Result {
        data object Timeout : Result
        data object Waiting : Result
        data object Negotiating : Result
        data object Blank : Result
        data object Layout : Result
        data object Ended : Result
        data class Error(val message: String, val disconnected: Boolean = false) : Result
        class Frame(buffer: ByteBuffer, packed: Long, val deliveredNs: Long = System.nanoTime()) : Result {
            val ageUs = buffer.getLong(buffer.capacity() - Long.SIZE_BYTES)
            val data: ByteBuffer = buffer.asReadOnlyBuffer().apply { limit(packed.toInt()) }
            val trial = packed ushr 32
        }
    }

    companion object {
        init { System.loadLibrary("android_native") }
        fun start(origin: String, id: String, host: String = "", key: String = ""): NativeSession =
            NativeSession(nativeStart(origin, id, host, key))
        @JvmStatic private external fun nativeStart(origin: String, id: String, host: String, key: String): Long
        @JvmStatic private external fun nativeNext(handle: Long, buffer: ByteBuffer, timeoutMs: Int): Long
        @JvmStatic private external fun nativeNetwork(handle: Long): String
        @JvmStatic private external fun nativeRoute(handle: Long, mode: Int): Boolean
        @JvmStatic private external fun nativeSwitchNode(handle: Long, index: Int, host: String, key: String): Boolean
        @JvmStatic private external fun nativeDecoded(handle: Long, trial: Long, ok: Boolean)
        @JvmStatic private external fun nativeConfigure(handle: Long, quality: Int, fps: Int, screen: Int): Boolean
        @JvmStatic private external fun nativeReport(handle: Long, width: Int, height: Int, fps: Int)
        @JvmStatic private external fun nativeStatus(handle: Long): String
        @JvmStatic private external fun nativeCommand(handle: Long, code: Int)
        @JvmStatic private external fun nativeClose(handle: Long)
        @JvmStatic private external fun nativeError(handle: Long): String
    }
}

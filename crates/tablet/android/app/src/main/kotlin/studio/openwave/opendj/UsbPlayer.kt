package studio.openwave.opendj

import android.annotation.TargetApi
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.min

/**
 * Multi-channel (4ch+) USB AudioTrack sink for openDJ.
 *
 * Uses Android AudioTrack instead of Oboe/AAudio for multi-channel USB output:
 *  - On Android 14+ (API 34+), reconfigures the USB mixer via
 *    `setPreferredMixerAttributes()` so AudioFlinger doesn't downmix/drop ch 3-4.
 *  - Requests `ENCODING_PCM_FLOAT` + `channelIndexMask` FIRST so Samsung/QTI
 *    devices route through the reconfigured mixer instead of `direct_pcm`
 *    (which fails `start()` with native `status -32`).
 *  - Verifies every candidate by calling `play()`, writing silence, and waiting
 *    for `playbackHeadPosition > 0`.
 *  - Never advances the engine when `write()` returns 0 (avoids runaway playhead).
 *  - Runs at `THREAD_PRIORITY_URGENT_AUDIO` with a `-0.3 dBFS` per-stereo-pair
 *    peak limiter.
 */
object UsbPlayer {
    private const val TAG = "openDJ"
    private const val SAMPLE_RATE = 48000
    private const val VERIFY_TIMEOUT_NS = 500_000_000L
    private const val MAX_STALLS = 200
    private const val STALL_SLEEP_MS = 5L
    private const val LIMIT_CEILING = 0.966f
    private const val LIMIT_RELEASE = 0.00026f

    data class StartResult(
        val ok: Boolean,
        val channels: Int,
        val deviceId: Int,
        val deviceName: String,
        val error: String = "",
    )

    @Volatile
    private var running = false
    @Volatile
    private var framesPerBlock = 256
    private var thread: Thread? = null
    private var track: AudioTrack? = null
    private var audioManager: AudioManager? = null
    private var preferredDevice: AudioDeviceInfo? = null
    private var preferredAttributes: AudioAttributes? = null
    private var activeDeviceId = 0
    private var activeDeviceName = ""
    @Volatile
    private var unexpectedStopListener: ((Int, String) -> Unit)? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    fun setBufferFrames(frames: Int) {
        framesPerBlock = frames.coerceIn(128, 1024)
    }

    fun isRunning(): Boolean = running

    fun activeId(): Int = activeDeviceId

    fun setUnexpectedStopListener(listener: ((id: Int, name: String) -> Unit)?) {
        unexpectedStopListener = listener
    }

    private fun mediaAttributes(): AudioAttributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
        .build()

    @Synchronized
    fun start(context: Context, deviceId: Int, channels: Int): StartResult {
        stop()
        val notes = ArrayList<String>()
        val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        audioManager = am
        val device = findDevice(am, deviceId)
        if (device == null) {
            return failure("No USB output device in AudioManager", notes)
        }

        var t: AudioTrack? = null
        if (Build.VERSION.SDK_INT >= 34) {
            t = openViaMixerAttributes(am, device, notes)
        } else {
            notes.add("Android ${Build.VERSION.SDK_INT}: preferred mixer attributes need API 34")
        }
        if (t == null) t = openViaDirectTrack(device, channels, notes)
        if (t == null) {
            return failure("Android refused a multi-channel USB track", notes)
        }

        track = t
        val actual = t.channelCount
        val routed = t.routedDevice ?: device
        val encoding = t.audioFormat
        activeDeviceId = routed.id
        activeDeviceName = routed.productName?.toString()?.trim().orEmpty().ifEmpty { "USB Audio" }
        running = true
        thread = Thread({ loop(actual, encoding) }, "opendj-usb-audio").apply {
            priority = Thread.MAX_PRIORITY
            start()
        }
        notes.add("track: ${actual}ch ${encodingName(encoding)} @${t.sampleRate}Hz")
        notes.add("routed to: $activeDeviceName (type ${routed.type})")
        Log.i(TAG, "usb start: ${notes.joinToString(" | ")}")

        val ok = actual >= 4
        return StartResult(
            ok = ok,
            channels = actual,
            deviceId = activeDeviceId,
            deviceName = activeDeviceName,
            error = if (ok) "" else "Only $actual channels available over USB",
        )
    }

    @Synchronized
    fun stop() {
        running = false
        thread?.join(500)
        thread = null
        try {
            track?.pause()
            track?.flush()
            track?.stop()
        } catch (_: Exception) {
        }
        track?.release()
        track = null
        activeDeviceId = 0
        activeDeviceName = ""
        clearPreferred()
    }

    private fun signalUnexpectedStop() {
        if (!running) return
        running = false
        val id = activeDeviceId
        val name = activeDeviceName
        val listener = unexpectedStopListener ?: return
        mainHandler.post { listener(id, name) }
    }

    private fun clearPreferred() {
        val am = audioManager
        val device = preferredDevice
        val attrs = preferredAttributes
        preferredDevice = null
        preferredAttributes = null
        if (Build.VERSION.SDK_INT < 34 || am == null || device == null || attrs == null) return
        try {
            am.clearPreferredMixerAttributes(attrs, device)
        } catch (e: Exception) {
            Log.w(TAG, "clearPreferredMixerAttributes: $e")
        }
    }

    private fun failure(message: String, notes: List<String>): StartResult {
        Log.e(TAG, "usb start failed: $message | ${notes.joinToString(" | ")}")
        return StartResult(false, 0, 0, "", message)
    }

    private fun findDevice(am: AudioManager, deviceId: Int): AudioDeviceInfo? {
        val outputs = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        return outputs.firstOrNull { it.id == deviceId }
            ?: outputs.filter { UsbDevices.isUsbOutput(it) }
                .maxByOrNull { UsbDevices.maxChannels(am, it) }
    }

    @TargetApi(34)
    private fun openViaMixerAttributes(
        am: AudioManager,
        device: AudioDeviceInfo,
        notes: MutableList<String>,
    ): AudioTrack? {
        val supported = try {
            am.getSupportedMixerAttributes(device)
        } catch (e: Exception) {
            notes.add("getSupportedMixerAttributes failed: $e")
            return null
        }
        if (supported.isEmpty()) {
            notes.add("device offers no mixer attributes")
            return null
        }
        for (m in supported) notes.add("offered: ${describe(m.format)} behavior=${m.mixerBehavior}")

        val multi = supported.filter { it.format.channelCount >= 4 }
        if (multi.isEmpty()) {
            notes.add("device offers no >=4ch mixer attribute")
            return null
        }
        val pick = multi.filter { isSupportedEncoding(it.format.encoding) }
            .maxByOrNull { score(it.format) }
        if (pick == null) {
            notes.add("4ch offered but encodings unsupported")
            return null
        }

        val attrs = mediaAttributes()
        val applied = try {
            am.setPreferredMixerAttributes(attrs, device, pick)
        } catch (e: Exception) {
            notes.add("setPreferredMixerAttributes threw: $e")
            false
        }
        if (!applied) {
            notes.add("setPreferredMixerAttributes rejected")
            return null
        }
        preferredDevice = device
        preferredAttributes = attrs
        notes.add("forced USB mixer to ${describe(pick.format)}")

        // Ask for PCM_FLOAT + channelIndexMask FIRST so Samsung/QTI devices hit the
        // reconfigured mixer thread instead of direct_pcm (which dies with status -32).
        val ch = pick.format.channelCount
        val sr = if (pick.format.sampleRate > 0) pick.format.sampleRate else SAMPLE_RATE
        val candidates = listOf(
            AudioFormat.Builder()
                .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                .setSampleRate(sr)
                .setChannelIndexMask((1 shl ch) - 1)
                .build(),
            pick.format,
        )
        for (format in candidates) {
            val t = build(attrs, format, device) ?: continue
            if (t.channelCount >= 4 && startAndVerify(t)) {
                notes.add("mixer track: ${describe(format)}")
                return t
            }
            notes.add("mixer track did not start: ${describe(format)}")
            t.release()
        }
        clearPreferred()
        return null
    }

    private fun openViaDirectTrack(
        device: AudioDeviceInfo?,
        channels: Int,
        notes: MutableList<String>,
    ): AudioTrack? {
        val attrs = mediaAttributes()
        val encodings = buildList {
            add(AudioFormat.ENCODING_PCM_FLOAT)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                add(AudioFormat.ENCODING_PCM_32BIT)
            }
            add(AudioFormat.ENCODING_PCM_16BIT)
        }
        val hasIndexMasks = device?.channelIndexMasks?.isNotEmpty() == true
        val counts = linkedSetOf(if (channels >= 8) 8 else 4, 4, 8)
        val candidates = ArrayList<AudioFormat>()

        fun addPositionQuad() {
            for (e in encodings) {
                candidates.add(
                    AudioFormat.Builder()
                        .setEncoding(e)
                        .setSampleRate(SAMPLE_RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_QUAD)
                        .build(),
                )
            }
        }

        fun addIndexMasks() {
            for (ch in counts) {
                for (e in encodings) {
                    candidates.add(
                        AudioFormat.Builder()
                            .setEncoding(e)
                            .setSampleRate(SAMPLE_RATE)
                            .setChannelIndexMask((1 shl ch) - 1)
                            .build(),
                    )
                }
            }
        }

        if (hasIndexMasks) {
            addIndexMasks()
            addPositionQuad()
        } else {
            addPositionQuad()
            addIndexMasks()
        }

        for (format in candidates) {
            val t = build(attrs, format, device)
            if (t != null && t.channelCount >= 4) {
                if (startAndVerify(t)) {
                    notes.add("direct track: ${describe(format)}")
                    return t
                }
                notes.add("direct track did not start: ${describe(format)}")
            }
            t?.release()
        }
        return null
    }

    private fun build(
        attrs: AudioAttributes,
        format: AudioFormat,
        device: AudioDeviceInfo?,
    ): AudioTrack? {
        val rate = if (format.sampleRate > 0) format.sampleRate else SAMPLE_RATE
        val bytesPerFrame = format.channelCount * bytesPerSample(format.encoding)
        val block = framesPerBlock
        // Keep AudioTrack ring buffer around ~30 ms floor (or 3x block) so
        // Sync/FX stay responsive while preventing crackles on hot USB bursts.
        val bufBytes = max(bytesPerFrame * (rate / 33), bytesPerFrame * block * 3)
        return try {
            val builder = AudioTrack.Builder()
                .setAudioAttributes(attrs)
                .setAudioFormat(format)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(bufBytes)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_NONE)
            val t = builder.build()
            if (t.state != AudioTrack.STATE_INITIALIZED) {
                t.release()
                return null
            }
            if (device != null) t.preferredDevice = device
            t
        } catch (e: Exception) {
            Log.e(TAG, "track build ${describe(format)}: $e")
            null
        }
    }

    private fun startAndVerify(t: AudioTrack): Boolean {
        val bytesPerFrame = t.channelCount * bytesPerSample(t.audioFormat)
        val silence = ByteBuffer.allocateDirect(bytesPerFrame * 256).order(ByteOrder.nativeOrder())
        return try {
            t.play()
            val deadline = System.nanoTime() + VERIFY_TIMEOUT_NS
            while (System.nanoTime() < deadline) {
                silence.position(0)
                if (t.write(silence, silence.capacity(), AudioTrack.WRITE_NON_BLOCKING) < 0) {
                    return false
                }
                if (t.playbackHeadPosition > 0) return true
                Thread.sleep(10)
            }
            Log.w(TAG, "usb track never advanced after play()")
            false
        } catch (e: Exception) {
            Log.w(TAG, "usb track start: $e")
            false
        }
    }

    private fun loop(channels: Int, encoding: Int) {
        val t = track ?: return
        val frames = framesPerBlock
        val samples = frames * channels
        val buffer = ByteBuffer.allocateDirect(samples * 4).order(ByteOrder.nativeOrder())
        val floats = buffer.asFloatBuffer()
        val ints = buffer.asIntBuffer()
        val shorts = if (encoding == AudioFormat.ENCODING_PCM_16BIT) ShortArray(samples) else null
        var stalls = 0

        try {
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO)
        } catch (_: Exception) {
        }

        val pairs = (channels + 1) / 2
        val limGain = FloatArray(pairs) { 1f }
        val overs = IntArray(pairs)
        val overPeak = FloatArray(pairs)
        var lastUnderruns = t.underrunCount
        var lastReport = System.nanoTime()

        while (running) {
            MainActivity.nativeUsbRender(buffer, frames, channels)

            for (fr in 0 until frames) {
                for (p in 0 until pairs) {
                    val i0 = fr * channels + p * 2
                    val i1 = if (p * 2 + 1 < channels) i0 + 1 else i0
                    val a = floats.get(i0)
                    val b = floats.get(i1)
                    val peak = max(abs(a), abs(b))
                    if (peak > 1f) {
                        overs[p]++
                        if (peak > overPeak[p]) overPeak[p] = peak
                    }
                    var g = limGain[p]
                    if (peak * g > LIMIT_CEILING) {
                        g = LIMIT_CEILING / peak
                    } else if (g < 1f) {
                        g = min(1f, g + (1f - g) * LIMIT_RELEASE)
                    }
                    limGain[p] = g
                    if (g < 1f) {
                        floats.put(i0, a * g)
                        if (i1 != i0) floats.put(i1, b * g)
                    }
                }
            }

            val now = System.nanoTime()
            if (now - lastReport > 2_000_000_000L) {
                lastReport = now
                val u = t.underrunCount
                if (u > lastUnderruns) {
                    Log.w(TAG, "usb out: underrun x${u - lastUnderruns}")
                    lastUnderruns = u
                }
                for (p in 0 until pairs) {
                    if (overs[p] > 0) {
                        val db = 20.0 * log10(overPeak[p].toDouble())
                        Log.w(TAG, "usb out: pair ${p + 1} over full scale x${overs[p]} (max +${"%.1f".format(db)} dB)")
                        overs[p] = 0
                        overPeak[p] = 0f
                    }
                }
            }

            when (encoding) {
                AudioFormat.ENCODING_PCM_32BIT -> {
                    for (i in 0 until samples) {
                        val v = floats.get(i).coerceIn(-1f, 1f).toDouble()
                        ints.put(i, (v * 2147483647.0).toInt())
                    }
                }
                AudioFormat.ENCODING_PCM_16BIT -> {
                    val s = shorts!!
                    for (i in 0 until samples) {
                        s[i] = (floats.get(i) * 32767f).toInt().coerceIn(-32767, 32767).toShort()
                    }
                }
            }

            var done = 0
            while (running && done < samples) {
                val written = if (shorts != null) {
                    t.write(shorts, done, samples - done, AudioTrack.WRITE_BLOCKING)
                } else {
                    buffer.position(done * 4)
                    val bytes = t.write(buffer, (samples - done) * 4, AudioTrack.WRITE_BLOCKING)
                    if (bytes < 0) bytes else bytes / 4
                }
                if (written < 0) {
                    Log.e(TAG, "usb write error $written")
                    signalUnexpectedStop()
                    return
                }
                if (written == 0) {
                    if (++stalls >= MAX_STALLS) {
                        Log.e(TAG, "usb track stopped consuming audio; giving up")
                        signalUnexpectedStop()
                        return
                    }
                    Thread.sleep(STALL_SLEEP_MS)
                } else {
                    stalls = 0
                    done += written
                }
            }
        }
    }

    private fun isSupportedEncoding(encoding: Int): Boolean =
        encoding == AudioFormat.ENCODING_PCM_FLOAT ||
            encoding == AudioFormat.ENCODING_PCM_32BIT ||
            encoding == AudioFormat.ENCODING_PCM_16BIT

    private fun bytesPerSample(encoding: Int): Int =
        if (encoding == AudioFormat.ENCODING_PCM_16BIT) 2 else 4

    private fun encodingName(encoding: Int): String = when (encoding) {
        AudioFormat.ENCODING_PCM_16BIT -> "pcm16"
        AudioFormat.ENCODING_PCM_FLOAT -> "float"
        AudioFormat.ENCODING_PCM_24BIT_PACKED -> "pcm24packed"
        AudioFormat.ENCODING_PCM_32BIT -> "pcm32"
        else -> "enc$encoding"
    }

    private fun score(format: AudioFormat): Int {
        var s = format.channelCount * 1000
        if (format.sampleRate == SAMPLE_RATE) s += 100
        s += when (format.encoding) {
            AudioFormat.ENCODING_PCM_FLOAT -> 30
            AudioFormat.ENCODING_PCM_32BIT -> 20
            else -> 10
        }
        return s
    }

    private fun describe(format: AudioFormat): String =
        "${format.channelCount}ch ${encodingName(format.encoding)} sr=${format.sampleRate} " +
            "mask=0x${Integer.toHexString(format.channelMask)} idx=0x${Integer.toHexString(format.channelIndexMask)}"
}

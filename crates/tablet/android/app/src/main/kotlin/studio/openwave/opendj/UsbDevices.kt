package studio.openwave.opendj

import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import kotlin.math.max

/**
 * Discovers multi-channel (>= 4ch) USB audio output devices (e.g. EP-136 K.O.
 * Sidekick, Pioneer DDJ-FLX4, Allen & Heath Xone:K2).
 */
object UsbDevices {
    const val MIN_MIXER_CHANNELS = 4

    fun isUsbOutput(d: AudioDeviceInfo): Boolean =
        d.isSink && (
            d.type == AudioDeviceInfo.TYPE_USB_DEVICE ||
                d.type == AudioDeviceInfo.TYPE_USB_HEADSET ||
                d.type == AudioDeviceInfo.TYPE_USB_ACCESSORY
            )

    fun maxChannels(am: AudioManager, d: AudioDeviceInfo): Int {
        var n = d.channelCounts.maxOrNull() ?: 0
        if (Build.VERSION.SDK_INT >= 34) {
            try {
                for (attr in am.getSupportedMixerAttributes(d)) {
                    n = max(n, attr.format.channelCount)
                }
            } catch (_: Exception) {
                // Some OEM USB stacks throw here; channelCounts still apply.
            }
        }
        return n
    }

    fun findBestMultiChannel(am: AudioManager): Pair<AudioDeviceInfo, Int>? {
        var best: AudioDeviceInfo? = null
        var bestCh = 0
        for (d in am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            if (!isUsbOutput(d)) continue
            val ch = maxChannels(am, d)
            if (ch < MIN_MIXER_CHANNELS) continue
            val preferDevice = d.type == AudioDeviceInfo.TYPE_USB_DEVICE &&
                best?.type != AudioDeviceInfo.TYPE_USB_DEVICE
            if (ch > bestCh || (ch == bestCh && preferDevice)) {
                best = d
                bestCh = ch
            }
        }
        return best?.let { it to bestCh }
    }

    /** Finds any plugged-in USB audio output device (for On-The-Go headphone cue). */
    fun findAnyUsbOutput(am: AudioManager): Pair<AudioDeviceInfo, String>? {
        val outputs = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        val best = outputs.firstOrNull { isUsbOutput(it) && it.type == AudioDeviceInfo.TYPE_USB_DEVICE }
            ?: outputs.firstOrNull { isUsbOutput(it) }
            ?: return null
        val name = best.productName?.toString()?.trim().orEmpty().ifEmpty { "USB Audio" }
        return best to name
    }

    fun findOnTheGoOutput(am: AudioManager): Pair<AudioDeviceInfo, String>? {
        val outputs = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        val priority = buildList {
            add(AudioDeviceInfo.TYPE_BLUETOOTH_A2DP)
            if (Build.VERSION.SDK_INT >= 33) {
                add(AudioDeviceInfo.TYPE_BLE_SPEAKER)
            }
            if (Build.VERSION.SDK_INT >= 31) {
                add(AudioDeviceInfo.TYPE_BLE_HEADSET)
            }
            add(AudioDeviceInfo.TYPE_WIRED_HEADPHONES)
            add(AudioDeviceInfo.TYPE_WIRED_HEADSET)
            add(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
        }
        for (type in priority) {
            val found = outputs.firstOrNull { it.isSink && !isUsbOutput(it) && it.type == type }
            if (found != null) {
                val raw = found.productName?.toString()?.trim().orEmpty()
                val name = raw.ifEmpty {
                    when (type) {
                        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP -> "Bluetooth speaker"
                        AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET -> "Wired headphones"
                        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "Phone speaker"
                        else -> "Bluetooth audio"
                    }
                }
                return found to name
            }
        }
        return null
    }

    fun activeDefaultOutputName(am: AudioManager): String {
        val outputs = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        val priority = listOf(
            AudioDeviceInfo.TYPE_USB_DEVICE,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
            AudioDeviceInfo.TYPE_WIRED_HEADSET,
            AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
            AudioDeviceInfo.TYPE_BLE_HEADSET,
            AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
        )
        for (type in priority) {
            val found = outputs.firstOrNull { it.isSink && it.type == type }
            if (found != null) {
                val label = found.productName?.toString()?.trim().orEmpty()
                if (label.isNotEmpty()) return label
                return when (type) {
                    AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_WIRED_HEADSET -> "Wired headphones"
                    AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLE_HEADSET -> "Bluetooth audio"
                    AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "Phone speaker"
                    else -> "USB audio"
                }
            }
        }
        return "Android audio"
    }
}

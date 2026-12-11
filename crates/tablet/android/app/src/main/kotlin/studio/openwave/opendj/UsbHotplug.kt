package studio.openwave.opendj

import android.content.Context
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper

/**
 * Watches Android audio output route changes so openDJ switches seamlessly
 * between 4ch+ USB AudioTrack output and 2ch internal Oboe/AAudio output.
 */
class UsbHotplug(
    context: Context,
    private val onTopologyChanged: () -> Unit,
) {
    private val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val handler = Handler(Looper.getMainLooper())
    private var registered = false

    private val callback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) {
            if (added.any { it.isSink }) {
                onTopologyChanged()
            }
        }

        override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>) {
            if (removed.any { it.isSink }) {
                onTopologyChanged()
            }
        }
    }

    fun start() {
        if (registered) return
        am.registerAudioDeviceCallback(callback, handler)
        registered = true
    }

    fun stop() {
        if (!registered) return
        am.unregisterAudioDeviceCallback(callback)
        registered = false
    }
}

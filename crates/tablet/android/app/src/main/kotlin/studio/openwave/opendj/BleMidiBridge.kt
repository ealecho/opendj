package studio.openwave.opendj

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.content.Context
import android.content.pm.PackageManager
import android.media.midi.MidiDevice
import android.media.midi.MidiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log

/**
 * Keeps connected Bluetooth LE MIDI devices registered with Android's
 * [MidiManager] so Rust's `midir` (AMidi) backend sees BLE controllers
 * alongside USB MIDI devices.
 */
object BleMidiBridge {
    private const val TAG = "openDJ"
    private val main = Handler(Looper.getMainLooper())
    private val openBleDevices = HashMap<String, MidiDevice>()

    private fun hasPermission(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) ==
                PackageManager.PERMISSION_GRANTED
        } else {
            true
        }

    @SuppressLint("MissingPermission")
    fun connectKnownBleMidi(context: Context) {
        if (!hasPermission(context)) return
        val midiManager = context.getSystemService(Context.MIDI_SERVICE) as? MidiManager ?: return
        val btManager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager ?: return
        val connected = try {
            btManager.getConnectedDevices(BluetoothProfile.GATT)
        } catch (_: Exception) {
            emptyList()
        }
        for (bt in connected) {
            val addr = bt.address ?: continue
            if (openBleDevices.containsKey(addr)) continue
            try {
                midiManager.openBluetoothDevice(bt, { dev ->
                    if (dev != null) {
                        openBleDevices[addr] = dev
                        Log.i(TAG, "BLE MIDI attached for midir: ${bt.name ?: addr}")
                    }
                }, main)
            } catch (e: Exception) {
                Log.w(TAG, "BLE MIDI open failed for $addr: $e")
            }
        }
    }

    fun closeAll() {
        for (dev in openBleDevices.values) {
            try {
                dev.close()
            } catch (_: Exception) {
            }
        }
        openBleDevices.clear()
    }
}

package studio.openwave.opendj

import android.Manifest
import android.app.NativeActivity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.util.Log
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import java.io.File
import java.nio.ByteBuffer

class MainActivity : NativeActivity() {
    companion object {
        private const val TAG = "openDJ"
        private const val REQ_AUDIO_PERMISSION = 1001
        private const val REQ_PICK_FOLDER = 1002

        init {
            System.loadLibrary("opendj_tablet")
        }

        @JvmStatic
        external fun nativeOnUsbAudioState(active: Boolean, channels: Int, deviceName: String)

        @JvmStatic
        external fun nativeUsbRender(buffer: ByteBuffer, frames: Int, channels: Int)

        @JvmStatic
        external fun nativeOnFolderPicked(path: String)

        @JvmStatic
        external fun nativeOnRescanRequested()
    }

    private external fun nativeConfigurePaths(
        filesDir: String,
        cacheDir: String,
        controllersDir: String,
        musicDir: String,
    )

    private val mainHandler = Handler(Looper.getMainLooper())
    private var hotplug: UsbHotplug? = null
    @Volatile
    private var engineReady = false

    override fun onCreate(savedInstanceState: Bundle?) {
        // Configure paths BEFORE super.onCreate() boots NativeActivity -> android_main.
        val controllersDir = syncControllerAssets()
        val musicDir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_MUSIC)
            ?.absolutePath
            ?: File(filesDir, "Music").apply { mkdirs() }.absolutePath
        nativeConfigurePaths(
            filesDir.absolutePath,
            cacheDir.absolutePath,
            controllersDir.absolutePath,
            musicDir,
        )

        super.onCreate(savedInstanceState)

        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        applyImmersiveMode()
        requestAudioPermissionIfNeeded()

        UsbPlayer.setUnexpectedStopListener { _, name ->
            Log.w(TAG, "USB audio stopped unexpectedly ($name); falling back to internal audio")
            UsbPlayer.stop()
            syncUsbAudio()
        }
        hotplug = UsbHotplug(this) {
            mainHandler.post { syncUsbAudio() }
        }
    }

    override fun onResume() {
        super.onResume()
        applyImmersiveMode()
        BleMidiBridge.connectKnownBleMidi(this)
        if (engineReady) {
            hotplug?.start()
            syncUsbAudio()
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) applyImmersiveMode()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // Re-request insets after rotations (including 180-degree landscape flips
        // where width/height stay identical) so Slint refreshes safe-area-insets.
        applyImmersiveMode()
        mainHandler.post { window.decorView.requestApplyInsets() }
    }

    override fun onDestroy() {
        hotplug?.stop()
        UsbPlayer.stop()
        BleMidiBridge.closeAll()
        super.onDestroy()
    }

    /** Called from Rust over JNI once `AudioEngine` and `ExternalOutput` are live. */
    @Suppress("unused")
    fun onNativeEngineReady() {
        engineReady = true
        mainHandler.post {
            hotplug?.start()
            syncUsbAudio()
            BleMidiBridge.connectKnownBleMidi(this)
        }
    }

    /** Called from Rust over JNI when the user changes buffer size in AUDIO menu. */
    @Suppress("unused")
    fun onBufferFramesChanged(frames: Int) {
        UsbPlayer.setBufferFrames(frames)
        if (UsbPlayer.isRunning()) {
            mainHandler.post {
                UsbPlayer.stop()
                syncUsbAudio()
            }
        }
    }

    /** Called from Rust over JNI when the user taps the Folder button. */
    @Suppress("unused")
    fun openFolderPicker() {
        mainHandler.post {
            try {
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
                }
                @Suppress("DEPRECATION")
                startActivityForResult(intent, REQ_PICK_FOLDER)
            } catch (e: Exception) {
                Log.e(TAG, "Failed to launch folder picker: $e")
            }
        }
    }

    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_PICK_FOLDER && resultCode == RESULT_OK) {
            val uri = data?.data ?: return
            try {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            } catch (_: Exception) {
            }
            val resolved = resolveTreeUriToPath(uri)
            if (resolved != null) {
                Log.i(TAG, "Picked music folder: $resolved")
                nativeOnFolderPicked(resolved)
            } else {
                Log.w(TAG, "Could not resolve tree URI to filesystem path: $uri")
            }
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_AUDIO_PERMISSION) {
            if (grantResults.any { it == PackageManager.PERMISSION_GRANTED }) {
                nativeOnRescanRequested()
            }
            BleMidiBridge.connectKnownBleMidi(this)
        }
    }

    private fun syncUsbAudio() {
        if (!engineReady) return
        val am = getSystemService(Context.AUDIO_SERVICE) as AudioManager
        val best = UsbDevices.findBestMultiChannel(am)
        if (best != null) {
            val (device, maxCh) = best
            if (UsbPlayer.isRunning() && UsbPlayer.activeId() == device.id) {
                return
            }
            val res = UsbPlayer.start(this, device.id, maxCh)
            if (res.ok) {
                nativeOnUsbAudioState(true, res.channels, res.deviceName)
                return
            }
            UsbPlayer.stop()
        } else if (UsbPlayer.isRunning()) {
            UsbPlayer.stop()
        }
        val fallbackName = UsbDevices.activeDefaultOutputName(am)
        nativeOnUsbAudioState(false, 2, fallbackName)
    }

    private fun requestAudioPermissionIfNeeded() {
        val needed = ArrayList<String>()
        if (Build.VERSION.SDK_INT >= 33) {
            if (checkSelfPermission(Manifest.permission.READ_MEDIA_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                needed.add(Manifest.permission.READ_MEDIA_AUDIO)
            }
        } else {
            if (checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) {
                needed.add(Manifest.permission.READ_EXTERNAL_STORAGE)
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            if (checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) {
                needed.add(Manifest.permission.BLUETOOTH_CONNECT)
            }
        }
        if (needed.isNotEmpty()) {
            requestPermissions(needed.toTypedArray(), REQ_AUDIO_PERMISSION)
        }
    }

    private fun syncControllerAssets(): File {
        val dstRoot = File(filesDir, "controllers")
        dstRoot.mkdirs()
        copyAssetTree("controllers", dstRoot)
        return dstRoot
    }

    private fun copyAssetTree(assetPath: String, dstDir: File) {
        val list = try {
            assets.list(assetPath)
        } catch (_: Exception) {
            null
        } ?: return
        for (name in list) {
            val childAsset = "$assetPath/$name"
            val sub = try {
                assets.list(childAsset)
            } catch (_: Exception) {
                null
            }
            val target = File(dstDir, name)
            if (!sub.isNullOrEmpty()) {
                target.mkdirs()
                copyAssetTree(childAsset, target)
            } else {
                try {
                    assets.open(childAsset).use { input ->
                        target.outputStream().use { output ->
                            input.copyTo(output)
                        }
                    }
                } catch (e: Exception) {
                    Log.w(TAG, "copy asset $childAsset failed: $e")
                }
            }
        }
    }

    private fun resolveTreeUriToPath(uri: Uri): String? {
        val docId = try {
            DocumentsContract.getTreeDocumentId(uri)
        } catch (_: Exception) {
            return null
        }
        val parts = docId.split(":", limit = 2)
        if (parts.isEmpty()) return null
        val volume = parts[0]
        val rel = parts.getOrNull(1).orEmpty().trimStart('/')
        val base = if (volume.equals("primary", ignoreCase = true)) {
            Environment.getExternalStorageDirectory().absolutePath
        } else {
            "/storage/$volume"
        }
        val path = if (rel.isEmpty()) base else "$base/$rel"
        return if (File(path).isDirectory) path else null
    }

    private fun applyImmersiveMode() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val lp = window.attributes
            val wanted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
            } else {
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
            if (lp.layoutInDisplayCutoutMode != wanted) {
                lp.layoutInDisplayCutoutMode = wanted
                window.attributes = lp
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.insetsController?.let { controller ->
                controller.hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
                controller.systemBarsBehavior =
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = (
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_FULLSCREEN
                )
        }
        window.decorView.requestApplyInsets()
    }
}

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
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.PopupWindow
import java.io.File
import java.nio.ByteBuffer

class MainActivity : NativeActivity() {
    companion object {
        private const val TAG = "openDJ"
        private const val REQ_AUDIO_PERMISSION = 1001
        private const val REQ_PICK_FOLDER = 1002
        private const val REQ_PICK_EXPORT_TREE = 1003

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
        external fun nativeOnExportTargetPicked(label: String)

        @JvmStatic
        external fun nativeOnRescanRequested()

        @JvmStatic
        external fun nativeOnTouchBatch(
            action: Int,
            changedIndex: Int,
            ids: IntArray,
            xs: FloatArray,
            ys: FloatArray,
            count: Int,
        )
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
    @Volatile
    private var onTheGoMode = false
    @Volatile
    private var multiTouchWanted = true
    @Volatile
    private var exportTreeUri: Uri? = null
    private var activityResumed = false
    private var touchPopup: PopupWindow? = null
    private val overlayLoc = IntArray(2)
    private val decorLoc = IntArray(2)
    private val touchIds = IntArray(16)
    private val touchXs = FloatArray(16)
    private val touchYs = FloatArray(16)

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
        activityResumed = true
        applyImmersiveMode()
        BleMidiBridge.connectKnownBleMidi(this)
        if (engineReady) {
            hotplug?.start()
            syncUsbAudio()
        }
        window.decorView.post { syncTouchOverlay() }
    }

    override fun onPause() {
        activityResumed = false
        dismissTouchOverlay()
        super.onPause()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applyImmersiveMode()
            window.decorView.post { syncTouchOverlay() }
        } else {
            dismissTouchOverlay()
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // Re-request insets after rotations (including 180-degree landscape flips
        // where width/height stay identical) so Slint refreshes safe-area-insets.
        applyImmersiveMode()
        dismissTouchOverlay()
        mainHandler.post {
            window.decorView.requestApplyInsets()
            syncTouchOverlay()
        }
    }

    override fun onDestroy() {
        dismissTouchOverlay()
        hotplug?.stop()
        UsbPlayer.stop()
        BleMidiBridge.closeAll()
        super.onDestroy()
    }

    /** Called from Rust over JNI when modals (Library/Settings/FX picker) open or close. */
    @Suppress("unused")
    fun setMultiTouchActive(active: Boolean) {
        multiTouchWanted = active
        mainHandler.post { syncTouchOverlay() }
    }

    private fun syncTouchOverlay() {
        if (!activityResumed || !multiTouchWanted || isFinishing || isDestroyed) {
            dismissTouchOverlay()
            return
        }
        val decor = window?.decorView ?: return
        if (decor.windowToken == null || !decor.isAttachedToWindow) {
            return
        }
        if (touchPopup?.isShowing == true) {
            return
        }
        val overlay = object : View(this@MainActivity) {
            override fun onTouchEvent(ev: MotionEvent): Boolean {
                val action = when (ev.actionMasked) {
                    MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> 0
                    MotionEvent.ACTION_MOVE -> 1
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> 2
                    MotionEvent.ACTION_CANCEL -> 3
                    else -> return true
                }
                getLocationOnScreen(overlayLoc)
                decor.getLocationOnScreen(decorLoc)
                val ox = (overlayLoc[0] - decorLoc[0]).toFloat()
                val oy = (overlayLoc[1] - decorLoc[1]).toFloat()
                val count = ev.pointerCount.coerceAtMost(touchIds.size)
                for (i in 0 until count) {
                    touchIds[i] = ev.getPointerId(i)
                    touchXs[i] = ev.getX(i) + ox
                    touchYs[i] = ev.getY(i) + oy
                }
                nativeOnTouchBatch(action, ev.actionIndex, touchIds, touchXs, touchYs, count)
                return true
            }
        }
        val popup = PopupWindow(
            overlay,
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT,
            false,
        ).apply {
            isFocusable = false
            isTouchable = true
            isOutsideTouchable = false
            isClippingEnabled = false
            isSplitTouchEnabled = true
            setBackgroundDrawable(null)
        }
        try {
            popup.showAtLocation(decor, Gravity.NO_GRAVITY, 0, 0)
            touchPopup = popup
        } catch (e: Exception) {
            Log.w(TAG, "Failed to attach multi-touch overlay: $e")
        }
    }

    private fun dismissTouchOverlay() {
        val popup = touchPopup ?: return
        touchPopup = null
        try {
            if (popup.isShowing) {
                popup.dismiss()
            }
        } catch (_: Exception) {
        }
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

    /** Called from Rust over JNI when the user toggles On-The-Go Mode in Settings. */
    @Suppress("unused")
    fun setOnTheGoMode(enabled: Boolean) {
        if (onTheGoMode == enabled) return
        onTheGoMode = enabled
        mainHandler.post {
            UsbPlayer.stop()
            syncUsbAudio()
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

    /** Called from Rust over JNI when the user taps Export to CDJ USB. */
    @Suppress("unused")
    fun openExportPicker() {
        mainHandler.post {
            try {
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    addFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
                }
                @Suppress("DEPRECATION")
                startActivityForResult(intent, REQ_PICK_EXPORT_TREE)
            } catch (e: Exception) {
                Log.e(TAG, "Failed to launch USB export picker: $e")
            }
        }
    }

    /** Called from Rust's background export thread over JNI to mirror the staged
     *  CDJ USB directory (`PIONEER/`, `Contents/`) into the picked SAF tree URI.
     *  Returns "" on success, or an error description on failure. */
    @Suppress("unused")
    fun copyExportStagingToTree(stagingPath: String): String {
        val treeUri = exportTreeUri ?: return "No USB export folder selected"
        val srcRoot = File(stagingPath)
        if (!srcRoot.isDirectory) return "Export staging directory missing"
        return try {
            val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
            val rootDocUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocId)
            mirrorDirToSaf(treeUri, rootDocUri, srcRoot)
            ""
        } catch (e: Exception) {
            Log.e(TAG, "CDJ USB SAF copy failed", e)
            e.message ?: e.toString()
        }
    }

    private fun mirrorDirToSaf(treeUri: Uri, dstDirUri: Uri, srcDir: File) {
        val existing = HashMap<String, Pair<Uri, Long>>()
        val existingDirs = HashMap<String, Uri>()
        val parentDocId = DocumentsContract.getDocumentId(dstDirUri)
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        contentResolver.query(
            childrenUri,
            arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_SIZE,
            ),
            null,
            null,
            null,
        )?.use { cursor ->
            while (cursor.moveToNext()) {
                val docId = cursor.getString(0) ?: continue
                val name = cursor.getString(1) ?: continue
                val mime = cursor.getString(2) ?: ""
                val size = if (cursor.isNull(3)) -1L else cursor.getLong(3)
                val uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                    existingDirs[name] = uri
                } else {
                    existing[name] = Pair(uri, size)
                }
            }
        }

        val entries = srcDir.listFiles() ?: return
        val buf = ByteArray(64 * 1024)
        for (entry in entries) {
            val name = entry.name
            if (entry.isDirectory) {
                val childDir = existingDirs[name]
                    ?: DocumentsContract.createDocument(
                        contentResolver,
                        dstDirUri,
                        DocumentsContract.Document.MIME_TYPE_DIR,
                        name,
                    )
                    ?: throw IllegalStateException("Could not create folder $name on USB")
                mirrorDirToSaf(treeUri, childDir, entry)
            } else if (entry.isFile) {
                val isAudio = name.endsWith(".mp3", true) || name.endsWith(".flac", true)
                    || name.endsWith(".wav", true) || name.endsWith(".aif", true)
                    || name.endsWith(".aiff", true) || name.endsWith(".m4a", true)
                val prev = existing[name]
                if (isAudio && prev != null && prev.second == entry.length()) {
                    continue
                }
                val dstFileUri = prev?.first
                    ?: DocumentsContract.createDocument(
                        contentResolver,
                        dstDirUri,
                        "application/octet-stream",
                        name,
                    )
                    ?: throw IllegalStateException("Could not create file $name on USB")
                contentResolver.openOutputStream(dstFileUri, "wt")?.use { out ->
                    entry.inputStream().use { inp ->
                        while (true) {
                            val n = inp.read(buf)
                            if (n <= 0) break
                            out.write(buf, 0, n)
                        }
                    }
                } ?: throw IllegalStateException("Could not open $name for writing on USB")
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
        } else if (requestCode == REQ_PICK_EXPORT_TREE && resultCode == RESULT_OK) {
            val uri = data?.data ?: return
            try {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                )
            } catch (_: Exception) {
            }
            exportTreeUri = uri
            val label = try {
                val docId = DocumentsContract.getTreeDocumentId(uri)
                docId.substringAfterLast('/').ifEmpty { docId.substringBefore(':') }
            } catch (_: Exception) {
                "USB"
            }
            Log.i(TAG, "Picked CDJ USB export target: $label ($uri)")
            nativeOnExportTargetPicked(label)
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
        if (onTheGoMode) {
            val target = UsbDevices.findOnTheGoOutput(am)
            val usbCue = UsbDevices.findAnyUsbOutput(am)
            if (target != null && usbCue != null) {
                val (btDev, btLabel) = target
                val (usbDev, usbLabel) = usbCue
                if (UsbPlayer.isRunning() && UsbPlayer.activeId() == btDev.id && UsbPlayer.activeCueId() == usbDev.id) {
                    return
                }
                val res = UsbPlayer.startOnTheGoDual(this, btDev, btLabel, usbDev, usbLabel)
                if (res.ok) {
                    nativeOnUsbAudioState(true, res.channels, res.deviceName)
                    return
                }
                UsbPlayer.stop()
            } else if (target != null) {
                val (device, label) = target
                if (UsbPlayer.isRunning() && UsbPlayer.activeId() == device.id && UsbPlayer.activeCueId() == 0) {
                    return
                }
                val res = UsbPlayer.startStereoOnDevice(this, device, label)
                if (res.ok) {
                    nativeOnUsbAudioState(true, 2, "${res.deviceName} · On-The-Go")
                    return
                }
                UsbPlayer.stop()
            } else if (UsbPlayer.isRunning()) {
                UsbPlayer.stop()
            }
            val fallbackName = UsbDevices.activeDefaultOutputName(am)
            nativeOnUsbAudioState(false, 2, fallbackName)
            return
        }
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

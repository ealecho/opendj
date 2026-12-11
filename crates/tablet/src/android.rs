//! Android entry point (`android_main`) and JNI bridge to `MainActivity`.
//!
//! Coordinates:
//! - Storage paths (`filesDir`, `cacheDir`, `controllersDir`, `musicDir`)
//! - 4ch+ USB `AudioTrack` pull rendering via [`opendj_engine::ExternalOutput`]
//! - USB audio hotplug state (channel count, device name, active flag)
//! - Android folder picker (`ACTION_OPEN_DOCUMENT_TREE`) and storage rescan
//! - Lifecycle (`Pause` / `Resume`) so drawing pauses in the background while
//!   audio continues uninterrupted.

#![cfg(target_os = "android")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JByteBuffer, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, JNI_TRUE};
use jni::{JNIEnv, JavaVM};
use opendj_engine::ExternalOutput;
use slint::android::android_activity::{MainEvent, PollEvent};

static EXTERNAL_OUT: OnceLock<ExternalOutput> = OnceLock::new();
static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();
static ACTIVITY: Mutex<Option<GlobalRef>> = Mutex::new(None);
static USB_ACTIVE: AtomicBool = AtomicBool::new(false);
static USB_CHANNELS: AtomicU16 = AtomicU16::new(2);
static USB_DEVICE_NAME: Mutex<Option<String>> = Mutex::new(None);
static EXTERNAL_SYNC_DIRTY: AtomicBool = AtomicBool::new(false);
static RESCAN_REQUESTED: AtomicBool = AtomicBool::new(false);
static ON_SCREEN: AtomicBool = AtomicBool::new(true);
static RESUMED: AtomicBool = AtomicBool::new(false);
static DEFAULT_MUSIC_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Entry point invoked by `android.app.NativeActivity` (subclassed by
/// `studio.openwave.opendj.MainActivity`).
#[no_mangle]
pub fn android_main(app: slint::android::AndroidApp) {
    // Fallback paths from AndroidApp in case MainActivity hasn't called
    // nativeConfigurePaths yet.
    if std::env::var_os("HOME").is_none() {
        if let Some(dir) = app.internal_data_path() {
            let _ = std::fs::create_dir_all(&dir);
            // SAFETY: called at process startup before spawning worker threads.
            unsafe {
                std::env::set_var("HOME", &dir);
                std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
                std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));
            }
        }
    }

    slint::android::init_with_event_listener(app, |event| {
        if let PollEvent::Main(main) = event {
            match main {
                MainEvent::Resume { .. } | MainEvent::InitWindow { .. } => {
                    ON_SCREEN.store(true, Ordering::Release);
                    RESUMED.store(true, Ordering::Release);
                }
                MainEvent::Pause | MainEvent::TerminateWindow { .. } => {
                    ON_SCREEN.store(false, Ordering::Release);
                }
                _ => {}
            }
        }
    })
    .expect("initialize Slint Android backend");

    if let Err(e) = crate::run() {
        eprintln!("openDJ exited with platform error: {e}");
    }
}

/// Registers the engine's external pull sink so `UsbPlayer` can pull frames
/// over JNI, then tells `MainActivity` that the engine is ready.
pub fn register_external_output(ext: ExternalOutput) {
    let _ = EXTERNAL_OUT.set(ext);
    if USB_ACTIVE.load(Ordering::Acquire) {
        EXTERNAL_SYNC_DIRTY.store(true, Ordering::Release);
    }
    call_activity_void("onNativeEngineReady");
}

/// Returns `Some((active, label))` whenever Kotlin's USB audio sink started or
/// stopped since the last poll, so the UI thread can park or resume `cpal`.
pub fn take_external_sync() -> Option<(bool, String)> {
    if !EXTERNAL_SYNC_DIRTY.swap(false, Ordering::AcqRel) {
        return None;
    }
    let active = USB_ACTIVE.load(Ordering::Acquire);
    let label = output_name();
    Some((active, label))
}

/// Returns true once if Kotlin asked to rescan (e.g. right after storage
/// permission was granted).
pub fn take_rescan_requested() -> bool {
    RESCAN_REQUESTED.swap(false, Ordering::AcqRel)
}

pub fn default_music_dir() -> Option<PathBuf> {
    DEFAULT_MUSIC_DIR
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .or_else(|| {
            let p = PathBuf::from("/storage/emulated/0/Music");
            p.is_dir().then_some(p)
        })
}

pub fn session_start() {}

pub fn take_resumed() -> bool {
    RESUMED.swap(false, Ordering::AcqRel)
}

pub fn on_screen() -> bool {
    ON_SCREEN.load(Ordering::Acquire)
}

pub fn audio_channels() -> u16 {
    USB_CHANNELS.load(Ordering::Acquire).max(2)
}

pub fn output_name() -> String {
    USB_DEVICE_NAME
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Android audio".into())
}

pub fn set_buffer(frames: u32) {
    with_activity(|env, activity| {
        if env
            .call_method(
                activity,
                "onBufferFramesChanged",
                "(I)V",
                &[JValue::Int(frames as jint)],
            )
            .is_err()
        {
            let _ = env.exception_clear();
        }
    });
}

pub fn request_folder_pick() {
    call_activity_void("openFolderPicker");
}

fn call_activity_void(method: &str) {
    with_activity(|env, activity| {
        if env.call_method(activity, method, "()V", &[]).is_err() {
            let _ = env.exception_clear();
        }
    });
}

fn with_activity<F>(f: F)
where
    F: FnOnce(&mut JNIEnv<'_>, &JObject<'_>),
{
    let Some(vm) = JAVA_VM.get() else {
        return;
    };
    let activity = ACTIVITY.lock().ok().and_then(|g| g.clone());
    let Some(activity) = activity else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    f(&mut env, activity.as_obj());
}

fn jstring_to_string(env: &mut JNIEnv<'_>, s: JString<'_>) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(&s)
        .ok()
        .map(|js| js.to_string_lossy().into_owned())
}

#[no_mangle]
pub extern "system" fn Java_studio_openwave_opendj_MainActivity_nativeConfigurePaths(
    mut env: JNIEnv<'_>,
    activity: JObject<'_>,
    files_dir: JString<'_>,
    cache_dir: JString<'_>,
    controllers_dir: JString<'_>,
    music_dir: JString<'_>,
) {
    if let Ok(vm) = env.get_java_vm() {
        let _ = JAVA_VM.set(vm);
    }
    if !activity.is_null() {
        if let Ok(global) = env.new_global_ref(&activity) {
            if let Ok(mut guard) = ACTIVITY.lock() {
                *guard = Some(global);
            }
        }
    }
    if let Some(files) = jstring_to_string(&mut env, files_dir) {
        let _ = std::fs::create_dir_all(&files);
        let config = PathBuf::from(&files).join("config");
        let _ = std::fs::create_dir_all(&config);
        unsafe {
            std::env::set_var("HOME", &files);
            std::env::set_var("XDG_CONFIG_HOME", &config);
        }
    }
    if let Some(cache) = jstring_to_string(&mut env, cache_dir) {
        let _ = std::fs::create_dir_all(&cache);
        unsafe {
            std::env::set_var("XDG_CACHE_HOME", &cache);
        }
    }
    if let Some(controllers) = jstring_to_string(&mut env, controllers_dir) {
        unsafe {
            std::env::set_var("OPENDJ_CONTROLLERS", &controllers);
        }
    }
    if let Some(music) = jstring_to_string(&mut env, music_dir) {
        if let Ok(mut guard) = DEFAULT_MUSIC_DIR.lock() {
            *guard = Some(PathBuf::from(music));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_studio_openwave_opendj_MainActivity_nativeOnUsbAudioState(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    active: jboolean,
    channels: jint,
    device_name: JString<'_>,
) {
    let is_active = active == JNI_TRUE;
    let ch = channels.clamp(2, 16) as u16;
    let prev_active = USB_ACTIVE.swap(is_active, Ordering::AcqRel);
    let prev_ch = USB_CHANNELS.swap(ch, Ordering::AcqRel);
    let new_name = jstring_to_string(&mut env, device_name);
    let name_changed = if let Ok(mut guard) = USB_DEVICE_NAME.lock() {
        let changed = *guard != new_name;
        *guard = new_name;
        changed
    } else {
        false
    };
    if prev_active != is_active || prev_ch != ch || (is_active && name_changed) {
        EXTERNAL_SYNC_DIRTY.store(true, Ordering::Release);
    }
}

#[no_mangle]
pub extern "system" fn Java_studio_openwave_opendj_MainActivity_nativeUsbRender(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    buffer: JByteBuffer<'_>,
    frames: jint,
    channels: jint,
) {
    let frames = frames.max(0) as usize;
    let channels = channels.max(0) as usize;
    let samples = frames.saturating_mul(channels);
    let bytes_needed = samples.saturating_mul(std::mem::size_of::<f32>());
    if bytes_needed == 0 || buffer.is_null() {
        return;
    }
    let Ok(ptr) = env.get_direct_buffer_address(&buffer) else {
        return;
    };
    let Ok(cap) = env.get_direct_buffer_capacity(&buffer) else {
        return;
    };
    if ptr.is_null() || cap < bytes_needed || (ptr as usize) % std::mem::align_of::<f32>() != 0 {
        return;
    }
    // SAFETY: Direct ByteBuffer is alive for the duration of this JNI call,
    // properly aligned for f32 (ByteBuffer.allocateDirect aligns to at least 8 bytes),
    // and exclusively owned by UsbPlayer's audio thread.
    let slice = unsafe { std::slice::from_raw_parts_mut(ptr.cast::<f32>(), samples) };
    if let Some(ext) = EXTERNAL_OUT.get() {
        ext.render(slice, channels);
    } else {
        slice.fill(0.0);
    }
}

#[no_mangle]
pub extern "system" fn Java_studio_openwave_opendj_MainActivity_nativeOnFolderPicked(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    path: JString<'_>,
) {
    if let Some(p) = jstring_to_string(&mut env, path) {
        if !p.is_empty() {
            crate::folder::set_picked(PathBuf::from(p));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_studio_openwave_opendj_MainActivity_nativeOnRescanRequested(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
) {
    RESCAN_REQUESTED.store(true, Ordering::Release);
}

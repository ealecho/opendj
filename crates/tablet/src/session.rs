//! The iPadOS audio session.
//!
//! cpal plays through the session but leaves its category alone. The
//! default category stops at the screen lock and follows the ringer
//! switch, so this sets Playback; and it asks for every output channel the
//! route has, so a controller with its own sound card (the DDJ-FLX4 has
//! four) gets the master on 1-2 and the headphones on 3-4.
//!
//! A phone call, FaceTime or Siri interrupts the session and stops the
//! output; when the interruption ends the session is made active again
//! and the app reopens the outputs (see [`take_resumed`]). While the app is
//! on screen the screen stays awake, as a set can run longer than the
//! auto-lock.

#[cfg(not(target_os = "android"))]
use std::sync::atomic::{AtomicBool, Ordering};

/// An interruption ended and the outputs haven't been reopened yet.
#[cfg(not(target_os = "android"))]
static RESUME: AtomicBool = AtomicBool::new(false);

/// Sets the session up, before any audio starts.
#[cfg(target_os = "ios")]
pub fn start() {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};
    // SAFETY: the shared session is a process-wide singleton, and these
    // calls only configure it, on the main thread.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        if let Some(playback) = AVAudioSessionCategoryPlayback {
            if let Err(e) = session.setCategory_error(playback) {
                eprintln!("audio session category: {}", e.localizedDescription());
            }
        }
        // The buffer picked in the AUDIO menu (256 frames, about 5 ms, at
        // first) is asked for in `set_buffer`, as the outputs open.
        if let Err(e) = session.setActive_error(true) {
            eprintln!("audio session: {}", e.localizedDescription());
        }
    }
    watch_interruptions();
}

/// Listens for the session's interruptions (a call, Siri) and marks the
/// end of each, for [`take_resumed`].
#[cfg(target_os = "ios")]
fn watch_interruptions() {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_avf_audio::{
        AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionType,
        AVAudioSessionInterruptionTypeKey,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber};

    // SAFETY: reads the system's notification name and key constants.
    let (Some(name), Some(key)) = (unsafe { AVAudioSessionInterruptionNotification }, unsafe {
        AVAudioSessionInterruptionTypeKey
    }) else {
        return;
    };
    let block = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: the notification centre passes a live notification.
        let note = unsafe { note.as_ref() };
        let kind = note
            .userInfo()
            .and_then(|info| info.objectForKey(key))
            .and_then(|v| v.downcast::<NSNumber>().ok())
            .map(|n| n.unsignedIntegerValue());
        if kind == Some(AVAudioSessionInterruptionType::Ended.0) {
            RESUME.store(true, Ordering::Release);
        }
    });
    // SAFETY: no object filter or queue (the block runs on the posting
    // thread), and the block only sets an atomic. The observer stays for
    // the app's life.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(observer);
}

/// Whether an interruption has ended since the last call and the session
/// is active again: the outputs should then be reopened. While the session
/// can't be made active yet (the call still on), it is tried again on the
/// next call.
#[cfg(target_os = "ios")]
pub fn take_resumed() -> bool {
    use objc2_avf_audio::AVAudioSession;
    if !RESUME.load(Ordering::Acquire) {
        return false;
    }
    // SAFETY: as in `start`.
    let active = unsafe { AVAudioSession::sharedInstance().setActive_error(true) };
    match active {
        Ok(()) => {
            RESUME.store(false, Ordering::Release);
            true
        }
        Err(e) => {
            eprintln!(
                "audio session after an interruption: {}",
                e.localizedDescription()
            );
            false
        }
    }
}

/// Keeps the screen from dimming and locking while the app is open. Set
/// again on each call, as iPadOS may reset it while the app is away.
#[cfg(target_os = "ios")]
pub fn keep_awake() {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::UIApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = UIApplication::sharedApplication(mtm);
    if !app.isIdleTimerDisabled() {
        app.setIdleTimerDisabled(true);
    }
}

/// The output channels the route has now, after asking for all of them.
/// Called again whenever the route may have changed (a controller plugged
/// in or out), as the preferred count only holds for the route it was set on.
#[cfg(target_os = "ios")]
pub fn channels() -> u16 {
    use objc2_avf_audio::AVAudioSession;
    // SAFETY: as in `start`.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let most = session.maximumOutputNumberOfChannels();
        if most > session.outputNumberOfChannels() {
            let _ = session.setPreferredOutputNumberOfChannels_error(most);
        }
        session.outputNumberOfChannels().clamp(0, u16::MAX as isize) as u16
    }
}

/// The output's name, as iPadOS calls it ("DDJ-FLX4", "Headphones",
/// "Speaker").
#[cfg(target_os = "ios")]
pub fn output_name() -> String {
    use objc2_avf_audio::AVAudioSession;
    // SAFETY: as in `start`; reading the current route.
    unsafe {
        let route = AVAudioSession::sharedInstance().currentRoute();
        let outputs = route.outputs();
        outputs
            .firstObject()
            .map(|port| port.portName().to_string())
            .unwrap_or_default()
    }
}

/// Asks for callbacks of `frames` frames (at 48 kHz), which the engine's
/// buffer setting can't set on iPadOS by itself.
#[cfg(target_os = "ios")]
pub fn set_buffer(frames: u32) {
    use objc2_avf_audio::AVAudioSession;
    // SAFETY: as in `start`.
    unsafe {
        let _ = AVAudioSession::sharedInstance()
            .setPreferredIOBufferDuration_error(f64::from(frames) / 48_000.0);
    }
}

#[cfg(target_os = "android")]
pub fn start() {
    crate::android::session_start();
}

#[cfg(target_os = "android")]
pub fn take_resumed() -> bool {
    crate::android::take_resumed()
}

#[cfg(target_os = "android")]
pub fn keep_awake() {}

#[cfg(target_os = "android")]
pub fn channels() -> u16 {
    crate::android::audio_channels()
}

#[cfg(target_os = "android")]
pub fn output_name() -> String {
    crate::android::output_name()
}

#[cfg(target_os = "android")]
pub fn set_buffer(frames: u32) {
    crate::android::set_buffer(frames);
}

#[cfg(target_os = "android")]
pub fn on_screen() -> bool {
    crate::android::on_screen()
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn output_name() -> String {
    "Default output".into()
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn set_buffer(_frames: u32) {}

/// On the desktop the system's sound settings apply as they are.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn start() {}

/// On the desktop nothing interrupts the outputs.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn take_resumed() -> bool {
    RESUME.swap(false, Ordering::AcqRel)
}

/// On the desktop the system's own power settings apply.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn keep_awake() {}

/// On the desktop: `OPENDJ_CHANNELS` to try the four-channel routing, else
/// the master only.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn channels() -> u16 {
    std::env::var("OPENDJ_CHANNELS")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(2)
}

/// Whether the app is on screen. iPadOS stops an app that draws with the
/// GPU while in the background (the music keeps playing there), so the
/// frame timer skips drawing until it is back.
#[cfg(target_os = "ios")]
pub fn on_screen() -> bool {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIApplicationState};
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    UIApplication::sharedApplication(mtm).applicationState() != UIApplicationState::Background
}

/// On the desktop a hidden window just isn't drawn.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn on_screen() -> bool {
    true
}

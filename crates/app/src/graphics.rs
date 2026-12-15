//! Picks the graphics backend, and falls back to another one when the last
//! start never got as far as drawing the window.
//!
//! Some GPU drivers take the whole process down while wgpu sets up or draws
//! its first frame (old Intel drivers on Windows, laptops with both Intel and
//! NVIDIA graphics), before any Rust code can catch it. So just before the
//! window opens, openDJ writes `graphics-starting` in the settings folder
//! with the backend it is about to try, and removes it once the first frame
//! is drawn. When the file is still there at the next start, the last start
//! died on the way, and this one tries the next backend in [`CHAIN`]. The
//! one that worked is kept in `graphics.txt` for the starts after.
//!
//! `OPENDJ_GRAPHICS` (dx12, vulkan, metal, gl or x11) picks one by hand and
//! turns the fallback off; `OPENDJ_GRAPHICS=auto` forgets a kept one and
//! starts from the top of [`CHAIN`] again.
//!
//! On Linux the fallback is the same GPU through X11 (XWayland on a Wayland
//! desktop), not OpenGL: Slint 1.18 sets up wgpu 30 without the window
//! system's display, and wgpu's OpenGL backend then finds no adapter that
//! can draw into any Linux window ("gl not compatible with provided
//! surface"), on Wayland or X11, so a start on it always failed (#1688).
//!
//! A computer with no graphics driver wgpu can use (a missing or very old
//! driver, a virtual machine, a remote desktop) has no GPU adapter at all,
//! and Slint refuses to start rather than draw with the processor. Then
//! [`Choice::select`] tries the other backends, and when none has a GPU,
//! draws with the processor (WARP on Windows, llvmpipe on Linux) and says
//! so once the window is up.
//!
//! The GPU can also go away while openDJ runs: Windows resets a GPU that
//! stops answering for two seconds (TDR), and a driver update, a sleeping
//! laptop or a display unplugged from the GPU drawing it can do the same.
//! wgpu then reports a lost device, which Slint gives back as an error that
//! ends its event loop ("WGPU surface validation error in
//! get_current_texture"). [`Recovery`] lets the window start its graphics
//! again on a new device instead, while the music plays on.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use slint::wgpu_30::{wgpu, WGPUConfiguration, WGPUSettings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Whatever wgpu picks (Vulkan first on Windows and Linux).
    Auto,
    Dx12,
    Vulkan,
    Metal,
    Gl,
    /// Linux: whatever wgpu picks, in a window opened through X11
    /// (XWayland on a Wayland desktop) rather than Wayland.
    X11,
}

/// The order backends are tried in after a start that didn't draw.
#[cfg(windows)]
// DirectX 12 first: Intel's Vulkan drivers have closed openDJ while it
// starts, and DX12 is what Windows drivers are tested hardest with.
const CHAIN: &[Backend] = &[Backend::Dx12, Backend::Vulkan, Backend::Gl];
#[cfg(all(unix, not(target_os = "macos")))]
// No OpenGL: it can't draw into a Linux window here (see the top).
const CHAIN: &[Backend] = &[Backend::Auto, Backend::X11];
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
const CHAIN: &[Backend] = &[Backend::Auto];

const STARTING: &str = "graphics-starting";
/// Lets Slint draw with a CPU adapter (WARP, llvmpipe).
const CPU_VAR: &str = "SLINT_WGPU_CPU";
const KEPT: &str = "graphics.txt";

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Auto => "auto",
            Backend::Dx12 => "dx12",
            Backend::Vulkan => "vulkan",
            Backend::Metal => "metal",
            Backend::Gl => "gl",
            Backend::X11 => "x11",
        }
    }

    pub fn parse(s: &str) -> Option<Backend> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "" => Some(Backend::Auto),
            "dx12" | "d3d12" | "directx" => Some(Backend::Dx12),
            "vulkan" | "vk" => Some(Backend::Vulkan),
            "metal" => Some(Backend::Metal),
            "gl" | "opengl" | "gles" => Some(Backend::Gl),
            "x11" | "xwayland" => Some(Backend::X11),
            _ => None,
        }
    }

    /// The one after this in [`CHAIN`], round to the first.
    fn next(self) -> Backend {
        let at = CHAIN.iter().position(|b| *b == self);
        match at {
            Some(i) => CHAIN[(i + 1) % CHAIN.len()],
            None => CHAIN[0],
        }
    }

    pub fn configuration(self) -> WGPUConfiguration {
        let mut settings = WGPUSettings::default();
        settings.power_preference = power_preference(std::env::var_os("WGPU_POWER_PREF").is_some());
        settings.backends = match self {
            Backend::Auto | Backend::X11 => settings.backends,
            Backend::Dx12 => wgpu::Backends::DX12,
            Backend::Vulkan => wgpu::Backends::VULKAN,
            Backend::Metal => wgpu::Backends::METAL,
            Backend::Gl => wgpu::Backends::GL,
        };
        WGPUConfiguration::Automatic(settings)
    }

    /// `selector` set up to open windows with these graphics.
    fn apply(self, selector: slint::BackendSelector) -> slint::BackendSelector {
        let selector = selector.require_wgpu_30(self.configuration());
        #[cfg(all(unix, not(target_os = "macos")))]
        if self == Backend::X11 {
            use slint::winit_030::winit::event_loop::EventLoop;
            use slint::winit_030::winit::platform::x11::EventLoopBuilderExtX11;
            let mut builder = EventLoop::with_user_event();
            builder.with_x11();
            return selector.with_winit_event_loop_builder(builder);
        }
        selector
    }
}

/// The fast GPU on a computer with two: wgpu otherwise takes the first one
/// the system lists, which on Windows laptops with Intel or AMD graphics
/// beside an NVIDIA one is usually the slower built-in GPU, so the
/// waveforms drop frames. wgpu's own `WGPU_POWER_PREF` still wins.
fn power_preference(set_by_hand: bool) -> wgpu::PowerPreference {
    if set_by_hand {
        wgpu::PowerPreference::from_env().unwrap_or_default()
    } else {
        wgpu::PowerPreference::HighPerformance
    }
}

/// Slint's refusal when the backends asked for have only CPU adapters, or
/// none: "... no GPU-backed WGPU adapter is available ...".
fn no_gpu(error: &dyn std::fmt::Display) -> bool {
    error.to_string().contains("no GPU-backed WGPU adapter")
}

/// Whether X11 windows can open: winit needs `DISPLAY`, and a failed try
/// can't be followed by another backend in the same start (winit makes one
/// event loop per process).
fn x_server(display: Option<std::ffi::OsString>) -> bool {
    display.is_some_and(|d| !d.is_empty())
}

/// Whether winit would open its windows through Wayland.
fn wayland_display(
    display: Option<std::ffi::OsString>,
    socket: Option<std::ffi::OsString>,
) -> bool {
    display.is_some_and(|d| !d.is_empty()) || socket.is_some()
}

/// What this start uses, and the file that says it is starting.
pub struct Choice {
    backend: Cell<Backend>,
    /// Drawn with the processor: no GPU adapter was found.
    on_cpu: Cell<bool>,
    /// Set by hand (OPENDJ_GRAPHICS or WGPU_BACKEND): never swapped.
    by_hand: bool,
    dir: Option<PathBuf>,
    armed: Cell<bool>,
    drawn: Cell<bool>,
}

/// The backend for this start: the one set by hand, the next one after a
/// start that didn't draw, or the one that worked last.
pub fn choose(dir: Option<&Path>) -> Choice {
    choose_with(dir, x_server(std::env::var_os("DISPLAY")))
}

/// [`choose`], told whether an X server is there for X11 windows.
fn choose_with(dir: Option<&Path>, x11: bool) -> Choice {
    if let Some(by_hand) = std::env::var("OPENDJ_GRAPHICS")
        .ok()
        .and_then(|v| Backend::parse(&v))
    {
        match (by_hand, dir) {
            // Back to the usual order, forgetting the one kept.
            (Backend::Auto, Some(dir)) => {
                eprintln!("graphics: back to the default (OPENDJ_GRAPHICS=auto)");
                let _ = std::fs::remove_file(dir.join(KEPT));
                let _ = std::fs::remove_file(dir.join(STARTING));
            }
            _ => {
                eprintln!("graphics: {} (OPENDJ_GRAPHICS)", by_hand.name());
                return Choice::by_hand(by_hand);
            }
        }
    }
    // wgpu's own WGPU_BACKEND, likewise.
    if std::env::var_os("WGPU_BACKEND").is_some() {
        eprintln!("graphics: as WGPU_BACKEND says");
        return Choice::by_hand(Backend::Auto);
    }
    let Some(dir) = dir else {
        return Choice::new(CHAIN[0], None);
    };
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .ok()
            .and_then(|s| Backend::parse(&s))
    };
    let backend = match read(STARTING) {
        Some(failed) => {
            let next = failed.next();
            eprintln!(
                "graphics: the last start stopped before drawing with {}; trying {}",
                failed.name(),
                next.name()
            );
            next
        }
        // One kept by an older openDJ that isn't tried here any more (OpenGL
        // on Linux) starts from the top instead.
        None => read(KEPT).filter(|b| CHAIN.contains(b)).unwrap_or(CHAIN[0]),
    };
    // No X server to open windows on (a Wayland desktop without XWayland).
    let backend = if backend == Backend::X11 && !x11 {
        eprintln!("graphics: no X server (DISPLAY isn't set); staying on auto");
        Backend::Auto
    } else {
        backend
    };
    if dir.join(STARTING).exists() {
        // A fallback start counts as this backend's try from here: if it
        // fails before the window opens, the next start moves on again.
        let _ = std::fs::write(dir.join(STARTING), backend.name());
    }
    eprintln!("graphics: {}", backend.name());
    Choice::new(backend, Some(dir.to_path_buf()))
}

impl Choice {
    fn new(backend: Backend, dir: Option<PathBuf>) -> Choice {
        Choice {
            backend: Cell::new(backend),
            on_cpu: Cell::new(false),
            by_hand: false,
            dir,
            armed: Cell::new(false),
            drawn: Cell::new(false),
        }
    }

    fn by_hand(backend: Backend) -> Choice {
        Choice {
            by_hand: true,
            ..Choice::new(backend, None)
        }
    }

    #[cfg(test)]
    pub fn backend(&self) -> Backend {
        self.backend.get()
    }

    /// The windows open through Wayland (Linux, not on X11 or XWayland),
    /// as winit picks: a Wayland display is named and X11 wasn't asked for.
    pub fn on_wayland(&self) -> bool {
        cfg!(all(unix, not(target_os = "macos")))
            && self.backend.get() != Backend::X11
            && wayland_display(
                std::env::var_os("WAYLAND_DISPLAY"),
                std::env::var_os("WAYLAND_SOCKET"),
            )
    }

    /// No GPU adapter was found, so the window is drawn with the processor.
    pub fn on_cpu(&self) -> bool {
        self.on_cpu.get()
    }

    /// Opens Slint's wgpu backend with this start's graphics. `selector`
    /// makes a selector, which this sets up for the graphics. When the
    /// backend has no GPU adapter, the others in [`CHAIN`] are tried (unless
    /// one was picked by hand), and when none has one either, the processor
    /// draws instead of openDJ not starting.
    ///
    /// Call it before other threads start: it may set an environment
    /// variable.
    pub fn select(
        &self,
        selector: impl Fn() -> slint::BackendSelector,
    ) -> Result<(), slint::PlatformError> {
        let first = self.backend.get();
        let error = match first.apply(selector()).select() {
            Ok(()) => return Ok(()),
            Err(e) if no_gpu(&e) => e,
            Err(e) => return Err(e),
        };
        eprintln!("graphics: {} has no GPU adapter ({error})", first.name());
        // Picked by hand: stay on it.
        if !self.by_hand {
            let x11 = x_server(std::env::var_os("DISPLAY"));
            let others = CHAIN
                .iter()
                .filter(|b| **b != first && (**b != Backend::X11 || x11));
            for &other in others {
                match other.apply(selector()).select() {
                    Ok(()) => {
                        eprintln!("graphics: {} has one; using it", other.name());
                        self.backend.set(other);
                        return Ok(());
                    }
                    Err(e) if no_gpu(&e) => {
                        eprintln!("graphics: {} has no GPU adapter either", other.name())
                    }
                    Err(e) => eprintln!("graphics: {} didn't open: {e}", other.name()),
                }
            }
        }
        eprintln!(
            "graphics: no GPU adapter on any backend; drawing with the processor on {}",
            first.name()
        );
        // Slint reads this before it lets a CPU adapter draw.
        std::env::set_var(CPU_VAR, "1");
        self.on_cpu.set(true);
        first.apply(selector()).select()
    }

    /// The window has drawn at least one frame.
    pub fn drawn(&self) -> bool {
        self.drawn.get()
    }

    /// The window was about to open but hasn't drawn yet.
    pub fn pending(&self) -> bool {
        self.armed.get() && !self.drawn.get()
    }

    /// Just before the window opens: until [`Choice::drew`], this start
    /// counts as one that didn't draw.
    pub fn arm(&self) {
        self.armed.set(true);
        if let Some(dir) = &self.dir {
            let _ = std::fs::write(dir.join(STARTING), self.backend.get().name());
        }
    }

    /// The first frame is on screen: this backend works here.
    pub fn drew(&self) {
        if self.drawn.replace(true) {
            return;
        }
        let Some(dir) = &self.dir else {
            return;
        };
        let _ = std::fs::remove_file(dir.join(STARTING));
        let kept = dir.join(KEPT);
        let backend = self.backend.get();
        if backend == CHAIN[0] {
            let _ = std::fs::remove_file(kept);
        } else {
            let _ = std::fs::write(kept, backend.name());
        }
    }
}

/// The GPU device the window draws with was lost, as wgpu told
/// [`watch`]'s callback.
static LOST: AtomicBool = AtomicBool::new(false);

/// Hears from wgpu when the window's GPU device is lost, and says why in
/// the log. Call it with each device Slint sets up.
pub fn watch(device: &wgpu::Device) {
    LOST.store(false, Ordering::Relaxed);
    device.set_device_lost_callback(|reason, message| {
        eprintln!("graphics: the GPU device was lost ({reason:?}): {message}");
        LOST.store(true, Ordering::Relaxed);
    });
}

/// `error`, which ended Slint's event loop, says the window's GPU device
/// was lost. Slint 1.18 reports a lost device as a validation error when it
/// asks the surface for the next frame.
fn device_lost(error: &dyn std::fmt::Display, told: bool) -> bool {
    told || error.to_string().contains("get_current_texture")
}

/// Slint destroys a hidden window, its graphics with it, instead of only
/// hiding it, while this is set. Showing it again makes a new window on a
/// new GPU device.
const DESTROY_ON_HIDE: &str = "SLINT_DESTROY_WINDOW_ON_HIDE";

/// At most this many graphics restarts in [`WINDOW`]: a GPU that keeps
/// failing ends openDJ with the error rather than flickering forever.
const RESTARTS: usize = 3;
const WINDOW: Duration = Duration::from_secs(600);

/// Starts the window's graphics again after the GPU device was lost.
#[derive(Default)]
pub struct Recovery {
    restarts: Vec<Instant>,
}

impl Recovery {
    /// Whether openDJ should restart the window's graphics after `error`
    /// ended the event loop at `now`: the window had drawn, the error is a
    /// lost GPU device, and it hasn't happened too often lately.
    pub fn should_restart(
        &mut self,
        error: &dyn std::fmt::Display,
        drawn: bool,
        now: Instant,
    ) -> bool {
        if !drawn || !device_lost(error, LOST.load(Ordering::Relaxed)) {
            return false;
        }
        self.restarts.retain(|t| now.duration_since(*t) < WINDOW);
        if self.restarts.len() >= RESTARTS {
            eprintln!("graphics: lost the GPU {RESTARTS} times in 10 minutes; giving up");
            return false;
        }
        self.restarts.push(now);
        true
    }

    /// Takes `window` down with its lost graphics and puts it up again, to
    /// draw on a new device once the event loop runs again.
    pub fn restart(&self, window: &slint::Window) -> Result<(), slint::PlatformError> {
        eprintln!("graphics: starting the window's graphics again on a new GPU device");
        // Only for this hide, which reads it on this thread. std's own
        // reads elsewhere take the same lock as this write.
        std::env::set_var(DESTROY_ON_HIDE, "1");
        let hidden = window.hide();
        std::env::remove_var(DESTROY_ON_HIDE);
        hidden?;
        window.show()
    }
}

/// For trying the recovery: `OPENDJ_TEST_GPU_LOSS=<seconds>` destroys the
/// window's GPU device that long after it is set up, as a GPU reset would.
pub fn test_loss(device: &wgpu::Device) {
    let Some(after) = std::env::var("OPENDJ_TEST_GPU_LOSS")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
    else {
        return;
    };
    let device = device.clone();
    let timer = slint::Timer::default();
    eprintln!("graphics: losing the GPU device in {after} s (OPENDJ_TEST_GPU_LOSS)");
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_secs_f64(after.max(0.0)),
        move || device.destroy(),
    );
    // Lives until it fires; one per device set up.
    std::mem::forget(timer);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("opendj-graphics-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_read_back() {
        for b in [
            Backend::Auto,
            Backend::Dx12,
            Backend::Vulkan,
            Backend::Metal,
            Backend::Gl,
            Backend::X11,
        ] {
            assert_eq!(Backend::parse(b.name()), Some(b));
        }
        assert_eq!(Backend::parse("OpenGL\n"), Some(Backend::Gl));
        assert_eq!(Backend::parse("glide"), None);
    }

    #[test]
    fn the_fast_gpu_is_asked_for_unless_set_by_hand() {
        assert_eq!(
            power_preference(false),
            wgpu::PowerPreference::HighPerformance
        );
    }

    // Slint 1.18's words; a Slint update that rewords them fails here
    // rather than leaving machines without a GPU unable to start.
    #[test]
    fn slints_no_gpu_refusal_is_recognised() {
        assert!(no_gpu(
            &"WGPU 30.x rendering was required but no GPU-backed WGPU adapter is available \
              for the requested backends. Set SLINT_WGPU_CPU=1 to allow CPU adapters."
        ));
        assert!(!no_gpu(&"Error creating wgpu window surface: lost"));
    }

    #[test]
    fn a_lost_device_is_recognised() {
        assert!(device_lost(
            &"WGPU surface validation error in get_current_texture",
            false
        ));
        assert!(device_lost(&"anything", true));
        assert!(!device_lost(&"Error creating wgpu window surface", false));
    }

    #[test]
    fn graphics_restart_only_after_drawing_and_not_forever() {
        let error = "WGPU surface validation error in get_current_texture";
        let mut recovery = Recovery::default();
        let t = Instant::now();
        // Before the first frame, the start fallback handles it.
        assert!(!recovery.should_restart(&error, false, t));
        assert!(!recovery.should_restart(&"some other error", true, t));
        for i in 0..RESTARTS {
            assert!(recovery.should_restart(&error, true, t + Duration::from_secs(i as u64)));
        }
        assert!(!recovery.should_restart(&error, true, t + Duration::from_secs(60)));
        // Ten minutes on, it may again.
        assert!(recovery.should_restart(&error, true, t + WINDOW + Duration::from_secs(5)));
    }

    // #1688: OpenGL can't draw into a Linux window with Slint 1.18's wgpu
    // 30 set-up, so a start that fell back to it never opened.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn linux_falls_back_to_x11_not_opengl() {
        assert_eq!(CHAIN, &[Backend::Auto, Backend::X11]);
        assert_eq!(Backend::Auto.next(), Backend::X11);
        // The file a start on OpenGL left behind moves on to the top.
        assert_eq!(Backend::Gl.next(), Backend::Auto);
    }

    #[test]
    fn wayland_is_told_by_its_variables() {
        assert!(wayland_display(Some("wayland-0".into()), None));
        assert!(wayland_display(None, Some("3".into())));
        assert!(!wayland_display(Some("".into()), None));
        assert!(!wayland_display(None, None));
    }

    #[test]
    fn x11_needs_a_display() {
        assert!(x_server(Some(":0".into())));
        assert!(!x_server(Some("".into())));
        assert!(!x_server(None));
    }

    // A Wayland desktop without XWayland: the fallback stays on auto, and
    // a start that fails before its window opens still moves the next on.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn without_an_x_server_the_fallback_stays_on_auto() {
        let dir = temp_dir("no-x");
        std::fs::write(dir.join(STARTING), "auto").unwrap();
        assert_eq!(choose_with(Some(&dir), false).backend(), Backend::Auto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_fallback_start_that_fails_before_its_window_still_moves_on() {
        let dir = temp_dir("early-fail");
        std::fs::write(dir.join(STARTING), "auto").unwrap();
        assert_eq!(choose_with(Some(&dir), true).backend(), Backend::X11);
        // Never armed: the start failed before its window opened.
        assert_eq!(choose_with(Some(&dir), true).backend(), Backend::Auto);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn an_opengl_start_left_by_0_9_8_moves_on_and_a_kept_one_is_dropped() {
        let dir = temp_dir("old-gl");
        std::fs::write(dir.join(STARTING), "gl").unwrap();
        assert_eq!(choose_with(Some(&dir), true).backend(), Backend::Auto);
        let _ = std::fs::remove_file(dir.join(STARTING));
        std::fs::write(dir.join(KEPT), "gl").unwrap();
        assert_eq!(choose_with(Some(&dir), true).backend(), CHAIN[0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_chain_goes_round() {
        let mut b = CHAIN[0];
        for _ in 0..CHAIN.len() {
            b = b.next();
        }
        assert_eq!(b, CHAIN[0]);
    }

    // OPENDJ_GRAPHICS and WGPU_BACKEND aren't set in the tests.
    #[test]
    fn a_start_that_didnt_draw_moves_on_and_the_one_that_did_is_kept() {
        let dir = temp_dir("chain");
        let first = choose_with(Some(&dir), true);
        assert_eq!(first.backend(), CHAIN[0]);
        first.arm();
        // The process dies here; the next start moves on.
        let second = choose_with(Some(&dir), true);
        assert_eq!(second.backend(), CHAIN[1 % CHAIN.len()]);
        second.arm();
        second.drew();
        assert!(!dir.join(STARTING).exists());
        // And the one after keeps it.
        assert_eq!(choose_with(Some(&dir), true).backend(), second.backend());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

# Changelog — openDJ Android (`android` branch)

All notable changes to the Android port of openDJ are documented in this file.

## [2026-12-15] — Upstream v0.9.8/v0.9.9-dev Merge, Playlists, CDJ USB Export & Mix Recording

### Added
- **Upstream `openwave-studio/opendj` v0.9.8 / v0.9.9-dev Merge**: Merged 70 upstream commits bringing rekordbox-style Beat FX Echo (trails + Low/Hi Cut/Freeze), Helix, Slip Roll, Pitch Echo, Pan, Robot, Build FX, Stretch, Shepard, Reverse Echo, Multi Tap, Drums stem fix, improved beatgrids, smoother waveforms, and Controller Mapping Standard 2.0/2.1.
- **Playlists Tab & Track Long-Press Menu**: Replaced the old `Played` and `Automix` Library bottom tabs with **Playlists** (`Songs | Playlists | Folders`), pinning **Recently Played** as the default playlist alongside custom playlists, `+ New`, vertical `⋮` menus (**Export to CDJ USB**, **Add All to Automix**, **Rename**, **Duplicate**, **Delete**, **Save as Playlist**, **Clear History**), and long-press on any song for **Analyze Track**, **Add to Playlist…**, **Add to Automix Queue**, and playlist track reordering.
- **Direct Pioneer CDJ USB-C Export**: Wired `opendj-export` + Android Storage Access Framework (`DocumentsContract`) to write full club-ready USB sticks (`export.pdb` Device Library + `exportLibrary.db` OneLibrary + ANLZ beatgrids/cues/loops/waveforms + album art + Camelot keys) straight from Android.
- **Mix Recording Button in Settings**: Added a red **Record** icon next to **Done** in the Settings top bar showing live recording duration (`MM:SS` / `H:MM:SS`) while recording 24-bit WAV + `.cue` + `.tracklist.txt` into `Recordings/`.
- **Automix in Settings**: Moved Automix controls (On/Off toggle, Mix Now, Skip Track, Mix Style) into **Settings → Library**.
- **Long-Press `Analyze` → `Reanalyze Library`**: Short tap analyzes new tracks; long press opens a dropdown with **Analyze New** and **Reanalyze Library** (fresh full-library pass ignoring cached results).
- **Key Lock ON by Default**: Enabled `[Channel1],keylock` and `[Channel2],keylock` on startup (alongside EBU R128 Auto Gain at `-14 LUFS`).
- **On-The-Go Mode (Bluetooth Master + USB MIDI Controller + K.O. Headphone Cue)**: Toggle in **Settings → Audio** routes Master stereo audio (ch 1–2) to a connected Bluetooth A2DP speaker (or phone speakers) via `AudioTrack.setPreferredDevice()` while simultaneously routing low-latency Headphone Cue (ch 3–4) to a plugged-in EP-136 / USB audio device and keeping full USB MIDI control active.
- **Headphone Cue / Master Bias Slider (`MSTR ◄──●──► CUE`)**: Added constant-power Cue/Master mix slider (`[Master],headMix`) to the **Mix** tab (Landscape & Portrait) and **Settings → Audio**, alongside **Cue Volume** (`headGain`, default 80%) and **Split Cue** (`headSplit`).
- **High-Accuracy Neural Analysis & BPM Range Settings**: Enabled **Beat This!** neural beat/downbeat analysis by default in **Settings → Library** (`Fast (DSP)` vs `High Accuracy (Neural)`) with selectable **BPM Detection Ranges** (`60–180`, `68–135`, `78–155`, `98–195`).

### Changed
- **Deck FX Only**: Streamlined the FX stage back to the 3-slot per-deck Deck FX layout backed by the upgraded v0.9.8/v0.9.9-dev DSP engine.
- **Android-Only Branch & README**: Set `android` as the default branch on `ealecho/opendj` and updated `README.md`, `docs/android.md`, and screenshots for Android.

### Fixed
- **Portrait Settings Scrolling**: Bounded the Settings `Flickable` and body layout with `min-height: 0px; preferred-height: 0px;` and explicit `detail-col` height so Audio settings scroll smoothly in both portrait and landscape.
- **Library Menu Backdrop Tap Bleed-Through**: Dismissed all Library dropdown/modal backdrops on `clicked` instead of `PointerEventKind.down` so tapping outside a menu never selects a track underneath.
- **Android `rusb` Display Guard**: Gated `crates/controllers/src/display.rs` USB bulk display thread off on Android as well as iOS.
- **Library Search Bleed-Through & Sticky Filter**: Added a full-screen touch blocker to `PhoneLibraryScreen` so tapping empty space below search results never moves the waveforms underneath, hoisted `library-query` to `PhoneLayout`, and kept the Search bar always visible in `Songs` with a one-tap `×` reset.
- **Analysis Progress Toast Lingering**: Kept live per-track analysis progress inside Library & Settings instead of holding the main deck screen's floating toast open.

## [2026-12-13] — Cue Markers, Library Search & Played, Tempo/BPM Menu, Settings & Sync

### Added
- **Cue & Hot Cue Waveform Markers**: Main cue (`C`, amber) and active hot cues (`1`–`16`, color-coded) now render on both overview waveform bars and scrolling detail waveforms (phone and desktop/tablet).
- **Previously Played Library Tab**: New **Played** tab (`Songs | Played | Folders | Automix`) automatically records tracks played on Deck A or Deck B (most recent first, deduplicated, up to 150 entries), persists across app restarts, and includes a **Clear** button.
- **Library Search**: Added a magnifying-glass **Search** icon next to the sort menu in Library with a collapsible, auto-focused search bar that filters live across title, artist, BPM, and Camelot key.
- **Tempo & Edit BPM Menu**: Tapping any deck's BPM readout opens a djay-style modal with Deck A/B switching, **SYNC**, **Tempo** tab (Key Lock, BPM pill, tempo `%`, horizontal tempo slider with `▼`/`▲` fine step buttons, Reset, Range ± `6%`/`8%`/`16%`/`50%`/`100%`, and Invert slider toggle) and **Edit BPM** tab (decimal BPM input, `−1`/`−0.1`/`+0.1`/`+1`, `÷2`/`×2`, `TAP`, and Reset).
- **Full-Screen Settings Screen**: Replaced the floating settings popup with a full-screen categorized Settings experience (**Audio**, **Controllers**, **Waveforms**, **Library**, **About**) featuring a sidebar in Landscape, category tabs in Portrait, live status indicators, channel badges, and RGB palette swatches.

### Changed
- **Moved Deck Tempo Sliders to BPM Menu**: Removed both decks' dedicated tempo sliders from the Wave stage, giving full-width waveforms in Landscape and taller waveforms in Portrait; removed redundant BPM text from the waveform corner.
- **Edge-to-Edge Punch-Hole Blending & Inner Padding**: `PhoneLayout` now fills 100% of the display so each bar and stage surface extends seamlessly behind the camera cutout and system bars while keeping all interactive controls padded comfortably inside rounded screen corners.
- **Pixel-Locked Center Logo Alignment**: Deck A, the center openDJ logo (and Portrait deck divider), and Deck B are positioned explicitly around the exact safe-area center so song title length never shifts the logo off-center from the waveform playhead needle.

### Fixed
- **Predictable CDJ/SideDeck-Style Sync**: Pressing **PLAY** on a synced deck while the leader is playing now snaps beat phase immediately instead of slowly drifting in, and manually adjusting the tempo fader, Reset, or BPM releases solo sync cleanly.
- **`[Mixer],mode` Logcat Spam**: Fixed `PhoneLayout` to resolve `[Mixer],knob_mode` and cached unknown control misses in `bind_controls` so stderr is never spammed on UI ticks.
- **Pads & FX Performance Lag**: Eliminated 60 fps `VecModel::set_vec` cue-marker tree rebuilds during playback, throttled off-wave header refreshes to ~15 Hz while keeping instant 0 ms state/pad updates, and skipped no-op `Controls.tick` invalidations on `PadFxButton` presses.
- **Library Tab Vertical Alignment**: Wrapped all four Library sub-tabs in a single full-height stack so hidden `Songs` rows no longer push `Played`, `Folders`, and `Automix` down to the middle of the screen.
- **Missing Glyph Boxes (`NO GLYPH`)**: Replaced Unicode `▾` characters on BPM buttons and headers with crisp vector `Path` chevrons.

## [2026-12-12] — Multi-Touch, Docs & Beta Polish

### Added
- **Multi-Touch Performance Controls** (`56cbe38b`): Per-finger Android `MotionEvent` dispatcher (`crates/tablet/src/multitouch.rs`) enabling simultaneous two-finger faders/knobs/pads, double-tap-to-reset, and waveform drag-to-scrub.
- **Android Documentation & Screenshots** (`ca75b404`): Added `docs/android.md`, device screenshots, and Android build/install instructions in `README.md` and `crates/tablet/README.md`.

### Fixed
- **Status Toast Auto-Clear** (`08385593`): Unified all UI notices (including deck-protect load-lock warnings) through `show_notice()` so toasts clear cleanly after 2 seconds.

## [2026-12-11] — Initial Android Beta Port (`0ea822e8`)

### Added
- **True 4-Channel+ USB Audio on Android**: Dedicated pull-mode `ExternalOutput` engine sink + Kotlin `UsbPlayer` (`AudioTrack` + Android 14+ `setPreferredMixerAttributes`, `ENCODING_PCM_FLOAT`, `THREAD_PRIORITY_URGENT_AUDIO`, `-0.3 dBFS` limiter, and live USB hotplug fallback to AAudio MMAP LowLatency).
- **Teenage Engineering EP-136 K.O. Sidekick Support**: Custom MIDI mapping + JS script with Sign-Bit relative encoder decoding, rising-edge pressure hysteresis, USB MIDI (`libamidi`), and `BleMidiBridge`.
- **Dedicated Phone UI**: Responsive Landscape & Portrait layout (`Wave`, `Mix`, `Pads`, `FX`, full-screen Library with album art, parallel DSP Analyze, sort dropdown, SideDeck-style 2-deck Sync, on-wave nudge buttons, and loop highlighting).
- **Android Build & SAF Integration**: `cargo-ndk` + Gradle build script (`crates/tablet/android/build-apk.sh`) and Storage Access Framework folder picker.

# openDJ for Android (Beta)

An Android port of openDJ built on the shared `opendj-engine` and `opendj-tablet` crates, designed for phones and tablets with **true 4-channel+ USB audio routing** and **Teenage Engineering EP-136 K.O. Sidekick** support.

## Why this branch exists

djay Pro on Android only plays audio through a single stereo channel rather than exposing independent multi-channel USB outputs (Master + Headphone Cue). That makes it impossible to cue tracks properly over headphones with compact 4-channel USB-C DJ controllers on Android.

This `android` branch ports openDJ to Android with a dedicated multi-channel USB `AudioTrack` backend and a responsive phone interface so you can plug in a **Teenage Engineering EP-136 K.O. Sidekick** (or another class-compliant 4-channel controller like the Pioneer DDJ-FLX4) and mix with full Master (ch 1–2) + Cue/Headphones (ch 3–4) separation right from an Android phone.

---

## Screenshots

Captured on Android (`SM-S9420`, landscape and portrait):

### Landscape — Stacked Waveforms & Decks
![openDJ Android Landscape Waveforms](android/landscape-wave.png)

### Landscape — Mixer & EQ
![openDJ Android Landscape Mixer](android/landscape-mix.png)

### Landscape — Performance Pads (Loop & Instant Stems)
![openDJ Android Landscape Pads](android/landscape-pads.png)

### Landscape — Dual-Deck Effects
![openDJ Android Landscape FX](android/landscape-fx.png)

### Landscape — Full-Screen Library & Search
![openDJ Android Library](android/landscape-library.png)

### Landscape — Playlists & CDJ USB Export
![openDJ Android Playlists](android/library-playlists.png)

### Tempo & Edit BPM Menu
![openDJ Android Tempo and BPM Menu](android/tempo-bpm.png)

### Full-Screen Settings (Audio, Controllers, Waveforms, Library, About)
![openDJ Android Settings](android/audio-midi.png)

### EP-136 K.O. Sidekick MIDI Control Map
![openDJ EP-136 K.O. Sidekick MIDI Control Map](android/ep136-midi-map.png)

### Portrait Layout
<p align="center">
  <img src="android/portrait-wave.png" alt="openDJ Android Portrait Layout" width="380" />
</p>

---

## What changed on the `android` branch

### 1. True 4-Channel+ USB Audio & Engine Backend
- **External pull-mode audio sink** (`crates/engine/src/output.rs`, `crates/engine/src/lib.rs`): Added `ExternalOutput` so Android's dedicated USB audio thread pulls rendered multi-channel blocks directly from `Engine::process` while closing conflicting `cpal` output streams.
- **Multi-channel Android `AudioTrack` sink** (`crates/tablet/android/app/src/main/kotlin/studio/openwave/opendj/UsbPlayer.kt`, `UsbDevices.kt`, `UsbHotplug.kt`, `crates/tablet/src/android.rs`):
  - Discovers 4-channel+ class-compliant USB audio interfaces (EP-136 K.O. Sidekick, Pioneer DDJ-FLX4, etc.) and automatically routes **Master to channels 1–2** and **Headphone Cue to channels 3–4**.
  - On **Android 14+ (API 34+)**, calls `AudioManager.setPreferredMixerAttributes()` so AudioFlinger configures a 4-channel USB mixer instead of downmixing or dropping channels 3–4.
  - Requests `ENCODING_PCM_FLOAT` + `channelIndexMask` first so Samsung/Qualcomm USB audio stacks route through the reconfigured mixer instead of `direct_pcm` (which fails `start()` with native `status -32`).
  - Verifies each candidate `AudioTrack` by playing silence and confirming `playbackHeadPosition > 0`, avoids advancing the engine on stalled `write()` calls, runs at `THREAD_PRIORITY_URGENT_AUDIO`, and applies a `-0.3 dBFS` per-stereo-pair peak limiter.
  - Live USB hotplug handling with automatic fallback to low-latency AAudio (`cpal` realtime) when unplugged.
  - **On-The-Go Mode (Dual-Output Bluetooth Master + USB Headphone Cue)**: Toggle **Settings → Audio → On-The-Go Mode** to pin the Master stereo mix (ch 1–2) to a Bluetooth A2DP speaker (or phone speakers) via `AudioTrack.setPreferredDevice()` while simultaneously routing low-latency Headphone Cue (ch 3–4) to your plugged-in EP-136 / USB controller — keeping full USB MIDI control active with zero Bluetooth delay in your headphones.
  - **Headphone Cue Mix (`MSTR ◄──●──► CUE`)**: Constant-power Cue/Master bias slider (`[Master],headMix`) right in the **Mix** tab and **Settings → Audio**, plus Cue Volume (`headGain`) and Split Cue (`headSplit`).
- **Android compilation & platform guards** (`crates/engine/Cargo.toml`, `crates/engine/src/midi_clock.rs`, `crates/controllers/Cargo.toml`, `crates/controllers/src/hid.rs`, `crates/separation/Cargo.toml`): Enabled `cpal` realtime support on Android and guarded desktop-only `hidapi`, virtual MIDI ports, and Burn Vulkan backends off on Android.

### 2. Teenage Engineering EP-136 K.O. Sidekick & Android MIDI
- **EP-136 House Echo mapping** (`res/controllers/Teenage-Engineering-EP-136.midi.xml`, `res/controllers/Teenage-Engineering-EP-136-script.js`, `crates/tablet/controllers.txt`):
  - 2-deck volume faders, 14-bit crossfader, 3-band EQ, per-deck filter, Play/Pause, Cue PFL, Load, flipped library browse rotary, track scrubbing, FX1/FX2 enable & wet/dry, and selected-deck Pitch Bend ± / 16-beat auto-loop.
  - Custom **Sign-Bit (Sign-Magnitude)** relative encoder decoding for Teenage Engineering rotaries.
  - **Rising-edge hysteresis** (`>= 10` trigger, `<= 3` re-arm) for clean one-shot triggering on pressure-sensitive buttons.
- **USB MIDI & Bluetooth LE MIDI** (`crates/tablet/android/app/src/main/kotlin/studio/openwave/opendj/BleMidiBridge.kt`): Uses Android's native `libamidi.so` via `midir` (minSdk 29 / Android 10+) for USB MIDI, plus `BleMidiBridge` to register paired BLE MIDI controllers with `MidiManager` automatically on resume.

### 3. Responsive Phone UI (Landscape & Portrait)
- **Dedicated phone layout** (`crates/tablet/ui/phone.slint`, `crates/tablet/ui/main.slint`, `crates/tablet/ui/types.slint`):
  - Adapts cleanly between **Landscape** and **Portrait** orientations without cramping, with edge-to-edge surface colors behind the camera punch-hole, comfortable inner corner padding, and the openDJ logo locked dead-center with the deck divider and waveform playhead needle.
  - Four switchable performance stages: **Wave**, **Mix** (EQ, filter, channel faders, VU meters, cue, and `MSTR ◄──●──► CUE` headphone bias slider), **Pads** (Hot Cues, Beat Loop, Beat Jump, Loop Roll, Pad FX, Instant/HQ Stems), and **FX** (3 independent Deck FX slots per deck powered by the upstream v0.9.8/v0.9.9-dev DSP engine, including rekordbox-style Beat FX Echo with trails/filters, Helix, Slip Roll, Pitch Echo, Pan, Robot, Build FX, Stretch, Shepard, Reverse Echo, and Multi Tap).
  - **Multi-touch performance controls** (`crates/tablet/src/multitouch.rs`): Simultaneous two-finger fader/knob/pad control, double-tap to reset knobs/faders, and drag-to-scrub on scrolling waveforms.
  - **Cue & Hot Cue waveform markers**: Renders the main cue (`C`) and active hot cues (`1`–`16`) on both the overview bars and scrolling detail waveforms with zero frame-time model churn.
  - **Tempo & Edit BPM menu**: Tap any deck's BPM readout to open a djay-style Tempo / Edit BPM modal with Deck A/B switching, horizontal tempo fader, Key Lock, Range ± (`6%`–`100%`), Invert slider, direct BPM input, `−1`/`−0.1`/`+0.1`/`+1`, `÷2`/`×2`, and `TAP` BPM—freeing up full-width waveforms in Landscape and taller waveforms in Portrait.
  - **SideDeck-style 2-deck Sync**: ±16% auto-fit tempo range, pins the other deck as leader, and unpins cleanly when loading a new track.
  - **On-waveform controls**: Direct `-` / `+` beat-nudge buttons on the scrolling waveforms and active loop-region highlighting.
  - **Full-screen Settings screen**: Categorized sidebar (Landscape) and top tabs (Portrait) for **Audio**, **Controllers**, **Waveforms**, **Library** (with **Automix** toggle & style controls), and **About**, plus a red **Record** button next to **Done** showing live recording duration (`MM:SS` / `H:MM:SS`) while recording 24-bit WAV + `.cue` + `.tracklist.txt` into `Recordings/`.
  - **Auto-clearing status toasts** (`crates/tablet/src/lib.rs`): All UI status notices (deck-protect warnings, sync prompts, analysis status) use `show_notice()` and clear automatically after 2 seconds.
- **Full-screen Library, Playlists & CDJ USB Export** (`crates/tablet/ui/phone.slint`, `crates/tablet/src/library.rs`, `crates/tablet/src/settings.rs`, `crates/export/`):
  - Progressive album art loading, deck A/B load indicators, **Songs / Playlists / Folders** bottom tabs, always-visible live **Search** bar (title, artist, BPM, key) with one-tap `×` reset, and sort dropdown (Artist, Title, BPM, Key, Time).
  - **Playlists tab**: Default **Recently Played** playlist + custom user playlists with `+ New`, vertical `⋮` dropdown (**Export to CDJ USB**, **Add All to Automix**, **Rename**, **Duplicate**, **Delete**, or **Save as Playlist** / **Clear History**), and track reordering.
  - **Long-press menus**: Long-press any track for **Analyze Track**, **Add to Playlist…**, or **Add to Automix Queue**; long-press **Analyze** for **Analyze New** or **Reanalyze Library** (fresh full-library pass).
  - **Direct Pioneer CDJ USB-C Export**: Exports playlists, audio, ANLZ beatgrids/cues/loops/waveforms, album art, **Device Library (`export.pdb`)**, and **OneLibrary (`exportLibrary.db`)** to any USB-C stick via Android Storage Access Framework (`DocumentsContract`).
  - **High-Accuracy Analysis, Key Lock & Auto Gain**: Neural `Beat This!` default with selectable BPM ranges (`60–180`, `68–135`, `78–155`, `98–195`), **Key Lock ON by default** on both decks, and EBU R128 **Auto Gain (-14 LUFS)**.

### 4. Android App Packaging & Platform Integration
- **Gradle + `cargo-ndk` build pipeline** (`crates/tablet/android/`): `studio.openwave.opendj` (`minSdk 29`, `targetSdk 35`, `arm64-v8a`), syncing bundled controller mappings from `crates/tablet/controllers.txt` into APK assets automatically.
- **Storage Access Framework (SAF)** (`crates/tablet/src/folder.rs`, `MainActivity.kt`): Pick any local music folder via Android's `ACTION_OPEN_DOCUMENT_TREE`, with persistent permissions and one-tap rescanning.
- **Lifecycle & Background Audio** (`crates/tablet/src/android.rs`, `crates/tablet/src/session.rs`): Keeps the screen awake in immersive fullscreen while active and pauses Skia UI drawing when backgrounded while audio playback continues uninterrupted.

---

## Building and installing the APK

### Prerequisites
- Stable Rust toolchain + Android target:
  ```sh
  rustup target add aarch64-linux-android
  cargo install cargo-ndk
  ```
- Android SDK (API 36 platform + NDK) with `ANDROID_HOME` set (defaults to `~/Android/Sdk` in the build script) and Java 17+.

### Build & install
```sh
# Fast optimized build (default — smooth 60 fps UI, compact APK)
./crates/tablet/android/build-apk.sh

# Install onto a connected phone over USB or wireless ADB
adb install -r crates/tablet/android/app/build/outputs/apk/debug/app-debug.apk
```

Pass `--release` to `build-apk.sh` for a full release build (`cargo --release` + `assembleRelease`), or `--debug` for an unoptimized debug build.

### Using a 4-channel USB controller
1. Connect your class-compliant 4-channel USB controller/audio interface (e.g., **Teenage Engineering EP-136 K.O. Sidekick** or **Pioneer DDJ-FLX4**) via USB-C.
2. Open the **openDJ logo** button at the top to open **Settings → Audio** and verify the detected 4-channel USB output and MIDI controller.
3. Master plays on outputs **1–2** and headphone cue plays on outputs **3–4**. On **Android 14+**, openDJ requests a 4-channel USB mixer via `setPreferredMixerAttributes` automatically.

### Using On-The-Go Mode (Bluetooth Speaker + USB MIDI Controller)
1. Connect your Bluetooth speaker (e.g., Sony SRS-XB13) to your phone and plug in your **EP-136 K.O. Sidekick** via USB-C in controller mode (with headphones plugged into the K.O. if you want cueing).
2. Open **Settings (center openDJ logo) → Audio** and turn **ON-THE-GO MODE** **ON**.
3. **Master** plays out of your Bluetooth speaker while **Headphone Cue** plays through your K.O. headphones (with full USB MIDI control). Use the **`MSTR ◄───●───► CUE`** slider in the **Mix** tab (or Settings → Audio) to blend Master and Cued track inside your headphones with zero Bluetooth latency.
4. Flip **ON-THE-GO MODE** **OFF** anytime to switch immediately back to 4-channel USB audio on the EP-136.

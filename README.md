# openDJ for Android

**An Android port of [openDJ](https://github.com/openwave-studio/opendj)** built for phones and tablets with **true 4-channel+ USB audio routing**, **On-The-Go dual Bluetooth + USB headphone cueing**, and native **Teenage Engineering EP-136 K.O. Sidekick** support.

Built on the shared `opendj-engine` and `opendj-tablet` crates, tracking upstream `openwave-studio/opendj` (`v0.9.8` / `v0.9.9-dev`).

> **Why this port exists:** Most Android DJ apps (including djay Pro) output through a single stereo channel instead of exposing separate Master and Headphone Cue pairs over USB-C. This port adds a dedicated multi-channel Android USB `AudioTrack` backend and a responsive phone interface so compact 4-channel USB-C controllers like the **EP-136 K.O. Sidekick** and **Pioneer DDJ-FLX4** work properly on Android.

![openDJ Android Landscape Waveforms](docs/android/landscape-wave.png)

<table>
  <tr>
    <td><img src="docs/android/landscape-mix.png" alt="Android Mixer View" /></td>
    <td><img src="docs/android/landscape-pads.png" alt="Android Pads and Stems View" /></td>
  </tr>
  <tr>
    <td><img src="docs/android/landscape-fx.png" alt="Android FX View" /></td>
    <td><img src="docs/android/landscape-library.png" alt="Android Library View" /></td>
  </tr>
  <tr>
    <td><img src="docs/android/audio-midi.png" alt="Android Audio and MIDI Settings" /></td>
    <td align="center"><img src="docs/android/portrait-wave.png" alt="Android Portrait Layout" width="220" /></td>
  </tr>
</table>

## Key Features

### Audio & Routing
- **True 4-channel+ USB audio**: Dedicated Android `AudioTrack` USB sink (`setPreferredMixerAttributes` on Android 14+, `PCM_FLOAT` + `channelIndexMask`, `-0.3 dBFS` per-pair limiter, live USB hotplug with AAudio low-latency fallback) routing **Master** to channels 1–2 and **Headphone Cue** to channels 3–4.
- **On-The-Go Mode (Bluetooth Master + USB Headphone Cue)**: Play Master audio over a Bluetooth speaker (or phone speakers) while keeping your EP-136 / USB controller plugged in over USB-C for low-latency headphone cueing and full MIDI control.
- **Headphone Cue Mix (`MSTR ◄──●──► CUE`)**: Constant-power Cue/Master bias slider right in the Mix tab and Settings, plus Cue Volume and Split Cue.

### Controllers & MIDI
- **Teenage Engineering EP-136 K.O. Sidekick**: Bundled House Echo mapping with Sign-Bit relative encoder decoding and pressure-sensitive rising-edge hysteresis.
- **Mapping Standard 2.0 / 2.1**: Bundled v2 mappings for Pioneer DDJ-FLX4 and Allen & Heath Xone:K2 alongside USB MIDI (`libamidi`, Android 10+) and Bluetooth LE MIDI bridging.

### Phone UI & Mixing Engine
- **Responsive Landscape & Portrait UI**: Edge-to-edge punch-hole blending, centered openDJ logo aligned to the waveform playhead, and simultaneous multi-touch faders, knobs, pads, and waveform scrubbing.
- **Four Performance Stages**: **Wave** (cue/hot-cue markers, on-wave ± nudge, loop highlighting), **Mix** (3-band EQ, filter, faders, VU meters, cue bias), **Pads** (Hot Cues, Beat Loop, Beat Jump, Loop Roll, Pad FX, Instant & HQ Stems with upstream Drums stem fix), and **FX** (3 independent Deck FX slots per deck powered by the v0.9.8/v0.9.9-dev DSP engine — Beat FX Echo with trails/filters, Helix, Slip Roll, Pitch Echo, Pan, Robot, Build FX, Stretch, Shepard, Reverse Echo, Multi Tap).
- **CDJ-style 2-Deck Sync & Tempo Menu**: Phase-snapping Sync on play with ±16% auto-fit, plus a dedicated Tempo & Edit BPM modal (horizontal tempo fader, Key Lock, Range ±6%–100%, Invert slider, direct BPM entry, `÷2`/`×2`, `TAP`).
- **Full-Screen Library, Playlists & CDJ USB Export**: Storage Access Framework folder picker (`ACTION_OPEN_DOCUMENT_TREE`), progressive album art, always-visible live Search, sort dropdown, **Playlists** tab (with **Recently Played** as default, custom playlists, `⋮` actions, and track reordering), long-press track menu (**Analyze Track**, **Add to Playlist**, **Add to Automix**), long-press **Analyze → Reanalyze Library**, **Key Lock ON by default** + **Auto Gain (-14 LUFS)**, and direct **Pioneer CDJ USB-C Export** (`export.pdb` + `exportLibrary.db` + ANLZ beatgrids/cues/loops/waveforms).
- **Mix Recording & Automix in Settings**: Red **Record** button right next to **Done** in Settings showing live recording duration (`MM:SS` / `H:MM:SS`) while writing 24-bit WAV + `.cue` + `.tracklist.txt` into `Recordings/`, plus an **Automix** toggle and style controls in **Settings → Library**.

## EP-136 K.O. Sidekick Control Map

![openDJ EP-136 K.O. Sidekick MIDI Control Map](docs/android/ep136-midi-map.png)

## Quick Setup

### 4-Channel USB Controller Mode
1. Connect your class-compliant 4-channel USB controller (e.g., **EP-136 K.O. Sidekick** or **Pioneer DDJ-FLX4**) via USB-C.
2. Tap the center **openDJ logo → Audio** to verify the 4-channel USB output and MIDI controller.
3. Master plays on channels **1–2** and Headphone Cue plays on channels **3–4**.

### On-The-Go Mode (Bluetooth Speaker + USB Controller)
1. Pair and connect your Bluetooth speaker to your phone, and plug in your **EP-136 K.O. Sidekick** via USB-C (with headphones connected to the K.O. if you want cueing).
2. Open **Settings (center openDJ logo) → Audio** and toggle **On-The-Go Mode** **ON**.
3. Master plays through your Bluetooth speaker while Headphone Cue plays through your K.O. headphones with zero Bluetooth delay. Use **`MSTR ◄──●──► CUE`** in the Mix tab to balance Master vs. Cue in your headphones.

## Building from Source

### Prerequisites
- Stable Rust toolchain + Android target:
  ```sh
  rustup target add aarch64-linux-android
  cargo install cargo-ndk
  ```
- Android SDK (API 36 platform + NDK) with `ANDROID_HOME` set (defaults to `~/Android/Sdk`) and Java 17+.

### Build & Install
```sh
# Fast optimized build (default — smooth 60 fps UI, compact APK)
./crates/tablet/android/build-apk.sh

# Install onto a connected Android device over USB or wireless ADB
adb install -r crates/tablet/android/app/build/outputs/apk/debug/app-debug.apk
```

Pass `--release` to `build-apk.sh` for a full release build (`cargo --release` + `assembleRelease`), or `--debug` for an unoptimized debug build.

## Documentation & Credits
- **[docs/android.md](docs/android.md)** — Full technical architecture, audio pipeline details, and feature breakdown.
- **[CHANGELOG.md](CHANGELOG.md)** — Release history for the Android port.
- **Upstream**: Forked from [openwave-studio/opendj](https://github.com/openwave-studio/opendj) (GPL-3.0).

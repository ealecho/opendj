# openDJ

**Free, open-source DJ software for macOS, Linux and Windows.** Fast, easy to pick up, and built to be taken apart: add-ons, plugins, skins and scripts let you shape it into your own setup.

**[Download](https://opendj.app/download/)** · [Nightly build](https://github.com/openwave-studio/opendj/releases/tag/nightly) · [Website](https://opendj.app) · [User guide](https://opendj.app/docs/) · [Discord](https://discord.gg/Q628RYTCy) · [Discussions](https://github.com/openwave-studio/opendj/discussions)

![openDJ](docs/screenshot.jpg)

openDJ is in beta. The latest release is **v0.9.7**; v0.9.8 is next, and a nightly build comes out of `main` every night. Windows is a preview.

## Android Port (`android` branch)

This branch adds a beta **Android port** of openDJ built for phones and tablets.

**Why:** djay Pro does not properly support multi-channel audio on Android (outputting through only a single stereo channel instead of separate Master and Headphone Cue pairs). openDJ was ported to Android here so a **Teenage Engineering EP-136 K.O. Sidekick** (and other 4-channel USB-C controllers like the Pioneer DDJ-FLX4) can be used on Android with full 4-channel audio routing and native MIDI.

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

### What's new on `android`

- **True 4-channel+ USB audio on Android**: Pull-mode `ExternalOutput` engine handle paired with a dedicated Android `AudioTrack` USB sink (`setPreferredMixerAttributes` on Android 14+, `PCM_FLOAT` + `channelIndexMask`, `-0.3 dBFS` per-pair limiter, hotplug + AAudio fallback) for independent Master (ch 1–2) and Headphone Cue (ch 3–4) output.
- **Teenage Engineering EP-136 K.O. Sidekick support**: Bundled House Echo MIDI mapping with Sign-Bit encoder decoding and pressure-sensitive rising-edge hysteresis, plus USB MIDI (`libamidi`) and Bluetooth LE MIDI bridging.
- **Responsive Phone UI (Landscape & Portrait)**: Dedicated `PhoneLayout` with Wave / Mix / Pads / FX modes, punch-hole safe-area insets, 2-deck Sync (±16% auto-fit), on-wave ± nudge, loop highlighting, auto-clearing status toasts, and a full-screen Library with album art, sorting, and parallel DSP analysis.
- **Android APK packaging & Storage Access Framework**: Self-contained Gradle + `cargo-ndk` build (`./crates/tablet/android/build-apk.sh`), Android folder picker (`ACTION_OPEN_DOCUMENT_TREE`), and uninterrupted background audio.

See **[docs/android.md](docs/android.md)** for the full changelog, technical architecture, and build/install instructions.

## What's in it

- **Decks and mixer**: two or four decks, sync, loops, pads and effects, with smooth waveforms and your own plugins.
- **Stems** on every track, ready as soon as it loads.
- **Automix** that mixes through a list for you.
- **Library** that keeps your music tidy, with Library Health to fix missing files, duplicates and tags.
- **Imports** from the DJ apps you already use, keeping your cues, grids and lists, and exports to USB for club gear.
- **Record and stream** your mixes.
- **Make it yours** with add-ons, skins, scripts and an accent color.

## Jam: play live over your mix

Any deck can become an instrument. Jam brings live music into a DJ set:

- **Instruments**: your CLAP, VST3 and Audio Unit synths, or hardware synths over MIDI, with presets, scales, chords, an arpeggiator and a step sequencer.
- **Groove Box**: a drum machine with classic kits, fills and pad controller support.
- **Sampler and looper**: trigger samples and record loops that stay in time with the mix.
- **Pure Data** patches as instruments and effects.
- Everything stays in time with the mix and plays from a keyboard, pads or your DJ controller.

See every feature on [opendj.app/features](https://opendj.app/features/), or
[make your own](https://opendj.app/make/) add-on, skin or DJ app on openDJ.

## Controllers

Over 200 controllers work as soon as they're plugged in, about 60 of them
from Pioneer DJ and AlphaTheta, plus Hercules, Numark, Reloop, Native
Instruments Traktor Kontrol, Denon DJ, Behringer, Novation, Akai and more.
Anything else can be mapped in the Controller Editor.
See the full list on [opendj.app/gear](https://opendj.app/gear/).

## Coming next

- **openDJ Studio**: a DJ-oriented DAW for making tracks, edits and sets. It opens and edits Ableton Live sets, and your recorded mixes open in it as arrangements. An early version is in the downloads.
- **openDJ Lite** for the Mac App Store.
- Skins you can share, and an iPad app.

See the [roadmap](openspec/roadmap.md) toward 1.0.

## Beta testing

openDJ is in beta, and feedback of any kind helps: bugs, ideas, or just how
it felt to use. In the app, **Settings › Help** has links to report a
problem or suggest a feature, with your version already filled in, and opens
the folder with your logs to attach. You can also
[open an issue](https://github.com/openwave-studio/opendj/issues/new/choose)
directly, or come chat on [Discord](https://discord.gg/Q628RYTCy).

What testers get:

- **Credit.** Everyone whose report or idea makes it into a release is thanked
  by name in its release notes and listed below.
- **A vote.** Give a 👍 to the
  [feature requests](https://github.com/openwave-studio/opendj/issues?q=is%3Aissue+is%3Aopen+label%3Aenhancement+sort%3Areactions-%2B1-desc)
  you want most; the most wanted are built first.
- **Your controller first.** If your controller doesn't work right,
  [tell us which one](https://github.com/openwave-studio/opendj/issues/new?template=controller.yml)
  and testers' controllers are fixed before anything else.
- **Early builds.** Test builds come out as
  [pre-releases](https://github.com/openwave-studio/opendj/releases) before
  each version. Watch the repository (Watch → Custom → Releases) to hear
  about them.

### Beta testers

Thank you to everyone who has helped test openDJ:

- *Your name here: send a report or an idea.*

## Building from source

Needs a recent stable Rust, CMake and a C++ compiler. On Linux you also need:

```sh
sudo apt install cmake libfontconfig-dev libxkbcommon-dev libasound2-dev libudev-dev libclang-dev libpipewire-0.3-dev libspa-0.2-dev libdbus-1-dev
```

Then:

```sh
cargo run --release
```

Working on openDJ? `cargo run --profile fast --bin opendj` rebuilds much faster after a change and still plays smoothly; see [CONTRIBUTING.md](CONTRIBUTING.md#building-while-you-work).

openDJ reads your `~/Music` folder. Set `OPENDJ_MUSIC=/path/to/music` to use another one.

## Thanks to Mixxx

openDJ draws on [Mixxx](https://mixxx.org) for controller compatibility and much
of its inspiration. It is a separate project, not affiliated with or endorsed by
Mixxx.

## Licence

openDJ's source is GPL-2.0-or-later. Built copies are distributed under GPL-3.0,
because the app uses [Slint](https://slint.dev). An additional permission
lets builds go out through app stores, such as openDJ Lite on the Mac App
Store, while the source stays GPL. See [LICENSE](LICENSE) and
[NOTICE](NOTICE). To report a security problem, see [SECURITY.md](SECURITY.md).

---

Built with love in Oakland, CA by [DJ Nahuel](https://opendj.app/about/).

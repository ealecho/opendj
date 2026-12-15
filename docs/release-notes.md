## Highlights

![openDJ 0.9.8](https://raw.githubusercontent.com/openwave-studio/opendj/main/docs/screenshot.jpg)

- 🎨 **Skins**: pick a skin for openDJ, tweak it, or get one from the new gallery at opendj.app/skins.
- 💿 **Timecode vinyl (preview) and Serato DJ import**: play decks from Serato, Traktor or MixVibes control records, and bring your Serato library over.
- 🎸 **An instrument on every deck**: each deck plays its own plug-in, synth or guitar, with a built-in amp and openDJ FM.

[Download](https://opendj.app/download/) · [Discord](https://discord.gg/Q628RYTCy) · [Full notes below](#whats-new)

---

openDJ 0.9.8 is another test release on the way to 1.0. Skins change openDJ's colors, icons, fonts, knobs and even where its rows sit, and there's a gallery to get more. Timecode vinyl arrives as a preview, and Serato DJ 4 and 5 libraries import with their cues, loops and grids. Every deck can play its own instrument, a guitar gets a deck with an amp and two loopers, and openDJ FM is a built-in FM synth. A Live Bar shows everything that plays out of sight. Memory cues show on the decks, the side panel gets tabs, waveforms have a Quality setting for slower computers, and every bundled controller mapping now uses the open version 2 format.

## What's new

**Decks and mixer**

- **Memory cues on the decks**: memory cues and saved loops from rekordbox, Traktor, Mixxx, djay or the Cues tab show on the scrolling and overview waveforms, and can be called from the deck.
- **Hot cue names on the pads**: a pad shows its cue's name instead of its time when it has one (Smart Cues read "Intro", "Drop"...). Right-click a pad to rename it.
- **Smart Cues bank menu**: right-click the Smart Cues button to save, fill empty pads, sort or clear the bank. Track menu › Save Smart Cues keeps them on many tracks at once.
- **Deck details**: a square Smart Cues key, a ☰ menu in the pads corner for Quantize, grid sizes and Matching, a narrower jog right-click menu with Vinyl and Slip chips and a compact Edit BPM, and the deck bar in the same order on both decks.
- **PLAY during a CUE preview keeps playing**: holding CUE and pressing PLAY now latches playback, as on CDJs.
- **Paused hot cues: Hold to preview**: Settings › Decks › Paused hot cues can make a pad on a paused deck play only while held and return to its cue on release, like a sampler. Tap to play stays the default.
- **Live Bar**: a row over the library shows every deck, Session or instrument still playing out of sight, so switching layout never stops sound without you seeing it. A deck can also play the Session mix or one Session track.
- **Mixer**: the 2-Deck's HI / MID / LOW / FILTER knobs run the full height beside the crossfader, evenly spaced.
- **Top bar**: the view pill reads Stems | Grid | FX | Wave ▾.
- **Stems bar**: each stem's level slider sits under its button, the bar fits and stays centred down to a 1280 px window, and Acapella and Instrumental live only on the deck's bar.
- **Stems: Drums** and Drum echo now take out the whole kit, not just the kick's low end.
- **Key color**: Settings › Appearance › Library › Key color shows keys in the accent or in Camelot wheel colors in the track list.

**Waveforms**

- **Quality setting**: Settings › Appearance › Waveform › Quality is Auto, High or Low. Low draws a lighter waveform at up to 60 Hz for computers without a strong GPU; Auto steps down by itself if frames are missed.
- **Faster drawing**: each waveform column is worked out once per frame instead of once per pixel.
- **Smoother on 120 Hz screens**: when the window can't keep up, waveforms move every other refresh in even steps instead of stuttering.
- **Follow EQ**: switch on EQ in the Wave panel, and each deck's large waveform shrinks the bands you turn down or kill, over a faint grey outline of the full shape. Off by default; overviews are unchanged.
- **Mono** keeps its tint instead of washing out to white.
- **Lyrics on the waveforms**: a cyan bar under every sung part at any zoom, and whole words near the play line. Time Words now starts each word on the voice.

**Skins**

- **Settings › Appearance › Skins**: pick a skin, see installed skins, Make a copy, and **My tweaks** for your own changes over any skin (brightness, contrast, tint and single colors).
- A new sample skin, **Mono** (plain greys, with Mono Light and Mono High Contrast), comes with openDJ, and five more openDJ skins (Moss, Glacier, Tape, Phosphor, Sakura) are in the skin gallery.
- **Get skins**: browse and install skins from **opendj.app/skins** inside Settings, or from an `opendj://skin` link. Nothing is fetched until you press Show skins.
- Skins can change colors, waveform band colors, icons, fonts, and the faces of knobs, faders and the jog. Skin layouts can move the window's rows and pick deck parts (ring transport, tempo beside the jog, labelled sync buttons) with options in Settings.
- While a skin is in use, the layout menu keeps the built-in names and opens the skin's own version of each layout; a **Skin / Standard** switch at the foot of the menu goes back to openDJ's layouts and keeps the skin's look. Phrase names stay readable on light schemes.
- **Inspect skin** shows which color setting draws what's under the pointer, and openDJ starts with the built-in look if a skin fails.
- For skin makers: `opendj skin validate`, sample skins, a user guide, an icon reference, and instructions for AI assistants at opendj.app/skins/llms.md.

**Timecode vinyl (DVS, preview)**

- **Settings › Audio › Vinyl**: per deck, pick the timecode input, format (all 14 Serato, Traktor and MixVibes records and CDs), 33/45, Line or Phono, and Absolute, Relative or Internal mode, with a signal scope and status. Decks show a mode badge.
- Lead-in, relative cueing, the end of the record and passthrough behave as DJs expect from other DVS software.

**Library and imports**

- **Import from Serato DJ** 4 and 5 (Settings › Library › Import): tracks, crates, History, and the cues, loops, colors and grids Serato keeps in each file. Older installs fall back to Serato's database V2 and crate files.
- **Import options per app**: the Import tab lists the imports you set up; **Add import…** opens a page per app to choose which parts come in (tracks, hot cues, memory cues, loops, grids, phrases, colors, ratings and plays) and whether it keeps in sync or imports once.
- **Imported grids**: only grids locked in Mixxx come in locked. Track menu › Grid › **Use openDJ's Grid** analyses afresh, editing a grid unlocks it, and grids can move by half a beat.
- **Better beat grids**: grids no longer land half a beat off the kick, a steady kick stays one steady tempo, a slowly drifting track gets one BPM, and bar 1 follows section changes.
- **Side panel tabs**: Queue (was Automix), Lists, Info and Tags, plus Match, Tonight, Notes, Requests and Lyrics from the + chooser.
- **Prep stages in Library Health**: Wanted, Inbox and In Prep moved out of the Library tree to Intake in Library Health, with To Prep / To Play Ready buttons. A Stage chip on the filter bar narrows any list and stays set between runs, and the track menu's stage moves are under Prepare.
- **Drop tracks on a folder** in the library tree to make a new playlist (or crate) there. Deleting a folder asks again.
- **Library browser tidy-up**: text fields keep the cursor in view; × clears the search and Esc returns to the list; the track menu groups less-used items under Edit, Prepare and Go to, and its side menus open at their line; the column menu is grouped and can hide artwork; ratings clear with ×; tag boxes work from the keyboard; the comment wraps; Grouping is a plain field.
- **Info › Look up online** shows each step as it runs, and says when an AcoustID key is refused.
- **Compact analysis cache** (opt-in, Settings › Library): stores less per track and rebuilds the detailed waveform on load (thanks to @topanthyago).
- A track dropped from Finder shows at once.

**Instruments, Jam and Session**

- **One instrument per deck**: each deck can play its own plug-in, hardware synth or guitar at the same time, and each keyboard plays the instrument on the deck it follows.
- **Guitar deck**: a guitar from an audio input with amp captures (`.nam`), a cabinet impulse response, tone stack, gate, tuner, octave and a LOOP page with two loops. Amp and Cab are also devices on Session and Studio tracks.
- **openDJ FM**: a built-in six-operator FM synth with eight macros and an ALGO view on the deck.
- **OPEN** on a plug-in instrument opens its own window. **Map Macros** opens inside the deck: drag any parameter onto a macro slot, with live values on every row.
- **Session tracks on decks**: Show on Deck from a Session track's menu, with a deck badge. A Session track on a deck uses the instrument deck's own face: scope, knobs, octave and SCALE / CHORD / ARP tiles that drive the track's MIDI Effect Rack. Drag an instrument from the Jam tree onto a deck and it comes in as a new Session track that the deck plays.
- **Session**: a bar with tempo, key, quantize and transport over the Session; a touch-sized mixer strip with a cue per track.
- **Jam column**: a category column, saved Sessions, narrower rows with an orange ! for what's missing, filter menus as small buttons, and Arturia presets only under the instrument that plays them.
- Loading a preset no longer freezes the window while a plug-in starts, and presets past number 999 drop on decks.
- The step sequencer's lane tabs can be switched while it plays.

**openDJ Studio (preview)**

- **Freeze tracks** and **comp take lanes** in the Arrangement.
- **Export DAWproject** opens your Arrangement in Bitwig Studio, Studio One or Cubase.
- **Deck effects** come along when a recording opens, and **Export Audio** renders the Arrangement.
- **MIDI Effect Racks** with a Scale · Chord · Arp rack, and a built-in **Wavetable** instrument that Live's Wavetable tracks open on.
- Studio follows skins.

**Effects**

- **Four new effects** in every FX slot and the Beat FX: **Stretch** (falls behind the beat and snaps back; also a Remix deck lever), **Shepard** (an endless rising or falling sweep), **Reverse Echo** and **Multi Tap**. The effect list is grouped.
- **Build FX**: Reverb, Spiral and Echo Up/Down, one-knob risers and fallers. They, Reverse Echo and Multi Tap ring out when the Beat FX switches off.
- **More new effects**: Pan, Helix, Slip Roll, Pitch Echo and Robot, plus Jet as a Color FX.
- **Low Cut, Hi Cut and Freeze** switches (LC / HC / FZ) on the echoes (Echo, Tape Echo, Filter Echo, Multi Tap, Reverse Echo, Pitch Echo), on the FX bar's second row.
- **Sweep the other way**: Flanger, Phaser and Shepard can sweep in reverse. Click the beat length to show a minus, or send negative beats from a controller.
- The **Resonator** no longer rings far louder than in-key music.
- **Beat FX Echo** sounds like the echo DJs know from club gear: each repeat drops about 3 dB instead of 7, repeats are brighter, and switching Echo, Tape Echo, Filter Echo, Spiral, Reverb or Hall off lets its tail ring out for 20 beats.

**Controllers**

- **Every bundled mapping uses format version 2**: the 72 supported mappings, the Beta ones the HID mappings, the XDJ-RX3 and the XDJ-AZ were each converted and checked message by message against the original. `opendj mapping convert` now turns plain script handlers into simple rows, and the format is published as the open **mapping standard 2.0** at opendj.app/make/mapping-standard for other apps to use.
- **Settings › Controllers**: a card per kind of controller, plain rows with a green Connected light and one Configure button. The Controller Editor has a Kind menu.
- The window says when a controller switches what it browses (for example "DDJ-FLX4 now browses Instrument presets").
- Hand-checked device files for the DDJ-FLX4 and Midi Fighter Twister, and set-up messages on connect and disconnect for assignable controllers.
- **Instant Doubles**: a controller can copy one deck's track, position, tempo and key onto another (the Traktor Kontrol S3, S4 MK3 and Denon SC Live 4 mappings already ask for it).
- **DDJ-FLX4 (Stems & Pad FX)**: a second, Beta FLX4 mapping (thanks to ElHanko) with stem mute, isolate and volume on SHIFT, Pad FX slots, Instant Doubles on a double-press of LOAD and four hot cue banks. The standard FLX4 mapping stays the default.
- **Control-click on macOS** opens right-click menus everywhere.
- **XDJ-RX3** (Beta, version 2 mapping): CUE/LOOP CALL calls memory cues, MEMORY and DELETE save and remove them, SEARCH, BEAT FX TIME, the X-PAD, MASTER CUE and AUX work. HEADPHONES MIXING works again on the XDJ-RX, AERO, R1, AZ, OPUS-QUAD and Anima.
- **Play through the controller**: the first time a controller with its own sound card connects, openDJ asks to play the master on its outputs 1-2 and the headphones on 3-4.
- **New Beta mappings**: Novation **Launch Control XL 3** (24 encoders on three macro pages with value lights and a screen showing the touched parameter) and **Launchpad X** (hot cues, loops and rolls, samplers and transport). Mappings can now drive screens, page-following macro knobs and value lights.

**Streaming partners**

- **Protected streams**: tracks a streaming add-on lends to be heard only are never recorded, broadcast, looped, sampled or cached while loaded, and protected add-ons stream them in memory. Their search results play with ▶ Play instead of downloading, and a deck holding one shows a lock. This is groundwork for streaming partners.

**Look and feel**

- **Splash screen**: the openDJ logo, the version and each startup step show while openDJ opens. Turn it off in Settings › Appearance › Theme. About openDJ shows the same card.
- **One tooltip style**: a short one-line chip under the control, with its shortcut, on the same timing everywhere. ⓘ explanations also show on hover.
- **Keeps running when the GPU resets** (driver reset, sleep, display change) by restarting the window's graphics instead of quitting.
- Short UI freezes when a USB MIDI device drops off are gone.
- The Background tasks row "Sound check" is now **Health: duplicates**.
- Settings › Audio › Devices rows no longer flicker on hover.

**Windows**

- **HQ stems on the CPU** when the only GPU is built in, so integrated AMD and Intel graphics no longer reset during separation.

**macOS**

- Test builds are signed with the Developer ID, so permissions are kept between builds.

**Linux**

- **ARM64 downloads (experimental)**: `.deb`, `.rpm`, AppImage and tarball for Asahi Linux on Apple Silicon Macs, Raspberry Pi 5 and ARM laptops. Reports welcome in issue #1554.

**Phone remote and iPad**

- **Remote Deck page** catches up with the 2-Deck: phrase counter and bar, key shift and KEY match, the flush pad block with 16 hot cues, the tempo column, and the app's waveform look, drawn faster.
- The phone remote answers only devices on your local network, and repeated wrong pairing codes lock out for longer.
- The iPad app gets a mixer between the decks, FX cards, stems, Automix and the desktop's library from its newest backup, plays through controllers at another sample rate, and no longer crashes at launch.

**openDJ Lite (Mac App Store)**

- Every layout and the Session, openDJ's own mappings for the Xone:K2 and 61 DJ controllers, audio inputs for hardware synths, Audio Units out of process, and files dragged in from Finder that still play after a restart.

**Website and install**

- A new opendj.app: home, Download, Questions, Community, Make and an apps directory, and a **community mapping directory** on the Gear pages.

## Install

**macOS** (Apple Silicon and Intel, macOS 11 or newer): if you have 0.3.0 or newer, openDJ offers this update itself when it starts. Otherwise download `openDJ-…-macos.zip`, unzip it and move openDJ to Applications.

**Windows** (preview; 64-bit Windows 10 and 11):

- `openDJ-…-windows-x64-setup.exe`: installs for your user, no administrator needed, and updates itself from now on.
- `opendj-…-windows-x64.zip`: portable. Unzip anywhere and run `openDJ.exe`.

The Windows build is signed with a test certificate only for now, so on first run SmartScreen still says "Windows protected your PC": click More info, then Run anyway. ASIO drivers show next to Windows Audio devices in Settings › Audio. Windows on ARM runs it through emulation.

**Linux** (x86_64, or ARM64 as an experiment, glibc 2.36 or newer, e.g. Debian 12+, Ubuntu 24.04+, Mint 22+, Fedora 37+):

- `opendj_…_amd64.deb` (Ubuntu, Debian, Mint, Pop!_OS) or `opendj-…x86_64.rpm` (Fedora, openSUSE): open it to install with your software centre, or run `sudo apt install ./opendj_…_amd64.deb` / `sudo dnf install ./opendj-…x86_64.rpm`. openDJ then shows up with your other apps, Traktor Kontrol controllers work without extra setup, and when a new version is out openDJ offers the new package.
- `openDJ-…-x86_64.AppImage`: make it executable (`chmod +x`) and run it. AppImages from 0.3.0 on update themselves.
- `opendj-…-linux-x86_64.tar.gz`: unpack anywhere and run `bin/opendj`.

On an ARM64 computer, take the same files with `arm64` or `aarch64` in place of `amd64` or `x86_64`. openDJ needs PipeWire or ALSA and a Vulkan driver, which most desktops already have.

Add your music folders in Settings › Library, or let the guided tour do it the first time openDJ starts. MIDI controllers that Mixxx supports load their mapping when plugged in.

## Known limits

- Windows is a preview: not yet signed with a trusted certificate, and less tested than macOS and Linux.
- Streaming services are browse only, except rows a playing add-on loads. Buying from stores opens the store's page; openDJ doesn't check out for you.
- Automix uses decks 1 and 2 only.
- Controllers marked Beta, including the Reloop, DDJ-1000 and Komplete Kontrol M32 mappings, haven't all been tried on the hardware yet. The S5 and S8 mappings are partial, and the FLX10 jog screens need a tester.
- Plugins: their latency isn't compensated. On Linux, plugin windows need X11 (XWayland on Wayland).
- Pure Data patches are experimental.
- The phone remote works on your local network only.
- Broadcasting: Icecast and Shoutcast only for now. Twitch, YouTube and Mixcloud Live streaming come later.
- USB export for Pioneer and Engine DJ players is experimental.
- Room EQ has no Isolator or booth EQ knobs yet.
- One Remix deck at a time.
- openDJ Studio is a preview. Recorded sets open in its Arrangement; the .als export comes later.
- DVS (timecode vinyl) is a preview: it decodes every Serato, Traktor and MixVibes timecode, but has only been tried with test recordings so far.
- Skins are new: the skin format may still change before 1.0.

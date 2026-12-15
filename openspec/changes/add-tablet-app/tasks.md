# Tasks

## 1. Tablet app

- [x] 1.1 `crates/tablet`: two decks, the music folder, play, cue, sync, seek, crossfader, stacked waveforms with beat ticks, overviews
- [x] 1.2 Controllers through Mixxx mappings: browse knob and LOAD buttons pick and load tracks; headphones on a four-channel controller
- [x] 1.3 Audio session: Playback category, short buffers, every output channel
- [x] 1.4 Shared crates build for iPadOS: Whisper optional, no HID, QuickJS bindgen, plain wgpu stems, Apple thread priority, folders and MIDI device watching
- [x] 1.5 Xcode project (XcodeGen) and Rust build script; README with install steps
- [x] 1.6 The desktop look: shared theme and fonts, logo, deck headers with cover or initials, the desktop's RGB waveform colours and bar lines, library headings and rows
- [x] 1.7 Audio routing: master 1-2, headphones 3-4 on a four-channel controller, re-routed when it is plugged in or out; headphone cue buttons; an AUDIO pill
- [x] 1.8 Controllers limited to the DDJ-FLX4 and the Xone:K2 two-deck mapping (`controllers.txt`), bundled by the Xcode build; a CONTROLLER pill
- [x] 1.9 Decks laid out as the desktop 2-Deck's for the 11" iPad, from the desktop's control-bound parts (`Controls` bound as on the desktop): header with the phrase counter, BPM and key; tempo fader with tempo and key lock; hot cue pads in banks A/B, beat loop, beat jump and loop roll pages; loop unit; slim SYNC
- [x] 1.10 Hot cues and saved loops kept between launches, by file path, in `tablet-cues.json` in the config folder
- [x] 1.11 Screen kept awake while the app is open; outputs reopened when a call or Siri interruption ends

## 2. On the iPad

- [x] 2.1 Build with Xcode on a Mac and install on an iPad
- [ ] 2.2 Play a set with the DDJ-FLX4: sound, headphone cue, browse and load, jogs and pitch

## 3. Next steps

- [x] 3.1 Pick a folder anywhere (iCloud Drive, USB drives) with security-scoped bookmarks; download iCloud files before loading
- [ ] 3.2 iPhone layout
- [ ] 3.3 Android tablet build: entry point, APK, Android MIDI, Storage Access Framework
- [x] 3.4 Library from the SD card or iCloud, read-only, from the newest desktop backup in the music folder: tracks matched by path, with the desktop's grids, keys, cues, loops and phrases; crates, playlists, smart lists and imported lists in the tree
- [x] 3.5 The desktop's waveform looks from a Wave menu (RGB in both palettes, 3-Band, Mono), with headroom, RGB's grey fade and white attacks, edge shading, the peak overview and the grid behind
- [x] 3.6 The desktop's mixer between the decks; an FX panel under them (each deck's three effects as cards, Beat FX and Color FX under the mixer); a Pad FX pad page
- [x] 3.7 Stems: instant stems on load and high-quality stems on the iPad's GPU (models downloaded on first use), or NI STEM files; a Stems page on the pads, whose side column makes high-quality stems
- [x] 3.8 Automix: the desktop's Automix (shared code) mixing decks A and B, in the desktop's side panel (Automix tab) beside the track list; + Automix adds the picked track
- [x] 3.9 The library under the decks in the desktop's parts: the source rail, the folder tree (All Tracks and the music folder's folders), the track list with its columns and deck marks, and the side panel; a double tap loads on a deck that isn't playing
- [x] 3.10 An AUDIO menu on the AUDIO pill: the output and its channels, the master's and headphones' channel pairs, and the buffer size, kept between launches

# Tasks

## 1. The Session plays

- [x] 1.1 The Session channel: a source that renders on its own real-time thread, one block ahead, into a channel with its own fader, EQ, effect units and cue; silence on a late block, never a wait
- [x] 1.2 Follows the leading tempo and beat (master deck, Link, clock in); its own tempo with nothing playing
- [x] 1.3 Opening a Live set (.als) into the Session (File › Open Live Set…), with its recordings, kits and samples
- [x] 1.4 A deck can play the Session, as it plays the Groove Box (`add-live-bar` 2.2)
- [ ] 1.5 A set's plug-in instruments and effects play in the Session, in helper processes
- [ ] 1.6 One Session track's audio on a deck, with the deck's FX, sync, key and BPM matching and waveform (1.4 sends the Session's main out instead; `add-live-bar` 2.3)

## 2. Session view

- [x] 2.1 A first clip grid in the Jam source: tracks, scenes, launch and stop, scene launch, stop all, track meters
- [ ] 2.2 The selected track's devices along the bottom, or down the right side panel's place, vertically, if a chain doesn't fit (to decide)
- [ ] 2.3 The Jam tree on the left (Instruments, Presets, Effects), hideable; the rail's Library switches it to a compact track list
- [x] 2.4 The Session in other views: a chip in the Live Bar (`add-live-bar` 1.2)
- [x] 2.5 The grid takes the browser area and the right side panel, left rail kept, with a mixer strip per track (pan, fader, meters, activator, solo) and Main (scenes, Stop all, main fader), as openDJ Studio lays them out
- [x] 2.7 Saving the Session as it is (tracks, clips, devices, mixer) as openDJ Studio's set file (.odset) in Music/openDJ/Sessions and opening it again, besides Live sets, from the Session menu: Open… ⌘O, Save ⌘S (asks for a name the first time), Save As… ⇧⌘S; it saves itself 30 s after a change (an unnamed one to a recovery file that opens on the next start)
- [x] 2.6 The Session deck: always right of the Jam tree in the Jam view, with a Session tab (clips and mixer, or a way to open a Live set when empty) and an Instrument tab for the instrument deck's plugin panel
- [x] 2.8 The Session header across the Jam view, from the rail over the search: the Session's name opens a menu with New Session, Open Live set… and the 8 sets opened lately; Sessions stay out of the Jam tree
- [x] 2.9 Jam always has a Session: the one open last time, or a new one (2 MIDI tracks, 2 audio tracks, returns A and B, Main); File › New Session
- [x] 2.10 Returns A (reverb) and B (delay) with a send knob for each on every track, and their strips beside Main; a Live set's own returns come in later
- [x] 2.11 The Session bar in the header in place of the Session | Instrument tabs: set menu, BPM (follows the master deck), key, launch quantize, play, stop, record, bar.beat.sixteenth position with beat lights, and Session | Arrange (Arrange greyed until it exists)

## 3. Adding to the Session

- [ ] 3.1 Dragging instruments, presets and effects onto a track, slot or new track
- [ ] 3.2 A library track dropped on a slot: one warped clip from the first downbeat
- [ ] 3.3 A deck's active loop or next 8 bars dragged onto a slot
- [ ] 3.4 The clip loop editor: bracket, 1 to 32 bars or whole, nudge by bars, loop on or off

## 4. Recording

- [ ] 4.1 MIDI from a controller into a clip, on the bar, with overdub
- [ ] 4.2 Audio from a deck (post FX) or the main mix into a clip; capture the last bars

## 5. Controllers and the instrument deck

- [ ] 5.1 Push and Launchpad drive the Session in openDJ
  - [x] 5.1.1 Push's code in a crate of its own (`opendj-push`), shared by openDJ Studio and openDJ
  - [x] 5.1.2 Push drives the Session deck: Mix, Session with Device, Note with Scales, drums and steps
  - [x] 5.1.3 A Mix screen as Live's: level meters with peaks under each track's value
  - [x] 5.1.4 Polyphonic aftertouch from Push's pads to instruments and plug-ins (AU, CLAP, VST3; VST3 also gets pitch bend and controllers)
  - [x] 5.1.5 Macros first in Device mode for a plug-in on its own, then its own pages
  - [ ] 5.1.6 Launchpad X drives the Session deck
- [ ] 5.2 The instrument deck as a one-track view of a Session track

# Proposal

Planned for: **v0.9.8** (issue #1611)

## Why

Streaming services that license their catalogue to DJ apps lend the audio to be heard and nothing else. Beatport Streaming, TIDAL and SoundCloud partners all switch mix recording off while a streamed track is loaded; rekordbox also blocks the sampler, capture, USB export and backups for streamed tracks. openDJ cannot offer such a service until it enforces the same rules, and because openDJ is open source the guard has to sit in the app while the service's keys and stream decryption stay in a closed add-on (the add-on protocol already runs add-ons as separate programs).

## What Changes

- **Protected audio.** A track's decoded audio can be marked as lent by a service (`Protection { service }`). The mark stays with the audio for as long as it is loaded.
- **One guard.** `[Master],protected` is 1 while any deck holds protected audio; `protected_loaded` answers the same for code outside the audio thread. Every feature below asks it.
- **Recording and going on air.** While a protected track is on a deck, the recording and broadcast taps get silence whatever the record source (an external mixer's record out carries the decks too); a running recording or broadcast stops and says why; neither can start. The loudness meter still reads the mix.
- **Capture and storage.** The sampler, slicer to sampler, CAPTURE, the looper and openDJ Studio recording cannot take protected audio; stems of protected tracks stay in memory and are never cached; USB export skips protected tracks and lists them; the Mixed Set Editor does not render them; backups keep the track entry and cues but no audio; MCP and CLI tools get no audio and no service metadata.
- **Add-on protocol.** A source says `protected: true`; `source.open_stream`, `source.read_stream` (base64 chunks of 1 MiB) and `source.close_stream` hand over the track's encoded audio in memory instead of a file, and the loader decodes it there and marks it protected (`Source::Stream { service, id }`). These are additions to protocol version 1, so older add-ons keep working. A streamed row whose link is on a protected source's site loads straight onto a deck instead of being downloaded. An open-source test add-on serves a tone as a protected stream so CI checks every guard.
- **Showing it.** A lock mark on protected rows and decks; each switched-off control says why in its tooltip ("Off while a Beatport track is loaded").
- **Kept.** BPM, key, grid, cues, loops and the waveform's shape are data about the track, not its audio, and stay, as in other DJ apps.

## Out of scope

- Any service's own add-on, sign-in, catalogue or keys (they live in private add-ons).
- Third-party audio plugins on decks or the master while a protected track plays (open question).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `mix-recording`: recording and going on air stop and refuse while a protected track is loaded.
- `add-ons`: protected sources that stream audio in memory.

## Impact

- Engine: `track.rs` (`Protection` on `Audio`), `lib.rs` (`protected_loaded`), `controls.rs` (`[Master],protected`), `engine.rs` (silence to the recording and broadcast taps), `recorder.rs` (refuse, stop, `protected_message`), later `sampler.rs`, `looper.rs`, `stems.rs`, `loader.rs`.
- Broadcast: `lib.rs` refuses to go on air and goes off air.
- Plugins: `remote.rs` stream messages, `source.rs` (`protected`, `stream`, `Streamed`).
- Engine: `streams.rs` (the app's opener, in-memory decode), `decode.rs` (`Decoder::open_memory`), `Source::Stream`.
- App and UI: tooltips and lock marks; export, backup, set render and MCP skip protected tracks.

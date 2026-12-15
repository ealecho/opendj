# Proposal

Planned for: **v0.9.8 · More test releases before 1.0** (a user request, issue #1588, 2026-12-12)

## Why

When a DJ cuts the bass on a deck, the large waveform still shows the bass. Mixxx and Serato can make the waveform follow the EQ, and DJs coming from them read a mix that way: they see what is actually playing. Some DJs don't want the picture to change while they mix, so this must be a choice.

openDJ is well placed for it. The waveform summary splits each slice into low, mid and high bands at the same crossovers as the deck's EQ (246 Hz and 2484 Hz), so a killed band takes out exactly what the DJ stops hearing. The shader already has each band's level per column, so following the knobs adds a few multiplications per pixel and no extra reads.

## What Changes

- **The Wave panel gets an EQ switch, off at first and saved.**
- With it on, each deck's large waveform follows that deck's low, mid and high knobs and kill buttons:
  - Each band is drawn at its knob's gain (0 killed, 1 flat, up to 4), so the colours follow too.
  - The shape grows or shrinks with the level left. A turned-down knob shrinks it part of the way; a kill takes the band out.
  - A faint grey outline of the waveform as analysed stays behind, so the DJ sees where a cut band comes back.
  - Up close, the real wave from the samples is scaled the same way.
- The overviews keep the whole track, and a live deck's waveform keeps its own look.
- With an outside mixer (external mixer mode), the knobs change nothing heard, so the waveforms stay as analysed.
- The filter knob and stem volumes don't change the waveform yet.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `waveforms`: the large waveforms can follow the deck's EQ

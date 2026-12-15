# Proposal

Planned for: **v0.9.8** (2026-12-08, a user request after comparing openDJ's effects with the effect lists of other DJ software; issue #1515)

## Why

openDJ has 23 built-in effects, Band FX, Release and the Remix deck, but a few effects DJs reach for in build-ups and transitions are missing: a stretch that slows the music down on the beat, an endless rising or falling sweep, a reverse echo and a multi-tap delay. Three Color FX are also missing (Jet, Sweep, Gate Comp). Other apps' code can't be reused (much of it is proprietary or taken from proprietary code), so these are written for openDJ from the textbook ideas, and how they sound is checked by ear against reference recordings.

## What Changes

1. **Stretch**: at the start of each cycle (1/4 to 2 beats, on the beat grid) the music plays live, then falls behind, slowed to 1/2 to 1/4 speed, and snaps back at the next cycle. The pitch is kept with overlapping grains; **Repitch** slows it like a tape instead. Also a Lever effect on the Remix deck (add-remix-fx 3.4).
2. **Shepard**: eight band-passes an octave apart climb (or fall) together, each fading in at the bottom and out at the top, so the sweep seems endless. One octave every 1/2 to 8 beats, locked to the grid; Direction up or down; Resonance narrows the bands.
3. **Reverse Echo**: each stretch of its time (1/4 to 2 beats) is played backwards once heard, with feedback.
4. **Multi Tap**: taps on each quarter of its time (1/4 to 4 beats), thrown left and right by Spread, the last feeding back.
5. **Color FX Jet, Sweep and Gate Comp** on the filter knobs.
6. **Sound check**: each new effect rendered on real music for listening (a test renders them offline), and compared with recordings of the same effects in other DJ software on the same music, for level, timing and character.

## Capabilities

### Modified Capabilities

- `effects`: four new effects in every slot and the Beat FX, Stretch on the Remix lever, three new Color FX

## Out of Scope

- Copying or porting code from other DJ software.
- Matching another app's effect sample for sample.

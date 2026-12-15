# Proposal

Planned for: **v0.9.8** (2026-12-12, a user request after reviewing an LV2 effect pack for Mixxx; issue #1639)

## Why

openDJ's Beat FX and deck FX have one main knob (LEVEL/DEPTH, or a slot's meta knob), which is all most controllers give an effect. Build-ups want effects made for that one knob: turn it up over 16 beats and the track thins out while the effect swells. Some effects DJs know from other mixers and apps are still missing (Helix, Pan, Slip Roll, Pitch Echo, Robot, and Jet as a Color FX). The echoes lack quick Low Cut, Hi Cut and Freeze switches, and sweeps can't be told which way to go.

Other apps' code can't be reused: the effect packs that copy them are ports of decompiled commercial software. Everything here is written for openDJ from textbook ideas, and any comparison with other apps is by measuring and listening to their output.

## What Changes

1. **Build family**, six one-knob risers and fallers: Reverb Up and Down, Spiral Up and Down, Echo Up and Down. Turning the knob up from nothing high-passes (Up) or low-passes (Down) the track and turns it down to half, while the effect fades in over the first third of the knob and grows: the reverb from a room to a long hall, the spirals' repeats coming faster (Up) or slower (Down), Echo Up's repeats each a semitone to three higher (Down: lower). The effect is fed without its sub-bass so long tails don't boom.
2. **The missing effects**: Helix (a held slice repeating with a rising or falling pitch), Pan (beat-synced auto-pan), Slip Roll (a roll that slips, the track running on underneath), Pitch Echo (an echo whose repeats are pitched by a set interval), Robot (a metallic ring-modulated voice), and Jet as a Color FX (a flanger swept by the filter knob; moved here from add-more-fx).
3. **Low Cut, Hi Cut and Freeze** switches on Echo, Tape Echo, Filter Echo, Multi Tap and Reverse Echo: Low Cut and Hi Cut filter the repeats, Freeze stops taking in the track and keeps the repeats going at full feedback.
4. **Signed beats** for sweeps: a beat value from −64 to +64 on Flanger, Phaser and Shepard, the sign setting the sweep's direction (up or down), on screen and from controllers.

## Capabilities

### Modified Capabilities

- `effects`: the Build family, five new effects and Jet, Low Cut/Hi Cut/Freeze on the echoes, signed beats on sweeps

## Out of Scope

- Copying, porting or reading the code of other DJ software, or of effect packs taken from it.
- Matching another app's effect sample for sample.

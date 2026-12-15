# Tasks

## 1. New effects

- [x] 1.1 engine `effects/more_fx.rs`: Stretch (granular, Repitch, cycle on the grid), Shepard (eight octave band-passes, endless climb, up or down), Reverse Echo (two crossfaded backward readers, feedback), Multi Tap (quarter taps, Spread, feedback); in every slot and the Beat FX, beat-synced lengths, meta links; tests; bench numbers (ns per frame at 48 kHz: Stretch 61, Shepard 76, Reverse Echo 73, Multi Tap 144)
- [x] 1.2 Stretch as the Remix deck's sixth Lever effect (add-remix-fx 3.4); effect list groups; FX docs
- [ ] 1.3 Color FX Sweep and Gate Comp (Jet moved to add-build-fx 2.2)

## 2. Sound check

- [x] 2.1 an ignored test that renders each new effect on a piece of music for listening (`render_for_listening`)
- [ ] 2.2 reference recordings of the same effects in other DJ software on the same music, level-matched, and tweaks from listening

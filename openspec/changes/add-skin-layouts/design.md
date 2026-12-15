# Design

## Shape of a layout file

```toml
#:schema https://opendj.app/schema/skin/1/layout.json
name = "Performance"          # shown dim beside its base's name in the layout menu
base = "2-deck"               # 2-deck | 4-deck | lite | player

bands = ["top-bar", "fx-bar", "waveforms", "decks", "sampler", "mic", "library"]

[band.fx-bar]
show = false                  # starts hidden; the top bar's FX button shows it
[band.waveforms]
height = "large"              # small | medium | large | xl, as the waveform height steps
[band.sampler]
slots = 16

[deck]
header = ["key-sync", "beat-sync", "master"]
pads = "bars"                 # tiles | bars
pad-times = false
transport = "rings"           # buttons | rings
jog-bpm = true
tempo = "beside-jog"          # edge | beside-jog | hidden

[mixer]
knobs = ["trim", "high", "mid", "low", "filter"]

[[option]]
id = "sampler"
label = "Sampler strip"
kind = "switch"
default = true
controls = "band.sampler.show"
```

## How it is drawn

- Slint can't build components from data at run time without the interpreter (layer 5). Layouts therefore pick from what is compiled in: every band is one element in `main.slint`, placed at the top of the window plus the heights of the bands before it in the `Layout` global's order (`Layout.order[kind]` = position). The library band takes the room left. Each part reads its style from a `LayoutStyle` global (`LayoutStyle.pads == 1` draws bars). A built-in layout is the same model filled from Rust, so built-in and skin layouts share one path.
- Moving a band moves the element, so nothing is rebuilt and no state is lost (the waveform and overview images, open menus, scroll places).
- Heights are steps or shares, never pixels, so a layout fits every window size the base layout fits. The window minimum stays 1280 × 720.

## Base and override

A layout lists only what differs from its base. Missing bands keep the base's place; missing styles keep the base's. A newer openDJ adding a band or part style reaches old layout files unchanged.

## Order of work

1. Bands model behind the built-in 2-Deck layout, no visible change (screenshots match).
2. Layout files: parse, check, list in the layout menu; band order, show, height.
3. New bands where openDJ has the part but not as a band: sampler strip, mic strip, FX bar on top.
4. Part styles needed first: pads as bars without times, labelled header sync buttons, transport rings beside the jog, BPM inside the jog, tempo fader beside the jog, mixer knob rows.
5. Options in Settings; validate, schema, gallery, guide, AI guide; sample layout.

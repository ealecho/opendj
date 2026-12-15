---
title: openDJ Controller Mapping spec
description: An open format for DJ controller mappings, version 2.
---

**Version 2.1** · Licence: [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) (the text and the schemas; any app, open or closed, may use them) · Schemas: [`device.json`](https://opendj.app/schema/controller-mapping/2/device.json), [`mapping.json`](https://opendj.app/schema/controller-mapping/2/mapping.json) · [Examples](https://github.com/openwave-studio/opendj/tree/main/website/schema/controller-mapping/2/examples)

This spec describes how a DJ controller's mapping is written down: what the
controller has, what each of its controls does, and the DJ's own changes. It
is the format openDJ uses, written so that other DJ apps, mapping tools and
AI assistants can read and write the same files. To have one write a mapping for you, give it the [one-file brief](https://opendj.app/make/mapping-standard/llms.md).

Version 1, openDJ's own format until now, is described in
[Controller mapping format](../dev/mapping-format.md). Every version 1
file, and every Mixxx `.midi.xml` mapping, reads as a version 2 mapping (see
[Older files](#older-files)).

The words SHALL, SHOULD and MAY are used as in RFC 2119.

## Three kinds of file

| File | Extension | Says | Written by |
| --- | --- | --- | --- |
| Device file | `.opendj-device` | What the controller has: every control by name, its kind, its MIDI or HID address, its lights and a drawing | Once per controller model |
| Mapping | `.opendj-mapping` | What each control does, on which conditions | Mapping authors |
| Override | `.opendj-mapping` with `based_on` | The DJ's changes to a mapping | DJs, usually through an editor |

A mapping names its device file. Rows then say `"control": "deck1.play"`
instead of `"midi": "90 0B"`, which lets a mapping move to another controller
whose device file uses the same names, and lets an editor show a mapping on a
drawing of the controller.

A mapping MAY leave out the device file and address controls by MIDI message,
as version 1 does.

## Files and versions

- Files are UTF-8 JSON.
- Every file SHALL have `format` (`"opendj-device"` or `"opendj-mapping"`) and
  `version` (`2`).
- A reader SHALL refuse a file with a higher `version` than it knows.
- A reader SHALL ignore fields it doesn't know, and a tool that writes a file
  back SHALL keep them, so newer files survive older apps.
- New optional fields can come in a minor revision of this spec without a new
  `version`. A change that makes an existing file mean something else needs a
  new `version`.

## Control names

A control name is lower-case words joined by dots: `deck1.play`,
`mixer.ch2.eq.low`. Use the common words below where they fit, so mappings
fit more controllers. Anything the list doesn't cover may use any name that
matches `^[a-z][a-z0-9_]*(\.[a-z0-9_]+)*$`.

| Area | Names |
| --- | --- |
| Deck (by position on the controller, `deck1` is the left one) | `deckN.play`, `.cue`, `.sync`, `.shift` (a deck's own SHIFT), `.keylock`, `.slip`, `.censor`, `.vinyl`, `.select` (deck 1/3 switch), `.tempo`, `.tempo_range`, `.jog`, `.jog.touch`, `.padmode`, `.pad1` … `.pad16`, `.padmode.hotcue` (a pad mode button), `.loop.in`, `.loop.out`, `.loop.auto`, `.loop.half`, `.loop.double`, `.beatjump.back`, `.beatjump.forward`, `.load` |
| Mixer | `mixer.chN.volume`, `.gain`, `.trim`, `.eq.high`, `.eq.mid`, `.eq.low`, `.filter`, `.cue`, `.fx1`, `.fx2`, `mixer.xfader`, `mixer.master`, `mixer.booth`, `mixer.phones.level`, `mixer.phones.mix`, `mixer.meter.l`, `mixer.meter.r`, `mixer.chN.meter` |
| Effects | `fx.on`, `fx.level`, `fx.select`, `fx.unitN`, `fx.beats.up`, `fx.beats.down`, `fx.slotN.on`, `fx.slotN.knob` |
| Browsing | `browse.knob`, `browse.press`, `browse.back`, `browse.view`, `browse.loadN` |
| Whole controller | `shift`, `master`, `rec`, `mic.level` |
| Keyboards and grids | `key.c3` … (note names, middle C = `c3`), `knobN`, `faderN`, `buttonN`, `padN`, `grid.r1c1` … , `pitch`, `mod`, `sustain` |

## Device files

```json
{
  "format": "opendj-device",
  "version": 2,
  "name": "Pioneer DDJ-FLX4",
  "vendor": "Pioneer DJ",
  "category": "decks",
  "match": { "midi_ports": ["DDJ-FLX4"], "usb": ["2b73:0042"] },
  "controls": {
    "deck1.play": { "kind": "button", "label": "PLAY/PAUSE", "midi": "90 0B", "light": { "midi": "90 0B" } },
    "deck1.jog": { "kind": "jog", "midi": "B0 21", "encoding": "rel64" },
    "deck1.jog.touch": { "kind": "touch", "midi": "90 36" },
    "deck1.tempo": { "kind": "fader", "midi": "B0 00+B0 20" },
    "deck1.pad1": { "kind": "pad", "midi": "97 00", "light": { "midi": "97 00", "type": "palette", "palette": "pads" } }
  },
  "palettes": { "pads": { "red": 1, "green": 25, "white": 127 } },
  "drawing": { "width": 600, "height": 340, "parts": { "deck1.play": [40, 280, 30, 30] } }
}
```

| Field | | What it is |
| --- | --- | --- |
| `name` | required | The model as the vendor writes it. A mapping's `device` points here. |
| `vendor` | optional | The brand. |
| `category` | optional | `keys`, `pads`, `assignable`, `surfaces`, `decks`, `mixers`, `standalone`, `sequencers`, `grooveboxes`, `synths`, `pedals` or `wind`. Apps use it for defaults (what the browse knob browses, where the controller is listed). |
| `match` | optional | `midi_ports`: port names the controller shows (a port whose name starts with one matches). `usb`: `vendor:product` ids in lower-case hex. |
| `channel` | optional | The MIDI channel (1-16) the controller uses by default. |
| `on_connect`, `on_disconnect` | optional | Whole MIDI messages as hex (`"9F 0C 7F"`, SysEx `"F0 00 20 29 02 0C 0E 01 F7"`) an app SHALL send, in order, when it opens the controller for a mapping (after a mapping's scripts start) and when it lets it go (after its scripts stop): a DAW or programmer mode, a layout, relative encoders. |
| `clock` | optional | 2.1. `true`: the controller wants MIDI clock on its output (tempo LEDs, a groovebox, a sequencer). While a mapping runs, an app that sends MIDI clock SHALL send it there too (clock, Start, Stop and Song Position) without the DJ picking the port, and SHOULD follow its own clock switch. |
| `controls` | required | Every control by name (below). |
| `palettes` | optional | Colour tables: palette name → colour name → the value the controller takes. |
| `drawing` | optional | `width`, `height`, `image` (a picture from above) and `parts`: control name → `[x, y, width, height]` from the top left. |
| `generated`, `mapping` | optional | Made by a tool (`true`, and may be written over) or checked by hand (`false`); the mapping file it was made from. |

Each control:

| Field | | What it is |
| --- | --- | --- |
| `kind` | required | `button`, `pad`, `knob`, `encoder` (endless), `fader`, `jog`, `touch`, `switch`, `strip` (touch strip), `pressure` (a pad's aftertouch, 2.1), `meter` (output only), `screen` (text, output only) or `display` (pixels, output only, 2.1). |
| `label` | optional | What is printed on the controller. |
| `midi` | one of | The message it sends: `"90 0B"` (status and number in hex), `"B0 00+B0 20"` (14-bit, MSB then LSB), `"E0"` (pitch bend), `"A0 24"` (poly aftertouch of note 24) or `"D0"` (channel pressure). A Note On control's release is its Note Off (or Note On with velocity 0). |
| `hid` | one of | Where it sits in a HID input report: `report`, `byte`, and `bit` (one bit) or `bits` (a value). |
| `release` | optional | The release message, when it isn't the Note Off of `midi`. |
| `encoding` | optional | For encoders and jogs: `absolute` (default), `rel64` (64 = still, 65 = one step right), `twos` (1 right, 127 left) or `signbit` (1 right, 65 left). |
| `light` | optional | `midi` or `hid` to send; `type` `single` (on/off), `dimmable` (0-127), `palette` (a colour from `palette`) or `rgb`; `color_notes` when the colour is picked by note (note + colour value), not velocity; for `rgb`, `message`: the message that sets the colour, hex bytes with `{r}`, `{g}`, `{b}` (each 0-127). |
| `deck` | optional | The deck position, for controls named by side. |
| `text`, `fields`, `targets`, `length` | optional | For a `screen`: the message that writes text, as hex bytes with `{field}`, `{text}` and optionally `{target}` (`"F0 00 20 29 02 15 06 {target} {field} {text} F7"`); the fields by name and their byte (`{ "title": 0, "value": 1 }`); the targets (`flash`, shown for a moment, and `resting`) and their byte in hex; and the most characters a field shows; `show`, a message sent after a target's text changes, to show it (hex bytes and optionally `{target}`). Text is ASCII; anything else is sent as `?`. |
| `width`, `height`, `pixels`, `frame` | optional | 2.1. For a `display`: its size in pixels; how a pixel is sent (`rgb565` and `bgr565` low byte first, `rgb565be` and `bgr565be` high byte first, `rgb888`, or `mono`, eight pixels a byte, leftmost in the top bit); and `frame`, how a picture gets there: `via` `usb` (a bulk `endpoint` in hex on `interface`, of the device's own USB ids or `usb` `"vendor:product"`) or `hid` (output `report` of `chunk` bytes after its id); `header` and `footer`, hex bytes around each picture, the header with `{x}`, `{y}`, `{w}`, `{h}` (two bytes each, high first) for the area sent; `partial: true` when the display takes part of a picture (only what changed is sent); `line_bytes`, a padded line's length; `xor`, bytes the picture is XORed with, repeating. |
| `of`, `mode` | optional | For a message the control sends in one of the controller's own modes (its SHIFT, a pad mode, deck 3 on a deck switch): the plain control's name and the mode's name. Such a message is a control of its own, named after the plain one with the mode added: `deck1.loop.in.shift` with `"of": "deck1.loop.in", "mode": "SHIFT"`. Editors draw it on the plain control. |

## Mappings

```json
{
  "format": "opendj-mapping",
  "version": 2,
  "name": "DDJ-FLX4 with roll pads",
  "author": "A DJ",
  "licence": "GPL-2.0-or-later",
  "device": "Pioneer DDJ-FLX4",
  "modifiers": {
    "shift": { "type": "hold", "control": "shift" },
    "padmode": { "type": "cycle", "states": ["hotcues", "rolls"], "next": "deck1.padmode" }
  },
  "rows": [
    { "control": "deck1.play", "bind": "[Channel1],play" },
    { "control": "deck1.play", "if": "shift", "script": "deck 1 goto_start" },
    { "control": "deck1.pad1", "if": "padmode == hotcues", "script": "deck 1 hot_cue 1" },
    { "control": "deck1.pad1", "if": "padmode == rolls", "bind": "[Channel1],beatlooproll_0.25_activate" }
  ],
  "lights": [
    { "control": "deck1.play", "bind": "[Channel1],play_indicator" },
    { "control": "deck1.pad1", "if": "padmode == hotcues", "script": "deck 1 hot_cue 1 ? color 'cue' : off" }
  ]
}
```

| Field | | What it is |
| --- | --- | --- |
| `name` | required | Shown in the app's mapping list. |
| `author`, `description` | optional | Free text. |
| `licence` | optional | An SPDX expression. Mappings shared in openDJ's directory are `GPL-2.0-or-later`. |
| `device` | optional | The device file's `name` or file name. Without it rows and lights use `midi`. |
| `controller` | optional | Version 1's block (`name`, `ports`, `layout`, `category`), for mappings with no device file. `hid` lists the USB HID devices an all-script HID mapping runs on: `usb` (`vendor:product`, lower-case hex), optional `usage_page` and `usage` (hex), `interface` (a number) and `keys: "midi"` (a keyboard whose keys come in over its own MIDI port). A mapping with `hid` is an HID mapping. |
| `category` | optional | As in the device file, when the mapping uses the controller differently (a keyboard used as a DJ controller). |
| `based_on` | optional | Another mapping this one changes (see [Overrides](#overrides)). |
| `imported` | optional | `app`, `file`, `date`: where the mapping came from. |
| `tested_with` | optional | `app`, `app_version`, `firmware`. |
| `scripts` | optional | JavaScript files run with the Mixxx controller script API: `[{ "file", "prefix" }]`. |
| `on_connect`, `on_disconnect` | optional | Set-up messages as in device files, for a layout this mapping picks: sent after the device file's on connect, and before them on disconnect. An override's replace the base's. |
| `clock` | optional | 2.1. As in device files; `false` turns off clock its device file asks for. An override's replaces the base's. |
| `settings` | optional | Options the DJ can change: `options` (as Mixxx's `<settings>`) and `values`. |
| `decks`, `deck_order` | optional | As in version 1: two- or four-deck use, and the deck at each position. |
| `modifiers` | optional | Named modifiers (below). |
| `layers` | optional | Named conditions (below). |
| `rows` | optional | What controls do. |
| `lights` | optional | What lights show. |
| `sources` | optional | Only in a shared file: file name → text, for scripts and for `based_on` or `device` files the reader may not have. |

## Modifiers

A modifier is a named value that controls set and conditions read. Each has a
`type`:

| Type | Set by | Value | Example |
| --- | --- | --- | --- |
| `hold` | `control` | 1 while held, else 0 | SHIFT |
| `toggle` | `control` | each press switches 0 and 1 | a pad lock |
| `latch` | `control` | 1 while held; a double press keeps it at 1 until the next press | SHIFT lock |
| `cycle` | `next`, `prev` | one of `states`, stepping (and wrapping unless `wrap` is false) | pad mode: hot cues → loops → rolls |
| `radio` | `controls` | `states[i]` when `controls[i]` is pressed | FX unit 1 or 2 |
| `timed` | `control` | 1 for `for` after a press (`"500 ms"`, `"2 bars"`) | a two-bar FX throw |
| `chord` | `controls` | 1 while all of them are held | SHIFT + SYNC |
| `value` | scripts only | any number | version 1 variables |

Other fields: `default` (the starting value), `saved` (kept across restarts),
`label` (shown in editors), and `consumes` (default `true`, except for
`chord`: the modifier's own controls do nothing else; `false` lets rows on
those controls act too). A
modifier may give `midi` instead of `control` in a mapping with no device
file.

A modifier's value can be used in a script line as `{name}`: with the
`deck_left` cycle modifier on `[1, 3]`, `deck {deck_left} play` plays deck 1 or
3.

## Conditions

Rows, lights and layers take a condition in `if`.

- Terms: a modifier or layer name (true while its value is above 0),
  `name == value`, `name != value`, `name > n`, `name < n`. A value is a number
  or one of a cycle or radio modifier's `states`.
- App state: the words below, and any app control written `[Group],key`
  (true while above 0, or compared like a modifier).
- Joined with `&` (and), `|` (or), `!` (not) and brackets.

| App-state word | True while |
| --- | --- |
| `deckN.playing` | deck N plays |
| `deckN.loaded` | deck N has a track |
| `deckN.loop` | deck N's loop is on |
| `deckN.sync` | deck N follows the tempo |
| `deckN.master` | deck N leads the tempo |
| `deckN.slip` | slip is on |
| `deckN.keylock` | key lock is on |
| `deckN.instrument` | deck N plays an instrument, not a track |
| `layout == name` | the app's layout is `name` (`two_deck`, `four_deck`, `jam`, `prep` …) |
| `browse.target == name` | this controller browses `library`, `instrument` or `focus` |

An app that doesn't know a word SHALL treat it as false and SHOULD list it in
its import report. Apps SHOULD publish which words they support.

**Which row acts.** When a control is used, every row for that control and
that `when` whose condition holds is a candidate; the one whose condition has
the most terms acts (`shift & padmode == loops` wins over `padmode == loops`,
which wins over a row with no `if`). On a tie, the row listed last acts,
except that rows with no `if` all act when none with an `if` does (as the
bindings of a Mixxx mapping on one message all act). Lights follow the same
rule.

## Layers

`layers` names conditions so rows can share them, and a layer may build on
another:

```json
"layers": {
  "loops": "padmode == loops",
  "loops_shift": "loops & shift"
}
```

A row with `"if": "loops_shift"` counts the terms of the whole expansion
(three here).

## Rows

A row says what one control does, on one condition.

| Field | | What it is |
| --- | --- | --- |
| `control` or `midi` | required | The control: a device file name, or a MIDI message. |
| `if` | optional | A condition. |
| `when` | optional | `press` (default; for a fader or knob, every move), `release`, `long` (held 500 ms), `tap` (let go before 500 ms) or `double` (two presses within 300 ms). |
| `bind` | one of | An app control, `"[Channel1],play"`, with `options` as Mixxx's (`button`, `switch`, `invert`, `soft-takeover`, `rot64`, `diff` …). |
| `js` | one of | A script function, `"PioneerDDJFLX4.jog"`, called with `group` (`"[Channel1]"`). |
| `script` | one of | An openDJscript line, `"deck 1 loop 4"`; in 2.1, `wait 200 ms` (or `1 beat`, `1 bar`) between `&`-chained actions runs the rest later. On a button that sends control changes, `"options": ["button"]` makes it act on presses, not on every value. |
| `takeover` | optional | For faders and knobs: `jump` (default), `pickup` or `scale`. |
| `range` | optional | `[low, high]`, 0 to 1: the part of the app control's range the hardware covers. |
| `smooth` | optional | For faders and knobs: how much moves are smoothed, 0 to 0.9. |
| `speed` | optional | For encoders: steps are multiplied by this; 0 for as sent. |
| `fine` | optional | For encoders: a condition (`"shift"`); while it holds, moves are a tenth as big. |
| `steps` | optional | For an encoder row with `script`: the line gets the clicks, not a position. |
| `accel` | optional | 2.1. For encoders, 0 to 1: the faster it turns, the more each click counts (up to 1 + 7 × `accel` times). 0 or absent: as sent. |
| `curve` | optional | 2.1. For faders and knobs: `linear` (default), `log` (more movement low down), `exp`, or a power (`log` is 0.5, `exp` 2), applied to the hardware's 0 to 1 before `range`. |
| `repeat` | optional | 2.1. For a press row: it acts again this often while the control is held (`"80 ms"`, `"1 beat"`), after `repeat_delay` (default `"400 ms"`). |
| `velocity` | optional | 2.1. On a pad or key: the press hands how hard it was hit, 0 to 1, to the bound control (a sample's level) or as `{velocity}` to the script, instead of 1; letting go leaves the control where it is. |
| `by_position` | optional | The row's deck follows `deck_order`. |
| `off` | optional | The row is kept but does nothing (imports use it for actions the app can't do). |
| `remove` | optional | In an override: take this control's rows on this `if` and `when` away. |
| `name`, `original`, `note`, `description` | optional | Names and notes from the app it came from. |

## Lights

| Field | | What it is |
| --- | --- | --- |
| `control` or `midi` | required | The light: a device file control (its `light`), or the message to send. |
| `if` | optional | A condition; a light whose rows' conditions don't hold is off. |
| `bind` + `min`, `max`, `on_value`, `off_value` | one of | On while the app control is between `min` and `max`. |
| `js` | one of | Lights driven by scripts (listed for editors). |
| `script` | one of | An openDJscript line ending in `on`, `off`, `blink <ms> '<colour>'` (or, 2.1, `blink 1 beat`, `blink 0.5 bar`: in time with the deck the line names, or the master deck; at the deck's tempo while it's paused), `color '<colour>'` (from the control's palette, or `cue` for the hot cue's colour), `dim`, or a number 0-127. |
| `colors`, `color_notes` | optional | For mappings with no device file: the colour table and whether colours go by note. |
| `text` | one of | On a `screen` control: `"touched"`, the name and value of the knob, fader or encoder moved last (the app's name for the parameter, else one from its address; its value text, else a percent), on the `flash` target for `hold_ms` (1500); or fixed words. With `pickup`, while a knob or fader hasn't caught its parameter, the value reads `Raise to 64%` or `Lower to 12%`. `resting`: words for the `resting` target once touched text has gone. A screen with one field shows name and value together. |
| `draw` | one of | 2.1. On a `display` control: what the app draws there. `deck` (title, artist, BPM, key, time left, cover and the waveform overview with cues), `jog` (the turning platter with its position), `waveform` (the scrolling waveform round the play head), `fx` (an effect unit's three effects and mix), `macros` (an instrument's macro page: names, values, page colour) or `browser` (what the library has selected). `deck`: which deck, effect unit or instrument, from 1 (default 1). `fps`: most pictures a second (default 30). With `if`, the screen goes dark while the condition doesn't hold. The look is the app's own. |
| `show`, `color` | optional | `show: "value"` with `bind`: the light shows the control's value, as brightness (value² on `rgb` lights, so low values stay dim; the value on `dimmable` ones) or, on `single` lights, on above half way. `color`: `#RRGGBB`, `page` (the colour of the macro page the bound instrument shows, `rgb` lights) or a colour of the light's palette. |

## Macro knobs

`[InstrumentN],macro1` to `macro8` are the eight knobs of the page of macros
the instrument deck shows (`[InstrumentN],knob_page`, from 0); `macro9` to
`macro16` are the next page's, up to `macro32`: `macroK` is
`parameter{page×8+K}`. They move when the page changes, and so do lights bound
to them (`color: page` is the colour of the page the parameter is on); screens
name them by the parameter they turn now.

## Overrides

A mapping with `based_on` holds only changes to another mapping. A reader
loads the base first (and its own base, if it has one), then:

- A row replaces the base's rows for the same `control` (or `midi`), `if` and
  `when`. Any other row is added.
- A row with `remove` deletes the base's rows for that `control`, `if` and
  `when`.
- An `off` row replaces nothing, so an import can't make a working control go
  dead.
- Modifiers, layers and settings with the same name replace the base's.
- Lights merge like rows.

Because rows are matched by control name, an override still fits when the base
mapping is updated, as long as the control names stay.

## Older files

A reader of version 2 SHALL also read:

- **Version 1** `.opendj-mapping`: `layer` becomes `if` (`"m1=2 & m2=0"` becomes
  `"m1 == 2 & m2 == 0"`), `variables` become modifiers of type `value`, and
  `based_on` keeps its meaning. Rows keep `midi`.
- **Mixxx** `.midi.xml` and `.hid.xml`: each `<control>` becomes a row with `midi`, `bind` and
  `options` (or `js` for `<Script-Binding/>`), each `<output>` a light with
  `bind`, `min`, `max`, `on_value` and `off_value`; `<info>`, `<settings>` and
  `<scriptfiles>` become `controller`, `settings` and `scripts`, and
  `<devices><product>` becomes `controller.hid`. Nothing is lost.

Going back, a writer of Mixxx files can write every row with `bind` or `js`
and every light with `bind`; other rows SHALL be listed in a report.

## Conformance

- A **reader** SHALL validate files against the schemas, refuse unknown
  versions, read version 1 and Mixxx files as above, and apply overrides.
- A **player** (an app running mappings) SHALL support every modifier type,
  `when` value and condition operator, and the app-state words it lists.
- An **editor** SHALL keep fields it doesn't know.

openDJ's reference reader is the `opendj-mapping` crate (MIT OR Apache-2.0),
and `opendj mapping validate` checks a file from the command line.

## Changes

| Version | Date | What changed |
| --- | --- | --- |
| 2.1 | 2026-12-15 | Published. Files keep `"version": 2`; a 2.0 app ignores the new fields, and writing a version 1 file reports them as left out. |
| 2.1 | 2026-12-15 | Pixel screens: `display` controls in device files (size, pixel format, how a picture is sent) and lights with `draw` (`deck`, `jog`, `waveform`, `fx`, `macros`, `browser`). |
| 2.1 | 2026-12-15 | `clock` in device files and mappings: controllers that ask get the app's MIDI clock. |
| 2.1 | 2026-12-15 | Lights blink on the beat (`blink 1 beat`, `blink 1 bar`); openDJscript `wait 200 ms` / `wait 1 beat` between chained actions. |
| 2.1 | 2026-12-15 | Rows: `repeat`, `repeat_delay`, `accel`, `curve`, `velocity`; `pressure` controls and aftertouch messages (`"A0 24"`, `"D0"`). |
| 2.0 | 2026-12-12 | Published as a standard: every mapping bundled with openDJ uses it. |
| 2.0 draft | 2026-12-12 | A device control's `encoding` (`rel64`, `twos`, `signbit`) sets how its encoder rows read clicks; screens' `show` message; `"options": ["button"]` on script rows. |
| 2.0 draft | 2026-12-12 | `[InstrumentN],macro1..32` follow the instrument's macro page; lights with `show: value` and `color` (`page`); rgb light `message`; rows with `fine`. |
| 2.0 draft | 2026-12-12 | Screen controls (`text`, `fields`, `targets`, `length`) and lights with `text`: the parameter touched, pickup hints, fixed words. |
| 2.0 draft | 2026-12-12 | `on_connect` and `on_disconnect` set-up messages in device files and mappings. |
| 2.0 draft | 2026-12-12 | `controller.hid` names the USB HID devices of an HID mapping, so Mixxx `.hid.xml` files move to version 2. |
| 2.0 draft | 2026-12-09 | Rows with no `if` on one control all act, so Mixxx mappings with two bindings on a message read the same. |
| 2.0 draft | 2026-12-05 | Device files, control names, typed modifiers, conditions with app state, layers, overrides by control name. |
| 1 | 2026-10-29 | openDJ's first format (MIDI messages, variable layers, script rows and lights). |

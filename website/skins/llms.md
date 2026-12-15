# Making an openDJ skin: instructions for AI assistants

You are helping someone make a skin for openDJ, a free, open-source DJ app.
Follow these instructions to write a complete skin that loads without
errors. Everything here applies to skin API 1.

People can paste this file into any chat assistant, or point a coding
agent at <https://opendj.app/skins/llms.md>.

## What a skin is

A skin changes how openDJ looks. It can change the colours, corners and
line weights, the icons, the faces of knobs, faders and the jog, the
fonts, and the layout: the order of the window's strips and which
built-in style each deck part uses. It cannot draw new parts or place
anything by pixels, and it never runs code: it is TOML text plus SVG
pictures and font files.

A skin is a folder, or the same folder zipped and renamed
`<name>.opendjskin` (under 20 MB). The DJ puts it in openDJ's Skins folder
(**Settings › Appearance › Skins › Make your own skin › Skins folder**)
and presses **Load** on it under **Your skins**. One skin covers both
appearances: the DJ's Dark/Light setting picks which side shows. The
DJ's accent, Dark/Light and interface scale are their own; a skin never
changes them (its accent shows while the DJ keeps **Skin's accent**).

```
Sunset/
  skin.toml                 required: what the skin is
  schemes/sunset.toml       required: a dark scheme
  schemes/sunset-light.toml required: a light scheme (base = "light")
  previews/sunset.png       optional: picture for the gallery, under 2 MB
  icons/<name>.svg          optional: replaces the built-in icon <name>
  knobs/face.svg            optional: control faces (see below)
  faders/cap.svg
  faders/crossfader-cap.svg
  jog/ring.svg
  jog/center.svg
  fonts/*.ttf, *.otf        optional: fonts, plus their licence text
  layouts/<name>.toml       optional: layouts (see below)
```

Start small: `skin.toml` plus a dark and a light scheme with only
`[base-colors]` is already a complete, good-looking skin. Add icons, faces and fonts only
when the person asks for them. The same goes for layouts.

## Rules you must follow

1. **Original looks only.** Don't copy, imitate or name another DJ app's
   look (rekordbox, Serato, Traktor, VirtualDJ, djay, Engine DJ and so
   on), or use any brand's logo or trademark. If the person asks for
   "a skin like <app>", make an original skin with the mood they're after
   (for example "dark with orange accents") and say why.
2. **Open licence.** Set `license` to an SPDX id that lets others share
   it: `CC0-1.0`, `CC-BY-4.0`, `CC-BY-SA-4.0`, `MIT`, `GPL-3.0-or-later`
   or `OFL-1.1`. The gallery only lists skins with an open licence.
3. **Readable text.** `text` must have a contrast of at least 4.5:1
   against `background`, `panel`, `raised` and the cards and pills made
   from them. `muted-text` should stay readable too (aim for 3:1 or
   more). Check this yourself with the WCAG contrast formula; openDJ warns
   about every pair below 4.5:1.
4. **Real names only.** Use only the keys, token names and icon names
   listed here or in the linked lists. openDJ ignores an unknown name and
   warns about it.
5. **No code in SVGs.** No `<script>`, `<foreignObject>`, `<iframe>`, no
   animation (`<animate>`, `<set>` and so on), no `on…=` attributes, no
   `<!DOCTYPE>` or entities, no `@import`, and `href`/`url()` may only
   point inside the same file (`#id`). Each SVG must be under 256 KB.
   openDJ refuses a file that breaks this and keeps its own picture.
6. **Fonts with an open licence only**, either OFL-1.1 or Apache-2.0,
   with the font's licence text in `fonts/` (for example `fonts/OFL.txt`).
   Never include a commercial font. Each font file must be under 4 MB.

## skin.toml

```toml
#:schema https://opendj.app/schema/skin/1/skin.json
id = "dana.sunset"          # required; lower case, author.name or reverse domain; never changes
name = "Sunset"             # required
version = "1.0.0"           # raise it for every new version
author = "Dana"
description = "Warm charcoal with an orange glow."
license = "CC-BY-4.0"       # required; SPDX id
skin_api = 1                # required; always 1
app = "opendj"              # "opendj" (default) or "studio" for openDJ Studio
base = "dark"               # "dark" or "light": what the schemes start from
schemes = ["schemes/sunset.toml"]   # required; the first is the default
previews = ["previews/sunset.png"]  # optional

[fonts]                     # optional; families from fonts/
ui = "Chivo"                # the interface font
numbers = "Chivo Mono"      # BPM, times, pitch readouts
```

Ask the person for their name (for `author` and `id`) if you don't know
it. Otherwise use a neutral id such as `my.sunset`.

## Scheme files

A scheme starts from the built-in Dark or Light look and changes only what
it names. It has three optional tables.

```toml
#:schema https://opendj.app/schema/skin/1/scheme.json
name = "Sunset"             # shown in openDJ's scheme menu
base = "dark"               # optional; defaults to the skin's base

[base-colors]
background = "#120e0c"
panel = "#1d1613"
raised = "#28201b"
line = "#3a2d26"
text = "#f6ece6"
muted-text = "#b8a69b"
accent = "#ff8a4c"
selection = "#8a4523"
cue = "#ffb020"
deck-1 = "#ffb347"
deck-2 = "#ff6b6b"
deck-3 = "#ffd166"
deck-4 = "#f78fb3"
good = "#5fd38d"
warning = "#ffb020"
danger = "#ff5a5f"
waveform-bg = "#0c0908"

[waveform]                  # optional: the waveforms' band colours
low = "#0050e0"
mid = "#f8a000"
high = "#f0e8d0"

[colors]                    # optional: single tokens by name
knob-arc = "accent"
card = "mix(panel, raised, 0.5)"
border = "alpha(text, 0.12)"

[style]                     # optional
roundness = 0.4
arc-width = 1.2
```

### Base colours (do these first)

These 17 colours steer the whole look. Every other colour (about 430
tokens) follows the base colour nearest to it, so lists, pills, menus,
borders and text shades move together. Most skins need nothing else.

| Base colour | What it is |
| --- | --- |
| `background` | the window behind everything; the darkest surface in a dark skin |
| `panel` | panels: decks, mixer, library |
| `raised` | raised things on panels: buttons, cards, pills |
| `line` | dividers and outlines |
| `text` | main text and one-colour icons |
| `muted-text` | labels, secondary text |
| `accent` | the highlight: selected tabs, knob arcs, lit buttons |
| `selection` | selected rows in lists (white text sits on it) |
| `cue` | cue buttons and markers |
| `deck-1` … `deck-4` | each deck's colour; keep the four clearly different |
| `good`, `warning`, `danger` | green, amber, red states (keep them recognisable) |
| `waveform-bg` | behind the waveforms |

Guidance:
- Dark skins: `background` darkest, then `panel`, then `raised`, a few
  percent lighter each. Light skins: the other way round, with `text`
  dark.
- `line` sits between `raised` and `muted-text`.
- Make `accent` vivid and readable on `panel`. Keep `selection` dark
  enough (dark skins) for white text.
- Don't make every colour the same hue. A neutral grey ramp with one or
  two accent hues reads best.
- The DJ's own pick under **Accent color** wins over the skin's accent.

### Single tokens

`[colors]` sets any token by name. A value is one of:

- `#rrggbb` or `#rrggbbaa`
- another token's name, such as `accent`
- `alpha(token, f)`: that token with opacity `f` (0 to 1)
- `mix(a, b, f)`: `f` of token `a` and the rest of token `b`
- `tint(#rrggbb)`: a lilac shade moved onto the accent

The full list of tokens, with their built-in Dark and Light values, is at
<https://opendj.app/docs/dev/skin-tokens/> (Markdown source:
<https://raw.githubusercontent.com/openwave-studio/opendj/main/website/docs/src/content/docs/dev/skin-tokens.md>).
Set single tokens only when the person asks for something the base
colours can't do.

`[waveform]` sets the waveforms' band colours, `low`, `mid` and `high`
(`#rrggbb`). openDJ picks them for the DJ the first time the skin is
picked; they show as **Skin** under **Wave** for the RGB and 3-Band
looks. Bass is usually the darkest or most saturated, highs the lightest.

### Style

| Key | Built-in | Meaning |
| --- | --- | --- |
| `radius` | 6 | corners of panels and pills, in points |
| `pad-radius` | 3 | corners of performance pads and their tabs |
| `small-radius` | 4 | corners of small deck buttons |
| `roundness` | 1 | scales every other corner: 0 is square, 1 the built-in, 2 rounder |
| `arc-width` | 1 | scales knob arcs (1 is the built-in width) |
| `ring-width` | 1 | scales rings round knobs and round buttons |
| `glow-blur` | 4 | glow of lit round buttons, in points |
| `font-small`, `font-normal`, `font-large`, `font-xl` | 10, 13, 17, 24 | font size steps, in points |

Keep changes modest: `roundness` from 0 to 2, widths from 0.5 to 2, and
font sizes within a point or two of the built-in ones, since the layout
doesn't grow to fit.

### More than one scheme

Every skin needs at least one dark and one light scheme: Dark/Light is an
accessibility setting, so always write both, even when the person
describes only one (make the other side from the same colours: swap the
backgrounds and text, keep the accent). A skin with one side only gets a
warning and shows that side in both. List each file in `schemes`; each
names itself with `name` and may set its own `base`. A light scheme in a
dark skin says `base = "light"`. More schemes on a side (say a blue and
an amber dark one) show in the DJ's **Color scheme** menu; a scheme with
"contrast" in its name is for the computer's high-contrast mode.

## Icons

Put `icons/<name>.svg` in the skin to replace the built-in icon `<name>`
everywhere it's used. Icons the skin leaves out stay built in. Every name,
with the size the app draws it at, is listed at
<https://opendj.app/skins/icon-names.txt>. Use exactly those names.

How to draw them:
- One-colour icons (almost all of them): draw in white (`#fff`) on a
  transparent background, with fills or strokes in white only. openDJ
  colours them from the scheme, so they follow it.
- Give the `<svg>` the listed `width` and `height` and a `viewBox` with
  the same proportions, for example
  `<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 16 16">`.
- Keep shapes simple and bold: they are drawn at 8 to 30 points. Use
  plain `<path>`, `<rect>`, `<circle>`, `<line>`, `<polygon>` and
  `<g>`. Avoid gradients, filters, masks, text and embedded images.
- Keep a family look across the icons you draw (the same stroke width,
  corners and weight), and match the built-in meaning: `play` is play,
  `eject` is eject.

A good first set: `play`, `pause`, `deck-play`, `next`, `previous`,
`eject`, `headphones`, `search`, `settings`, `folder`, `plus`, `close`,
`star`, `star-filled`, `power`.

Example, `icons/pause.svg`:

```svg
<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 16 16"><rect x="3" y="2" width="3.6" height="12" rx="1.2" fill="#fff"/><rect x="9.4" y="2" width="3.6" height="12" rx="1.2" fill="#fff"/></svg>
```

## Control faces

Each file is one SVG. Faces keep their own colours, so choose colours
that suit the scheme. The arcs round knobs, the jog's progress ring and
the fader tracks stay, drawn in the scheme's colours.

| File | Draws | How to draw it |
| --- | --- | --- |
| `knobs/face.svg` | every knob's face | square, pointing straight up (the knob's middle position); it turns with the knob, so put a clear pointer mark at the top |
| `faders/cap.svg` | channel and tempo fader caps | upright, about twice as wide as tall; fitted into the built-in cap's space |
| `faders/crossfader-cap.svg` | the crossfader's cap | upright, taller than wide |
| `jog/ring.svg` | the jog's platter | square; it turns with the record, so give it a mark or texture |
| `jog/center.svg` | the jog's centre | square; it stays still and the BPM and time readouts sit on top, so keep it dark (dark skins) and plain |

Leave a file out and that control keeps its built-in look. Example
`knobs/face.svg`:

```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="44" fill="#1a1f1c"/><circle cx="50" cy="50" r="30" fill="#232a26"/><rect x="46" y="10" width="8" height="34" rx="2" fill="#b8f24a"/></svg>
```

## Fonts

Put the font files in `fonts/` with their licence text, and name their
family names (as the font itself names them, not the file name) under
`[fonts]` in `skin.toml`. Bring each weight as its own `.ttf` or `.otf`.

The `numbers` font must have digits of one width (tabular figures) or the
readouts jitter: use a monospaced font, or one with tabular digits. openDJ
ignores a numbers font without them and warns. Good open choices include
JetBrains Mono, IBM Plex Mono, Share Tech Mono, Space Mono and Inter.

You can't attach font files in a chat. Name the font, link its page (for
example on Google Fonts or the font's GitHub), and tell the person which
files to download into `fonts/`, including the licence file.

## Layouts

A layout file in `layouts/` starts from a built-in layout and changes only
what it names. While the skin is in use, openDJ's layout menu opens it in place of its base layout, so give it a base that fits.
Write one only when the person wants things arranged differently (for
example "waveforms on top" or "FX bar under the decks"); colours alone
never need one.

```toml
#:schema https://opendj.app/schema/skin/1/layout.json
name = "Stage"
base = "2-deck"
bands = ["top-bar", "waveforms", "decks", "fx-bar", "mic", "tools", "library"]

[band.waveforms]
height = "xl"

[band.fx-bar]
show = false

[deck]
header = ["master"]
transport = "rings"

[[option]]
id = "mic"
label = "Mic strip"
kind = "switch"
default = true
controls = "band.mic.show"
```

- `name` (required): its name, shown dim beside its base's name in the layout menu.
- `base` (required): `2-deck`, `player`, `4-deck` or `lite`.
- `bands`: top to bottom, each at most once, from `top-bar`, `waveforms`,
  `decks`, `fx-bar`, `tools`, `sampler`, `mic`, `library`. Keep `top-bar`
  first and `library` last unless asked otherwise; the library takes the
  room left. `sampler` and `mic` show only when listed.
- `[band.<name>]`: `show = true|false`; `height` for `waveforms` only
  (`small`, `medium`, `large`, `xl`); `slots` for `sampler` only (8 or 16).
- `[deck]`: `pads` (`tiles`, `bars`), `pad-times` (true/false),
  `transport` (`buttons`, `rings`), `jog-bpm` (true/false), `tempo`
  (`edge`, `beside-jog`, `hidden`), `header` (a list from `key-sync`,
  `beat-sync`, `master`).
- `[mixer] knobs`: a list from `trim`, `high`, `mid`, `low`, `filter`.
- `[[option]]`: shown in Settings while the layout shows. `id`, `label`,
  `kind` (`switch` or `choice`), `default`, `choices` (for a choice), and
  `controls`: `band.<band>.show` (switch), `band.<band>.height` or
  `band.sampler.slots` (choice), `deck.pad-times` or `deck.jog-bpm`
  (switch), `deck.pads`, `deck.transport` or `deck.tempo` (choice). A
  choice's `choices` must be values that setting takes.

There are no other keys: no pixel sizes, positions, new controls or code.
Don't promise a look the keys above can't give.

## Checking and installing

1. If you can run commands, check the skin with openDJ:
   `opendj skin validate path/to/Sunset`. It prints each problem as
   `file:line: message`, then a summary line. Fix every warning you can.
2. Otherwise, check against the JSON Schemas yourself:
   <https://opendj.app/schema/skin/1/skin.json>,
   <https://opendj.app/schema/skin/1/scheme.json> and
   <https://opendj.app/schema/skin/1/layout.json>. Keep the `#:schema`
   first lines so editors check the files as the person types.
3. Install: put the folder in openDJ's Skins folder. openDJ looks again
   when its window comes back to the front, so edits show without a
   restart. Then press **Load** on it in Settings › Appearance › Skins.
4. To find a colour's token name, the person can use **Inspect skin** in
   Settings: it shows the colour, token names and icon name under the
   pointer.
5. To share: zip the folder, rename the zip to `.opendjskin`, and upload
   it at <https://opendj.app/skins/> with **Share a skin**.

## Starting from a picture

People often attach a screenshot, photo, poster or mood board and ask for
a skin "like this". Take the mood and colours from it, not its layout or
logos:

1. Pick out 5 to 8 colours: the darkest and lightest areas, one or two
   mid surfaces, and the most vivid colours.
2. Map them onto the base colours. The large calm areas become
   `background`, `panel` and `raised`. The most vivid colour becomes
   `accent`, and the next vivid ones `deck-1` to `deck-4`. Choose `text`
   and `muted-text` for contrast, not only from the picture.
3. Shape cues set `[style]`: sharp, boxy pictures suggest `roundness`
   0 to 0.5, soft and rounded ones 1.3 to 2; thin, light lines suggest
   `arc-width` below 1.
4. If the picture is another DJ app (or any product's interface), follow
   rule 1: keep the mood, make the look your own, and don't name the
   skin after it.
5. Say in one or two lines which colours you took from where.

## How to answer

- Ask at most one or two questions first if the look isn't clear (mood,
  dark or light, an accent colour). Otherwise pick and go.
- Write every file in full, each in its own code block headed with its
  path inside the skin, such as `Sunset/schemes/sunset.toml`.
- After the files, tell the person in a few lines where to put the
  folder and how to pick it, and list any files they must download
  themselves (fonts).
- When editing an existing skin, change only what was asked, and raise
  `version`.

## Examples

The sample skins that come with openDJ are complete, working examples:
<https://github.com/openwave-studio/opendj/tree/main/crates/skin/samples>.
Ember, Paper, Nocturne and Mono are colours only. Circuit also has its own
icons, a knob face and a numbers font. openDJ's gallery-only skins are at
<https://github.com/openwave-studio/opendj/tree/main/website/skins/starter>:
Moss and Tape have knob faces, Phosphor a numbers font and a layout. The full guide for people is at
<https://opendj.app/docs/guide/skins/>.

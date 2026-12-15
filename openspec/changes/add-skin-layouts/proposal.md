# Proposal

Planned for: **v0.9.8** (moved from later releases 2026-12-12, as it shipped on main). A user request, issue #1531, 2026-12-09 (bring a whole Mixxx skin's look over, not only its colours and art). Layer 4 of the skin format in add-skin-format's design; builds on add-skin-assets and grows out of add-layout-customization.

## Why

Skins can change colours, corners, icons, control faces, fonts and waveform colours, but every part of the window stays where openDJ puts it. A look that arranges the screen differently, such as an FX panel above full-width waveforms, a sampler strip under the decks, or decks with labelled sync buttons and solid pad bars, can't be made today. Mixxx and VirtualDJ skins can do this, so DJs who switch over ask for it, and it is the bulk of what a full skin port needs.

## What Changes

- **Layout files in skins.** A skin can hold `layouts/<name>.toml`. Each one starts from a built-in layout (`base = "2-deck"`, `"4-deck"`, `"lite"`, `"player"`) and changes only what it names. The layout menu keeps the built-in names: while the skin is in use, the built-in layout opens the skin's version (a Skin / Standard switch at the menu's foot shows openDJ's own instead).
- **Bands.** The window is a stack of bands, top to bottom: `top-bar`, `fx-bar`, `waveforms`, `decks`, `tools` (grid editor or Stems bar), `sampler`, `mic`, `library`. A layout sets their order, which ones show, and their height (steps or a share of the window). An FX bar or sampler strip can also be shown and hidden from the top bar.
- **Deck arrangement.** Inside the `decks` band, a layout picks where the deck's parts go and which built-in style each part uses: header buttons (for example labelled Key sync, Beat sync and Master), pads (tiles, or solid colour bars without times), transport (buttons, or rings beside the jog), the jog (BPM inside it or not), the tempo fader (at the edge, or thin beside the jog), and the mixer's knob rows. Only openDJ's own parts and their listed styles can be used.
- **Options.** A layout can declare a few typed options (switch, choice) that show in Settings › Appearance, such as "Show sampler strip".
- **Safe and checked.** Layout files are data, never code. Unknown bands, parts or styles are warnings, and the base layout fills in whatever is missing. `opendj skin validate`, the JSON Schema, the gallery and the AI skin guide cover layouts. Safe start (Shift or `--default-skin`) skips skin layouts too.
- **A sample.** An original sample skin layout arranges the screen differently from the built-in layouts.

## Capabilities

### Modified Capabilities

- `app-layout`: skin layouts (bands, deck arrangement, part styles, options)

## Out of Scope

- Custom widgets drawn by the skin (layer 5): only built-in parts and styles.
- Buttons that run openDJscript: a later step, once openDJscript is public.
- Free pixel positioning: layouts arrange bands and named slots, and sizes stay responsive.
- openDJ Studio layouts.

## Impact

- `crates/app/ui`: `main.slint` lays bands out from a model; deck, pads, transport, jog and tempo parts gain style variants behind a `LayoutStyle` global.
- `crates/skin`: layout file parsing and checks; `crates/app`: layout loading, the layout menu and Settings options.
- Docs, schema, gallery, skin-wasm and `website/skins/llms.md`.

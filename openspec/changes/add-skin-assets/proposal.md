# Proposal

Planned for: **v0.9.8** (moved from later releases 2026-12-12, as it shipped on main). A user request, issue #1457, 2026-12-07 (vector graphics for skins). Layer 3 of the skin format in add-skin-format's design; builds on add-skin-format and add-studio-skins.

## Why

Skins change colours and corner styles today, but every icon, knob, fader cap and jog is drawn the same way in every skin. A skin that wants a look of its own (thin line icons, chunky knobs, a different font for numbers) can't get there with colours alone. The add-skin-format design already reserves `icons/`, `knobs/` and `fonts/` in the package for this layer.

## What Changes

- **Named icons, built in as SVG files.** Every icon in openDJ is named and stored as an SVG file in `crates/app/ui/icons/` (most are vector paths written inside the `.slint` files today, about 210 of them). The app looks exactly the same afterwards. Icons are drawn in one colour and take their colour from the theme where they sit, so schemes keep working on them.
- **Skins replace icons by name:** `icons/<name>.svg` in a skin replaces the built-in icon of that name everywhere it appears; an icon the skin leaves out stays built in. Skin icons are drawn white and take the theme's colours, like the built-in ones.
- **Controls with faces:** a skin can give knobs a face (`knobs/face.svg`, drawn under the value arc, which stays native and follows the theme), fader and crossfader caps (`faders/cap.svg`, `faders/crossfader-cap.svg`), and the jog's centre and ring (`jog/center.svg`, `jog/ring.svg`). SVG, or PNG at twice the drawn size.
- **Fonts:** a skin can bring OFL or Apache fonts (`fonts/*.ttf`, `*.otf`) and pick them in `skin.toml` for the interface (`[fonts] ui = "…"`) and for numbers such as BPM, time and pitch (`numbers = "…"`). openDJ makes a font's digits one width for numbers, as it does for its own.
- **Safe and small:** skins still hold no programs. SVG files are read with the same SVG reader Slint uses (resvg); scripts, animation and links to anything outside the file are refused. Limits: 256 KB per SVG, 2 MB per picture or font, 20 MB per skin as today.
- **Checked:** `opendj skin validate` names unknown icon names, SVGs it can't read, pictures over the limit and fonts without an open licence. An asset that can't be read falls back to the built-in one with a warning. Inspect skin shows the icon's name under the pointer.
- **Listed:** the token reference lists every icon name with its built-in picture; the gallery shows which layers a skin uses (colours, style, icons, controls, fonts) and draws its icons in the preview.
- **A sample:** one original sample skin uses its own icon set, knob face and number font (all CC0 or OFL).

## Capabilities

### Modified Capabilities

- `app-layout`: skin assets (icons, control faces, fonts)

## Out of Scope

- openDJ Studio's icons (Studio draws few; a later step once openDJ's work).
- Brand marks, artwork, the waveforms and the instrument scope: they stay openDJ's.
- Animated icons, and layouts (layer 4) and widgets (layer 5).

## Impact

- `crates/app/ui`: inline icon paths move to SVG files behind an `Icons` global; knob, fader and jog components gain optional face images.
- `crates/skin`: asset scanning, SVG and font checks; `crates/app`: loading assets into `Icons` and registering fonts.
- Docs, schema, gallery and skin-wasm: icon names, layers used, preview icons.

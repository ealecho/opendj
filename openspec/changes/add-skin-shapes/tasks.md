# Tasks

## 1. Background pictures and logos

- [ ] 1.1 `[background]` and `[logo]` in skin.toml: parse, size limits, schema, `opendj skin validate` (contrast of text over the picture, openDJ's own logo refused)
- [ ] 1.2 Backgrounds behind the decks band (library heavily dimmed; fill, tile, center; dim, blur; see-through panels, near-solid control plates with a thin edge, solid buttons, dark overviews and waveforms)
- [ ] 1.3 Logos in empty jog centres and empty cover-art boxes (top bar, splash and About keep openDJ's); openDJ's dark gray ring mark in empty jogs by default
- [ ] 1.4 Adjust skin panel: Background and Logo sections with Use my own… (`skin_picture`, `skin_logo`)
- [ ] 1.5 Gallery: rights checkbox on upload, flag reason, previews show the picture; a sample skin with a picture and a logo

## 2. Faces follow the scheme

- [ ] 2.1 `var(--token)` colours in face SVGs, filled in per scheme; warnings for unknown tokens; Circuit's knob face uses it

## 3. Frames and button faces

- [ ] 3.1 Nine-slice frame part and `Frames` global; `frames/*.svg` for deck, mixer, FX slot, card, library, top bar and waveforms
- [ ] 3.2 Button, pill, pad, play, cue, sync and tab faces with hover, on and pressed versions

## 4. Deck canvas

- [ ] 4.1 `[deck.canvas]` in layout files: parse, check, schema
- [ ] 4.2 The deck draws placed parts on the canvas background, mirrored for right-hand decks

## 5. Sharing

- [ ] 5.1 `opendj skin validate`, skin-wasm and the gallery list frames, button faces and canvases
- [ ] 5.2 Skins guide, `website/skins/llms.md` and the Circuit sample cover shapes

## 6. Shaped window (later stage)

- [ ] 6.1 See-through window with `frames/window.svg` on macOS, behind a setting

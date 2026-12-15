# Design

## Background pictures

```toml
[background]
image = "backgrounds/blossom.jpg"     # or per scheme: [background.schemes] "sakura-night" = "..."
where = "decks"                       # decks (default) | window | library
fit = "fill"                          # fill | tile | center
dim = 0.35                            # 0-1, darkens (dark side) or lightens (light side)
blur = 0.2                            # 0-1
```

- PNG or JPG, at most 3840×2160 and 8 MB each; the skin's 20 MB limit still holds. Decoded once on load and scaled once per window size, so playback costs nothing.
- The picture sits behind the decks band by default (decks, mixer, FX bar). Over it only `background` and `panel` draw see-through (default opacity 0.4); buttons, pills, pads and other `raised` fills stay solid so their labels read. Text drawn straight on the picture gets a soft shadow.
- Control plates: the pad block, the transport row, the mixer and each FX slot sit on a plate of `panel` at 90% with a 1 px edge in `line` (or the deck colour at 30%) and the usual corner radius. The picture shows in the deck header, around the jog and in the gaps between plates. A skin can't turn plates off; the DJ's Dim slider still applies to the gaps.
- The deck overviews and the big waveforms always keep their solid background (at most a 10% tint), whatever the skin says.
- In the library the picture is dimmed hard: at least 0.85 dim, so rows read as on a plain panel. `where = "window"` uses that for the library part too. Slint has no backdrop blur, so the blur is applied to the picture itself (a pre-blurred copy per size), not live.
- The contrast check samples the picture (after dim and blur) under each text role's usual places and warns, with file, when body text falls under 4.5:1. The Dim slider is the DJ's fix.
- The DJ's settings: `skin_picture` {"<skin id>": {image?, where, fit, dim, blur}}; `image` is a path on their computer, copied into the config folder so it survives the original moving. A skin without a picture can still take the DJ's own.

## Logos

```toml
[logo]
image = "logo.svg"                    # or logo-dark / logo-light per side
show = ["jog", "deck-art"]             # never the top bar, splash or About
```

- SVG (checked like icons) or PNG up to 1024 px. The top bar, the splash screen and any About screen always show openDJ's logo; skins can't change them. In the jog it fills the centre circle only while the deck is empty; in the cover box it shows only when there is no track or no art.
- The window title stays "openDJ". Gallery skins can't use openDJ's logo files as their own logo (checked by file hash) to avoid looking official.
- Without a skin logo, an empty jog centre shows openDJ's ring mark (no wordmark) in dark gray (about #4a464f to #35323a), a quiet watermark; a skin logo or the DJ's own replaces it.
- The DJ's own logo: `skin_logo` {"<skin id>": {image?, show}}.

## Gallery

- Uploading a skin with pictures or a logo asks the author to confirm they made them or have the right to share them; the flag button gets a "Not theirs to share" reason. Pictures the DJ picks for themselves are never uploaded.

## Colour by token

Face, frame and button SVGs may write a colour as `var(--<token>)` (any `Theme` token, or `deck` for the deck's own colour). When the scheme or accent changes, openDJ replaces each with the resolved colour and reloads the image. An unknown token is a warning and draws as the `text` colour. Files are filled in once per scheme change, not per frame.

## Nine slices

A frame or button file declares its unscaled border in its root element, `data-slice="12 12 12 12"` (top right bottom left, in SVG units). openDJ rasterises it at the needed scale, then draws corners at their size, stretches the edges along one axis and the middle along both. Slint's nine-slice in `@image-url` is compile-time only, so the app draws the nine pieces with `source-clip` on one runtime image.

## Canvas

```toml
[deck.canvas]
size = [600, 360]          # design units; scales to the deck's box, keeping aspect
background = "frames/deck-canvas.svg"

[[deck.canvas.place]]
part = "jog"
at = [380, 40]
size = [200, 200]

[[deck.canvas.place]]
part = "play"
at = [400, 270]
size = [70, 70]
```

Parts are named from a fixed list (`jog`, `play`, `cue`, `sync`, `tempo`, `pads`, `loop`, `header`, `overview`, `key`, `bpm`, `time`). A part placed twice is a warning; a part not placed shows in the deck's usual layout beside the canvas only if the layout asks with `fill = true`. The deck's 4-Deck and 2-Deck mirrors flip the canvas for the right-hand decks unless `mirror = false`.

## Shaped window (later stage)

The window becomes transparent and borderless, `frames/window.svg` draws its outline and the system shadow is dropped. Clicks outside the shape still land on the window (hit testing stays rectangular). macOS first; elsewhere the setting is hidden. Safe start and a setting turn it off.

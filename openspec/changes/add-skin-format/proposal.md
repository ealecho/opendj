# Proposal

Planned for: **v0.9.8** (moved from later releases 2026-12-12, as it shipped on main) (a user request, issue #921, 2026-11-20; widened from colour schemes to the skin format, 2026-12-06)

## Why

DJs coming from VirtualDJ and Mixxx expect to change how the app looks, and openDJ can't do that yet beyond Dark, Light and an accent colour. Both of those apps have community skins, and both formats show what to keep and what to avoid:

- A Mixxx skin is a folder with an XML manifest, colour schemes as named variables, XML templates, SVG art and a Qt stylesheet. It is tidy, but a skin can only place Mixxx's fixed widget types, so skins lose features the app has.
- A VirtualDJ skin is one large XML file per layout and a PNG sprite sheet drawn at one resolution. Every button runs a VDJScript action, which makes skins powerful, but colour schemes and options are string conditions repeated on every element (116 colour scheme checks in the stock Pro layout), and each layout is a full copy.

Colour scheme files were planned on their own for v1.0. If they ship in a format of their own, the later levels (icons, layouts, widgets) need a second format or a migration. Settling one skin package now, with colours and style values as its first layers, means the files DJs make for 1.0 keep working as skins grow.

## What Changes

- One skin format: a folder or a `.opendjskin` zip holding `skin.toml` (manifest) and the files it names. Skins live in `Skins/` in the openDJ data folder.
- The manifest has an id, name, version, author, licence (SPDX, required), `skin_api = 1`, `app = "opendj"` (Studio skins use the same format with `app = "studio"` and their own tokens), a base (`dark` or `light`), one or more scheme files, previews, and typed options.
- Skins override, never copy: a scheme file starts from Dark or Light and names only the tokens it changes; tokens it leaves out keep the base value.
- Layer 1, colours: a scheme overrides any `Theme` colour token by name, including the accent from add-accent-color (v0.9.7). Theme colours become values Rust sets from one token table holding the Dark and Light values. Dark and Light look exactly as before.
- Layer 2, style: a scheme can change the shared controls' style values in `Theme` (corner radius, power ring width, knob arc width, pill fill, font size steps). The hard-coded corner radii in `.slint` files move onto these tokens.
- The colour literals still written in `.slint` files move onto tokens, except the few kept on purpose (the karaoke screen, the mini player's artwork overlay, brand art and fader caps).
- Settings › Layouts › Appearance lists Dark, Light, Match system and each skin found, with its schemes. **Make a copy** writes a new skin folder with every token in it and shows it in the file manager. Skins are read again when the window regains focus, so an edit shows without a restart.
- Checking: a JSON Schema for `skin.toml` and scheme files (CC0), and `opendj skin validate <path>`, which names unknown tokens and fields with their line, low-contrast text (under 4.5:1) and a missing licence. Settings shows the same warnings on the skin's row; a skin with warnings still applies.
- **Base colours:** a scheme can set about 15 base colours (background, panel, raised, line, text, muted text, accent, deck 1-4, cue, warning, good) and every other token is derived from them, the way add-accent-color derives the lilac shades; full token names stay as overrides on top. A 15-line scheme gives a complete skin.
- **Light and dark:** each scheme says its `appearance`, and a skin can ship a dark and a light scheme. Settings has preferred skins for Dark, Light, High contrast dark and High contrast light; Match system switches between them as the OS does.
- **My tweaks:** a personal override file applied over any skin, either for every skin or scoped to one, with a reset per value; Settings adds Brightness, Contrast and Tint sliders, and the accent picker becomes one of these tweaks. **Make a copy** includes the tweaks.
- **Inspect:** a mode that shows the token names and values under the pointer, with click to copy.
- **Stable names:** token names stay fixed within `skin_api` 1; a renamed token keeps its old name as an alias with a validator warning. A token reference page (name, what it colours, Dark and Light values) is generated from the token table.
- **Safe start:** holding Shift at launch, or `opendj --default-skin`, opens with Dark and sets the skin aside for that run.
- **Coverage:** a skin reaches every native window (main window, Settings, dialogs, Controller Editor, mini player), including Slint's own text fields. The phone remote pages follow only the base appearance and the accent.
- Skins hold no programs. Anything that runs code stays an add-on or a user script.
- openDJ ships two or three original sample skins. Bundled and listed skins don't copy another DJ app's look or name.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `app-layout`: Skins from files, on top of Dark, Light and Match system

## Out of Scope

- Layer 3, assets (SVG icons, knob faces, fader caps, fonts), layer 4, layouts built from parts with typed options, and layer 5, `.slint` widgets through `slint-interpreter`. `design.md` sets out how they fit the same package; each gets its own change after 1.0. Showing and hiding deck sections stays in add-layout-customization, which layer 4 later builds on.
- openDJ Studio's skin loader and token table: the format reserves `app = "studio"`, and Studio keeps its own theme until a later change.
- The skins gallery on opendj.app and Get skins in Settings (add-skin-gallery), double-click install and Export as `.opendjskin`.
- Typed skin options, layouts per deck, stackable tweak files and an in-app skin builder.
- Colour-blindness checks for deck and cue colours, and a bundled high-contrast skin.
- Waveform colours, which keep their own setting.

## Difficulty

**Large: seven PRs.** The token table and the Rust setter are mechanical and checked by screenshots (Dark and Light must not change by a pixel). Moving the last colour literals follows the light-mode sweep. Moving about 720 corner radii onto style tokens is the biggest sweep, also checked by screenshots. Base colours with derived tokens need care so Dark and Light stay pixel-identical. The loader, Settings row, tweaks, inspect, validator and schema are small to medium.

## Performance

Nothing per frame. Picking a skin sets the tokens once; reading the folder on focus costs a directory listing.

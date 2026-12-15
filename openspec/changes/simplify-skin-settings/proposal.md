# Proposal

Planned for: **v0.9.8** (moved from later releases 2026-12-12, as it shipped on main). A user request after mockups, issue #1578, 2026-12-10. Reworks the Settings side of add-skin-format and add-skin-gallery.

## Why

Settings › Appearance › Theme holds everything about skins in one long scroll: appearance, accent, four skin cards (Dark, Light, two high contrast), My tweaks, layout options, the installed list with the samples mixed in, Get skins, and the interface scale at the very bottom. Most DJs only want to browse the skins they have, get more, make small changes and be done; the tools for making skins get in their way. Picking a skin per appearance also means a dark-only skin silently does nothing in Light.

## What Changes

- **Theme tab** keeps only what every DJ sets: appearance (Dark, Light, Match system), the accent and the interface scale. A skin never changes them. The accent's first swatch is **Skin's accent** (the default): any other swatch applies over every skin.
- **One skin for both appearances.** Picking a skin uses it in Dark and in Light; the appearance picks which side shows. A skin should have a dark and a light scheme: one with only one side still loads, `opendj skin validate` and the gallery warn, and switching the appearance then keeps its one side. The sample skins get both sides.
- **Skins tab** (new, after Theme):
  - **Current skin**: a picture, the name, what it brings, and **Adjust skin**, which opens the color scheme (a skin's schemes for the side showing), brightness, contrast and tint (My tweaks for this skin) and the layout's options.
  - **Your skins**: one row per skin with a picture, name and what it brings; **Load**, and **Uninstall** for skins that didn't come with openDJ (moved to the Trash; the skin in use goes back to openDJ first). openDJ is first in the list whenever it isn't the current skin.
  - **Get more skins** opens a panel over Settings: a scrolling list of gallery skins with a big preview, chips worked out from the skin's files (Full skin, Dark + Light or one side, High contrast, Icons, Font, Knob faces, N-Deck layout), author, stars, downloads and last update, and buttons Install or Uninstall, Preview or Load, Page. Search, and Popular / New / Updated. Nothing is asked of opendj.app until it opens.
  - **Make your own skin**, folded: Copy for the samples, Make a copy, Inspect skin, high contrast schemes, Skins folder, problems found, and links to the skins guide, the AI guide and sharing.
- **Load and Install** apply the skin at once and switch to its layout: one built on the deck count in use if it has one, else its first.
- Buttons only, no text links.

## Capabilities

### Modified Capabilities

- `app-layout`: skin settings (Theme and Skins tabs, one skin for both appearances, Get more skins panel)

## Out of Scope

- Changing what skins can do (layers 1 to 4 stay as they are).
- Generating a missing side automatically.
- openDJ Studio's Skin menu.

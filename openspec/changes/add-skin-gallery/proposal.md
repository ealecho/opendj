# Proposal

Planned for: **v0.9.8** (moved from later releases 2026-12-12, as it shipped on main) (a user request after mockups modelled on Blender Extensions, issue #1427, 2026-12-06). Builds on add-skin-format and the community setup from add-mapping-directory.

## Why

Skins only spread if they are easy to find and install. Blender's extensions site shows the shape that works: a grid of themes with pictures, one page per theme with a big preview and a side panel of facts, and an in-app browser so nobody has to find a folder. opendj.app already runs the same pieces for controller mappings (GitHub sign-in, stars, reports, moderation, a validator in WebAssembly), so a skins gallery is mostly reuse.

## What Changes

- **opendj.app/skins** (under Make): a grid of skins, each card with a small openDJ preview drawn in the skin's own colours, a strip of its base colours, name, one-line description, tags (Dark, Light, High contrast, Booth/daylight, Colour-blind safe), author, stars and downloads. Search, tag chips and Sort (Most stars, Most downloaded, Newest, Recently updated).
- **A page per skin** (`opendj.app/skins/<slug>/`), laid out like a Blender extension page: name, description and author; About, What's new, Stars & comments and Version history tabs; a large preview with a Dark/Light switch for skins with both; a side panel with **Open in openDJ**, **Download .opendjskin**, **Make a copy to edit**, author, stars, version, published and updated dates, downloads, openDJ versions it works with, skin API, layers used, licence, source and Report a problem. Below the preview: the skin's base colours with their hex values, and the checks from `opendj skin validate`.
- **Previews are drawn, not uploaded:** the site renders each card and page preview from the skin's colours, so every skin is shown the same way and nothing can be faked; an author may add up to four screenshots.
- **Sharing a skin:** sign in with GitHub, upload a `.opendjskin` or a skin folder as a zip; it is checked on the server with the same validator (errors block publishing, warnings are shown) and is published straight away, since skins hold no code. Open licences only (CC0, CC BY, CC BY-SA, GPL, MIT, OFL for fonts). New versions keep stars and comments.
- **Originals only:** skins named after or copying another DJ app's look are not listed; reports and moderation use the existing queue.
- **In openDJ, Settings › Layouts › Skins:** the four appearance slots (Dark, Light, High contrast dark, High contrast light) with previews, then Installed, Get skins and My tweaks tabs, a search field and Inspect skin. Get skins lists the gallery with Get and Preview (Preview applies the skin until the window closes or another is picked); Installed offers updates when the gallery has a newer version.
- **Open in openDJ** uses an `opendj://skin/<slug>` link; openDJ downloads the skin into `Skins/`, checks it and asks before switching.

## Capabilities

### Modified Capabilities

- `app-layout`: a skins gallery on opendj.app and in Settings

## Out of Scope

- Paid skins, accounts other than GitHub, and skins for openDJ Studio (same gallery later with an `app` filter).
- Layers 3-5 content (icons, layouts, widgets); the gallery shows the layers a skin uses so it can grow with them.

## Impact

website (`website/skins/`, `website/functions/api/skins/`, a `skins` table set beside the mappings schema), the app's Settings › Layouts, and an `opendj://` link handler.

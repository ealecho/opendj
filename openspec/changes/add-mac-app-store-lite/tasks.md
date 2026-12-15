# Tasks

## 1. Build

- [x] 1.1 `lite` Cargo feature compiles out the stripped features; their menus, Settings pages and rail icons are hidden; 2-Deck layout only
- [x] 1.2 Usage stats behind a first-run consent prompt in the Lite build
- [x] 1.3 Bundled controller mappings in Lite limited to openDJ-authored files (no Mixxx mappings), with an openDJ stand-in for Mixxx's common-controller-scripts.js
- [x] 1.4 New DDJ-FLX4 mapping written from Pioneer's MIDI list
- [x] 1.5 openDJ's own standard mappings (version 2), made from the device files by `scripts/generate-lite-mappings.py`, for the DJ controllers with no mapping in Lite

## 2. Sandbox

- [x] 2.1 Music folder picked in a native open panel on first run and in Settings, kept as a security-scoped bookmark and reopened on launch
- [x] 2.1a Audio files dragged in from Finder keep a security-scoped bookmark each (unless a kept folder covers them), so they still play after a restart
- [x] 2.2 Settings, library, analysis cache and recordings in the app's container
- [x] 2.3 Native open and save panels replace AppleScript pickers
- [x] 2.4 No online lyrics lookup in Lite (LRCLIB's lyrics aren't licensed); Player layout offered beside 2-Deck
- [x] 2.5 Audio Unit plugins and a sandboxed plugin helper behind the `lite-au` feature, for test builds only (Release run with "lite_au"); off in App Store builds
- [x] 2.6 Every layout offered in Lite (4-Deck, Prep, Player beside 2-Deck) and the Session, Jam's home for live sounds: it starts on its own, with New, Open and Save in the menu
- [x] 2.7 No skin gallery in Lite (skins others share are user-generated content); skin files the DJ adds still work

## 3. Store

- [x] 3.1 Store Info.plist, App Sandbox entitlements, bundle ID `app.opendj.lite`
- [x] 3.2 Release workflow job: Apple Distribution signing, .pkg with productbuild, TestFlight upload on tags
- [x] 3.3 App-store permission in LICENSE and NOTICE with contributor consent; Slint royalty-free credit in About
- [ ] 3.4 Store listing (screenshots, description, privacy labels, review notes with demo tracks) and first submission

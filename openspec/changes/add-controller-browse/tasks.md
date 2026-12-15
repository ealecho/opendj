# Tasks

## 0. Categories

- [x] 0.1 Controller category (Keys, Pads, Assignable, Surfaces, Decks, Mixers, Standalone, Sequencers, Grooveboxes, Synths, Pedals, Wind) from the mapping's `category` attribute or a guess, with tests
- [x] 0.2 Settings › Controllers: list grouped by category; the kind is changed in the Controller Editor (Kind menu, kept per mapping in settings)
- [x] 0.3 Bundled mappings state their category

## 1. Browse actions

- [x] 1.1 `[Browse]` move, step, enter, back, column, load, load_deck, target; per-controller target (Library, Instrument, Focus) starting from the category, with tests
- [x] 1.2 Library and Jam answer the Library target with the keyboard browsing rules; `[Library]` controls become aliases
- [x] 1.3 Instrument presets answer the Instrument target: groups column, knob turns show names and load on enter, next/previous buttons load at once; `[Instrument1]` preset controls become aliases
- [x] 1.4 Focus target follows the last clicked or typed-in pane or preset picker (deck and plugin panel)

## 2. Feedback

- [x] 2.1 Cursor item and target name as controller texts; target change shown in the status line (the window's notice: "DDJ-FLX4 now browses the instrument's presets.")

## 3. Mappings and docs

- [x] 3.1 DDJ-FLX4 uses `[Browse]` (the Komplete Kontrol M32 keeps its own screen browser, which already shows names on a turn and loads on a press, and its preset buttons); controls list and catalog names
- [x] 3.2 User guide: browsing from controllers
- [x] 3.3 Check on a DDJ-FLX4 and the M32 together (both browse knobs, each its own target, at once)

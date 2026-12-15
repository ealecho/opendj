## ADDED Requirements

### Requirement: Skin layouts
A skin SHALL be able to hold layout files that start from a built-in layout and change only what they name: the order, visibility and height of the window's bands (top bar, FX bar, waveforms, decks, tools, sampler, mic, library), where a deck's parts go and which built-in style each uses, the mixer's knob rows, and a few typed options shown in Settings. While a skin is in use, the layout menu SHALL keep the built-in layouts' names and each SHALL open the skin's version of that layout where the skin has one (two or more listed under it); a Skin / Standard switch at the foot of the menu SHALL show openDJ's own layouts instead, keeping the skin's look. Anything a layout leaves out or gets wrong SHALL come from its base layout, with a warning naming the file and line. Layout files SHALL hold no code, and safe start SHALL skip them.

#### Scenario: FX bar above the waveforms
- **WHEN** a skin's layout lists `fx-bar` before `waveforms` with `show = false`, and the DJ picks that layout
- **THEN** the FX bar is hidden until the top bar's FX button shows it, above the waveforms

#### Scenario: Pads as bars
- **WHEN** a layout sets `pads = "bars"` and `pad-times = false`
- **THEN** each deck's hot cues show as solid bars in their cue colours without times, and every other deck part keeps the base layout's style

#### Scenario: A layout option
- **WHEN** the layout showing has an option `sampler` (a switch on `band.sampler.show`) and the DJ turns it off in Settings › Appearance
- **THEN** the sampler strip hides, and it stays hidden the next time that layout shows

#### Scenario: An unknown band
- **WHEN** a layout lists a band `lights` that openDJ doesn't have
- **THEN** the layout still loads without it, and `opendj skin validate` names the file and line

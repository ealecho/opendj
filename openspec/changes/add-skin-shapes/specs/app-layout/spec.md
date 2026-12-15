## ADDED Requirements

### Requirement: Skin pictures
A skin SHALL be able to bring a background picture (PNG or JPG, per scheme or for all) behind the decks by default (the library only heavily dimmed), and a logo shown in empty jog centres and empty cover boxes only; the top bar, the splash screen and any About screen SHALL always show openDJ's own logo. The picture SHALL show in the deck header, around the jog and in gaps, while pads, transport, mixer and FX slots sit on near-solid plates so controls stay easy to find; deck overviews and waveforms SHALL keep their dark background. The DJ SHALL be able to dim and blur the picture, choose where it shows and how it fits, and use a picture or logo of their own with any skin; their own files SHALL stay on their computer. The window title SHALL stay "openDJ".

#### Scenario: A blossom background
- **WHEN** a skin's `[background]` names `backgrounds/blossom.jpg`
- **THEN** the picture shows behind the decks, mixer and FX bar, the buttons and pads stay solid, the overviews and waveforms keep their dark background, the library shows it only faintly, and the Dim slider darkens the picture without changing the text

#### Scenario: The DJ's own logo on empty decks
- **WHEN** the DJ picks Use my own… under Logo and chooses a PNG, with Empty jogs on
- **THEN** an empty deck shows that logo in its jog centre, and the jog shows the playing info again once a track loads

#### Scenario: Controls stay easy to find
- **WHEN** a busy picture shows behind the decks
- **THEN** the pads, transport buttons, mixer and FX slots sit on near-solid plates with a thin edge, and only the deck header, the jog surround and the gaps between plates show the picture

#### Scenario: A picture too busy for text
- **WHEN** a skin's background makes body text fall under 4.5:1 contrast
- **THEN** `opendj skin validate` warns, naming the file, and the skin still loads

#### Scenario: Too big
- **WHEN** a background picture is larger than 3840×2160 or 8 MB
- **THEN** the skin loads without it and `opendj skin validate` says why

### Requirement: Skin shapes
A skin SHALL be able to give panels, buttons, pills and pads their own shapes with SVG frames and faces stretched in nine slices, name colours in its SVGs by token so they follow the scheme showing, and place a deck's existing controls freely on a deck canvas from a layout file. Anything a skin leaves out SHALL keep openDJ's own look. Shapes SHALL be data only (TOML and checked SVG), and safe start SHALL skip them.

#### Scenario: A knob face follows the scheme
- **WHEN** a skin's knob face fills its body with `var(--raised)` and the DJ switches from a dark scheme to the skin's light scheme
- **THEN** the knobs redraw in the light scheme's raised colour without another file

#### Scenario: A bevelled button
- **WHEN** a skin has `buttons/button.svg` and `buttons/button-on.svg` with `data-slice` borders
- **THEN** every plain button draws that art at its own size with crisp corners, switches to the "on" art while lit, and keeps its label and icon on top

#### Scenario: A canvas deck
- **WHEN** the layout showing has a `[deck.canvas]` that places `jog`, `play` and `cue` on a background image
- **THEN** each deck draws those controls at their positions, scaled to the deck, mirrored on the right-hand deck, and they work as usual

#### Scenario: An unknown part
- **WHEN** a canvas places a part `crossfader` that a deck doesn't have
- **THEN** the layout still loads without it, and `opendj skin validate` names the file and line

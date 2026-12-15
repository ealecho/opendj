## ADDED Requirements

### Requirement: Repeat while held
A press row with `repeat` SHALL act on the press, then again every `repeat` interval after `repeat_delay` (default 400 ms) while the control stays held, and stop on release.

#### Scenario: Stepping through the library
- **WHEN** a browse-down button with `"repeat": "80 ms"` is held for one second
- **THEN** the selection moves once on the press and then every 80 ms after 400 ms

### Requirement: Encoder acceleration
An encoder row with `accel` above 0 SHALL multiply its clicks by more the faster the encoder turns; with `accel` 0 or absent clicks count as sent.

#### Scenario: Fast spin
- **WHEN** an encoder row with `"accel": 0.5` is spun quickly
- **THEN** the bound value moves further per click than when turned slowly

### Requirement: Velocity and pressure
A row with `"velocity": true` SHALL hand the press's velocity (0 to 1) to its bound control or script instead of 1. Device files SHALL be able to name poly aftertouch and channel pressure messages as `pressure` controls, which rows bind like knobs.

#### Scenario: Soft pad hit
- **WHEN** a sampler pad row with `"velocity": true` is hit at velocity 64
- **THEN** the sample plays at about half its level

### Requirement: Beat-synced blink
A light script ending in `blink <n> beat` or `blink <n> bar` SHALL blink in time with the light's deck, or the master deck when the light has none.

#### Scenario: Play button on the beat
- **WHEN** a loaded, paused deck's play light uses `blink 1 beat`
- **THEN** the light turns on at each beat of the grid and off half way

### Requirement: Wait in scripts
openDJscript SHALL accept `wait <duration>` between `&`-chained actions; the actions after it SHALL run after the duration without blocking other rows.

#### Scenario: Stop, wait, jump, play
- **WHEN** a row runs `deck 1 pause & wait 200 ms & deck 1 jump -4 & deck 1 play`
- **THEN** the deck pauses, and 200 ms later jumps back four beats and plays

### Requirement: Response curves
A fader or knob row with `curve` SHALL shape the hardware value (`log`, `exp` or a power) before `range` is applied.

#### Scenario: Log volume
- **WHEN** a fader row with `"curve": "log"` is at half way
- **THEN** the bound value is above half

### Requirement: Pixel screens
A device control of kind `display` SHALL describe its size, pixel format and transport. A light row with `draw` SHALL show an app-drawn view on it (`deck`, `jog`, `waveform`, `fx`, `macros` or `browser`), sending only changed areas at no more than its `fps`.

#### Scenario: Deck view
- **WHEN** a controller's display has a light row `"draw": "deck"` for deck 1 and a track loads on deck 1
- **THEN** the display shows the track's artwork, title, BPM, key, time and waveform

### Requirement: Clock to the controller
When a device file or mapping says `clock: true`, the app SHALL send its MIDI clock, Start, Stop and Song Position to the controller's output while the mapping runs, unless the mapping says `clock: false`.

#### Scenario: Groovebox follows
- **WHEN** a controller whose device file has `clock: true` is connected and the master deck plays at 124 BPM
- **THEN** the controller receives MIDI clock at 124 BPM without the DJ picking it in Settings

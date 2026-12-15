## ADDED Requirements

### Requirement: Device set-up messages
A device file MAY list `on_connect` and `on_disconnect` MIDI messages, SysEx included. The app SHALL send `on_connect` in order when it opens the device for a mapping, and `on_disconnect` when it closes it.

#### Scenario: Launch Control XL 3 in DAW mode
- **WHEN** a Launch Control XL 3 with its mapping is plugged in
- **THEN** the app sends `9F 0C 7F`, the DAW layout and relative-encoder messages, and the encoders report to the app
- **AND** on quit it sends `9F 0C 00`

### Requirement: Screen text
A light row on a `screen` control SHALL write text through the control's message template: the last moved parameter's name and value, a pickup hint while a pickup fader hasn't caught its value, or a line of app-state words.

#### Scenario: Pickup hint
- **WHEN** a fader with `takeover: pickup` sits below its parameter's value and is moved
- **THEN** the screen shows the parameter's name and "Raise to" its value until the fader catches it

### Requirement: Macro page controls
The app SHALL offer `[InstrumentN],macro1` to `macro8`, addressing the eight parameters on the instrument deck's current Map Macros page, with their names, value text, steps and the page's colour, so one mapping works for every instrument.

#### Scenario: Changing the page
- **WHEN** the DJ moves the instrument deck to the next macro page
- **THEN** the same eight encoders control the new page's parameters, and their lights take the new page's colour

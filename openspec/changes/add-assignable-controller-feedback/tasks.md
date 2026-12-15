# Tasks

## 1. Spec

- [x] 1.1 Device files and mappings: `on_connect`, `on_disconnect`; schema and changelog
- [x] 1.2 Lights: `text` (touched, pickup hint, fixed words, resting words, `hold_ms`)
- [x] 1.3 Device files: screen `text`/`fields`/`targets`/`length`; schema and changelog
- [x] 1.4 Lights: `show: value`, `color: page`; rows: `fine`; rgb light `message`

## 2. Runtime

- [x] 2.1 Connect and disconnect messages sent; `opendj mapping test` prints them
- [x] 2.2 Screen writer: touched parameter, pickup hint, resting text
- [x] 2.3 Value lights in a colour or the macro page's colour
- [x] 2.4 `[InstrumentN],macro1..8` following the Map Macros page (names from the parameter, page colour); `fine` encoder moves
- [ ] 2.5 Plugin value text, stepped parameters (4 clicks a step) and page names for macro knobs, from the plugin host
- [x] 2.6 A device control's `encoding` sets how its encoder rows read clicks

## 3. Mappings

- [x] 3.1 Novation Launchpad X device file and mapping (Programmer mode), Beta
- [x] 3.2 Novation Launch Control XL 3 device file and mapping (DAW mode), Beta until someone tries it
- [ ] 3.3 Launchpad X checked on hardware, then Supported

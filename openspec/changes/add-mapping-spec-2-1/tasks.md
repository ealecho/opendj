# Tasks

## 1. Spec

- [x] 1.1 Spec page, schemas (2.0 and 2.1), changelog: `repeat`, `repeat_delay`, `accel`, `velocity`, `curve`, `pressure` controls
- [x] 1.2 Lights `blink N beat|bar`; openDJscript `wait`
- [x] 1.3 Device `display` controls (size, pixels, hid/usb transport) and light `draw` views
- [x] 1.4 Device/mapping `clock`
- [x] 1.5 Validator, `downgrade` to 2.0 with a report, website validator wasm, AI brief (llms.md)

## 2. Runtime: small

- [x] 2.1 Repeat while held
- [x] 2.2 Encoder acceleration
- [x] 2.3 Velocity to bound controls and scripts; aftertouch messages as pressure controls
- [x] 2.4 Beat-synced blink
- [x] 2.5 `wait` in chained openDJscript lines
- [x] 2.6 Fader and knob curves

## 3. Clock

- [x] 3.1 A mapping with `clock` gets the app's MIDI clock on its output port while it runs

## 4. Pixel screens

- [x] 4.1 Renderer for `deck`, `jog`, `waveform`, `fx`, `macros`, `browser` views, sized to the display, in openDJ's own colours
- [x] 4.2 Senders: HID reports and USB bulk, dirty rectangles, fps cap
- [ ] 4.3 Push 2 display moved onto the device file + renderer
- [x] 4.4 Native Instruments Kontrol S4 MK3 display device file and views, Beta until checked on hardware

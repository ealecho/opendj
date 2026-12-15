# Design

## Connect messages

`on_connect` / `on_disconnect` are arrays of hex strings (`"F0 00 20 29 02 0C 0E 01 F7"`, `"9F 0C 7F"`). They live in the device file, because they belong to the hardware and every mapping needs the same ones. A mapping may add its own `on_connect` after the device's, for a layout it picks. The runtime sends `on_connect` after the scripts' `init` and `on_disconnect` after their `shutdown`, so a scripted mapping's own start-up and LED clean-up come first. A mapping's own messages follow the device's on connect and come before them on disconnect. `opendj mapping test` prints them.

## Screens

A screen control's `text` is the message with `{field}`, `{text}` and optional `{target}` placeholders. `fields` maps names to bytes, and `length` cuts the text. The LCXL3 one is `F0 00 20 29 02 15 06 {target} {field} {text} F7`, with fields `title` 0 and `value` 1, and targets `flash` 0x36 and `resting` 0x35. Text is ASCII: anything else becomes `?`.

A light row for a screen has `text` instead of `bind`/`script`:
- `"touched"`: name and value text of the parameter of the last row that moved (from the app control's metadata: plugin parameter names and value text, or the control's label). It shows on the flash target for `hold_ms` (default 1500), then the resting target shows the deck or page name.
- `"pickup": true` on that light: while a `takeover: pickup` row hasn't caught its value, the value field reads `Raise to 64%` or `Lower to 12%`.
- Fixed words: any other string. `resting` gives the words the resting target shows once touched text has gone. App-state words (`{page_name}`) come with the macro pages.
- Names come from the app's texts (`[Instrument1],parameter3_name`, the same ones scripts read with `engine.getText`), else from the address (`Deck 1 volume`); values from `<key>_text`, else a percent.

## Macro controls

Today `[InstrumentN],parameter1..32` and `knob_page` exist, and Map Macros keeps the picked parameters per plugin. The new `macro1..8` are aliases the controller resolves when it reads them: `macroK` → `parameter{page×8+K}`; `macro9..32` reach the following pages, so a controller with 24 knobs shows three pages from the one on screen. They are not engine controls, so the engine and app need no change. Names and value text are the parameter's (`parameterN_name`, `parameterN_text`). Page colours are a fixed list of eight (page 1 Electric Lilac). Aliases keep soft takeover working, because the alias moves and the takeover state moves with it on a page change; bound lights are resolved again then too.

Stepped parameters (`macroK_steps` > 0) count encoder clicks: 4 clicks per step. `fine` on a row (`"fine": "shift"`, a condition) divides moves by 10.

## Value lights

`"show": "value"` with `"color": "#B69CFF" | "page" | palette name`. Brightness is v² for RGB lights (scaled to the light's range) and v for dimmable ones; single lights are on above 0.5.

## Ports

Already done in move-mappings-to-v2 (#1559): a version 2 mapping's ports come from its device file's `match.midi_ports`, and the two APC mk2 mappings moved. The LCXL3 and Launchpad X device files list their DAW/MIDI ports the same way.

## Not in this change

Per-plugin shareable macro-page files (lcxl3bridge-style name-based profiles) and MCP tools that write macro pages stay ideas for later.

---
title: Controllers
---

openDJ uses [Mixxx](https://mixxx.org)'s controller mappings, so most MIDI
controllers that Mixxx supports load their mapping as soon as they're plugged
in. There's nothing to set up.

A controller with its own sound card, such as the DDJ-FLX4 or the XDJ-RX3,
brings a question the first time it's plugged in: **Play through the
XDJ-RX3?** **Use It** plays the master on its channels 1 & 2 and the
headphones on 3 & 4; **Not Now** leaves **Settings › Audio** as it is. It
asks once per controller, never while a deck plays, and not when the
master already plays through it.

**Settings › Controllers** lists the controllers plugged in that openDJ has a
mapping for, each with **Configure**. Configure shows its settings under it:
**On**, its **Mapping**, the **Deck** it plays and the mapping editor. To add another MIDI
device, such as gear without a mapping, press **+** under the list and pick
it in the new row; the computer's own ports (macOS's Network Session and IAC
Driver) come last. Under each name, a green light and **Connected** say it's
plugged in and answering; in its place, a short note says what stops it. **×** takes a controller off the list and stops using it
until you add it again.

If a controller is missing or stops answering (after the computer slept, or a
USB hub was unplugged), press **Reconnect controllers · Refresh** at the
bottom of the list: openDJ closes every controller and connects them again.
When a controller goes away, openDJ lets go of whatever it held on a deck: a
touched jog, a brake or spinback, reverse, or a pitch bend button.

Every MIDI mapping can also be downloaded from its page under [Supported
controllers](../controllers/index.md), as a zip. To add one, for openDJ Lite
(which comes with only openDJ's own mappings) or on another computer, press
**Add mapping from file · Add…** at the bottom of the list and pick the zip.
openDJ keeps it in its settings folder, and a controller plugged in picks it
up at once. **Find your controller · Open** opens that list on opendj.app.
openDJ never downloads a mapping by itself.

Other DJs share their own mappings on the [Gear page](https://opendj.app/gear/):
pick your controller to see its community mappings, rated and with reports
of who it works for. In a controller's **Mapping** menu, **Community
mappings…** opens its page. A community mapping downloads as one
`.opendj-mapping` file; add it the same way, with **Add mapping from file**.
To share yours, export it from the Controller Editor and press **Share your
mapping** on the controller's page (you sign in with GitHub).

USB HID controllers work too: Native Instruments' Traktor Kontrol S2 (MK1,
MK2 and MK3), S3, S4 (MK2 and MK3), S5, S8, D2, F1, X1 MK3, Z1 (and MK2)
and MX2, and the Maschine Mikro MK3 for the [Groove Box](groove-box.md).
Their mapping is picked by the device itself rather than its name. They're
listed with the MIDI controllers and can be turned off there. An HID mapping
is all script, so it can't be changed in the Controller Editor, but the
popular ones have a picture there that says what each control does. The S4
MK3's, S5's, S8's and D2's screens stay dark. On Linux they need openDJ's udev rule
first; see the [Traktor Kontrol S2 MK3](../controllers/traktor-kontrol-s2-mk3.md)
page. The Traktor Kontrol X1 (first model) is a MIDI controller and has a
MIDI mapping. The Pioneer DDJ-FLX10 is both: a MIDI controller whose jog
screens take waveforms over HID, from a second mapping listed as "Pioneer
DDJ-FLX10 jog screens".

Pioneer's CDJ and XDJ players in HID mode (such as the CDJ-3000) don't work:
they only talk to software Pioneer has licensed.

The **Pioneer DDJ-FLX4** has a page of its own: [Pioneer DDJ-FLX4](controllers/ddj-flx4.md).

## MIDI keyboards and decks

A MIDI device with no mapping, such as a keyboard, plays the instrument
plugin on a deck (see [Instruments](fx.md#instruments)). A controller running
a mapping never plays instruments. Neither do a keyboard's DAW or Mackie
Control port, the computer's own ports, or
the MIDI side of an HID controller running its HID mapping (except a
keyboard's, such as the Komplete Kontrol M32's, whose keys keep playing). To
make any of them play instruments, pick **Play instruments** in its mapping
menu.

Its **Deck** menu picks the deck the device plays:

- **Auto**: follows the instrument for a device that plays instruments, and
  as mapped for the rest. The menu shows which, **Auto · Follow** or
  **Auto · Mapped**.
- **As mapped**: the decks its mapping names.
- **Follow instrument**: the deck that holds the instrument plugin, or else
  the Groove Box. Drag the instrument to another deck and the device goes
  with it.
- **Deck 1** to **Deck 4**: that deck. A keyboard set to a deck plays the
  instrument only while the instrument is on that deck.

With **Follow instrument** or a deck, the mapping moves along so that its
deck 1 is that deck, lights and all. openDJ keeps these choices.

The first time a keyboard plays the instrument, a message names it, so a
device that shouldn't play it is easy to spot. The keyboard button in the
instrument deck's header shows which keyboard played it last.

A keyboard with its own mapping (the Komplete Kontrol M32 first) does more:
its knobs turn the instrument's knobs on the page the deck shows, **PLAY**
and **STOP** run the instrument deck's sequencer, its preset buttons step
through the instrument's presets, and its browse knob picks instruments and
presets, with its screen showing what plays. See its page under
[Supported controllers](../controllers/index.md#popular-controllers).

## Browsing from a controller

Each controller browses one thing at a time, and two controllers can browse
different things at once: a DJ controller's browse knob moves through your
tracks while a keyboard's steps through the instrument's presets.

Where a controller starts depends on what kind it is:

| Kind | Starts on |
| --- | --- |
| Decks, Mixers, Standalone | your tracks |
| Keys, Synths, Wind | the instrument deck's presets |
| Pads, Assignable, Surfaces, Sequencers, Grooveboxes, Pedals | whatever you last clicked: the browser, or the preset picker |

A mapping with a browse-target button switches its controller between these.

**Settings › Controllers** shows your controllers in a card for each kind.
openDJ takes the kind from the mapping, or guesses it. To change it, open the
controller in the **Controller Editor** and pick another in **Kind**, next to
the mapping. The change applies to every controller that uses that mapping.

- **In the browser**, turning moves in the column with the selection, a
  press opens the folder (from the tracks it goes back to the folders), and
  **SHIFT** + press closes it or goes back to the sources. Only a **LOAD**
  button loads a track: moving between columns never does.
- **In the presets**, turning walks through the presets of the group picked
  in the preset picker and shows each name in the deck's preset box,
  without loading it. A press loads the one shown. Back goes to the groups
  (All, Starred, Mine, sound types), where turning picks a group and a press
  opens it. Preset ‹ › buttons load the next or previous preset at once.

## Controller Editor

To see what every control does, press **Edit** next to a controller in
**Settings › Controllers**. The editor opens on that controller's mapping;
pick another at the top. Its controls are in the same table as in Map mode:
**Ch** (the MIDI channel), **Control** (the note, such as D#2, or CC 21, with
a chip for SHIFT or another layer), **Target** (Deck 1, Mixer, Library…) and
**Action**, sorted by channel, and the **Light** column as in Map mode.
**Normal | SHIFT** switches to what the
controls do with SHIFT held, the chips over the table pick a target, with
how many controls each has, and the search finds a row by any of its words.

- **Picture.** For the [popular controllers](../controllers/index.md#popular-controllers),
  a drawing of the controller is on the left, with every control in about the
  place it sits: filled lilac when the mapping uses it, only outlined when it
  doesn't, glowing when its row is selected. Point at a part to name it, and
  click it to list only what it does, with the messages it sends and the
  lights it shows.
- **Press to find.** With the controller plugged in, press or turn a control
  and the list jumps to it.
- **Lights** lists what each LED shows, and **Options** how the controller
  plays with this mapping (**Knobs and faders**: Pick-up waits for the
  hardware to reach a knob moved on screen, Scale takes over at once and
  closes the gap; **Pitch bend** and **Scratch** for how its jog wheels
  feel) and the mapping's own settings with their defaults.
- **Your own mappings.** The **Mapping** menu next to the controller has the
  original mapping, which never changes, and your own copies of it: choose
  **Duplicate…** to make one, and **Rename…** or **Delete…** to tidy up. The
  controller runs the one picked.
- **Change a control.** Click a row and the panel under the list shows what it
  does. **Change…** opens every function by category, with a search; pick one
  and the controller uses it at once. Pick the deck or effect unit beside it.
  **Does nothing** turns the control off, and **Back to original** puts the
  row back as the original mapping has it. Changed rows are marked in lilac.
  Changing the original makes your own copy first, called "My" and the
  controller's name, so the original stays as it is.
- **Advanced**, folded under the function, sets when the row acts (press,
  release, long press, tap or double press, so one button can do more than one
  thing), how a button is read, the knob type (absolute, or one of the endless
  kinds) and invert. A knob or fader also has **Range** (the part of the
  control it covers, such as 0% to 50% for a filter that should only go half
  way) and **Smoothing** for one that jitters; an endless encoder has
  **Speed**, how far each click moves. Each has a short hint.
  A row run by the mapping's script can be given a plain function too; the
  script keeps running the other controls.
- **Scripts, shift and modes.** **Does**, at the top of the panel, picks
  what the control does: *A function*, *An openDJscript line* (the same
  one-line actions as [keyboard shortcuts](shortcuts.md), checked as you type
  and used when you press Enter, such as `var 'shift' ? sync : play_pause`),
  *Shift: on while held* or *Mode: on/off each press*. A shift or mode button
  sets a variable, `shift` or `mode` unless you name it otherwise. **Only
  when** makes any row work only while variables are on: `shift`, or
  `mode=2 & shift`. Type it and press **Move** to put the row there, or
  **Copy** to keep it where it was too. So to make SHIFT + CUE sync: make a
  button *Shift: on while held*, select CUE, type `shift` in Only when,
  **Copy**, and change the copy's function to Sync.
- **Import…** in the same menu brings a mapping across from another DJ app:
  VirtualDJ (`.xml` from `Documents/VirtualDJ/Mappers`), Traktor (`.tsi`),
  rekordbox (`.midi.csv`), djay Pro (`.djayMidiMapping`) or an openDJ
  `.opendj-mapping`. Each file becomes a mapping of your own, built on the
  controller's original mapping. Controls openDJ can't do yet are kept but
  greyed, with the reason, and the original keeps working for them; a report
  says how many came across. A VirtualDJ keyboard file becomes a keyboard
  shortcut set instead (see [Keyboard shortcuts](shortcuts.md)).
- **2 or 4 decks.** A mapping with a layout for two decks and one for four,
  such as VirtualDJ's Xone K2, adds **Used with** to the editor's **Options**
  tab, and with four decks **Deck order**: which deck each column is from
  left to right (3 1 2 4 to start, as on the 4-Deck screen).
- **Export…** writes the mapping as one `.opendj-mapping` file that works on
  another computer, and **Export for Mixxx…** writes a `.midi.xml` with its
  scripts; a report lists anything Mixxx can't do.

## Map mode

The quickest way to see and change what a controller does: press **MIDI
Map** in the MASTER panel (under SYNC follows, beside the controller's
name), pick **File › MIDI Map** (⌘L, Ctrl+L on Windows and Linux), or press
**MIDI map** in the Controller Editor.

A column opens on the right with a table of everything the controller has
mapped, as Ableton Live lists its MIDI mappings: **Ch** (the MIDI channel),
**Control** (the note, such as D#2 with middle C as C3, or CC 21), **Target**
(Deck 1, Mixer, Library…) and **Action**. It is sorted by channel, which on
most DJ controllers groups it by deck. The chips over it pick a target, with
how many controls each has; **Normal | SHIFT** switches to what the controls
do with SHIFT held; the search finds a control by any of its columns. Point
at a row and its control lights up on screen, and the other way round; ×
takes a mapping away. The **Light** column has a green dot when the
control's light shows something and a dash when it has none. Click it for
the light's panel: **Follows** its function (lit while the function is on)
or a **Level meter** (a deck or Main, above a level such as 75%), the
**Colour** from what the controller's lights can show (red, amber and green
on a Xone K2, the ring colours on a Midi Fighter Twister; plain on and off
on a DDJ-FLX4), **Turn off**, or **Back to mapping**. Give a column of three
or four buttons meter lights at rising levels, green at the bottom and red at
the top, and they make a level meter on any controller. The column folds away with ›, and the tab on the
window's edge brings it back. When the window is wide enough the column sits
beside everything else; otherwise it covers the right side.

With **Learn** on (it is when Map mode starts), every control on screen that
can be mapped is marked: a thin dashed outline when the controller doesn't
do it yet, filled lilac when it does. Click one, then press, turn or move a
control on the controller, and from then on it does that. Its row flashes in
the table, and the bar says what changed and what the control did before.
**Keep both** makes it do both, **Undo** (or ⌘Z, Ctrl+Z on Windows and
Linux) takes the last change back, removals included, and **Done** or Esc
ends Map mode. While learning, the controller only teaches: pressing PLAY
doesn't start a deck. Turn Learn off to read the table with the controller
playing as usual.

**Show Advanced**, at the foot of the column, opens a drawer under the table
for the row you click: what it **Does** (a function, a line of openDJscript,
or a shift or mode switch), the function and the deck it acts on, **Only
when** (the modifiers that must be held), and under Advanced when it acts
(press, release, long press…), how a button behaves (toggle, hold…), the
knob type (absolute or one of the endless kinds), **Range** and
**Smoothing** for knobs and faders, **Speed** for endless encoders, and
**Invert**. Changes are
saved as you make them and the table updates.

Starting Map mode keeps a copy of the mapping in use: **Restore backup** in
the column's ⋯ menu puts it back as it was, however much was changed.

Besides the deck and mixer controls, the effects (ON, D/W, the second
control's slider and the ‹ › that step through effects), the pad mode tabs
over the pads and the headphone cue buttons can all be mapped.

Map mode works out endless encoders and 14-bit faders by itself. The
changes go into your own mapping, as in the editor ("My" and the
controller's name the first time), so the original stays as it is.

Mappings that run a script are tried out in a sandbox to see what each
control does, so even those read in plain words.

## Mapping wizard

For a controller openDJ has no mapping for, or to map one from scratch:
press **Map it** next to it in **Settings › Controllers**, or **Mapping
wizard** in the Map mode bar or the column's ⋯ menu. From there it first
asks which controller,
with a button for each one plugged in (or press a button on one that
already runs a mapping); the
computer's own MIDI ports, such as macOS's Network Session, are never
offered. Then it asks whether the controller is used with two decks or four,
then walks through the usual controls one at a time, lighting each up on
screen: deck 1's PLAY, CUE, SYNC, jog wheel, tempo fader, headphone cue,
gain, EQs, filter, channel fader, pads 1 and 2 and LOAD, then the crossfader
and the browse knob. Press or move each on the controller, or **Skip** one
it doesn't have. Pads 3 to 8 follow on from pads 1 and 2.

The other decks aren't walked: pressing PLAY on deck 2 (and 3 and 4) shows
how they differ from deck 1, usually another MIDI channel, and deck 1's
controls are copied over. With four decks, **Used with** and **Deck order**
in the editor's **Options** then work for it as for any four-deck mapping.

The wizard makes a new mapping called "My" and the controller's name and puts
it in use; the mapping the controller ran before stays in the menu next to
it. When the walk is done Map mode stays on, so you can try it and change
anything by clicking a control on screen.

## Popular controllers

openDJ looks after a list of popular controllers itself, each with a drawing
in the Controller Editor and a guide page:

- **Pioneer DJ and AlphaTheta:** DDJ-FLX2, FLX4, FLX6, FLX10, GRV6, REV5,
  200, 400, 800, 1000, the DDJ-SB, SB2, SB3, SR, SP1, SX, SX2, RB, RR, RX, RZ, RZX,
  SZ, ERGO, WeGO (1 to 4), XP1 and XP2; the XDJ-RX, RX2, RX3, RR, XZ, AZ,
  AERO, R1 and AN, the OPUS-QUAD and OMNIS-DUO; the DJM-250MK2, 450, 750MK2,
  900NXS2, A9, V5, V10, TOUR1, S7, S9, S11 and T1 mixers, the euphonia and
  the PLX-CRSS12.
- **Native Instruments:** Traktor Kontrol S2 MK1, S2 MK3, S3, S4 MK3, S5,
  S8, D2, X1 MK3, Z1 MK2, Traktor MX2, Maschine Mikro MK3 and the Komplete
  Kontrol M32 keyboard.
- **Denon DJ:** SC LIVE 4, PRIME 4, PRIME GO, MC7000, MC6000MK2, MC4000,
  MC3000, DN-SC2000 and DN-HS5500.
- **Numark:** Mixtrack Platinum FX, Mixtrack Pro FX, NS4FX, Mixstream Pro,
  DJ2GO2 Touch, Party Mix (and MKII), Scratch and V7.
- **Hercules:** DJControl Inpulse 200, 200 MK2, 300, 300 MK2 and 500, Jogvision, Mix and Mix Ultra.
- **Reloop:** Mixtour, Mixtour Pro, Ready, Buddy, Mixon 4, Mixon 8 Pro, Beatpad, Beatpad 2, Beatmix, Beatmix 2/4, Terminal Mix 2/4, Mixage, Elite, Digital Jockey 2, Jockey 3 ME, RP-8000 and RP-8000 MK2.
- **Akai Professional:** APC Key 25 mk2 and APC mini mk2, for the instrument
  deck and Groove Box.
- **Others:** Allen & Heath Xone:K2 and DJ TechTools Midi Fighter Twister.

The DDJ-REV1 and DDJ-REV7 are coming.
[Supported controllers](../controllers/index.md#popular-controllers) has
the whole list with notes on each.

They're marked **Beta** in **Settings › Controllers** and the editor until
someone has tried the mapping in openDJ on the real controller, and
**Supported** once that's done and the mapping is settled. If you have one
of them, try it and
[tell us how it goes](https://github.com/openwave-studio/opendj/issues/new?template=controller.yml).

[Supported controllers](../controllers/index.md) lists every controller with
a mapping, and what each control does where the mapping describes it.

If your controller doesn't work right,
[tell us which one](https://github.com/openwave-studio/opendj/issues/new?template=controller.yml).
Beta testers' controllers are fixed first.

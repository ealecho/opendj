---
title: Pads
---

Each deck has eight pads, with tabs on top that switch what they do. The
tabs follow the pad mode buttons of a Pioneer DDJ-FLX4, so the screen and
the controller always show the same page.

## Pad pages

Four tabs show at a time in a strip over the pads, the open one lighter;
click one to open it. The first four are **Hot cues**, **Pad FX 1**,
**Beat jump** and **Sampler**. **Shift-click** a tab for its partner, as
SHIFT + a pad mode button does on the controller: **Keyboard**, **Pad FX
2**, **Beat loop** and **Key shift**.

Each pad shows its name over a line in its color: grey until it plays, then
white. On a wide 2-Deck window (about 2000 px and up) each deck shows two
pages side by side, the first four tabs on the left and the second four on
the right, each with its own tabs. Right-click a tab on the right to put
**Stems** there, for example.

**Right-click** a tab to put another page in it. There are twelve pages in all;
**STEMS**, **LOOP ROLL**, **SLICER** and **FREEZE** are only there this way. For example, put STEMS
in place of the sampler. A controller's pad mode button then opens whatever
page is in its tab. The menu's last row turns to the other four tabs.

A page's own setting sits under the pads, on the right: the bank on SAMPLER,
**×1**, **×½** or **×¼** on BEAT JUMP, **Match** on KEY SHIFT and **Roll**
on BEAT LOOP. In 2-Deck it shares that row with the loop box. Quantize is on
**SYNC**'s right-click menu (see [Sync and quantize](decks.md#sync-and-quantize)).

| Page | Pads |
|---|---|
| **HOT CUES** | Eight hot cues |
| **PAD FX 1** | Echo, reverb, filters, flanger and more, while held (see [Effects](fx.md#pad-fx)) |
| **BEAT JUMP** | Jump back or forward 4, 8, 16 or 32 beats |
| **SAMPLER** | 16 short sounds, eight at a time (see [Sampler](sampler.md)) |
| **STEMS** | Mute and solo the track's stems (see [Stems](stems.md#stems-pads)) |
| **BEAT LOOP** | Loops from 1/4 to 32 beats (see [Looping](looping.md#beat-loop-pads)) |
| **PAD FX 2** | Roll, gate, echo out, brake and more, while held |
| **KEYBOARD** | Play from a hot cue at another key |
| **KEY SHIFT** | Shift the track's key |
| **LOOP ROLL** | Loops while held, from 1/16 to 8 beats (see [Looping](looping.md#loop-rolls)) |
| **SLICER** | Four or eight beats of the track, cut across the pads (see [Slicer](#slicer)) |
| **FREEZE** | Eighths of the playing beat, repeating while held (see [Freeze](#freeze)) |

## Hot cues

A hot cue marks a place in the track to jump back to.

- **Press an empty pad** (it shows only a dark line) to set a hot cue where the track is
  playing.
- **Press a set pad** to jump there and play, also on a paused deck. To have
  a paused deck play only while you hold the pad, as a sampler, choose **Hold
  to preview** for **Paused hot cues** in Settings › Decks; letting go goes
  back to the hot cue and stops, and PLAY pressed while holding keeps it
  playing.
- **Shift-click a pad** to delete its cue.
- **Right-click a set pad** to name it: type the name and press Enter (Esc
  leaves it as it was). A pad with a name shows it instead of the time; an
  empty name brings the time back.

The eight hot cues are blue, green, yellow, orange, red, pink, purple and
teal, and show in the same color on the waveform. A pad shows its cue's
time, such as **0:32**; a saved loop shows **Loop** before it. Hot cues from VirtualDJ come in with their names
and colors, and are written to the stick in a
[USB export](usb-export.md). Players have eight hot cues, so hot cues 9–16 go
to the stick as memory cues.

### Memory cues

Memory cues and saved loops are markers on no pad, such as the ones a
rekordbox library brings in. The waveforms show each as a thin line with a
small triangle on the bottom edge, in its color, and a saved loop's length as
a band along the bottom. To step through them, map a controller's CALL
buttons (or any buttons) to `memory_prev` and `memory_next`, or press
**Shift+←** and **Shift+→** in Prep. On a paused deck the cue point moves
there too, so CUE comes back to it; a playing deck jumps and plays on. A
saved loop is set up but not turned on: press the loop button to play it.
Add, name and remove them in the side panel's **Cues** tab, or with a
controller's MEMORY and DELETE buttons (`memory_set` and `memory_delete`):
MEMORY saves one at the playhead, or the playing loop as a saved loop, and
DELETE removes the one the playhead is on, so CALL to it, then DELETE.

### Smart Cues

Smart Cues place hot cues from the track's phrases when it loads, always on
the same pads, so pad 5 of the bank is the first drop on every track:

| Pad | Cue |
|---|---|
| 1 | **Start**: the first bar with music |
| 2 | **Intro end**: where the first phrase after the intro starts |
| 3 | **All in**: the first chorus, verse or drop (left out when it is the first drop) |
| 4 | **Build**: the phrase just before the first drop |
| 5 | **Drop**: the first drop |
| 6 | **Break**: the longest break after the first drop |
| 7 | **Drop 2**: the drop after that break |
| 8 | **Outro**: where the outro starts, or 16 bars before the end |

Each cue sits on a bar line and is named after the phrase it is in, such as
**Build** or **Drop + 16**. A pad stays empty when the track has no such
part.

Turn them on with the **Smart Cues** button (a sparkle) in the 2-Deck deck bar, or in
**Settings › Decks › Smart Cues**, which also sets the **Bank** (B by
default, so pads 1–8 stay yours) and the **Number of cues**. Your own cues
are never moved or deleted: a pad that holds one keeps it. Turn on **Hide own
cues** to let the Smart cues take the whole bank; your cues there come back
when Smart Cues are off.

Smart cues are not saved on their own. Move, delete, rename or recolor any
one of them, or press **K** in Prep, and the whole set is saved as your own
cues. Own cues the set covered are then kept as memory cues.

Right-click the Smart Cues button for the bank menu, which works on the bank
the pads show:

- **Save Smart Cues**: keep the set shown.
- **Fill empty pads**: put Smart cues on the bank's empty pads only.
- **Sort bank**: renumber the bank's cues in time order.
- **Clear bank**: remove the bank's cues.

To place Smart cues on many tracks at once, pick them in the library,
right-click and choose **Save Smart Cues**. Tracks not analysed yet are
skipped.

## Slicer

Open **SLICER** and the eight beats from the beat playing loop, one beat on
each pad. The pad of the slice playing is lit, so you can watch the section go
round.

- **Hold a pad** to play its slice. It keeps time: it starts at the same place
  in the beat as the track was, and repeats while you hold it.
- **Let go** and the section carries on from where it would have been, so you
  never lose the phrase.
- **Open another page** to leave the slicer. The track plays on from where it
  is.

The slicer's settings sit left of the pads (under the pads when they have
gaps between them):

- **½ ▾** opens the slicer's menu:
  - **Repeat length**: how much of the slice a held pad repeats, from ⅛ of a
    beat to 1 beat. It is ½ to start with.
  - **Range**: a section of **8 beats** (a beat on each pad) or **4 beats**
    (half a beat on each pad).
- **Loop**: lit, the section loops. Off (**Ongoing**), the section moves on
  with the track: once the track plays past it, the next section is on the
  pads.

A slicer pad also works from a controller or in Map mode without opening the
page: the first press starts the section.

## Freeze

**FREEZE** stutters the beat playing. Hold a pad and the beat is cut into
eight short slices: pad 1 repeats the first eighth, pad 8 the last. Press
other pads while holding to play other slices of the same beat. Let go of
them all and the track carries on from where it would have been, as with a
loop roll.

## Keyboard and key shift

**KEYBOARD** plays from the deck's hot cue at another key, like a sampler
keyboard: the pads go 0, +1, +2, +3 semitones on the top row and −4, −3,
−2, −1 on the bottom. They take the color of the hot cue they play.
With **☰ › Keys on pads** on an instrument deck they play the instrument
plugin instead, from C up (see [Instruments](fx.md#instruments)).

**KEY SHIFT** sets the track's key shift: 0, +1, +2, +3 on top and −3, −2,
−1, 0 below. Shift-click a pad to move the key up or down by its step
instead. A pad is lit while the deck plays at its key.

See [Keys](decks.md#keys) for key lock and key matching.

On the **DDJ-400**, hold **SHIFT** and press **HOT CUE** for Keyboard,
**BEAT LOOP** for Pad FX1, **BEAT JUMP** for Pad FX2, or **SAMPLER** for
Key Shift. Release SHIFT to play the selected mode. Pad FX stays on while
a pad is held and turns off when released. SHIFT + a Key Shift pad moves
the key by that pad's step.

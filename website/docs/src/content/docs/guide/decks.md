---
title: Decks and mixer
---

Drag a track from the browser onto a deck to load it, or select it and
press a controller's **LOAD** button. You can also drag an audio file
straight from Finder, Explorer or your file manager onto a deck: it loads
there and joins your library. (On Linux this needs an X11 session; Wayland
doesn't pass file drops to openDJ yet.)

## Decks

In 2-Deck each deck runs, from the outer edge in:

- **The tempo column**: the tempo % on top (click it for the
  [tempo panel](#tempo-panel-and-range), with fine steps), the tempo
  fader, and a slim **SYNC** right under it. The 0 notch on the fader's
  outer side glides the tempo back to the track's own. The padlock on its
  inner side is [key lock](#keys): lilac while on, and a click switches it.
- **The pads**, with their tabs on top (see [Pads](pads.md)), and the loop
  box under them (see [Looping](looping.md)). On a wide window each deck
  shows two pad pages side by side.
- **The jog wheel**, with **CUE** and **PLAY** under it, next to the mixer.
  Drag round its rim to bend the tempo, and scroll over it to nudge. It
  shows the tempo %, the BPM, and the time played and left.
  Right-click it for **Vinyl**, **Slip** (see
  [Slip, bend and censor](#slip-bend-and-censor)) and a quick **Edit BPM**
  (/2, the BPM, ×2, Tap and the grid type, kept with **Apply**); while Slip
  is on, its word shows in the jog's top right corner.

Above them, the deck's header shows the cover, title and artist, the time
left and the key, with the overview waveform of the whole
track. Its height is each moment's peak, with the highs drawn lower, so
the bass and the kicks stand out and hiss and hats stay small. Click the
overview to jump; dragging it moves without playing what it passes.

To empty a deck, point at its cover and click the small **⏏** in the
corner (the Mixer has it at the end of its title bar instead). It works on
whatever the deck holds: a track, the Groove Box, the Looper, an input or
the Mixer. It only shows while the deck isn't playing. Right-clicking the
cover has **Unload deck** too, and <kbd>⇧</kbd> <kbd>⌥</kbd> <kbd>←</kbd> /
<kbd>→</kbd> unload decks 1 and 2. If it was a mistake, click
**↺ Put back** on the empty deck: a track comes back where it was.

### Waveform look

Right-click the waveform icon in the top bar, or pick **View › Waveform
Look…**. At the top are two sliders: the waveforms' **Height** and their
**Zoom** (how many seconds show across them); double-click one to go back to
its default.
Under them, each row's choices sit side by side, one click each:

- **Size**: **Full** (the default) mirrors the waveforms about their middle;
  **Half** grows them from the bottom edge, as on rekordbox. It applies to
  the large waveforms and the overviews under the decks alike.
- **Style**:
  - **RGB** (the default): one shape, colored by where the sound is
    loudest. A **Color** row under it picks **Red-Amber** (the default: deep
    red bass, amber mids, ice-blue highs) or **Red-Green-Blue**. On the
    large waveforms a hit flashes white where it sounds across the whole
    range (a kick's click), and the color fades to grey as the sound dies
    away, so each hit stands apart from its tail.
  - **3-Band**: the bass, mids and highs stacked in their own colors, the
    bass widest, as on rekordbox. A **Color** row under it picks
    **Blue-Orange** (rekordbox's colors) or **Lilac-Cyan**.
  - **Stems**: each stem (kick, hi-hats, bass, instruments, vocals) in the
    color of its stem pad, so you can see where the vocals come in or the
    bass drops out. A **Layout** row under it picks **Layered** (the
    default: the track's own waveform cut into a layer per stem, kick and
    bass at the middle, vocals and hi-hats on the outside) or **Split**
    (three small waveforms on the large ones: drums, music and vocals; the
    overviews stay stacked). A track shows RGB until its stems are ready.
  - **Mono**: one color, dimmer where the track is quiet and lighter
    where the highs are loud (hi-hats, a snare's crack), so you read the
    sound by brightness alone. A **Color** row
    under it picks **Accent** (the default: your accent color, from
    Settings › Appearance), **White** (grey to white) or **Custom** (one of
    the accent swatches, picked in a row of dots under it).
- **Needle**: where the play line sits on the large waveforms. **Center**
  (the default) shows as much of what has played as what is coming;
  **Left** puts it a quarter of the way in, so three quarters of the
  waveform shows what is coming next.
- **Phrases**: a switch for the colored phrase bar along the bottom of the
  overviews and the phrase flags on the large waveforms (on at first). It
  is the same switch as **Settings › Appearance › Phrases**.
- **Lyrics**: a switch for the track's timed lyrics in cyan along the
  bottom of the large waveforms (on at first).
- **EQ**: a switch (off at first) that makes each deck's large waveform
  follow its EQ knobs and kill buttons. Turning a knob down shrinks its
  band in the waveform, and turning it up makes the band grow; a kill
  takes the band out. A faint grey outline keeps the waveform's full
  shape behind, so you can see where the bass comes back. The overview
  keeps the whole track. With an outside mixer, the waveforms stay as
  they are.

On a grid whose tempo moves (Flexible, or with tempo sections), the large
waveforms show the BPM where it changes.

The changes show straight away and the menu stays open, so you can try them
out.

**Settings › Appearance › Waveform** has the same **Style**, **Shape**,
**Size** and **Needle** choices as the menu; the colors of each style are
picked in the menu.

**Settings › Appearance › Waveform › Size follows gain**, on at first, makes a deck's
large waveform taller or shorter as you turn its gain knob.
The overview keeps its height.

**Settings › Appearance › Waveform › Quality** is **Auto** at first. **Low**
draws less, for computers whose waveforms stutter (most often ones drawing
without a working graphics card):

- no close-up wave from the audio when zoomed right in,
- no white flashes on hits in RGB,
- the large waveforms at standard resolution on high-resolution screens,
- at most 60 frames a second on faster displays.

**Auto** starts at **High** and times the window's frames for the first ten
seconds a deck plays. If more than one frame in twenty takes longer than a
60 Hz frame (16.7 ms), it switches to **Low** and starts at **Low** on that
computer from then on. On a computer with no graphics card it starts at
**Low**. The row's **i** says what Auto chose. Pick **Auto** again to make
it time the frames again, or **High** to always draw everything.

### Waveform zoom

The large scrolling waveforms zoom in twenty steps of 5%, from **5%** (about
75 seconds across, a long blend's worth) to **100%** (about a third of a
second, where each cycle of a kick's bass shows). They start at **40%**, ten
seconds across. Every large
waveform zooms together, in every layout, so beats stay the same distance
apart on each deck; the overviews under the decks always show the whole
track.

- Scroll the mouse wheel or swipe on the trackpad over a large waveform: up
  zooms in, down zooms out. The zoom follows smoothly and settles on the
  nearest step when you stop.
- Use the bar at the edge of the waveform under the pointer (the side away
  from the grid pencil), widest at the top: click the grey track to move the lilac marker there, or drag the
  marker up and down.
- **⌘=** and **⌘−** (**Ctrl** on Windows and Linux) step in and out, **⌘0**
  goes back to 40%. They are also in **View** and in a large waveform's
  right-click menu.
- On a controller, map **Zoom waveform in**, **Zoom waveform out**, **Reset
  waveform zoom** or **Waveform zoom** (1 to 20).

The step shows for a moment on the waveform under the pointer (or the top
one). openDJ remembers it for next time. Decks playing an input, an
instrument or the Groove Box keep ten seconds across.

### Waveform height

The large scrolling waveforms have ten heights, **1** to **10**; **3** is the
usual one. Each layout remembers its own, so tall waveforms in 2-Deck don't
make 4-Deck taller.

- Drag the line under the waveforms: a lilac grip shows when the pointer is
  on it. The waveforms stretch with the pointer and settle on the nearest
  height when you let go, with the number in the middle. Double-click the
  line to go back to 3.
- Right-click the waveform icon in the top bar and
  drag the **Waveform height** slider: the waveforms resize as you drag and
  settle on the nearest height when you let go. The arrow keys move it a
  height at a time.
- Right-click a large waveform and use **−** and **+** under Height.
- **⌥⌘↑** and **⌥⌘↓** (**Ctrl+Alt** on Windows and Linux) make them taller
  or shorter. They are also in **View**.
- On a controller, map **Taller waveforms**, **Shorter waveforms**, **Reset
  waveform height** or **Waveform height** (1 to 10).

The library always keeps room for about five tracks. When the window is too
short for the height you chose, the waveforms show the highest one that
fits, and grow back when the window does. The decks never shrink.

### Beat counter

Beside the title, four squares light up one beat at a time, so you can see
where the bar is: the first beat of each bar lights white, the others in the
deck's color. The thin bars under them fill up through each group of four
bars, and all four turn lilac in the last bar before a new phrase starts,
so you know the change is one bar away.

Next to the squares, the count reads **phrase.bar.beat** (for example
**3.2.1**: phrase 3, bar 2, beat 1), and under it **↓ 6 › DROP** says the
next phrase, a drop, starts in 6 bars. The phrases come from the track's
[phrase analysis](music.md#phrases); a track without phrases is counted in phrases of
eight bars from its first bar. If beat 1 doesn't land on the downbeat, the
beat grid is off: click the pencil on the waveform and choose **Set Downbeat** on a
downbeat (see [Beat grids](music.md)).

Choose **Off**, **Beats** (squares only) or **Beats and phrases** under
**Settings › Decks › Beat counter**. The 4-Deck strips show the squares
only.

In **2-Deck** the phrase counter sits in the header, between the time left
and the key: the bars left to the next phrase and what it is, in its color
(for example **↓ 10 DROP**), over four squares lit one beat at a time (the
first beat of each bar white, the others in the color of the phrase playing
now), with the beat number beside them. With the counter set to Beats, the
countdown is hidden. The counter shows and hides with the overview's
phrases (**Show/Hide** on the phrase colors).

Under each 2-Deck overview, the phrase bar names each phrase (INTRO, DROP,
BREAK…) in its color where the name fits; hover the overview for the
others. **Settings › Appearance › Phrases › Phrase labels** picks what each
block says: **Off**, **Type** (the default, for example DROP), **Type +
length** (DROP 16, the length in bars; just DROP where both don't fit) or
**Length** (16). The flags on the large waveforms always name the next
phrase. The phrase playing now is filled, and the ones already played fade.
Point at a phrase to light it up, and click it to jump to its start. On a
paused deck, press and hold a phrase to hear it from its start: it plays
until you let go, then goes back to the start, like holding a hot cue.

### Phase meter

The phase meter is off by default: switch it on under **Settings › Decks ›
Phase meter**. A thin strip under the overview then shows how well the deck's beats line up
with the master deck's (see **SYNC** below for which deck that is), like the phase meter on a club player:

- The line runs from half a beat **EARLY** to half a beat **LATE**, with a
  marker at this deck's beats: right of centre when they land late (nudge
  the jog forward), left when early. Its color says how close: green
  tight (within 10 ms), yellow close (within 35 ms), orange off.
- **+1 BEAT** or **−1 BEAT** means the beats line up but on the wrong beat
  of the bar: the deck's downbeat lands on the master's second beat, or its
  fourth.
- The two arrows are the tempo guide: the lit one points the way to move
  the deck's tempo fader until its BPM matches the master's, and both go
  dark once it does. They follow the tempo fader's direction setting.
- A track at half or double the master's tempo counts as matched.
- On the master deck itself the line is grey and reads **MASTER**.

With **SYNC** on, the deck stays at 0 ms; the meter is for mixing by ear.

**PLAY**, **CUE** and **SYNC** show an outline in the deck's color while
they're on. **Shift-click** and hold PLAY while the deck plays for
[censor](#slip-bend-and-censor).

The decks' effects are in the [FX bar](fx.md#the-fx-bar) under them.

### Jam on a deck

A deck can play something live instead of a track. Click **Jam** in
the rail at the far left (the keyboard icon) and drag one onto a deck:

- A **Groove Box** kit: a drum machine in time with the mix (see
  [Groove Box](groove-box.md)).
- An **instrument plugin** you ticked in **Settings › Instruments & plugins**, played with
  a MIDI keyboard or the **KEYBOARD** pads. **OPEN** on the deck opens its
  own window for its sounds and presets (see
  [Instruments](fx.md#instruments)).
- The **Looper**: four layers you record in time with the mix and play
  back (see [Looper](#looper)).
- The **Microphone**, from the input picked in **Settings › Audio**.
- The **Mixer**: up to eight aux inputs from **Settings › Audio**
  (turntables, a drum machine, a phone, another DJ's mixer) summed into the
  one deck. The numbers on the deck turn each input on and off; a new
  input starts off. The deck's fader is the Mixer's master, and one deck
  holds the Mixer at a time.

It plays through that deck's channel, so the EQ, filter, effects, fader and
crossfader all work on it. A track on the deck is stopped and ejected
first. An input plays on one deck at a time: dropping it on another deck
moves it there, and while a deck has it, its own channel in the MIC panel
stays quiet. The Jam page shows which deck each one is on.

The deck's scrolling waveform draws what it plays as it plays: the sound
comes in at the play line and scrolls away to the left, with nothing ahead
of it. The beat lines and bar numbers are those of the track leading the mix
(the sync leader, or else the first deck playing a track), so you can see
your part land on its beats. The leading track's phrases show too: a thin
strip along the top in each phrase's color, running on ahead of the play
line, and a flag at each new phrase, so you can see the drop coming and
bring your part in on it.

On a deck playing an instrument plugin, the notes you play show as bars on
a note roll over a faint copy of the sound: one row per note, fitted to the
notes played in view, with the notes still held lit up to the play line.
The rows of the scale the instrument plays in (its Scale setting, Auto or a
picked scale) are tinted.

On a Groove Box deck, the scrolling waveform shows eight step lanes, kick
on top, over a faint copy of the sound. The hits it played scroll away to
the left, and the hits still to come are drawn ahead of the play line as
outlines, so you can see the next bars before they play. Fills are drawn in
lilac, and a groove you queue shows from the next bar on.

On an instrument deck, the small sliders button at the waveform's top
right switches to macro lanes: the knobs on the page the deck shows, drawn
as lines up to the play line across the waveform's full height, each in its
own colour, so you can see the filter ride you did a few bars back. Only the
knobs that moved in view get a line. The list just past the play line names
all eight with their values and colours, dimming the ones left alone. Click
the button again to go back to the note roll. Macro lanes are in 2-Deck
only; a Groove Box deck always shows its step lanes.

To go back to a track deck, load a track onto it, or press EJECT while it is
stopped. openDJ remembers what each deck plays for next time.

### Looper

Drag **Looper** from the **Jam** list onto a deck. In 2-Deck the deck shows
four layers, two by two, with **▶ PLAY** and four beat lights under them. The
header shows the tempo the Looper plays at, and whether it is in time with
the mix.

- **FROM** picks what it records: **Mix** (the main mix), **Mic**,
  **Aux**, **Instr.** (the instrument plugin), **Aux 2** or **Aux 3**.
- **BARS** sets how long a new layer is: 1, 2, 4, 8 or 16 bars.
- Tap a layer's **● REC** to record it. It shows **NEXT BAR** until the
  next bar starts, then **RECORDING**, then **▶ PLAY** with its length once
  the bars are done. Tapping a layer on a stopped deck starts the deck.
- Tap a playing layer to **OVERDUB**: what comes in is added on top of
  it. Tap it again to go back to playing. With **THEN OVERDUB** on, a layer
  goes straight on to overdub when it finishes recording.
- **CAPTURE** puts the bars just heard into the first empty layer, even if
  you weren't recording. **LAST** picks how many: 1, 2, 4 or 8 bars.
- Each layer has **M** to mute it, a level knob, and **×** to clear it.
- **UNDO** takes back the last recording or overdub, and **REDO** brings
  it back. While a layer waits for the bar or records, **UNDO** cancels it.
- **▶ PLAY** under the layers starts all of them together, and **■ STOP**
  stops them.

A layer holds up to about 48 seconds, 16 bars at 80 BPM. If what you pick
is longer, the deck says **Too long to fit: pick fewer bars.** To go back
to a track deck, drop a track on it.

## Slip, bend and censor

**SLIP** keeps the track in time while you play with it. Right-click the
jog and switch **Slip** on (2-Deck only): the word Slip then shows in lilac
in the jog's top right corner; click it to switch Slip off. While it's on,
scratching, a loop, a hot cue held down, reverse or a pause takes the sound
away, but a silent playhead carries on, drawn as a dashed lilac line on the
waveforms. When the trick ends (you let go of the jog or the pad, end the
loop, turn reverse off or press PLAY) the track carries on from that line,
on the beat and the phrase, as if it had played on. In slip mode a hot cue
plays only while you hold it. SLIP blinks while the track is held elsewhere;
switching it off then also brings the track back. Slip only works on a deck
that's playing: on a paused deck, scratching finds a spot as
usual. Let go of a spinning jog in slip mode (a back-spin) and the deck
follows the jog until it stops turning, then carries on from the line.

**Scratching** follows your hand closely. openDJ smooths a controller's jog
the way Mixxx does when you hold the record or push it at a steady speed,
so the sound doesn't wobble. When your hand changes speed quickly, as in a
baby scratch, a quicker filter takes over, so the record keeps up: about
10 ms behind your hand, where Mixxx's smoothing alone is about 26 ms behind.
The audio buffer (Settings › Audio) comes on top of that, so a smaller
buffer feels tighter still.

**Vinyl mode** (Settings › Decks) decides what touching the top of a
controller's jog does. On (the default), it grabs the record so you can
scratch. Off, the top bends the tempo like the rim does, so brushing the jog
doesn't stop the track, as CDJ mode does on a Pioneer player. The DDJ-400,
DDJ-FLX4, DDJ-FLX6 and DDJ-FLX10 follow it, and a controller's own VINYL
button still switches it for its deck.

**Pitch bend** nudges a deck's beat into line by ear: it plays a little
faster or slower while you bend and springs back when you stop. Turn a
controller's jog rim, or drag round the on-screen jog's rim. On the keyboard, hold
<kbd>W</kbd> or <kbd>E</kbd> to bend deck 1 slower or faster, and <kbd>U</kbd>
or <kbd>I</kbd> for deck 2. <kbd>←</kbd> and <kbd>→</kbd> bend the deck you
started last, the one you're mixing in, while the browser doesn't have the
keys (press <kbd>Esc</kbd> to take them back from it).
Every controller's rim bends the tempo this way, including the mappings
that come from Mixxx, and **SHIFT** + jog searches through the track.

**Jog feel** is set for each controller in the
[Controller Editor](controllers.md)'s **Options**: **Pitch bend** (Fine,
Normal, Strong) sets how much the rim bends the tempo, and **Scratch**
(Loose, Normal, Tight) how closely the record follows your hand. Tight
answers quick cuts sooner; Loose is smoother on long pushes.

**Censor** plays the deck backwards while you hold it, then carries on as if
it had played forwards, to bleep a word. Shift-click and hold PLAY while the
deck plays, or hold SHIFT and PLAY on the DDJ-FLX4.

## Tempo panel and range

Click a deck's tempo % (over the tempo fader in 2-Deck, beside SYNC in
2-Deck Basic, under the BPM in a 4-Deck strip) for its tempo menu. In
2-Deck and 2-Deck Basic it has two sides:

- **Tempo**: the BPM and tempo %, the tempo fader on its side with fine
  **−** and **+**, **Key lock**, **Range** and **Reset** (back to the
  track's own tempo).
- **Edit BPM**: the track's own BPM, for when the beat grid is wrong.
  **/2** and **×2** halve or double it, click the number to type one, and
  **Tap** sets it as you tap along (the T key does too). **Grid** picks
  **Auto** (follows the music where its tempo drifts), **Fixed** (one BPM)
  or **Flexible** (keeps every anchor). Changes wait for **Apply**;
  **Reset** puts back the grid analysis found. Custom controller mappings
  can set a track's BPM with **beats_set_bpm** (for example `124`).

In 4-Deck the menu has **KEY LOCK**, **QUANTIZE** and **RESET**.

**Range** shows how far the tempo fader goes either way, and a
click lists the ranges: **4%**, **6%**, **8%**, **10%**, **16%**, **24%**,
**50%** and **100%**, the current one ticked. The new range applies to that
deck straight away and the tempo stays where it is: the fader moves to
match, or goes to its end when the tempo doesn't fit the new range.
**Settings › Decks › Tempo fader range** sets the range every deck starts
with, and changing it there also changes every deck's range the same way.
Custom controller mappings can set a deck's range the same way with
**rate_range_set** (for example `0.16` for 16%); **rateRange** stays Mixxx's
raw range control.

## Sync and quantize

**SYNC** sits under the tempo fader. It stays on while it's lit: the deck
follows the **master** deck's tempo and keeps its beats in step, at half or
double tempo when that's closer. Press it again to let go. **Shift-click**
SYNC to match the tempo and beat once, without staying synced, as SYNC does
in VirtualDJ.

openDJ picks the master deck that synced decks follow; there is no button
for it:

- **One deck playing:** that deck is the master. SYNC on another deck
  locks it to the playing one.
- **Two decks playing:** the deck you press SYNC on follows, and the other
  becomes the master.
- **No deck playing:** pressing SYNC on one deck makes the other the master.
- **The master stops:** the master moves to a deck that is still playing,
  or to a deck that starts or loads a track.

The **☰** in the corner over the pads' side column holds **Quantize** (see
below) and the **Matching** helpers, which switch for every deck:

- **Match BPM** matches a new track's tempo to the playing deck when it loads.
- **Match Key** matches its key on load.
- **Sync on Play** syncs a deck once when you press play, if it isn't synced already.

The same switches live under **Settings › Decks**, with **Key lock on at
start**, which turns key lock on for each track you load.

**Right-click SYNC**, or open the pads' **☰**, for **quantize**. While it's on, cues and loops are set
on the beat, and play, CUE, hot cues and jumps land in step with the other
playing deck. The same menu sets the step: **1/16**, **1/8**, **1/4**,
**1/2** or **1** beat, or **4** to land on the same beat of the bar. Cues and
loops snap to a beat at most. A hot cue or saved-loop pad pressed closer to the
upcoming step waits for it instead of jumping ahead of the master; the current
audio keeps playing until then. **Settings › Decks › Quantize** sets whether
quantize starts on for every deck.

## Keys

**Key lock** is the padlock beside the tempo fader: while it's lilac, moving
the fader keeps the track's key. It's on from the start; click the padlock
(or right-click the tempo fader) to switch it off and on (**Settings › Decks › Key lock on at
start** sets how decks start). Under the deck's key,
**‹** and **›** shift it a semitone at a time, and clicking the key itself
switches every key in openDJ between Camelot numbers (8A) and notes (Am).

**KEY**, between the arrows, shifts the deck up to two semitones so it mixes
with the other deck, with key lock on: the same key if it can, else its
relative or a next number with the same letter, else a next number with the
other letter (8A with 9B), the smallest shift first. A track that already
mixes stays as it is. KEY stays lilac while the shift holds; press it again
to go back to the track's own key.

The track list shows in lilac the keys that mix with the track playing now.
**Settings › Decks › Key mixing** picks which ones count:

- **Harmonic** (4 keys): the same Camelot number, or the next number up or
  down with the same letter. 8A mixes with 8A, 8B, 7A and 9A.
- **Fuzzy** (6 keys): the letter doesn't matter, so 7B and 9B mix with 8A
  too. This is [fuzzy keymixing](https://www.digitaldjtips.com/fuzzy-keymixing-the-new-way-to-dj/).

A key one semitone from mixing gets a small **+1** or **−1** in a dimmer
lilac. With **Match key on load** (Off, ±1 or ±2 semitones, ±1 by default), a
track loaded while another deck plays is shifted by that much, with key lock
on, so it mixes. At ±2, keys two semitones away are marked **+2** or **−2**
in grey.

A deck playing in a shifted key shows a filled tag beside its key: orange
**+1** or **+2** when shifted up, blue **−1** or **−2** when shifted down.

## Auto reset on load

Loading a track puts its deck back to normal, so the last track's settings
don't carry over. In **Settings › Decks**, under **Auto reset on load**, each
of these can be switched off (all are on to start):

- **Effects**: the deck's effects switch off. Their beats and dry/wet stay as
  you set them. An effect that also plays on the main mix or on another
  playing deck, such as a shared Beat FX, keeps going.
- **EQ and filter**: EQ, kills, filter and sculpt go back to the middle.
- **Gain**: the gain knob goes back to 0 dB (or the track's own gain, if its
  info sets one). Auto gain still levels each track.
- **Tempo**: the tempo fader goes back to 0%, so the track starts at its own
  BPM. A synced deck still takes the tempo it follows.

## Asking before quitting

Closing openDJ's window, or picking **Quit** from the menu or with its key,
asks first while quitting would stop something: a deck playing, or a
recording or broadcast running. **Cancel** is the default, so pressing Return
or Esc by mistake keeps the set going.

Choose when it asks in **Settings › Help & Privacy**, under **Ask before quitting**:
**While playing or on air** (to start), **Always** or **Never**.

## Mixer

Between the decks, each channel has four knobs down its outer side, its
gain, and a channel fader beside the main level meter. Under the faders are
the headphone **CUE** buttons and the crossfader.

The menu over the meters picks what the four knobs do:

- **EQ**: high, mid and low, and the [Color FX](fx.md#color-fx) filter knob,
  which you right-click to pick the Color FX.
- **STEMS**: the level of each [stem](stems.md).
- **SCULPT**: a low-pass, a sculpt band with its frequency and cut or boost,
  and a high-pass, after PlayDifferently's Model 1.

A controller's EQ knobs follow the same choice.

Hold the pointer over an EQ, gain or stem knob and its label shows the level
in dB, in the band's color. Over the filter knob it shows the side and how
far it is turned, such as **LP 38%** (low-pass) or **HP 20%** (high-pass).

**Crossfader curve** (Settings › Mixer): **Smooth** for blends, **Linear**,
or **Scratch**, where both sides play at full level until the very end. With
Scratch, **Cut-in** sets how close to the end a side opens fully: 0.5%, 1%,
2% (the default, under a millimetre on most controllers) or 5% of the
crossfader's travel.

**The crossfader** can be switched off, so it no longer fades either side:
right-click it, or use **Settings › Mixer**.

## Master, phones and mic

The knob at the right of the top bar is the master level, with the left and
right meters beside it; the clock has its own pill after it. Click the ▾ at
the end of the master pill, or right-click the knob, to open the output
levels: **Master**, **Phones**,
**Booth**, and **Cue / Mix**, which blends cue and main in the headphones.
**Room EQ** shows its preset while one is on, and **Setup** opens it. The
**Link** switch is described in [Ableton Link](link.md). **Audio Settings…** opens the
outputs in Settings. Levels are kept between runs.

Click **Mic** to turn the microphone on. Right-click it to open the
microphone panel, with **ON**, a level and one **MIC FX** slot of its own, which the decks' effects never touch.
Auxiliary inputs play on a deck from the **Jam** source. Choose
the inputs in **Settings › Audio**: **+** under the inputs adds a second
and third auxiliary input, and each auxiliary input takes a pair of
channels (stereo) or one (mono).

**If the sound device goes away** (an audio interface unplugged, or a dock
disconnected), the decks stop where they are and stay usable: you can load,
cue and seek, and a message says what happened. openDJ plays on that device
again as soon as it's back, or pick another one in **Settings › Audio**.

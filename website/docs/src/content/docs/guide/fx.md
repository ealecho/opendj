---
title: Effects
---

openDJ has four kinds of effects:

- **Deck effects**: three on each deck, in the FX bar.
- **Beat FX**: one effect for the main mix or a deck, under the mixer.
- **Color FX**: one on each channel's filter knob.
- **Pad FX**: played from the pads while you hold them.

All of them follow the tempo of the track, so echoes and gates stay on the
beat. Gates, flangers, phasers, the chorus and rolls also lock to the track's
beat grid: a gate opens on the beat, and a roll starts on it.

## The FX bar

**FX** in the top bar, beside the waveform icon, shows or hides the
FX bar. It runs the width of the window, under the decks and above the
browser: each deck's three effects across that deck's width, and the Beat
FX in the middle, under the mixer. Each effect takes two rows, and its
controls carry no labels: hover one for its name.

Each effect has:

- **Its name.** Click it for the list of effects, or step through them with
  the arrows either side. The arrows, and a controller's FX SELECT, go
  through the effects in the list's order, then your plugins, and wrap
  round at the end.
- **ON** to switch it on and off.
- **Its length in beats**, with ◀ and ▶ to halve and double it, up to 64
  beats. Some effects have their own range: flanger and phaser 1/2 to 64
  beats, gate 1/16 to 16. Echo and filter echo go up to 4 beats on a deck
  and 16 on the Beat FX; rolls up to a beat on a deck and 16 on the Beat FX.
  On the sweeps (Flanger, Phaser and Shepard) a click on the length turns
  the sweep around, shown with a minus: **−4** sweeps down first, and on
  Shepard it falls instead of rising. Controllers set this with a negative
  `beats` value, −64 to +64.
  Switching to another effect with a
  length keeps it as near as that effect allows. Effects
  that have no length show a slider instead, for their main setting:
  reverb's decay, the filter's resonance, the bitcrusher's bit depth, the
  noise's sweep, the drive's tone, the ladder's resonance, the hall's decay.
- **D/W**, how much of the effect you hear over the dry track.
- **Band**, the three small bars under ON: click them for **Whole signal**
  (the bars grey), or **Low**, **Mid** or **High** (that bar lit in its
  color) to put the effect on that band only. The other bands
  play on untouched, so an echo on **High** echoes the hi-hats while the
  kick and bass stay dry. The bands are the mixer EQ's, in the waveform's
  colors: low red, mid amber, high blue. In 4-Deck the bars sit beside D/W.
  A plugin in the slot hears only its band too.

A deck's effects start as **Reverb**, **Echo** and **Gate**. They play one
after another, so you can stack them.

In 4-Deck each deck's three effects are stacked in three short rows under
that deck.

### The effects

| Effect | What it does |
|---|---|
| Echo | Repeats the sound on the beat, fading out |
| Reverb | Puts the sound in a room or a hall |
| Filter | Low-pass and high-pass, with resonance |
| Flanger | A sweeping jet sound |
| Bitcrusher | Lo-fi: fewer bits and a lower sample rate |
| Phaser | A softer sweep than the flanger |
| Gate | Cuts the sound in and out on the beat |
| Roll | Repeats a short slice, for a stutter |
| Echo Out | Lets the track go, leaving its echo |
| Brake | Slows the track to a stop, like a turntable |
| Noise | A white noise sweep, for build-ups |
| Spiral | An echo that rises in pitch |
| Drive | Warm overdrive, from a little grit to full crunch |
| Chorus | Thickens the sound with slowly drifting copies, wide in stereo |
| Ladder | A resonant analogue-style low-pass that closes as you turn it up |
| Hall | A big, smooth concert hall, with pre-delay |
| Rev Roll | Repeats a short slice backwards |
| Filter Echo | An echo whose repeats get thinner (or darker) |
| Tape Echo | An echo with a tape loop's warmth and gently wobbling pitch |
| Ducker | Dips the sound on every beat and swells it back, like a pumping compressor |
| Rhythm | Cuts the beat into slices and replays some from a little earlier, for a new rhythm |
| Solo | Plays only the bands chosen in Band, muting the rest |
| Resonator | The music strikes a bank of tuned metal and string resonances that ring on in the track's key. Structure goes from string-like to bell-like, Brightness opens the overtones, Decay sets how long it rings |
| Stretch | Slows the music down on the beat, then snaps back to it at the next cycle. Stretch sets how slow (down to a quarter); Repitch makes it slow like a tape, with the pitch dropping |
| Shepard | An endless filter sweep that seems to rise (or fall) for ever, for build-ups. Rate is how long each octave takes; Resonance narrows the bands |
| Reverse Echo | An echo whose repeats play backwards, swelling into the beat |
| Multi Tap | Repeats on every quarter of its time, thrown left and right, then the whole pattern repeats |
| Reverb Up | A build-up on one knob: turning it up thins the track out from the bottom while a bright reverb grows over it |
| Reverb Down | The same, falling: the track darkens while a dark reverb grows over it |
| Spiral Up | A build-up on one knob: echoes that come faster and faster, rising, over a thinning track |
| Spiral Down | Echoes that come slower and slower, falling, over a darkening track |
| Echo Up | A build-up on one knob: each echo comes back a little higher, over a thinning track. Turning further adds more repeats and a bigger step |
| Echo Down | Each echo comes back a little lower, over a darkening track |
| Pan | Swings the track between the speakers on the beat. Depth sets how far |
| Helix | Catches a slice when you switch it on and loops it, each time round a little higher (or lower) in pitch. Speed in the middle holds the pitch |
| Slip Roll | A roll whose length follows its knob while it plays, catching the track afresh each time the length changes |
| Pitch Echo | An echo whose repeats each come back shifted by Pitch, up to an octave up or down |
| Robot | A metallic, talking-machine voice: ring modulation at Pitch, with a ringing comb set by Mod |

The echoes (Echo, Tape Echo, Filter Echo, Multi Tap, Reverse Echo and Pitch
Echo) have three small switches between their beat length and D/W in the FX bar:

- **LC** (Low Cut) takes the bass out of the repeats, so they don't muddy the
  next track's kick.
- **HC** (Hi Cut) takes the top off the repeats, for darker, softer echoes.
- **FZ** (Freeze) stops the echo taking in the track and keeps what it holds
  repeating, without fading, until you turn it off.

Both cuts touch only the repeats: the track itself plays on untouched.
Controllers reach them as `button_parameter1` to `button_parameter3` of the
effect slot.

## Release

The Beat FX has a red **Release** button beside D/W. Hold it, and every effect on every deck and the Beat FX stops at
once. Right-click it to pick how:

- **Echo**: the effects stop taking in the music, and their echoes and
  reverb ring out over the next beats.
- **Brake**: the main mix also slows to a stop over a beat, like a
  turntable switched off. It comes back when you let go of the button.
- **Spin**: the main mix spins back for a beat, then comes back when you
  let go.
- **Cut**: the main mix is silent while you hold the button, and the
  effects stop dead.

Controllers and OSC reach it as `[Master],fx_release` and
`[Master],fx_release_mode` (0 Echo, 1 Brake, 2 Spin, 3 Cut).

Switching an effect off fades it out quickly. On a DDJ-FLX4,
**SHIFT** + **BEAT FX ON/OFF** releases the Beat FX instead: it stops
taking in the track, and its echo or reverb rings out for a few beats.

## Beat FX

The **BEAT FX** cell under the mixer is one effect on its own. Pick it by
name, then use **ON**, its beats and **D/W** as on a deck effect. It plays
on decks 1 and 2 until a controller picks where it goes.

A Pioneer controller's BEAT FX section plays it: DDJ-FLX4, DDJ-FLX6,
DDJ-FLX10, DDJ-400, DDJ-800, XDJ-RX3 and XDJ-AZ. CH SELECT picks the deck
(and, where the switch has it, **MASTER** the main mix): the effect plays
only where the switch points.

When an effect changes from anywhere but its own list (a controller's FX
SELECT, the arrows, OSC), its name glows for a moment. On the Beat FX a
strip also shows the effect before and after it in the list for about two
seconds, so you can see where you are without looking at the list.

Its **LEVEL/DEPTH** works as on a Pioneer mixer: echoes are fully wet at
the centre and turning further adds feedback; flanger, phaser and chorus
are dry only fully left. Deck effects keep a plain dry/wet.

### Pioneer DDJ-400

The controller’s **BEAT FX** section controls the Beat FX under the mixer:

- **FX SELECT** steps through the effects; hold **SHIFT** to step backwards.
- **LEVEL/DEPTH** adjusts the effect’s depth. As with other controller
  knobs, move through the on-screen value to pick it up.
- **BEAT ◀ / ▶** halve or double the effect’s beat length, within its range.
- **CH SELECT** routes it to deck **1**, deck **2** or **MASTER** (the main
  mix).
- **ON/OFF** toggles the effect; **SHIFT + ON/OFF** releases its tail.
- **SHIFT + BEAT ◀** returns to automatic tempo; **SHIFT + BEAT ▶** taps
  the effect tempo.

## Color FX

Each channel's filter knob plays a **Color FX**. Right-click the knob to pick
which. Each deck keeps its own. The knob does nothing in the
middle and more the further you turn it either way.

- **Filter**: a low-pass to the left, a high-pass to the right.
- **Space** and **Dub Echo**: the same filter, gentler, sent into a reverb
  or an echo on the beat. The tail rings on for a few seconds after the knob
  is back in the middle.
- **Noise**: adds filtered white noise.
- **Crush**: lowers the bit depth and sample rate.
- **Pitch**: shifts the deck down to the left and up to the right, up to an
  octave, keeping its tempo.
- **Jet**: a jet-plane flanger that the knob sweeps by hand, falling to the
  left and rising to the right, ringing harder the further you turn.

On a DDJ-FLX4, **SHIFT** + **SMART CFX** steps through the Color FX.

## Pad FX

The **PAD FX 1** and **PAD FX 2** pad pages play an effect while you hold
the pad, and stop it when you let go: quick throws without touching the FX
bar. See [Pads](pads.md) for how to open them.

| PAD FX 1 | PAD FX 2 |
|---|---|
| Echo | Roll |
| Reverb | Gate |
| Low pass | Echo Out |
| High pass | Brake |
| Flanger | Noise |
| Phaser | Spiral |
| Crush | Gate Fast |
| Echo Max | Reverb Max |

## When you load a track

Loading a track switches its deck's effects off, so the last track's echo
doesn't carry over. Their beats and dry/wet stay as you set them. Turn this
off in **Settings › Decks** under **Auto reset on load** (see
[Decks and mixer](decks.md#auto-reset-on-load)).

## Plugins

openDJ runs CLAP and VST3 plugins, and Audio Units on a Mac. Nothing is
loaded until you ask:

1. Open **Settings › Instruments & plugins**, check the folders on the **Folders** tab
   and press **Scan**. Each file is opened once in a separate helper, a few
   at a time, so a broken plugin only fails its own row.
2. On the **Effects** tab, tick the effects you want. Plugins are grouped by
   maker: tick a maker to take all of theirs, or open it with the arrow.
   The **CLAP**, **VST3** and **AU** chips narrow the list to those formats
   (none lit shows all), and the search box finds a plugin or a maker.
   Only ticked effects show in the effect lists,
   under a line after the built-in effects, in every slot: decks, Beat FX,
   Mic and Aux. A plugin's first four settings follow the slot's
   parameter knobs.

### The plugin's own window

When a slot plays a plugin, an **EDIT** button shows beside its **ON**
(in the FX bar, the Beat FX and the Mic FX). Press it to open the plugin's
own window, with its presets and every setting; press it again, or close
the window, to put it away. The window floats above openDJ and is titled
after the plugin and where it plays, for example "Pro-Q 3 · Deck 1 · FX 1".
Closing it leaves the plugin playing.

When an FX unit plays on more than one deck, each deck has its own copy of
the plugin and **EDIT** opens the first one's window. Changes made in the
window last while the plugin stays loaded; openDJ doesn't keep them when it
restarts the plugin or quits yet. On Linux the windows need X11 (XWayland
on a Wayland desktop).

Each plugin runs in its own helper process. If it crashes, openDJ restarts
it once with the slot switched off; if it crashes again, or keeps the
audio waiting, it is switched off and a message says so. The music keeps
playing either way.

### Instruments

Tick an instrument on the **Instruments** tab of **Settings › Instruments & plugins**,
then click **Jam** in the rail and drag it from the list onto a deck (see
[Jam on a deck](decks.md#jam-on-a-deck)). It plays through that deck's
channel, with its EQ, filter, effects and fader.

In 2-Deck the deck has a slim title, like the Mixer and Groove Box decks:
the lilac **☰** menu, the plugin's name and format (**CLAP**, **VST3** or
**AU**), its preset with **‹** and **›** to step through the instrument's
presets in the order the browser lists them, and a heart. Once you turn a
knob the preset's name gets an asterisk (**Squelch Bass\***) and the heart
empties: click it to save over your preset. For one of the plugin's own
presets, or a sound with no preset yet, the heart asks a name and saves a
copy. **☰** has **Save preset**, **Save preset as…**, **Rename…** and
**Tags…** (what the preset is and how it sounds, for the browser's chips),
**Keys on pads**, **Open plugin window** and **Unload deck**. openDJ keeps
the plugin's state, so the sound comes back next time.

In 2-Deck the deck shows:

- A box with a scope of what the instrument plays, its level, **TRIM** and
  **PAN**. A safety limiter keeps the deck from clipping whatever the trim.
- Eight knobs for the plugin's settings, on a backdrop in the instrument's
  color. When it has more than eight, tabs above them show the next pages,
  named after the plugin's own pages where a CLAP plugin names them.
  Right-click a knob to pick the setting it turns; **The plugin's own
  choice** puts it back.
- **OCT ‹ ›** and the **SCALE**, **CHORD**, **ARP** and **HOLD** pills. Click
  a pill's light to switch it on or off, and its name for its settings.
- A keyboard the width of the deck that lights the notes held in lilac, with
  pitch bend and mod wheel strips on its left.

**☰ › Play with** shows the keyboard (**Keys**) or, in its place, the step
sequencer (**Steps**). **☰ › Color**
picks the instrument's color; each plugin starts with its own.

A 4-Deck strip shows the scope, **OPEN**, the first four knobs and
**TRIM**, with the preset in its header.

Each of the three opens a small editor with the same light at its top:
switched off, notes play as they are.

**Scale** moves each note you play to the nearest note of a scale, so
every key sounds in key with the mix. **Key › Auto** takes the master
deck's key; **Pick** uses the **Root** (C to B) and **Scale** (**Maj**,
**Min**, **Pent** or **mPent**) you choose. The keyboard on the deck marks
the scale's keys and dims the rest.

**Chord** plays a chord built on the scale from each key: **Triad**,
**7th**, or **Power** (root, fifth and octave). For a chord of your own,
press **Learn a chord**, hold its keys and let go; **Mine** then plays it
from any key.

**Arp** plays the notes you hold one at a time, on the mix's beat. Pick its
**Order** (**Up**, **Down**, **Up/Dn**, **Rand** or **Played**), step the
**Rate** with **‹ ›** (1/4 to 1/32, with triplets), and set **Octaves**
(1 to 4) and **Gate** (how long each note sounds, 25% to 100%). **Hold**
keeps it playing after you let go, until you play new keys. It plays the
chords from **Chord** too.

**HOLD** keeps the notes you play sounding after you let go of the keys,
until you play new ones or switch it off. With **ARP** on it is the
arpeggiator's **Hold**.

### Step sequencer

With **☰ › Play with › Steps** the keyboard makes room for a riff of up to
16 steps that plays by itself, on the mix's beat and in key, while your
hands are on the mixer. Its notes go in where the keys' do, so **SCALE**,
**CHORD**, **ARP** and **HOLD** work on them too.

- **▶** starts it on the next bar of the playing deck's beat (or at once
  when no deck plays; the button is outlined while it waits) and **■**
  stops it. **A B C D** are four patterns; a new one starts on the next
  bar.
- **FWD**, **BACK**, **P-PONG** (forward and back) or **RAND** is the order the
  steps play in; the rate (**1/4** to **1/32**, with triplets), **SW**
  (swing, every second step late) and **LEN** (1 to 16 steps) sit under it.
- **PITCH** is the tall lane. Click a step to put a note at that height,
  click its bar to take it off, and drag to move it. Heights are notes of
  the deck's scale, or C minor while **SCALE** is off, from the root in the
  middle up and down an octave.
- The lane under it is picked by the tabs: **CHANCE** (how likely the step
  plays), **VEL** (how hard; the top is the accent, drawn brighter),
  **OCT** (click for +1, −1 or 0 octaves), **GATE** (how long the note
  sounds; full ties it into the next step) and **SLIDE** (the note runs
  into the next one, so a mono synth glides).
- Each lane has **⚄** (fill it at random, in key), **✕** (clear it) and
  **‹ n ›**, its own length. A lane shorter than the pattern repeats sooner
  and drifts against the others; it is dim while it follows the pattern.
- **●** (REC) writes what you play on the keys or pads into the step
  nearest each note while the sequencer runs: the note, its octave and how
  hard you played it.
- **⚄ DICE** writes a whole new riff into the pattern, in key, in the
  style picked beside it: **RIFF** (anything goes), **BASS** (root and
  fifth, eighths and offbeats, some slides) or **ARP** (up or down the
  chord). **↶** puts the old pattern back and **✓** keeps the new one.
  **AUTO** rolls a new riff by itself every 1, 2, 4 or 8 bars while it
  plays.

**SAVE** keeps the four patterns, their order, rate, swing and lane lengths
with the sound in the preset, and opening the preset brings them back. In
**4-Deck** the instrument's strip has **▶** and **A B C D** next to
**OPEN**, so the riff can be started, stopped and switched without the
Steps view.

**OCT ‹** and **›** move the **KEYBOARD** pads up or down an
octave, three at most each way. The pads play the white keys from middle C.

Any MIDI keyboard without a mapping plays the instrument. The keyboard
button in the deck's header picks which one (**Any keyboard** or one by
name) and which **CHANNEL** (**Any channel** or 1 to 16), and shows which
keyboard played it last. See
[MIDI keyboards](controllers.md#midi-keyboards-and-decks) for which
devices play instruments and which deck each one plays.

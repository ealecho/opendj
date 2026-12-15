---
title: Stems
---

Every track you load gets stems: openDJ separates it with Spleeter as it
loads, starting with the part around the cue point, so the stems pads work
within a second or two. Nothing needs installing. The first time, openDJ
downloads the stems model (about 80 MB).

The stems play over the original track: with every stem on you hear the track
exactly as it is, and turning a stem down only takes that stem out. Where a
part of the track isn't separated yet, the original plays.

## Stems bar

In 2-Deck, the last button in the top bar's view pill shows the bar under the
FX bar: the Stems bar or the grid editor, whichever was there last. Its icon
says which (a drum for stems, beat lines with a pencil for the grid), and its
caret (or a right-click) picks one from a short list. Each deck's side of
the Stems bar has, from its outer edge:

- the **HQ** ring (see [High quality stems](#high-quality-stems)),
- **Vocals**, **Melody**, **Bass** and **Drums**, each a button over its
  level slider. The button is lit in the stem's colour while it plays and
  dark while it is muted: click it to mute or bring back the stem,
  **Shift**-click to hear it alone (again for every stem). Drag the slider
  for the stem's level; double-click it to reset.

Acapella and Instrumental are on each deck's bar, beside the loop.

The Stems bar and the [grid editor](music.md#grid-editor) share the slot
under the FX bar: the **Stems | Grid** switch in the middle of either one
swaps them. The FX bar can show above either.

## Stems pads

Open the **STEMS** pad page (right-click a pad tab to put it there):

| Vocals | Melody | Bass | Drums |
|---|---|---|---|
| **Acapella** | **Instrumental** | **Vocal Echo** | **Drum Echo** |

- **Vocals**, **Melody**, **Bass** and **Drums** mute and unmute their
  stem. A pad is lit while its stem plays.
- **Acapella** plays the vocals alone; press it again for every stem.
- **Instrumental** plays everything but the vocals; press it again for every
  stem.
- **Vocal Echo** and **Drum Echo** echo that stem out (see below); press
  again to bring it back dry.

The mixer's knobs in stems mode (the **EQ** menu above the mixer) also set how
loud each stem is.

On the DDJ-FLX4, press **KEYBOARD** twice for the stems pads. **SHIFT** + a
stem's pad plays that stem alone. On the Xone K2 and the FLX4, the EQ knobs
turn the stems while the mixer is in stems mode.

In 2-Deck the same two are always at hand as icon buttons beside the loop
box, on the deck's inner side: the **note** (Instrumental) and the **mic**
(Acapella). Each is lilac while on; press it again for every stem. They stay
dim until the track has stems.

## Echo out a stem

**Vocal Echo** and **Drum Echo** send that stem into an echo and mute it, so
its echo rings on and fades while the rest plays dry. Press again to bring
the stem back (any echo still ringing fades out by itself). The echo is half
a beat, at the track's tempo, and the stem keeps playing for half a beat
after the press, so the echo has something to repeat.

On the DDJ-FLX4, pad 7 of the stems pads switches them all to echo out:
each stem's pad then echoes its stem out, **Instrumental** echoes out the
vocals and **Acapella** everything but the vocals.

Controllers can also use Mixxx's
`[QuickEffectRack1_[ChannelN_StemM]],enabled` to send a stem into the echo,
`[ChannelN],stem_fx` (1 Echo, 2 Reverb) and `[ChannelN],stem_fx_mode`.

## High quality stems

Spleeter is quick but lets a little of each stem bleed into the others, so
openDJ also makes cleaner high quality stems by itself: when you Analyze a
track, and when you load a track that doesn't have them yet (a track on a deck
goes ahead of the rest). You can also right-click a track in the browser, or a
stems pad, and choose **Prepare HQ Stems**. openDJ separates it with HTDemucs in the
background (on the graphics card; the first time it downloads the 84 MB model),
one track at a time; the footer's [Background panel](music.md#background-work)
shows how far along it is and lets you pause or stop it. To get a whole crate,
playlist or set ready before a gig, right-click it in the sidebar and choose
**Prepare HQ Stems for All**: its tracks join the same queue, skipping any that
have them already. For a track on a deck, the separation starts where the deck
is playing and works outwards, mostly ahead, so the high quality stems play
there within seconds instead of once the whole track is done. The deck
crossfades to them in a fiftieth of a second, so nothing clicks even with a
stem muted; if you jump somewhere they haven't reached yet, the quick stems play
there until they do. Once it's done, the track loads with them from then on.

The **HQ** ring at each deck's outer end of the Stems bar shows which stems
are playing: grey for the quick ones made on load, a grey arc filling while
the high quality ones are prepared (the part already done plays them; point
at it for the percent), and white all round once the whole track has them.
Click it to prepare them. The top-right stems pad says the same in words:
**INSTANT**, **HQ…** while waiting, **HQ 42%**, then **HQ**.

## Settings

**Settings › Library › Analysis › Stems** has:

- **Stems on load**: turn it off to save CPU on an older computer. Tracks then
  only get stems you prepare with Prepare High Quality Stems (or from an NI
  stem file).
- **High quality stems**: on at first. Analyze Track and loading a track also
  make high quality stems in the background. Turn it off and only Prepare HQ
  Stems makes them. They are skipped for mixed sets, and when only the
  processor (no graphics card) could run them, which would take minutes a track.
- **High quality stems kept**: high quality stems take about 3 times the
  space of the track. Once they pass this size (10 GB at first), the stems
  played longest ago are deleted to make room. Shows how many tracks have
  them and how much space they take.
- To delete them all, use **Manage › Clear high quality stems** under
  **Settings › Library › Storage**.
- Whether each stems model is downloaded yet.

NI stem files (`.stem.mp4`) play their own stems.

## Stem files

To take high quality stems to another computer, or to other DJ software that
plays NI stem files, pick a list, crate, set or folder in the sidebar and
choose **File › Export › Stem Files…**, then a folder. openDJ saves a
`.stem.mp4` there for each track that has high quality
stems, named after the track, holding the track itself and its drums, bass,
other and vocals in Apple Lossless, with the track's title, artist and album.
Players that don't know stems play just the track. Tracks without high quality
stems yet are skipped (the message at the end says how many); prepare them
first with **Prepare HQ Stems for All**.

---
title: Your library
---

Your **library** is every track openDJ knows about, with everything it
knows about them: one database file with every track's tags, rating,
color, cues, loops and beat grid, your playlists, smart lists and folders,
and the history of what you played. It points at your audio files where
they are, and only moves them between your stage folders when you turn that
on (see [Stages](#stages-inbox-in-prep-and-play-ready)).

**All Tracks** is the top of the tree on the left, under **Library**, the first
source in the rail. Together with Files and the streaming services it makes up the
**browser**, the lower half of the screen.

## Keyboard browsing

The browser has three parts that take the keys in turn: the source rail,
the folder tree and the track list. The one with the keys has the bright
selection; the others' selections dim. Click one, or press <kbd>Tab</kbd>
(<kbd>Shift</kbd> <kbd>Tab</kbd> to go back) to move between them.

- <kbd>↑</kbd> and <kbd>↓</kbd> move through the sources, folders or tracks.
- In the tree, <kbd>→</kbd> opens a folder, then steps into it; on a
  playlist or crate it goes to its tracks. <kbd>←</kbd> closes a folder,
  then steps up to the one above, and from the top to the rail.
- In the track list, <kbd>←</kbd> goes back to the tree.
- <kbd>Shift</kbd> <kbd>←</kbd> and <kbd>Shift</kbd> <kbd>→</kbd> load the
  picked track onto deck 1 or deck 2.
- <kbd>Esc</kbd> hands the keys back to the decks, where <kbd>←</kbd> and
  <kbd>→</kbd> bend the deck you started last.

Jam's tree and instruments work the same way. In the Prep layout,
<kbd>Tab</kbd> and <kbd>←</kbd> <kbd>→</kbd> keep their Prep jobs (phrase by
phrase, and beat jumps).

A controller's **BROWSE** knob does the same: turn it to move, press it to
step right, and hold **SHIFT** while pressing to step left. In the track
list, a press goes back to the tree, so a controller with only the press
still gets from one to the other.

## Sources

The rail at the far left picks where the tree and the track list come from:

- **Library**: all your tracks, with their stages, crates, sets, playlists
  and history.
- **Files**: any folder on your computer, as it is on disk.
- **Spotify**, **TIDAL**, **Apple Music**, **SoundCloud** and
  **Mixcloud**: your playlists and saved tracks on those services, for
  browsing (see [Streaming services](#streaming-services)).
- **Jam**: the Groove Box, your instrument plugins, the Mic and the
  Mixer (your aux inputs), dragged onto a deck to play there instead of a track (see
  [Jam on a deck](decks.md#jam-on-a-deck)).
- **Plex**, **Navidrome** and **Jellyfin**: your own music server, searched from openDJ
  with its tracks downloaded into your library (see
  [Your own music server](#your-own-music-server)).
- **Bandcamp**, **Beatport** and **OneLibrary**: coming soon.

**Settings › Sources** lists every source by kind (streaming services,
stores, your own servers, free music, add-ons and the built-in ones). Each
row says whether the source is signed in or set up, and its **In rail**
switch shows or hides it in the rail, as right-clicking the rail does. Click
a source to open its settings: its server and sign-in, the folder its
downloads go to, or **Sign out** for a streaming service. The cache for
tracks played from your own servers is at the top of the page: one size
for all of them (10 GB unless you pick another); **Manage** under
**Settings › Library › Storage** clears it.

### Streaming services

openDJ shows what you saved on a streaming service, but doesn't play its
audio: a track plays on a deck when your library holds the same track,
and the others are greyed out. Double-click one to open it on the service's
own site, or, when an add-on that plays that service's tracks is
installed, to download it through the add-on and load it onto a deck.
Dragging it onto a deck, or **Download** when you right-click it, does
the same. The deck shows the track's title and artist with the download's
progress over its waveform until it loads. The file joins your library
in the **Inbox** and takes the streamed track's place in every list it
stood in. SoundCloud tracks and Mixcloud shows also have a **▶** button
(and **Play on…** when you right-click) that plays them there in your
browser. Tracks are matched by ISRC when both sides have one, then by
artist and title. If a match is wrong, right-click the track and pick
**Change Match…**.

To keep track of songs you mean to get, right-click a greyed-out track
(or several picked ones) and pick **Add to Wanted**. Right-click a
playlist and pick **Add to Wanted** to use it as a shopping list: its
tracks you don't have go on the Wanted list, and so does anything you add
to it later, each time openDJ signs in or you open it. Tracks you take off
the Wanted list stay off. **Stop Adding to Wanted** leaves what's there.
With a download add-on such as the Soulseek add-on installed, **Add to
Downloads** sits beside it and searches the add-on for each track.

A download add-on's panel lists your **Searches**, then **Downloads**
(everything it is fetching and has fetched, with cancel, retry and clear),
then any page of the add-on's own, such as the Soulseek add-on's
**Sharing**: what you share, and uploads now, waiting and done lately.

Under the playlists, **Signed in as** shows your account; click it to
**Sign out**.

Each service is signed in to with your own app, so openDJ ships no keys:

- **Spotify**: create an app at developer.spotify.com with the redirect URI
  `http://127.0.0.1:8898/callback` and paste its client ID.
- **TIDAL**: create an app at developer.tidal.com with the same redirect
  URI and the scopes `user.read`, `playlists.read`, `collection.read` and
  `search.read`, and paste its client ID. If you signed in before search
  came, sign in again. With an add-on that browses TIDAL installed, the
  TIDAL source signs in through the add-on instead, so one sign-in lists
  your playlists, searches and plays.

  In the TIDAL source, typing in the search box opens a list of matching
  artists, albums and tracks under it. Click an artist to see their top
  tracks and albums (‹ goes back), an album to list its tracks, or a track
  to load it onto a deck; press ↵ to list every track found. **Download**
  on a track's right-click (or on several picked tracks) downloads it into
  your Inbox without loading it: its row shows the progress in the
  waveform's place, and it is analysed once in. Clear the box to see the playlist again. TIDAL tracks show the
  BPM and key TIDAL gives them before they are downloaded; once a track is
  in the library, openDJ's own analysis takes over.
- **Apple Music**: needs an Apple Developer account. Under **Certificates,
  Identifiers & Profiles › Keys**, create a key with **MusicKit** and
  download its `.p8` file. Enter your Team ID, the key's Key ID and the
  file's path, then sign in with your Apple ID on the page that opens. You
  see your library's songs and playlists.
- **SoundCloud**: register an app at soundcloud.com/you/apps with the same
  redirect URI and paste its client ID and secret. You see your Likes, your
  own tracks and your playlists.
- **Mixcloud**: just type your username. You see your shows, favourites,
  listening history and playlists; shows play on mixcloud.com.

openDJ keeps your playlists and the tracks of those you opened, so after a
restart they show straight away. A playlist you open is checked again in
the background and updated if it changed (Spotify, TIDAL, SoundCloud and
Apple Music say when a playlist changed, so unchanged ones aren't fetched
again at all). The refresh button at the top right of the side panel,
beside the service's name, fetches the list of playlists again. Signing out forgets what was kept.

### Your own music server

If your music lives on a **Plex Media Server**, on **Jellyfin** (or Emby),
or on **Navidrome** (or any other server that speaks the Subsonic API, such
as Gonic, Airsonic, Ampache or LMS), openDJ can search it and bring tracks into your library. These
are your own files, so unlike the streaming services they play on decks.

Pick the source in the rail: until it's set up, its panel asks for the
server and sign-in, and **Connect** saves them. You can also fill them in
later in **Settings › Sources**: click **Plex**, **Jellyfin** or
**Navidrome** to open its settings.

- **Navidrome**: the server's address (for example
  `http://192.168.1.20:4533`), your username and your password. The
  password is only ever sent as a salted token.
- **Jellyfin** (or Emby): the server's address (for example
  `http://192.168.1.20:8096`), your username and your password. openDJ signs
  in once and then uses the server's access token.
- **Plex**: the server's address (for example `http://192.168.1.20:32400`)
  and your Plex token. To find the token, open any track's **⋯** menu in
  Plex Web, pick **Get Info › View XML**, and copy the `X-Plex-Token` at
  the end of the address that opens.

Then pick the source in the rail, type in the search bar at the top and
press Return. The cog next to it sets what to search for: **Auto** finds
albums and songs, **Track**, **Album** and **Artist** narrow it down (Artist
lists that artist's albums), and **Playlist** lists your server's playlists
whose name has the text in it (leave it as `*` for all of them). Open an
album or playlist to see its songs.

Each song, album and playlist offers two ways to bring it in:

- **Play** (double-click a song, or its **▶**) loads it onto a deck that
  isn't playing, fetching it into the cache first. A FLAC on your home
  network takes a second or two.
- The **cloud** downloads it into the cache, to play later or offline. A
  filled cloud means it's there. Cached tracks stay out of your library,
  and the oldest go when the cache is full (10 GB for all sources together
  unless you pick another size in **Settings › Sources**). Their waveform, tempo and key are kept as
  long as the file stays in the cache.
- **+ Library** (or **+ Album**) brings it into your library for good:
  `Downloaded/Plex`, `Downloaded/Jellyfin` or `Downloaded/Navidrome` in your
  music folder, one
  folder per artist and album with its cover, or the **Library folder**
  set for the source in **Settings › Sources**. A song already in the cache moves over from
  there instead of downloading again.

Tick several rows to **Download** them to the cache or **Add to Library**
together. openDJ fetches the original files, so a FLAC stays a FLAC.

## How tracks come in

Tracks come into your library in three ways:

- **Your music folders.** openDJ looks through them each time it starts,
  and when you press the circling arrows at the top right of the Library
  sidebar. New files are added, and changed files have their tags read
  again. Add as many folders as you like under **Music Folders** in
  **Settings › Library** with **+** (pick the folder in Finder or your
  file manager), and take one out by selecting it and pressing **−**, or start openDJ with the
  `OPENDJ_MUSIC` environment variable set to one. There's no default folder:
  `~/Music` is where Ableton, GarageBand and other apps keep their samples,
  so openDJ only looks there if you add it. When a folder is no longer looked through,
  its tracks leave your library, except ones you rated, played, staged or put
  in a list. The files stay where they are.
- **Files.** The **Files** source in the rail browses any folder on your
  computer. Load or drag a track from there to add it.
- **Another DJ app.** openDJ can bring in your VirtualDJ library (see below).

Bringing a track in only reads its tags: title, artist, album, genre, year,
key, BPM, rating, comment and cover art. It is quick, and nothing is played
or analysed yet.

## Stages: Inbox, In Prep and Play Ready

Stages take new music from wherever it lands to tracks that are ready to
play. Set them up in **Settings › Library › Stages**:

- **Inbox**: the folder where new music arrives, such as Downloads, a
  Soulseek folder, or where purchases land.
- **In Prep**: where tracks you are preparing are kept.
- **Play Ready**: where prepared tracks are kept. Its subfolders
  (such as `Albums`) stay as they are.

Every track gets the stage of the folder it is in. What's still to do is
under **Intake** in [Library Health](library-health.md): **Wanted**,
**Inbox** and **In Prep**, each with its track count. To see one stage in
any list, use the **Stage** chip on the filter bar: set it to **Play
Ready** for a gig and it stays so, even after a restart.

Right-click tracks and point at **Prepare** to move them along: **To
Inbox**, **To Prep** or **To Play Ready**. The Intake pages have the same
as buttons for every track listed, and you can drag tracks onto a stage
there.

1. **To Prep** for inbox tracks worth keeping. Tracks you don't want go to
   [Quarantine](library-health.md#quarantine).
2. In In Prep, prepare each track: tags, cover, rating, tempo and key. Show
   the **Prep** column (right-click a column heading) for a dot each for
   tags, rating, and tempo and key; tracks in In Prep are analysed in the
   background, so tempo and key fill in on their own. The In Prep list has
   its own columns, to see what each track still needs: **Grid** (✓ locked,
   ✓ edited, ? check when the analysis wasn't sure, the number of tempo
   sections, or detected), **Cues** (how many hot cues), **Tags** (✓ with a
   genre and at least one of your tags) and **Cover**. Pick other columns
   from the header's menu as in any list; In Prep keeps its own set.
3. **To Play Ready** when it's ready.

**To Prep** and **To Inbox** also move a track back a stage, and
**⌘Z** (Ctrl+Z on Windows and Linux), or **Edit › Undo** on a Mac, takes
back the last change.

Files only move between the folders when **Move files** is on. Leave it
off while another app, such as VirtualDJ, still uses them: tracks change
stage in openDJ at once, their moves wait, and they are made when you turn
it on. Files going from the inbox to In Prep are renamed `Artist - Title
(Remix)` from their tags, unless you turn **Rename files** off. A file is never moved over another one.

Search with `stage:inbox`, `stage:prep` or `stage:playready` (the older
`stage:triage` and `stage:collection` work too), and
`is:prepped` for tracks with tags, rating, tempo and key.

## When tracks are analysed

Tracks in In Prep are analysed in the background. Any other track is
analysed the first time it is loaded on a deck: its waveform,
tempo and beat grid, and its key when the tags don't have one. It plays
while that happens, and the waveform fills in as it goes. The result is
saved, so the track loads at once next time.

**Settings › Library › Storage** shows how
the disk with your music is used: your music, the analysis results, high
quality stems, tracks played from your servers, everything else, and how
much is free. **Manage** clears the analysis results, the stems or the
played tracks, each after saying what it costs, and **Show cache folder**
opens the folder they are kept in.

**Analysis cache** in **Settings › Library › Analysis** picks how much of
each analysis is kept on disk. **Fast loading** keeps the detailed waveform.
**Save space** keeps a smaller waveform with the same tempo, grid, key,
loudness and beats, about 85% less disk, and rebuilds the detail in a second
or so when a track loads; the deck shows the smaller waveform until then.
**Compact existing** shrinks tracks analysed before; it stops while a deck
plays and carries on where it left off when run again. Older openDJ releases
analyse compact tracks again when they load them. Stems have their own
storage setting.

Grids, keys and cues brought in from VirtualDJ are used as they are, so
those tracks don't wait for analysis.

The beat grid stays at one steady tempo unless the track really drifts,
as live drums and older recordings do; only then does it get tempo
sections, and its BPM in the list shows a ~ (as in VirtualDJ). With
**Beat detection** set to **Neural** (the default, in
**Settings › Library › Analysis**), openDJ then listens for each beat and downbeat
with Beat This!, so bar 1 starts on a downbeat. That takes a few seconds
more, after the waveform appears: the track plays on its first grid
meanwhile. The first time, openDJ downloads the model (about 11 MB).

Beat This! also sets the tempo, from the beats it hears, which suits slow
and soft music (ambient, acoustic) far better than the standard detector.
Tempos are kept within **BPM range** (**Settings › Library › Analysis**, 60 to 180
BPM unless you change it): a faster reading is halved, a slower one
doubled.

### Grid modes

Each track's grid follows its tempo in one of three ways:

- **Auto** (the default): one steady tempo unless the track really drifts
  for a while, as described above.
- **Fixed**: one tempo for the whole track, always. Use it when Auto split
  a steady track into sections.
- **Flexible**: the grid follows the beats bar by bar, so it stays on a live
  drummer who pushes and pulls the tempo.

Pick a track's mode in the **Edit Grid** popover or the grid menu
(**Fixed · Auto · Flexible**), or right-click tracks in the list and choose
**Grid**. The grid changes at once: openDJ keeps the beats it heard, so it
doesn't need to listen again, and **Undo** brings the old grid back. Tracks
without a mode of their own use **Grids** in **Settings › Library › Analysis**. A
locked grid keeps its grid whatever the mode. Search `grid:fixed` or
`grid:flexible` to list the tracks set to a mode.

Where the tempo changes, the scrolling waveform labels it: a gray tab with
the new BPM, in whole numbers. A label only appears when the whole number
changes and at least 16 bars after the last one, so a drifting track shows a
few labels, not dozens; the first tempo is labelled too, so you can see
where it went from. When the change comes on or within 2 beats of a phrase
flag, the BPM joins the flag instead (**DROP · 124**). The overview marks
each label with a small tick along its top. While you edit the grid, every
tempo change is labelled, to a tenth of a BPM. Turn them off with **BPM
labels** in the drop-down on the waveforms button.

**Lock** (key **L** in Prep) keeps a grid as it is: a locked grid can't be edited,
and analysing the track again leaves it alone. Grids imported from another
app come in locked (from Mixxx, only the ones you locked there); **Unlock**
in the Edit Grid popover frees one, and so does starting to edit it.
**Reset** throws away your edits or the imported grid and uses openDJ's own.
For many tracks at once, right-click them and pick **Grid › Use openDJ's
Grid**: openDJ analyses them again and replaces imported or edited grids
with its own, locked so the next import sync leaves them alone. A detected grid that fits the beats poorly says **Check
by ear** in the Edit Grid popover.

To check a grid by ear, turn on the click (key **M** in Prep): the deck
clicks on every beat of the grid, higher on bar 1, through the deck's
fader and cue like the music. If the clicks drift off the music, fix the
grid while it plays.

### Edit Grid

The quickest way to fix a grid is the pencil in the bottom corner of each
deck's big waveform (left for decks 1 and 3, right for 2 and 4). It stays
dimmed until you point at it. Click it, or press **G** for the master
deck, to start editing: the beat lines run through the waveform, bar lines
in lilac, and the pencil lights up. While you edit:

- **Drag the waveform** to move the grid under the music; the audio slides
  and the beat lines stay put until you let go. Hold **Alt** (⌥) to scrub as
  usual instead.
- **Set Downbeat** in the Edit Grid popover makes the beat at the play line
  bar 1, and the two arrows under it move bar 1 a beat earlier or later
  (the beats stay where they are).
- **Reset** goes back to the detected grid.
- **Show Editor** opens the grid editor; **Hide Editor** closes it. The
  last button in the top bar's view pill does the same (its caret picks
  Stems or Grid Editor in 2-Deck).

### Grid editor

The grid editor shows under the FX bar, in the slot it shares with the
[Stems bar](stems.md#stems-bar). In 2-Deck it has deck 1's tools on the left
and deck 2's on the right, with the **Stems | Grid** switch between them;
in 4-Deck it shows the deck whose
pencil opened it, and Prep shows deck 1's. At each outer edge are the grid
**Type** (click it to pick **Auto**, **Fixed** or **Flexible**) and
**Reset**. Then four groups:

- **BPM**: the tempo with **Tap** beside it (tap along to set it), and
  **½** and **×2**.
- **Downbeat**: **Set** makes the beat at the play line bar 1; the arrows
  move bar 1 a beat either way.
- **Anchor**: an anchor is where the tempo changes, for a live track that
  speeds up or slows down. **Add** puts one on the beat at the play line,
  the crossed pin removes the one there, and the arrows move the nearest
  one a little earlier or later: the beats either side stretch to meet it.
- **Grid**: **Set** puts a beat at the play line, **Clear** takes the grid
  away (for a track with no steady beat; Undo or **Reset** brings it back),
  the arrows nudge the whole grid a little earlier or later, and **½**
  between them moves it half a beat, for a grid sitting on the off-beat
  hats instead of the kick.

Point at a button to see what it does, and its key.

Click the pencil again or press **Esc** to finish editing. Editing keeps
whatever zoom the waveform is at, and loading another track finishes it.
In the [Prep layout](layouts.md) the grid is always open for editing while
it is unlocked, and the metronome turns on by itself there and back off
once the grid is locked. Controllers and keyboard shortcuts can use
`edit_grid` (the `beats_edit` control), and set the grid mode with
`beats_mode` (0 Auto, 1 Fixed, 2 Flexible).

To analyse tracks yourself, right-click them and choose **Analyze Track**
(or **Analyze 12 Tracks** when you picked several), or right-click a
list, folder or stage and choose **Analyze All**. **Analyze Track**
analyses the tracks again from scratch in the background, one at a time:
tempo, beat grid, key, loudness, mini waveform and phrases. **Analyze All**
skips that work for tracks analysed before, which keep their analysis, so
running it again on a folder only analyses what is new. A grid you edited
and a key you typed in or got from the tags stay as they are. While it runs, each waiting
track has a gray dot by its title (lilac and pulsing while it is being
analysed), and the footer's ring shows how far along it is (see
[Background work](#background-work)).

A track with no cover also gets one: openDJ takes the first cover it finds
online, if it is at least 600 pixels, and saves it in the file's tags. When
the first one is smaller the track is left without, so you can pick one
yourself from the cover dialog in **Info**.

A track with no lyrics gets the closest ones on
[LRCLIB](https://lrclib.net), saved as an `.lrc` file beside it (see
[Lyrics](lyrics.md#when-tracks-are-analyzed)). Pick others with **Find…** in the
Lyrics tab.

## Phrases

Once a track has a beat grid, openDJ splits it into phrases of whole
bars: intro, build (up), drop (peak), chorus (main groove), verse, break
and outro. Each deck's overview shows them as a bar under the minute dots:
deep blue for the intro and outro, violet for a build, rose for a drop,
green for a chorus, gold for a verse and tangerine for a break. Phrases
are 8 to 32 bars long, so a short fill never gets one of its own.
openDJ listens for changes in the bass, the level and the chords, so a
new part starts where the music changes even when it doesn't get louder,
and it matches parts that come back: a second verse is a verse too. They are saved in your
library with the track, and move with the grid when you edit it.

Rest the pointer on a deck's overview to see the phrase under it: its
kind, how many bars it runs and where it starts and ends.

The scrolling waveforms flag where each phrase starts: a line in the
phrase's color and a small tab with its name (INTRO, BUILD, DROP and so on)
just under the bar numbers. Between flags the waveform is left as it is. In
4-Deck, where the waveforms are thin, only the lines show.

Pick which show with **Phrases** in the drop-down on the waveforms button
in the top bar: **Overview** for the bars, **Waveform** for the flags,
**Both** or **Off**. It applies to every deck.

## Bringing in a VirtualDJ library

Open **Settings › Library › Import**. It lists the imports you set up,
one line each. Press **Add import…** and pick **VirtualDJ** (apps found on
this computer come first). Its page opens in place, with **‹ Imports** to
go back:

- **VirtualDJ library.** openDJ looks for `database.xml` in
  `~/Library/Application Support/VirtualDJ` (or `~/.vdj` on Linux). Choose
  another file if yours is elsewhere.
- **Bring in.** **Everything**; **Tracks and lists**, which leaves cues,
  loops and grids out for prepping again here; or **Prep only**, which puts
  cues, loops and grids on tracks you already have and adds no tracks or
  lists. When your ticks under What comes in match none of them, none is
  picked and What comes in says **Custom**.
- **What comes in** opens a page with a switch for each part VirtualDJ
  keeps: new tracks, hot cues, saved loops, beat grids, colors, ratings and
  plays (rekordbox adds memory cues and phrases). A part you switch off later leaves what
  already came in as it is.
- **Lists › Choose…** Every playlist, virtual folder, filter folder (as a
  smart list) and history session is in a tree with a tick box. Ticking a
  folder ticks everything in it, and **All lists** at the top does the lot.
  History is grouped by year. Everything starts ticked except filter
  folders, whose searches may not mean quite the same here. Lists you add in
  VirtualDJ later come in ticked.
- **Updates.** **Keep in sync** reads VirtualDJ's library again each time
  openDJ starts after it changed. **Import once** reads it now, and again
  only when you press **Import again**, for moving over for good.
- **When both changed** opens a page for a track changed in both apps:
  - **When tags differ:** VirtualDJ's titles, ratings and colors win while
    you still use it, or openDJ's.
  - **Cues:** **Merge** keeps cues you set in openDJ and takes VirtualDJ's
    on the rest. **VirtualDJ** replaces yours. **openDJ** only takes
    VirtualDJ's on tracks with no cues.
  - **Beat grids:** VirtualDJ's unless you edited the grid here, or
    **openDJ**, which only takes VirtualDJ's on tracks with no grid.

Press **Import**. Each track keeps VirtualDJ's tags, stars, color, comment,
play count, dates, BPM, beat grid, key, hot cues with their names and
colors, saved loops, gain, and its remix and automix points. Anything
VirtualDJ leaves empty is filled in from the file's own tags. The lists go
into a **VirtualDJ** folder, and history into the History tab. A VirtualDJ
folder that holds songs itself becomes a folder whose first list, with the
same name, holds those songs.

openDJ only ever reads VirtualDJ's files. With **Keep in sync**, openDJ
checks its files each time it starts and brings in what changed.
Tracks are matched by their file, so nothing is added twice. Grids and cues
you edited in openDJ are kept. The VirtualDJ folder is made again each time,
so change those lists in VirtualDJ, or copy one out of the folder to keep
editing it in openDJ.

Once it's on, VirtualDJ's switch in the list is on and its options stay
there to change; each change brings it in again. The switch, or **Stop**,
leaves what came in but stops updating it. **Remove…** takes out
the VirtualDJ folder and history, VirtualDJ's cues, grids and markers, and
the tracks only VirtualDJ had. Tracks in your own lists or music folder
stay.

### Lists of online tracks

Streamed tracks (TIDAL and VirtualDJ's other online catalogues, or TIDAL,
Spotify and the other streaming services in rekordbox) have no file to
play, so they stay in their lists as placeholders, in their place. A
placeholder is greyed out and shows its service (**TIDAL**) where the album
would be. It keeps the artist, title and length the app saved, and the
service's own track id. Double-click one to open it on the service's site,
or to download it and load it onto a deck through an add-on that plays that
service's tracks (dragging it onto a deck works too). The download takes
its place in the list.
Lists made only of streamed tracks come in too, marked **online only** in
the list picker.

When the song comes into your library later (you buy it and it lands in
the inbox, or a scan finds the file), the placeholder becomes that track,
in the same place. openDJ matches by ISRC when both sides have one, then by
artist and title at the same length (within 2 seconds). While you're signed
in to TIDAL or Spotify, openDJ asks the service for its tracks' ISRCs, so
the match is sure. If a match is wrong, or one is missed, right-click the
track and pick **Change Match…**.

Placeholders aren't put on the **Wanted** list for you: right-click one
(or several) for **Add to Wanted** or **Add to Downloads**, or right-click
the list in the tree to add every placeholder in it. To have every
streamed track in the app's playlists go on the Wanted list, turn on **Add
streamed tracks to Wanted** under that app in Settings › Library › Import.
New ones join at each import; tracks you take off stay off. History is
never added: what you played isn't always what you want to keep.

The Wanted list holds only what you put there: tracks you clicked Buy on
and tracks you added with **Add to Wanted**. It's under **Intake** in
Library Health, and in the stores' tree while the stores are on. The search
box narrows it. A track leaves the list once your library has it; to
take tracks off by hand, pick them (⌘A picks all) and right-click for
**Remove from Wanted**.

### Downloading Wanted tracks

With the TIDAL add-on installed, right-click tracks on the Wanted list and
choose **Download from TIDAL**. openDJ looks for each one on TIDAL by its
ISRC, else by its title and a length within 3 seconds, and downloads only
the same recording: a remix or a radio edit isn't taken instead. The row
shows how far it got, then the track goes to the **Inbox** stage and comes
off the Wanted list. A track TIDAL doesn't have says **Not on TIDAL** and
stays on the list. **Download from** a download source (Soulseek, yt-dlp)
searches that source instead. **Open in Spotify** (or the track's store)
opens its page.

### Buying Wanted tracks

Pick tracks on the Wanted list, right-click and choose **Buy Track** (or
**Buy N Tracks**). openDJ looks for each track in the stores it knows: the
artist's own site and Bandcamp, Mirlo, the iTunes Store, Qobuz, Bleep,
Boomkat, Beatport, Juno Download, Traxsource and Amazon Music. It finds
tracks by their ISRC on MusicBrainz, by Bandcamp's and the iTunes Store's
search, and opens a search on the stores it can't ask.

For each track it chooses a store that has it, preferring the artist's
own site, Bandcamp and Mirlo, where most of the money goes to the artist,
then the store whose files reach your library fastest, then lossless
files. A store that doesn't have the track only shows up as **Try**, to
search there. Click a track's store to choose another one it's sold on.

The tracks are grouped by store. **Open** opens the first track's page:
add it to the store's cart, then press **Next** for the next one. Click a
track to open just its page. Check out once on that store when they're all
in the cart. openDJ never sees your payment, and its links carry no
referral codes.
Tracks you opened show **Buying on …** for a week.

Turn on **Bring purchases into Inbox** and what you download into
Downloads afterwards is filed into your music folder, goes to the
**Inbox** stage and comes off the Wanted list, matched by ISRC or by
artist, title and length. Zips are unpacked. It takes only files that
arrive after you turn it on. On a Mac, **Also take purchases from the
Music app** does the same for iTunes Store purchases the Music app
downloads, taking only tracks you are buying and leaving them where the
Music app keeps them.

## Bringing in a rekordbox library

**Import from rekordbox** works the same way. openDJ reads rekordbox 6 and
7's own database, `master.db`, which it finds where rekordbox keeps it
(`~/Library/Pioneer/rekordbox` on a Mac, `AppData\Roaming\Pioneer\rekordbox`
on Windows). For rekordbox 5, or if the database can't be opened, export
your library from rekordbox (**File › Export Collection in xml format**)
and choose that file in the first step.

From `master.db` each track keeps its tags, stars, color, comment, play
count, date added, key, My Tags (each category a tag group, see
[Your tags](#your-tags)), hot cues A to H
with their names and colors, memory cues, saved loops, its beat grid with
any tempo changes, and rekordbox's phrases (Intro, Verse, Chorus and so on,
shown on the waveform as openDJ's own phrases are). Playlists come in their
folders, intelligent playlists as smart lists where openDJ's search can say
the same thing, and history into the History tab. An XML export holds
tracks, grids, cues and playlists, but no phrases, history or intelligent
playlists.
## Bringing in a Mixxx library

**Import from Mixxx** works the same way. openDJ reads Mixxx's
`mixxxdb.sqlite` (only reading it, so Mixxx can stay open), which it finds
where Mixxx keeps it: `~/Library/Containers/org.mixxx.mixxx/Data/Library/Application Support/Mixxx`
or `~/Library/Application Support/Mixxx` on a Mac, `~/.mixxx` on Linux and
`AppData\Local\Mixxx` on Windows.

Each track keeps its tags, stars, color, comment, play count, dates, key,
hot cues with their labels and colors, saved loops, the main cue (as a
memory cue), intro and outro (as sections) and its beat grid, whether a
steady grid or a beat map with tempo changes. Playlists come in a
**Playlists** folder, crates in a **Crates** folder, and history sessions go
to the History tab. Auto DJ's queue stays in Mixxx.

## Bringing in a Traktor library

**Import from Traktor** works the same way. openDJ reads Traktor's
`collection.nml` (only reading it), which it finds in the newest
`Documents/Native Instruments/Traktor x.y.z` folder on a Mac or Windows. If
yours is elsewhere, choose the file in the first step.

Each track keeps its tags, stars, color, comment, play count, dates, key,
hot cues 1 to 8 with their names, saved loops, its beat grid, other cues (as
memory cues) and fade in and fade out (as Automix points). Playlists come in
their folders, folders within folders just as Traktor shows them. Traktor's
own `_LOOPS` and `_RECORDINGS` lists and its smart lists stay out.

## Bringing in a djay Pro library

**Import from djay Pro** works the same way. openDJ reads a copy of djay's
`MediaLibrary.db`, so djay can stay open and its library is never changed.
It finds it in `Music/djay/djay Media Library.djayMediaLibrary` on a Mac or
`Music/djay/djay Media Library` on Windows. If yours is elsewhere, choose
the file in the first step.

Each track that is a file on this computer keeps its title, artist, album,
genre, BPM, key, rating, year, comment, hot cues 1 to 8 with their names and
colors, saved loops (as memory cues), Automix start and end (as Automix
points), play count and color. When you set the first downbeat in djay, the
grid starts there. Playlists come in a **djay Pro** folder, in djay's order
and with djay's folders, and djay's history comes as one session per set.
Tracks streamed from TIDAL, Beatport, SoundCloud or Spotify show in their
lists as streamed tracks, with their artist, title and length.

## Bringing in a Serato DJ library

**Import from Serato DJ** works the same way for Serato DJ Pro and Serato
DJ Lite 4 and 5. openDJ reads a copy of Serato's library, `master.sqlite`
in `Library/Application Support/Serato/Library` in your home folder, so
Serato can stay open and its library is never changed. A library from
Serato 3 or older needs opening once in Serato 4 or 5 first, which brings
it up to date.

Each track keeps its tags, BPM, key, rating, color, play count and the date
it was added. Hot cues 1 to 8 (with their names and the colors Serato
shows), saved loops (on pads 9 to 16, in Serato's loop order), the beat grid
and its lock, and the track gain come from the file's own Serato tags, the
same ones Serato reads. Crates come in with their sub-crates in folders,
smart crates (off at first) as the tracks they last held, and each History
session as a day of history. Tracks streamed from Spotify, TIDAL and other
services show in their lists as streamed tracks.

When `master.sqlite` can't be read, openDJ reads the older files Serato
still writes when it quits: `database V2` and the crates in `Music/_Serato_`
and in the `_Serato_` folder of each connected drive. Those have no History,
and the preview line says so.

## Bringing in an iTunes or Music library

**Import from iTunes** works the same way for iTunes and the Music app on a
Mac, and iTunes on Windows. openDJ reads the library's XML file (only
reading it):

- **Music app:** choose **Music › Settings › Advanced** and turn on **Share
  Library XML with other applications**, so Music keeps
  `Music/Music/Library.xml` up to date. Or choose **File › Library › Export
  Library…** once and save `Library.xml`.
- **iTunes:** it keeps `iTunes Library.xml` (or `iTunes Music Library.xml`)
  in its `Music/iTunes` folder by itself.

openDJ looks in those places, and for an exported `Library.xml` in your Music
folder or on the Desktop. If yours is elsewhere, choose the file in the first
step. When Music's file changes, openDJ reads it again at its next start.

Each track keeps its title, artist, album, genre, grouping, composer,
comments, year, track and disc number, BPM, stars (not the ones Music worked
out from the album), play count, date added and when it was last played. The
file has no cues or beat grids, so openDJ analyses the tracks as usual.
Playlists come in their folders, folders within folders. Music's own lists
(Library, Music, Purchased, Genius and the like) stay out. Smart playlists
are off at first; ticked, each comes in as a plain list of the tracks it held
when Music last wrote the file. Podcasts, audiobooks, videos and voice memos
stay out. Apple Music songs you added but don't have as files (and protected
downloads, which openDJ can't play) show in their lists as streamed tracks,
with their artist, title and length.

### The same song from two apps

When a second app's library has a different file of a song you already have
(the same artist and title, ignoring case and punctuation, and a length
within two seconds), openDJ doesn't add it twice. The copy already in your
library stays, and the second app only fills in what it left empty. Its
lists point at that copy. Its grid is only used when the track has none from
another app, and its hot cues come in as memory cues when the track already
has hot cues, so nothing is lost. Removing the second import takes out what
it added and leaves the track as it was.

## The tree

The library's tree has these parts:

- **All Tracks**, with how many tracks you have. The **Stage** chip on the
  filter bar narrows it (or any list) to Inbox, In Prep, Play Ready or
  tracks with no stage; **Wanted** and the stages' to-do lists are under
  Intake in [Library Health](library-health.md).
- **Crates**: lists for sorting your music, such as Yoga, Journeys, Dance
  or a style. A crate has no order of its own (it sorts like
  All Tracks) and holds each track once. The **+** beside the heading adds
  a crate or a **Crate Folder**; crates have a box icon, or the one you
  pick.
- **Playlists**: running orders, for gigs or anything else. A playlist
  keeps the order you add tracks in, and a track can be in it twice. Its
  icon is always lines with a note. The **+** beside the heading adds a
  playlist, a smart playlist or a folder. Your smart lists are here too.

Right-click any folder for **New Crate**, **New Playlist** or **New
Folder**, so folders can hold folders and a folder can hold both. Right-click
a list for **Make It a Crate** or **Make It a Playlist** (a playlist that
becomes a crate keeps each track once).

Crates, playlists and folders stay in the order you put them. Drag one
and a lilac line shows where it will land: drop it on the top or bottom
edge of a row to put it before or after that row, or on the middle of a
folder (outlined in lilac) to put it first inside. Hold it over a closed
folder for a moment and the folder opens; near the top or bottom of the
tree, the tree scrolls. Drop it on the **Crates** or **Playlists** heading
to take it back to the top (a crate's top is Crates, a playlist's is
Playlists; a folder can go under either). The list stays selected where it
landed. Without dragging, press ⌥⌘↑ / ⌥⌘↓ (Ctrl+Alt+↑ / ↓ on Windows
and Linux) while the tree has the keys to move a list up or down.
Shift-click or ⌘-click (Ctrl-click) more lists to pick several; dragging
and those keys then take them all together. A new
crate, playlist or folder starts at the top of the folder or section you
make it in, with its name ready to type over. **Delete…** on a list's
menu asks first and says what goes with it; the tracks stay in your
library.
- **Imported**: other apps' lists (a folder per app) and **Tags** (one
  list per hashtag the files carry). They are read-only, because the app's next import makes them
  again, so they show a padlock and dimmer names. To keep an app's lists as
  your own (say, once you stop using that app), right-click any of them and
  pick **Make These Lists Mine**: they move to Playlists and can be changed, and that
  import keeps bringing in tracks, cues and grids but no more lists.
  Turning the import off and on again brings its lists back.

Everything starts closed, and the tree remembers which folders you left
open. Drag tracks onto a crate or playlist to add them. Or right-click tracks and point at **Add to playlist**: a
panel opens beside the menu with the lists you added to most recently at
the top. Type to find one, or pick **New crate** to make one with the
tracks in it. **Show in playlist** lists the crates and playlists a track
is in and opens the one you pick.

Hold <kbd>⌥</kbd> (Alt on Windows and Linux) as you drop tracks dragged out
of the open list or the Lists tab to **move** them: they go into the list
you drop them on and leave the one they came from. The row you hover says
**Add 3** or **Move 3**. A playlist leaves out tracks it already has; the
note that says so has **Add them again** to add them anyway.

To take tracks out of the open crate or playlist, pick them and press
Delete, or right-click them for **Remove from this list**. A playlist listed
by **#** (click the heading), with no search or filter on, can also be put
in a new order by dragging its rows up or down.

After each add, move or removal a note at the bottom of the list says what
happened, with **Undo**; ⌘Z (Ctrl+Z) takes it back too.

**Go to Artist** and **Go to Album** on the track menu show the whole
library narrowed to that artist (any track they're on) or album, with
a chip on the filter bar; clear the chip to see everything again.

A track can be in as many crates as you like, and the **Crates** column
(right-click a heading) shows which ones it is in. Search with
`crate:yoga` for tracks in a crate with "yoga" in its name, `crate:=yoga`
for that crate only, and `crate:""` for tracks in no crate yet.

### The side panel

The panel on the right of the track list has tabs. **Queue**, **Lists**,
**Info** and **Tags** show at first; right-click the tab titles to switch
on **Match**, **Tonight**, **Notes**, **Requests** and **Lyrics**, switch
any off, or drag them into another order.

- **Queue** is the list [Automix](automix.md) plays.
- **Lists** holds a list beside the track list, so you can build it while
  you browse anywhere else (see below).
- **Info** shows the selected track's fields (**Track**) and its file
  (**File**); **Tags** its stage, crates and tags, to tag tracks quickly.
- **Match** is about the track playing now (or, with **Selected**, the
  track selected in the list): its versions, the tracks you played next to
  it, and the 30 tracks in your library that mix best with it, by key and
  tempo. Tracks on a deck and tracks played tonight are left out. Drop a
  track on it to link the two as versions.
- **Tonight** lists the tracks played in this [History](#history) session,
  the last one first, with the time each was played.
- **Notes** is a text pad for the gig, saved as you type.
- **Requests** is one list of requests for the gig: what guests ask for
  (**Guest**), songs that must play (**Must**), songs that must not
  (**Never**) and karaoke singers (**Sing**). Press **+ Add**, type
  "Artist - Title" (either way round, or just the title), pick the kind
  and add who asked or when. Each line says whether your library has it:
  drag a found one to a deck or double-click it to load it; right-click a
  missing one to find it or put it on Wanted. A request is struck through
  once its track has played, or when you mark it played. A deck that loads
  a track on a **Never** line says **On Do not play**.

### Lists tab

The **Lists** tab shows **Picks** or one of your playlists; the button at
its top picks which.

**Picks** is a scratch list, kept until you clear it, even after you quit.
Drag tracks into it, or pick tracks and press <kbd>S</kbd>; drag its rows
to change their order, and Delete takes the picked ones out. **Clear**
empties it, and **Save** keeps it as a playlist named Picks at the top of
Playlists, shows that in the tab and starts new, empty Picks.

Pick a playlist with the button at the top, drag it from the tree onto the
Lists tab, or right-click it and choose **Show in Lists Tab**. What you
drop, reorder or take out there changes that playlist straight away.
Taking out every track asks first; anything else has **Undo** and ⌘Z
(Ctrl+Z).

Drop tracks on the **Queue** or **Lists** tab title to add them to the end
of its list. Hold them over the title for a moment and the tab opens, so
you can drop them at a spot in the list instead.

### History

Every track that plays on a deck for 30 seconds goes into that night's
history session, named after when it started (such as "Sat 31 Oct 2026,
22:15"), in the History tab beside the tree. A session opens in the order
you played it: the **#** column is the play order and **Played At** the time
each track was played. Click any heading to sort by it, and **#** to go back
to the order played. History sessions have their own columns, so changing
them doesn't change your other lists. Playlists and crates open in their own
order too, and the library keeps its sort.

Right-click a session, playlist or crate and pick **Export to Spotify
Playlist** to make a private Spotify playlist of it in that order. openDJ
finds each track on Spotify by its ISRC, then by artist, title and length;
the list's header says how many went in and names those Spotify doesn't
have, and the new playlist opens in your browser. If you signed in to
Spotify before this was added, sign out and in again so openDJ may make
playlists.

Pick a session and **File › Export › YouTube Chapters…** to save its
tracklist as chapters for a video's description, such as a set you
streamed or filmed: one `0:00 Artist - Title` line per track, timed from
when each was played, the first at 0:00. openDJ follows YouTube's rules:
a track played for under 10 seconds joins the one before, and the
message under the list's header says when a set has fewer than the three
chapters YouTube needs. A recording picked in **Mixed Sets** gets its
chapters from its tracklist instead, saved beside it.

### Playlist files

Right-click a playlist, crate, folder, history session, album or mixed set
and pick **Export as M3U8…**, then the folder to save it in. A list becomes
one `.m3u8` file named after it; a folder becomes a folder of them, with
its folders inside. Tracks kept in the file's folder or below it are
written with paths from there, so a USB stick with the music beside the
list works on any computer; the rest are written in full. Online tracks
in a list have no file, so they go in as a note with their name and
service.

To bring a list in from another app, pick **Import Playlist File…** from
the **+** beside Playlists. openDJ reads M3U, M3U8, PLS and XSPF (from
VLC, foobar2000, Winamp, Serato and others), makes a playlist with the
file's name and finds each track in your library: by its path, by its
path from the file's folder, then by its file name. Files on disk that
aren't in your library yet join it. The list's header names any tracks
it couldn't find.

### Taking your library to another app

**File › Export › rekordbox XML…** (or right-click **All Tracks** and pick
**Export as rekordbox XML…**) saves your whole library as one
`rekordbox.xml` file: every track with its tags, rating, color, comment,
date added and play count, its beat grid (one marker per tempo change, so
a grid that changes tempo comes across), hot cues with their numbers and
colors, memory cues and saved loops, and every crate, playlist and folder
in its tree. Right-click a single list or folder to save just that one.

To open it in rekordbox, pick the file under **Preferences › Advanced ›
Database › rekordbox xml**, turn on **rekordbox xml** under **Preferences ›
View › Layout**, and it shows as a node in rekordbox's tree. Library
tools such as Lexicon and Rekord Buddy read it too and convert it to
Serato, Traktor, Engine DJ and VirtualDJ. A few things don't fit the
format:

- Your tags go into the comment as `/* Tag / Tag */`, the way rekordbox
  writes its own My Tags there.
- rekordbox has eight hot cues (A to H) and eight track colors: pads 9
  and up come across as memory cues, and a track's color as the nearest
  of the eight.
- Phrases, stems, stages and online tracks with no file are left out.

## Library Health

[Library Health](library-health.md), the cross under Library in the
rail, finds what needs fixing in your library: duplicates, junk in names,
missing or poor tags, covers, low bitrates, files that went missing, and
more.

## Search and filters

Search, the filter bar and smart lists have a page of their own:
[Filtering tracks](filtering.md).

## Picking several tracks

Click a track to pick it, **shift-click** another to pick every track in
between, and **⌘-click** (Ctrl-click on Windows and Linux) to add or drop
one track at a time; ⌘A picks the whole list. Right-click, drag, rate or
add to a playlist and it applies to every picked track. Sorting or a
refreshed list keeps the same tracks picked. With several picked, the list's
heading says how many and their total time ("12 selected · 1h 14m") in
place of the whole list's time.

The track menu's **Rating** and **Color** rows set every picked track at
once; the colors are the ones `color:red`, `color:blue` and so on search for.

A track's color shows as a dot in the **Color** column (headed ●, sorted
red, orange, yellow, green, cyan, blue, purple, pink). **Settings › Library ›
Track color** changes that to a strip at the row's left edge or a soft tint
of the whole row, or turns it off; color searches work either way.

## Track info

The **Info** tab on the right of the browser shows the picked track (or
the track on a deck) and lets you edit it in place. The rating is under the
title. Below, three tabs keep everything in view without scrolling:

- **Track**: track, artist, remix, album and genre, then year and track
  number, BPM and key, gain and time, two to a line.
- **Tags**: your tag groups, grouping and the comment. Each tag is a
  chip: **×** takes it off, and the **+ tag** box adds one (or several,
  with commas between), suggesting tags you already use.
- **File**: format, audio, size, the file (with Show in Finder), its folder,
  plays, when it was added and last played.

openDJ remembers the tab you were on. Tags go into the file as well as your
library.

The magnifier at the top right looks the track up online. It turns into a
spinner, and a line above the fields says what it's doing (listening to the
track, searching MusicBrainz, checking Discogs, finding the genre), then what
it found. Fields it would change are marked ● and wait for **Apply**. It
needs an artist and a title to search by, unless you add an AcoustID key in
**Settings › Library** so it can match the track by its sound.

Pick several tracks and **Info** edits them together. A field they share
shows its value; one that differs says how many values it has. Type a value
to give it to them all, or click **▾** to pick one of the values they have
(with how many tracks have it), keep each track's own, or clear it in all.
Changed fields are marked in lilac (a tab with changes gets a dot) and wait
for **Apply** (or **Discard**).
Apply writes them to your library and the files' tags in one go, and
⌘Z takes the whole change back. Fields you typed this way are left alone by
Clean up and Look up online. The stars set the rating of every picked track
at once.

Tags work on all the picked tracks at once, with no Apply. A tag on only
some of them shows how many have it ("dreamy 5/12"): click it to put it on
all. **×** takes a tag off all of them, and **+ tag** adds one to all.
⌘Z takes a tag change back. You can also right-click tracks and choose
**Add Tag**: it lists the tags you added lately, then the ones you use most,
and you can type to find one or make a new one.

## Fixing names

Right-click one or more tracks and choose **Fix Names…** to tidy their names
in one go. Pick a tool, choose **In**: all names (track, artist, remix and
album) or one field such as Genre or Comment, and watch the preview:

- **Find and Replace**: what to find and what to put instead (leave it empty
  to take it out). **Match case**, **Whole words**, and **Pattern** for a
  regular expression, where `$1` in the replacement puts back what the first
  brackets found.
- **Change Case**: Title Case (small words like "of" and "the" stay lower,
  DJ, MC and UK stay in capitals, names like McCartney are kept), Sentence
  case, UPPER or lower.
- **Remove Brackets**: takes out what's in (round) and [square] brackets.
- **Swap Artist and Title**: for tracks that have them the wrong way round.

**Review** opens the review table: untick what you'd rather keep, then
**Apply**. Undo takes the whole change back. A track or artist name is never
emptied.

## Columns

Right-click any column heading to choose which columns the list shows, your
tag groups included, or **Reset columns** to go back to the default. Drag a
divider on a heading's right edge to make that column wider or narrower (the
columns after it move along and keep their widths), and drag the heading itself
to move it. Click a heading to sort by it. openDJ remembers your columns.

## Your tags

Tags sit in groups you make in **Settings › Library › Tags**, for example
Mood, Instruments or Vibe: add as many as you need, rename them, and set
each to **Several** tags per track or **One**. A tag is a name of its own,
spaces included ("Peak Time"), with no `#` needed. Removing a group takes its
tags off every track (openDJ asks first when tracks use it), and **↑**
moves a group up.

**Tags** on a group's row lists its tags with how many tracks have each.
Give a tag a color (it shows as a dot on its chip), or type a new name and
press Return to rename it on every track: a name the group has already
merges the two into one. **×** deletes a tag from every track.

Each group's name works as a search word (`mood:uplifting`,
`vibe:"peak time"`), and so does its place (`tag1:uplifting` for the first
group); `tag:` searches every group. The `#` in front of a tag is optional
when searching. Grouping is a plain text field like Comment (`grouping:`).

Tags from other apps come into your groups: VirtualDJ's User 1 and User 2
each fill a group (each word a tag, the `#` dropped), and each rekordbox My
Tag category becomes a group of the same name. A group you already have
with that name takes them. Rename a group made this way and later imports
still go into it.

## Backups

openDJ backs up your library (cues, tags, crates, playlists and
history) and your settings once a day, under **Backups** in
**Settings › Library › General**. **Back up** sets how often: **Off**,
**Daily** (the default) or **Weekly**. The newest 10 backups are kept.
Each is one `.opendjbackup` file, which also holds your own controller
mappings. Sign-ins to streaming services stay out of it.

**Backup folder** is a `Backups` folder next to openDJ's settings until
you pick another; a cloud folder (iCloud Drive, Dropbox) keeps your
backups off the computer. **Back Up Now** makes one straight away.

**Restore…** picks a backup. It goes in when openDJ next starts, so quit
and open it again. How things were before is saved first, as a
"Before restore" backup in the backup folder, and you stay signed in to
your services. **Cancel** drops a restore that hasn't happened yet.
Music and sample files are not part of a backup.

## Background work

While openDJ works in the background (analysing tracks, preparing high
quality stems, timing lyrics, or Library Health listening to and looking
at your files) a small ring shows in the footer, filling as the work goes.
Click it for the **Background** panel: each kind of work with how many of
how many, a bar, the time left and the track it is on. **Pause** stops it at
the next track (high quality stems and lyrics within seconds), **✕** stops
it, and **Do next** moves a waiting track to the front, for the request you
need ready now. **Pause all** pauses everything, and stays paused after a
restart until you resume it. The ring turns amber while everything is
paused and shows a green check once it is all done.

**While a deck plays** at the panel's foot says what background work does
during a set: **Slow down** (one core, resting between tracks; high
quality stems rest between parts of a track, unless a deck is waiting for
them), **Pause** (it waits until the decks stop) or **Keep going**.

In the track list, a small **HQ** ring left of the title shows a track's
high quality stems: grey and filling while they are made, closed once they
are ready (the gray analysis dot takes its place while the track waits to
be analysed). A track not analysed yet shows a faint dashed line where its
mini waveform will be. The **Stems** column (right-click the header to show
it) says where each track's high quality stems are in words: **Waiting**, the percent done,
**Paused**, **Ready** or **Failed**.

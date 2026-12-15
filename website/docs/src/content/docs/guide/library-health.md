---
title: Library Health
---

**Library Health**, the cross under Library in the rail, checks the
whole library for what needs fixing.

**Overview** starts with one bar of your library split by stage (Inbox,
In Prep and Play Ready, adding up to 100%), with your Wanted list as a grey
bar under it on the same scale. Then the clean score: a track is clean when
no check in Files, Location, Duplicates or Metadata flags it (Prep doesn't
count). Under the score, each check that holds it back shows how many
tracks it finds and how many points the score would gain if you fixed
them. Then every check has a tile, under its section; the first check with
work says Start here.

**Intake**, under Overview, lists what's still to get and to prepare:
**Wanted** (tracks you went to buy or added with **Add to Wanted**), then
**Inbox** and **In Prep** with their track counts (see
[Stages](music.md#stages-inbox-in-prep-and-play-ready)). The Inbox page
has **To Prep** and **To Play Ready** buttons for every track listed, In
Prep has **To Play Ready** and **To Inbox**; pick some tracks and
right-click › **Prepare** to move only those. Tracks with no stage are
under **Strays**.

The sidebar lists every check under five sections, in the order they're best
fixed: **Files** (Missing files, Low bitrate), **Location** (Outside folders,
Long tracks, Strays, Not music), **Duplicates**, **Metadata** (Junk in
names, Missing information, No cover, Album tags differ) and **Prep** (Not
analyzed, Unrated). **Organization** has the Tags and Lists pages (see
[Tags](#tags) and [Lists](#lists)), which don't count against the score. A dot shows how a check stands (red: won't play,
yellow: to look at, grey: a goal) and turns into a green tick when it finds
nothing.

A check's page starts with its name and a line on what is listed, then its
fixes as **numbered steps** in the order to do them, one button each; the
step to do now is outlined, and a done step gets a tick. **Show** tabs under
the steps only filter the list (on Duplicates: each kind of copy); they
never change anything. The list has a **Problem** and a **Fix** column.

- The first step is often the sure fixes, with one clear answer: relinking
  a missing file to the only file that matches it, merging easy
  duplicates, and taking the junk the clean-up rules know out of names.
  Undo takes the whole run back. On Not analyzed the button reads
  **Analyze** and queues every track not analysed yet.
- **Review** goes through the check one track at a time on a card.
  **Return** applies the fix shown, **→** skips, **I** ignores the track for
  that check, **E** opens its Info tab, **Space** plays it in the headphones,
  **⌘Z** (Ctrl+Z) undoes and **Esc** goes back to the list. When the check is
  done, **Next** carries on with the next one with work.

To fix only some tracks from the list, pick them (shift-click for a range,
⌘-click or Ctrl-click for single tracks) and right-click. Tracks you told a
check to leave alone (I on the card) are under **Ignored**;
**Bring back** lets every check see them again.

**Quarantine**, the last row, lists every track taken out of your
library: merged copies, tracks moved to quarantine and ones you
removed, newest first, with where each file is. **Bring back** on a row
(or on the tracks you pick) puts it back in your library; a file that
went to quarantine moves to your In Prep folder, to be looked at again.
A track you removed keeps its file where it was, and openDJ's scan leaves
it out from then on; **Move files to quarantine** moves those files out of
your music and stage folders, into the quarantine folder. **Show folder**
opens the quarantine folder.

| Check | Finds | Fixes |
|---|---|---|
| Not music | Audiobooks, podcasts and spoken word: Apple Books and Podcasts folders, `.m4b` files, genres such as Audiobook, "(Unabridged)" albums, and chapters (several tracks in one folder sharing a title) | Remove from library, It's music |
| Strays | Files outside your Inbox, In Prep and Play Ready folders | To Prep, Remove from library |
| Outside folders | Files outside your music folders and stage folders, such as ones that came in with a VirtualDJ import | To Prep, Remove from library |
| Duplicates | The same track more than once: same artist, title and remix | Merge the sure ones, Keep this copy, Link as versions (see [Duplicates](#duplicates)) |
| Not analyzed | No tempo or key | Analyze, in the background |
| Missing information | No artist, title, album, year or genre, or one that says nothing, like "Unknown Artist", "Untitled" or "Track 01" | Look up online (see [Online lookup](#online-lookup)); Fill from file name… (`Artist - Title.mp3`, shown in the review table before anything is written). The page says what the flagged tracks lack, such as "80 no genre, 12 no artist or title" |
| Low bitrate | Compressed files under 192 kb/s, which can sound dull on a big system | None yet: replace them with a better copy |
| Junk in names | Track numbers, web sites, "(Official Video)", underscores, or a remix or guest in the title | Clean up… (see [Clean-up](#clean-up)), Look up online |
| No cover | No picture in the file's tags or its folder | Find covers online, or one by one from the track's info panel |
| Unrated | No stars; never counts against the score | Rate them in the list |
| Missing files | The file isn't where your library expects it | Relink the sure ones relinks a file found under the same name in your stage folders and music folders, when there is only one; Look in a folder… searches a folder you pick (another drive, a backup) and relinks the files it finds for sure; Find file… for one track; Move to Wanted puts the track on the Wanted list with a store search, to buy again, and takes it out of your library; Remove from library |
| Long tracks | Over 20 minutes: recorded sets and long pieces | Tag as #mix |

**Ignore for** in the right-click menu tells a check to leave a track
alone. A track that isn't music is left out of the other checks, so an
audiobook doesn't also show up as missing its cover.

**Remove from library** keeps the file where it is. The track no longer
shows, and a rescan or a VirtualDJ import doesn't bring it back; adding the
file again does, and so does **Bring back** at the bottom of the page.

Each check is also a search: `is:notmusic`, `is:stray`, `is:outside`, `is:unanalyzed`,
`is:noinfo`, `is:lowbitrate`, `is:junk`, `is:nocover`, `is:unrated`, `is:missing`, `is:long` and
`is:duplicate`.

Covers are looked for in the background, and a file is looked at again
only when it changes. On a Mac, files that iCloud has taken off the disk
are skipped, so the check doesn't download your whole library.

**Find covers** looks online (Cover Art Archive, iTunes, and Discogs with
a Discogs token in Settings › Library) for each track, one at a time in the
background, and embeds the largest cover found, scaled down to 1024 pixels
when it is bigger. Tracks it finds nothing for stay in the list: search
those from the track's info panel.

## Clean-up

**Clean up…** on Junk in names (or a right-click on some of its tracks)
shows every change before anything happens: the track, the field, what it
says now and what it becomes. Untick a change to leave it, then **Apply**.
The changes go to your library and to the files' tags. **Undo** in the bar
or the track menu takes the whole batch back.

| Rule | Example |
|---|---|
| Track numbers | `03 - Road` becomes `Road`; `Lane 8 - Fingerprint` by Lane 8 becomes `Fingerprint` |
| Web sites | `Glue www.free-mp3.com` becomes `Glue` |
| Video words | `Awake (Official Video) [HD]` becomes `Awake` |
| Underscores and spaces | `bicep_glue` becomes `bicep glue` |
| Remix to its field | `Bodhi Mandala (Drumspyder Remix)` puts `Drumspyder Remix` in Remix |
| Featured artists | `Road (feat. Arctic Lake)` by Lane 8 becomes `Road` by `Lane 8 feat. Arctic Lake` |
| Title Case (off) | `CARBON BASED LIFEFORMS` becomes `Carbon Based Lifeforms` |

Each rule can be turned off in Settings › Library › Health, under
Clean-up. Titles that start with a number, such as `99 Luftballons`, stay
as they are.

## Tags

**Tags**, under Organization, shows how your genres and each of your tag
groups are used. Each has a card: the share of tracks with at least one,
the most used names, how many names are spelled like another (but for
capitals, spaces or punctuation, such as `Deep House` and `Deep-House`) and
how many are used on one track only. The sidebar's count is the names a
roll-up would merge.

Pick a card to list its names, with **Show** tabs for every name, the ones
spelled alike (lilac) and the ones used once.

- **Roll up** merges each set of names spelled alike into its most used
  spelling, in one go.
- Or tick names that mean the same, type the name to keep (the most used
  one is filled in) and **Merge**.

Genres are written to the files' tags too; tag groups live in your
library. **Undo** takes a roll-up or merge back. In Settings › Library
› Tags, a tag's × also offers **Merge into…** another tag of its group.

## Lists

**Lists**, under Organization, shows how many of your lists and crates are
tidy, then a row per problem:

- entries for tracks taken out of your library;
- tracks listed more than once (a crate holds each track once);
- empty lists, except a gig's lists and ones you made in the last month,
  which often start empty;
- a list with the same name as another list or folder beside it.

**Tidy the sure ones** takes out entries for removed tracks and repeats in
crates, and deletes lists an import brought in that were always empty.
Everything else waits for you: each row has its own button (**Keep the
first**, **Delete**, or **Rename**, which opens the list), and clicking a
list's name opens it.

## Online lookup

**Look up online** on Missing information or Junk in names works on
every track listed (or a right-click on some of them). It looks each track
up on MusicBrainz in the background, paced as MusicBrainz asks, and opens
the same review table as Clean-up with what it found: artist, title, album,
year (of the recording's first release) and genre, and with a Discogs token
also the label and style (as the genre). Next to each track is where the
match came from and how sure it is.

To match more of a DJ library, openDJ searches for the title as tagged
first, then without bracketed parts and guests ("Kerala (Original Mix)
[Ninja Tune]" by "Bonobo feat. X" is also searched as "Kerala" by
"Bonobo"), then by the words in any order. "Unknown Artist", "Track 01" and
the like count as empty: they aren't searched by, and a file called
`Artist - Title.mp3` stands in for them. When the match gives no name, or
nothing is found, the file name's artist and title are offered as
"File name".

Only changes that fill an empty field (or one that says nothing) from a
match at least 80% sure are ticked, and file-name suggestions for an empty
artist or title. A genre that is the artist's rather than the track's is
shown unticked. A change to something the track already has is shown
unticked, so nothing you named yourself is overwritten unless you tick it.
Fields you typed in the track's info panel are never proposed. **Apply**
writes the ticked changes to your library and the files, and Undo takes
them back.

When it's done, the status line says how many were found (and how many by
their sound), how many aren't on MusicBrainz (often DJ edits, promos and
bootlegs), how many couldn't be looked up because there was no connection
or MusicBrainz was busy (try those again later), and how many are in iCloud
only, so they were looked up by name and not by their sound.

With an **AcoustID key** (free on acoustid.org; paste it in Settings ›
Library › Health under Online lookup) openDJ recognises tracks by their sound, so
files called `track01.mp3` are found too. Without one, tracks are looked up
by artist and title (from the tags or the file name), and those with
neither are skipped.

**Fill from file name…** opens the review table with the artist and title
each file's name gives, for those that have none. Check them before
**Apply**: a file called `Title - Artist.mp3` gives them the wrong way
round.

## Duplicates

Copies are tracks with the same artist, title and remix, ignoring case,
punctuation and "Original Mix", or tracks that sound the same. openDJ
listens to the first two minutes of each file in the background, once, and
again only when the file changes, so a renamed `Track 03.mp3` is found as
a copy of the tagged FLAC it came from. While it listens, the Background
tasks panel shows a **Health: duplicates** row. A match by sound is always Sure.
On a Mac, files that iCloud has taken off the disk are skipped. openDJ
sorts the copies into groups by what tells them apart:

| Group | What it is | What happens |
|---|---|---|
| Same file | The same file, byte for byte, in two places | One is kept |
| Better copy | The same recording, one lossless or at a higher bitrate | The better file is kept |
| Same format | The same recording in the same format, in different folders | One is kept |
| Different lengths | More than 3 seconds apart: an edit and an extended mix, say | You decide: **Link as versions** or **Keep the best copies** |

Each group is one row. Its Problem says how sure the match is and why:
**Sure** (the same file, or the same name and length to the second),
**Likely** (a second or two apart: look before merging) or **Versions**,
with how many copies there are. Its Fix says what differs, such as
"Keeps FLAC 1411 · 6:12 over MP3 192 · 6:12". **Show copies** on the bar
opens every group; right-click a row and choose **Show or hide its
copies** to open just that one.

In an open group the copy kept comes first and the others are dimmed. openDJ
keeps the copy in your Play Ready folder, then a lossless file over a lossy
one, then the higher bitrate, then the one with cues or a checked grid,
then the most played. To keep another one, right-click it and choose
**Keep this copy**. The **Location** column (right-click a heading) shows
which folder each copy is in.

**Merge the sure ones** on Duplicates merges every Sure group at once. Merging
loses nothing: the kept copy takes the others' lists and history, cues and
grid (when it has none), links, the highest rating, all their plays, the
earliest date added, and any tags it lacks. The other copies leave your
library and their files go to `_Quarantine/<date>/`, next to your
Play Ready folder. With **Move files** off in Settings › Library, the moves
wait until you turn it on. openDJ never deletes anything there: the bottom
of the Library Health page shows how many files are waiting, and
**Show folder** opens it, so you can empty it once you're sure.

**Undo** in the bar (or the track menu) brings the copies back and moves
their files back. The merged plays and tags stay on the kept copy.

**Link as versions** keeps copies of different lengths and links them, so
each shows the others on its Match tab, and they leave the Duplicates list.

## Quarantine

To put away a track you don't want, without deleting it, right-click it and
choose **Move to Quarantine**. It leaves your library and its file goes to the
same `_Quarantine/<date>/` folder as duplicates, and **Undo** brings it back.

Settings › Library › Storage › Manage has **Clear analyses of files
gone…**: it deletes the waveforms, tempo and key kept for files that are no
longer in your library (deleted, moved or changed), once they've been
untouched for a month.

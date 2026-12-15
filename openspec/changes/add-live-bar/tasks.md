# Tasks

## 1. Live Bar

- [x] 1.1 Live Bar, a row over the library browser: a chip per deck playing that the layout doesn't show (2-Deck and 2-Deck Basic show 1-2, Prep 1, Player its deck, the expanded browser 1-2; the Jam source counts the deck in its plugin panel as shown), with number and colour, what plays, a level meter and mute; a click switches to 4-Deck
- [x] 1.2 The Session as a chip while it plays outside the Jam source: name, level, Stop all; a click opens the Jam source
- [ ] 1.3 An instrument that sounds on no deck as a chip, with Put on deck
- [ ] 1.4 Stop on a track deck's chip; a controller pointed at a hidden deck lights its chip
- [ ] 1.5 Switching to a layout that hides a playing deck says so once ("Decks 3 and 4 keep playing in the Live Bar")

## 2. A deck plays a Session track

- [ ] 2.1 The deck's menu: Track, each Session track (with "on deck N"), + New Session track…, Session mix, Eject
- [x] 2.2 The Session mix on a deck, the Session's own channel quiet (`add-session-view` 1.4)
- [x] 2.3 One Session track on a deck through the deck's channel, one fader shared with the Session and Push (`add-session-view` 1.6)
- [ ] 2.4 A plug-in dropped on a deck becomes a Session track shown on that deck; Eject puts it back in the Session main at the same level
- [x] 2.5 The Session view marks a Session track shown on a deck
- [x] 2.6 From the Session: Show on Deck 1-4 and Back to Session in the track menu, a track header dragged onto a deck, and the track on each deck saved in the Session file (restored onto free decks)
- [x] 2.7 A Session track on its own on a deck shows the instrument deck's own face for the track's instrument: its name and OPEN on the title, the scope, its knobs page by page and the octave (the face's `[SessionDeckN]` controls kept in step with the track)
- [x] 2.8 The face's SCALE, CHORD and ARP tiles drive the parts and settings of the track's Scale · Chord · Arp rack (put before the instrument the first time a tile turns on), and show the rack's parts turned on or off elsewhere
- [ ] 2.9 The face's preset box lists and loads the track instrument's presets
- [x] 2.10 An instrument dropped from the Jam tree on a deck comes in as a new Session MIDI track that deck shows

## 3. Wording

- [ ] 3.1 In-app text and docs follow the wording: no "instrument deck"; Settings › Devices is Audio & MIDI; a glossary page in the docs

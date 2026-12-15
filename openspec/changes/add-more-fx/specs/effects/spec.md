## ADDED Requirements

### Requirement: Stretch, Shepard, Reverse Echo and Multi Tap
Every effect slot and the Beat FX SHALL offer Stretch, Shepard, Reverse Echo and Multi Tap.
Stretch SHALL play live at the start of each cycle of 1/4 to 2 beats, on the beat grid when there is one, then fall behind at 1/2 to 1/4 speed until the next cycle; it SHALL keep the pitch unless Repitch is on.
Shepard SHALL sweep band-passes an octave apart up or down without end, one octave every 1/2 to 8 beats, at a steady level.
Reverse Echo SHALL play each stretch of its time backwards once it has been heard, with feedback.
Multi Tap SHALL repeat on each quarter of its time, the taps spread left and right by Spread, the last one feeding back.
The Remix deck's Lever SHALL offer Stretch.

#### Scenario: Stretch keeps the pitch
- **WHEN** Stretch is on at a quarter speed without Repitch over a held note
- **THEN** the note keeps its pitch while the music falls behind, and the music is back in time at the next cycle

#### Scenario: Endless rise
- **WHEN** Shepard is on going up over a track for 16 beats
- **THEN** the sweep keeps rising with no audible jump back down and no change in level

#### Scenario: Reverse Echo
- **WHEN** a snare hits with Reverse Echo on at 1 beat
- **THEN** the snare comes back backwards, swelling up, after it is heard

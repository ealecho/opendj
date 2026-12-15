## ADDED Requirements

### Requirement: Build family
Every effect slot and the Beat FX SHALL offer Reverb Up, Reverb Down, Spiral Up, Spiral Down, Echo Up and Echo Down, each driven by one Build knob: the slot's meta knob or the Beat FX's LEVEL/DEPTH.
At no build they SHALL leave the track as it is. As the build grows, the Up effects SHALL high-pass the track (to about 2 kHz) and the Down effects low-pass it (to about 300 Hz), turning it down to half, while the effect fades in over the first third of the knob and grows.
Reverb Up and Down SHALL grow from a room to a long hall, bright going up and dark going down. Spiral Up's repeats SHALL come faster and Spiral Down's slower, halving or doubling their time every 4 beats. Echo Up's repeats SHALL each come back one to three semitones higher, and Echo Down's lower.

#### Scenario: A build on one knob
- **WHEN** Reverb Up is on the Beat FX and LEVEL/DEPTH is turned from 0 to full over 16 beats
- **THEN** the track loses its bass and quietens while a bright reverb swells over it

#### Scenario: Nothing at zero
- **WHEN** Echo Up is switched on with its knob at 0
- **THEN** the track sounds as it did with the effect off

#### Scenario: Echo Down sinks
- **WHEN** a note is played into Echo Down at full build
- **THEN** each repeat comes back lower than the one before

### Requirement: Helix, Pan, Slip Roll, Pitch Echo, Robot and Jet
Every effect slot and the Beat FX SHALL offer Helix, Pan, Slip Roll, Pitch Echo and Robot, and the filter knobs SHALL offer Jet as a Color FX.

#### Scenario: Slip Roll
- **WHEN** Slip Roll is switched off after 4 beats
- **THEN** the track plays on from where it would have been, not from where the roll began

### Requirement: Echo switches
Echo, Tape Echo, Filter Echo, Multi Tap, Reverse Echo and Pitch Echo SHALL have Low Cut, Hi Cut and Freeze switches. The cuts SHALL filter only the repeats. Freeze SHALL stop taking in the track and keep the repeats going.

#### Scenario: Freeze
- **WHEN** Freeze is on and the track goes quiet
- **THEN** the frozen repeats keep playing without fading

#### Scenario: Cuts touch only the repeats
- **WHEN** Low Cut is on
- **THEN** the bass of the repeats drops and the track itself plays unchanged

### Requirement: Signed beats on sweeps
Flanger, Phaser and Shepard SHALL take beat values from −64 to +64, the sign setting the direction of the sweep.

#### Scenario: Sweep down
- **WHEN** Shepard is set to −4 beats
- **THEN** its sweep falls, an octave every 4 beats

#### Scenario: Effects without a direction
- **WHEN** a negative beat value reaches an effect that is not a sweep
- **THEN** it takes the value's size and the beat switch shows it as positive

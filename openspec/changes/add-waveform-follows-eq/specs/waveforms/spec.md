## ADDED Requirements

### Requirement: Waveforms follow the EQ
The Wave panel SHALL offer an EQ switch, off at first, saved. While it is on, each deck's large waveform SHALL draw each band (low, mid, high) at that deck's EQ knob gain, 0 when the band's kill is on, with the shape's height following the level left, over a faint grey outline of the waveform as analysed. The overview and a live deck's waveform SHALL NOT change with the EQ, and no waveform SHALL change with the EQ while external mixer mode is on.

#### Scenario: Bass killed
- **WHEN** EQ is on and the DJ presses a deck's low kill
- **THEN** the deck's large waveform loses its bass colour and shrinks to the mids and highs, and a grey outline shows the full shape behind

#### Scenario: Knob turned down part way
- **WHEN** EQ is on and the DJ turns the low knob to about -6 dB
- **THEN** the bass part of the large waveform shrinks part of the way

#### Scenario: Switch off
- **WHEN** EQ is off and the DJ kills the bass
- **THEN** the waveforms stay as analysed

#### Scenario: Overview
- **WHEN** EQ is on and the DJ kills the bass
- **THEN** the overview still shows the whole track as analysed

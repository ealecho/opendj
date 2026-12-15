## ADDED Requirements

### Requirement: No recording of protected tracks
While any deck holds a track whose audio a streaming service lent to be heard only, recording and going on air SHALL receive silence instead of the mix, whatever the record source; a recording or broadcast running SHALL stop and say why; neither SHALL start. The loudness meter SHALL still read the mix. `[Master],protected` SHALL be 1 while such a track is loaded.

#### Scenario: Pressing Rec with a Beatport track loaded
- **WHEN** a Beatport track is on deck 2 and the DJ presses Rec
- **THEN** no recording starts and the reason reads "Recording is off while a Beatport track is loaded"

#### Scenario: Loading a protected track while recording
- **WHEN** the DJ is recording and loads a protected track
- **THEN** the recording stops and keeps what was recorded before it, with the reason shown

#### Scenario: On air
- **WHEN** the DJ is on air and loads a protected track
- **THEN** the stream goes off air with "Off air while a streamed track is loaded" and none of the track is sent

#### Scenario: Ejected
- **WHEN** the last protected track is ejected
- **THEN** recording and going on air work again

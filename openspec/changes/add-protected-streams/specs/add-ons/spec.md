## ADDED Requirements

### Requirement: Protected streaming sources
An add-on source MAY say it is protected. Its tracks SHALL play from audio the add-on hands over in memory (`source.open_stream`), never from a file openDJ writes, and their audio SHALL be marked protected for as long as it is loaded. Protected audio SHALL NOT be recorded, broadcast, sampled, captured, looped, cached as stems, exported, rendered or backed up, nor given to MCP or CLI tools; data about the track (tempo, key, grid, cues, loops, waveform shape) MAY be kept. Add-ons on protocol version 1 SHALL keep working.

#### Scenario: Streaming a protected track
- **WHEN** the DJ loads a track from a protected source
- **THEN** it plays on the deck, nothing of its audio is written to disk, and a lock mark shows on the deck

#### Scenario: Sampling it
- **WHEN** the DJ tries to capture part of a protected track to the sampler
- **THEN** nothing is captured and the control says why

#### Scenario: Export
- **WHEN** the DJ exports a list holding protected tracks to a USB stick
- **THEN** the other tracks are exported and the report lists the protected ones as skipped

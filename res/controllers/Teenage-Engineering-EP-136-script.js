// Teenage Engineering EP-136 K.O. Sidekick — House Echo mapping for openDJ.
// Converted from EP-136-House-Echo.djayMidiMapping.

var EP136 = {};
EP136.selectedDeck = 1;
EP136.held = {};

EP136.init = function() {
    EP136.selectedDeck = 1;
    EP136.held = {};
    // Route EffectUnit1 -> Channel1 and EffectUnit2 -> Channel2 with full wet/dry
    // unit mix so per-effect `meta` knobs control FX1/FX2 wet/dry directly.
    for (var d = 1; d <= 2; d++) {
        var unit = "[EffectRack1_EffectUnit" + d + "]";
        engine.setValue(unit, "group_[Channel" + d + "]_enable", 1);
        engine.setValue(unit, "mix", 1.0);
    }
};

EP136.shutdown = function() {};

// Rising-edge latch with hysteresis for pressure-sensitive and standard CC
// buttons: triggers ONCE on initial touch (value >= 10), ignores continuous
// pressure fluctuations while held, and re-arms only on release (value <= 3).
EP136.edge = function(id, value) {
    if (value >= 10) {
        if (!EP136.held[id]) {
            EP136.held[id] = true;
            return true;
        }
        return false;
    }
    if (value <= 3) {
        EP136.held[id] = false;
    }
    return false;
};

// Teenage Engineering EP-136 relative encoders use Two's Complement
// encoding: clockwise = 1..63 (+step), counter-clockwise = 127..65 (-1..-63).
EP136.relativeDelta = function(value) {
    if (value === 0 || value === 64) {
        return 0;
    }
    if (value < 64) {
        return value;
    }
    return value - 128;
};

EP136.selectedGroup = function() {
    return "[Channel" + EP136.selectedDeck + "]";
};

EP136.playPause = function(_channel, _control, value, _status, group) {
    if (EP136.edge("play:" + group, value)) {
        var playing = engine.getValue(group, "play");
        engine.setValue(group, "play", playing ? 0 : 1);
    }
};

// Momentary CDJ Transport Cue with hysteresis (ignores pressure jitter while held):
// tap paused to set cue, hold at cue to preview-play (snaps back on release),
// or tap while playing to stop and return to the cue point.
EP136.cdjCue = function(_channel, _control, value, _status, group) {
    var id = "cdjcue:" + group;
    if (value >= 10) {
        if (!EP136.held[id]) {
            EP136.held[id] = true;
            engine.setValue(group, "cue_default", 1);
        }
    } else if (value <= 3) {
        if (EP136.held[id]) {
            EP136.held[id] = false;
            engine.setValue(group, "cue_default", 0);
        }
    }
};

EP136.monitorToggle = function(_channel, _control, value, _status, group) {
    if (EP136.edge("pfl:" + group, value)) {
        var pfl = engine.getValue(group, "pfl");
        engine.setValue(group, "pfl", pfl ? 0 : 1);
    }
};

EP136.loadTrack = function(_channel, _control, value, _status, group) {
    if (EP136.edge("load:" + group, value)) {
        engine.setValue(group, "LoadSelectedTrack", 1);
    }
};

EP136.browseLibrary = function(_channel, _control, value) {
    var delta = EP136.relativeDelta(value);
    if (delta !== 0) {
        // Clockwise (right) = +delta (scroll down), counter-clockwise (left) = -delta (scroll up).
        engine.setValue("[Library]", "MoveVertical", delta);
    }
};

EP136.scrub = function(_channel, _control, value, _status, group) {
    var delta = EP136.relativeDelta(value);
    if (delta !== 0) {
        engine.setValue(group, "jog", delta * 3.0);
    }
};

EP136.selectDeck = function(_channel, _control, value, _status, group) {
    if (EP136.edge("sel:" + group, value)) {
        EP136.selectedDeck = (group === "[Channel2]") ? 2 : 1;
    }
};

EP136.pitchBendMinus = function(_channel, _control, value) {
    engine.setValue(EP136.selectedGroup(), "rate_temp_down", value >= 8 ? 1 : 0);
};

EP136.pitchBendPlus = function(_channel, _control, value) {
    engine.setValue(EP136.selectedGroup(), "rate_temp_up", value >= 8 ? 1 : 0);
};

EP136.autoLoop16 = function(_channel, _control, value) {
    if (EP136.edge("loop16", value)) {
        engine.setValue(EP136.selectedGroup(), "beatloop_16_toggle", 1);
    }
};

EP136.fx1Toggle = function(_channel, _control, value, _status, group) {
    if (EP136.edge("fx1:" + group, value)) {
        var d = (group === "[Channel2]") ? 2 : 1;
        var unit = "[EffectRack1_EffectUnit" + d + "]";
        var slot = "[EffectRack1_EffectUnit" + d + "_Effect1]";
        engine.setValue(unit, "group_[Channel" + d + "]_enable", 1);
        var on = engine.getValue(slot, "enabled");
        engine.setValue(slot, "enabled", on ? 0 : 1);
    }
};

EP136.fx2Toggle = function(_channel, _control, value) {
    if (EP136.edge("fx2", value)) {
        var d = EP136.selectedDeck;
        var unit = "[EffectRack1_EffectUnit" + d + "]";
        var slot = "[EffectRack1_EffectUnit" + d + "_Effect2]";
        engine.setValue(unit, "group_[Channel" + d + "]_enable", 1);
        var on = engine.getValue(slot, "enabled");
        engine.setValue(slot, "enabled", on ? 0 : 1);
    }
};

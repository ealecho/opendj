#!/usr/bin/env python3
"""Writes device files (`.opendj-device`, the open controller mapping spec)
for the bundled controllers, from the Controller Editor's drawings
(crates/controllers/layouts/*.json) and the Mixxx mappings they draw.

    python3 scripts/device_files.py            write res/controllers/devices/
    python3 scripts/device_files.py --check    exit 1 if a file would change

Control names follow the spec's vocabulary where a label fits it (PLAY/PAUSE
on the left deck is `deck1.play`); anything else is named from the drawing's
id. A control that sends other messages in the controller's own modes (its
SHIFT, a pad mode, deck 3) gets one name per message: the plain name, and
the name with the mode added (`deck1.loop.in.shift`), which say `of` and
`mode`. A control lights when the mapping sends to its message.

Device files checked by hand (`"generated": false`) are left alone, and
their controllers get no generated file.
"""

import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAYOUTS = ROOT / "crates/controllers/layouts"
MAPPINGS = ROOT / "res/controllers"
OUT = MAPPINGS / "devices"

CATEGORIES = {
    "keys", "pads", "assignable", "surfaces", "decks", "mixers", "standalone",
    "sequencers", "grooveboxes", "synths", "pedals", "wind",
}

# Label (upper case, trimmed) -> name on a deck side.
DECK_WORDS = {
    "PLAY/PAUSE": "play", "PLAY": "play", "PLAY / PAUSE": "play", "PLAY/STUTTER": "play",
    "CUE": "cue", "SYNC": "sync", "BEAT SYNC": "sync", "SHIFT": "shift",
    "KEY LOCK": "keylock", "MASTER TEMPO": "keylock", "KEYLOCK": "keylock",
    "SLIP": "slip", "VINYL": "vinyl", "CENSOR": "censor",
    "TEMPO": "tempo", "PITCH": "tempo", "TEMPO SLIDER": "tempo", "PITCH FADER": "tempo",
    "TEMPO RANGE": "tempo_range", "JOG WHEEL": "jog", "JOG": "jog", "PLATTER": "jog",
    "LOAD": "load", "LOOP IN": "loop.in", "IN": "loop.in", "LOOP OUT": "loop.out",
    "OUT": "loop.out", "AUTO LOOP": "loop.auto", "LOOP": "loop.auto",
    "LOOP 1/2X": "loop.half", "1/2X": "loop.half", "LOOP 2X": "loop.double", "2X": "loop.double",
    "HOT CUE": "padmode.hotcue", "PAD FX": "padmode.padfx", "BEAT JUMP": "padmode.beatjump",
    "SAMPLER": "padmode.sampler", "ROLL": "padmode.roll", "SLICER": "padmode.slicer",
    "BEAT LOOP": "padmode.beatloop", "KEYBOARD": "padmode.keyboard",
    "PITCH BEND −": "bend.down", "PITCH BEND +": "bend.up",
    "DECK SELECT": "select",
}
# Label -> name on a mixer channel.
CHANNEL_WORDS = {
    "VOLUME": "volume", "CH FADER": "volume", "CHANNEL FADER": "volume", "FADER": "volume",
    "GAIN": "gain", "TRIM": "trim", "HI": "eq.high", "HIGH": "eq.high", "MID": "eq.mid",
    "LOW": "eq.low", "FILTER": "filter", "COLOR": "filter", "CUE": "cue",
    "HEADPHONE CUE": "cue", "INPUT": "input",
}
# Label -> name for a channel strip drawn with a deck side.
LR_CHANNEL_WORDS = {
    k: v for k, v in CHANNEL_WORDS.items() if k not in ("CUE", "INPUT", "FADER")
} | {"CFX": "filter"}
# Label -> name anywhere.
WHOLE_WORDS = {
    "CROSSFADER": "mixer.xfader", "CROSS FADER": "mixer.xfader",
    "MASTER": "mixer.master", "MASTER LEVEL": "mixer.master", "MASTER VOLUME": "mixer.master",
    "BOOTH": "mixer.booth", "BOOTH LEVEL": "mixer.booth",
    "HEADPHONES LEVEL": "mixer.phones.level", "PHONES LEVEL": "mixer.phones.level",
    "HEADPHONES MIX": "mixer.phones.mix", "PHONES MIX": "mixer.phones.mix",
    "BROWSE": "browse.knob", "BACK": "browse.back", "VIEW": "browse.view",
    "SHIFT": "shift",
}


def slug(text):
    s = text.lower().replace("+", " ").replace("/", " ").replace("·", " ")
    s = s.replace("◀", " left ").replace("▶", " right ").replace("−", " minus ")
    s = re.sub(r"[^a-z0-9]+", "_", s).strip("_")
    if not s:
        return "x"
    return s if s[0].isalpha() else "c" + s


def base_name(cid, label):
    """The control's plain name: its side or channel, then a word."""
    lab = re.sub(r"\s+", " ", (label or "").strip().upper())
    m = re.match(r"^(l|r|ch[1-4]|c[12])-(.*)$", cid)
    if lab in WHOLE_WORDS and not (m and m.group(1) in ("l", "r") and lab in DECK_WORDS):
        return WHOLE_WORDS[lab]
    if m:
        side, rest = m.groups()
        if side in ("l", "r"):
            prefix = "deck1" if side == "l" else "deck2"
            pad = re.match(r"^PAD ?(\d+)$", lab)
            if pad:
                return f"{prefix}.pad{pad.group(1)}"
            word = DECK_WORDS.get(lab)
            # A channel strip drawn with its deck: TRIM, HI, CUE 1, CHANNEL FADER 1.
            bare = re.sub(r" ?\d+$", "", lab)
            if not word and (bare in LR_CHANNEL_WORDS or re.match(r"^CUE \d$", lab)):
                ch = "1" if side == "l" else "2"
                return f"mixer.ch{ch}.{LR_CHANNEL_WORDS.get(bare, 'cue')}"
        else:
            prefix = "mixer.ch" + side.lstrip("chc")
            word = CHANNEL_WORDS.get(lab)
        return f"{prefix}.{word or slug(rest)}"
    return slug(cid)


def mode_slug(layer):
    return slug(layer)


def parse_message(text, channel):
    layer, _, msg = text.rpartition("|")
    parts = msg.split()
    if len(parts) != 2:
        return None
    st, num = parts
    if st.endswith("?"):
        status = (int(st[0], 16) << 4) | ((channel or 1) - 1)
    else:
        status = int(st, 16)
    number = int(num, 16)
    # Channel messages only: a SysEx-driven control is left out.
    if not 0x80 <= status < 0xF0 or number > 0x7F:
        return None
    return layer, f"{status:02X} {number:02X}"


def parse_hid(text):
    m = re.match(r"Report (\w+) · bytes? (\d+)(?:-(\d+))?(?: · 0x([0-9A-Fa-f]+))?", text or "")
    if not m:
        return None
    report, first, last, mask = m.groups()
    out = {"report": int(report, 16), "byte": int(first)}
    if mask:
        bit = int(mask, 16).bit_length() - 1
        if 1 << bit == int(mask, 16):
            out["bit"] = bit
    elif last:
        out["bits"] = (int(last) - int(first) + 1) * 8
    return out


def join_14bit(plain, kind):
    """A fader's or knob's two Control Changes, 32 apart, are one 14-bit
    control: `B0 00+B0 20`."""
    if kind in ("fader", "knob") and len(plain) == 2:
        (s1, n1), (s2, n2) = (p.split() for p in plain)
        if s1 == s2 and s1[0] == "B" and int(n2, 16) == int(n1, 16) + 0x20:
            return [f"{plain[0]}+{plain[1]}"]
    return plain


def v2_info(path):
    """The same for a mapping moved to version 2: its lights name controls
    of the device file made before, or give their MIDI."""
    data = json.loads(path.read_text())
    ctl = data.get("controller") or {}
    device, ports = {}, []
    for f in (MAPPINGS / "devices").glob("*.opendj-device"):
        d = json.loads(f.read_text())
        if d.get("mapping") == path.name:
            device = d.get("controls", {})
            # The ports came from the Mixxx file's <info><ports>: keep them.
            ports = d.get("match", {}).get("midi_ports", [])
    lit = set()
    for light in data.get("lights", []):
        midi = light.get("midi") or ((device.get(light.get("control")) or {}).get("light") or {}).get("midi")
        if midi:
            lit.add(" ".join(midi.split()[:2]))
    name = re.sub(r"\s*-\s*Mixxx Mapping$", "", (data.get("name") or "").strip())
    return name, ctl.get("category"), ports, lit


def mixxx_info(path):
    """Name, category, ports, and the messages its outputs send to."""
    if path.suffix == ".opendj-mapping":
        return v2_info(path) if path.exists() else (None, None, [], set())
    try:
        root = ET.parse(path).getroot()
    except (ET.ParseError, FileNotFoundError):
        return None, None, [], set()
    # The model, without a note some mappings add on where they come from.
    name = re.sub(r"\s*-\s*Mixxx Mapping$", "", (root.findtext("info/name") or "").strip())
    ports = [p.text.strip() for p in root.findall("info/ports/port") if p.text]
    ctl = root.find("controller")
    category = ctl.get("category") if ctl is not None else None
    lit = set()
    for o in root.iter("output"):
        try:
            s = int((o.findtext("status") or "").strip(), 0)
            n = int((o.findtext("midino") or "").strip(), 0)
            lit.add(f"{s & 0xFF:02X} {n & 0x7F:02X}")
        except ValueError:
            pass
    return name, category, ports, lit


def device_for(layout):
    mapping = MAPPINGS / layout["file"]
    name, category, ports, lit = mixxx_info(mapping)
    if not name:
        name = re.sub(r"\.((midi|hid)\.xml|opendj-mapping)$", "", layout["file"]).replace("-", " ")
    channel = layout.get("channel")
    controls = {}
    parts = {}
    seen = set()

    def unique(n):
        out, i = n, 2
        while out in controls:
            out = f"{n}_{i}"
            i += 1
        return out

    for c in layout["controls"]:
        kind = c.get("kind", "button")
        messages = [m for m in (parse_message(t, channel) for t in c.get("midi", [])) if m]
        mine = set()
        messages = [
            (layer, msg)
            for layer, msg in messages
            if msg not in seen and not (msg in mine or mine.add(msg))
        ]
        # A note's Note Off is its release, not a message of its own.
        ons = {msg for _, msg in messages if msg[0] == "9"}
        messages = [(l, m) for l, m in messages if not (m[0] == "8" and "9" + m[1:] in ons)]
        hid = parse_hid(c.get("hid"))
        plain = join_14bit([msg for layer, msg in messages if not layer], kind)
        moded = [(layer, msg) for layer, msg in messages if layer]
        # (mode, message): the plain messages first. A control with none
        # takes its name from its first mode's message.
        entries = [("", msg) for msg in plain] + moded
        if not entries:
            if not hid:
                continue
            entries = [("", None)]
        base = unique(base_name(c["id"], c.get("label")))
        first = True
        for layer, msg in entries:
            if first:
                n = base
            elif layer:
                n = unique(f"{base}.{mode_slug(layer)}")
            else:
                n = unique(base)
            # A knob's or jog's press and touch are buttons of their own.
            if layer.lower() == "touch":
                k = "touch"
            elif layer.lower() == "press" and kind in ("encoder", "knob", "jog"):
                k = "button"
            else:
                k = kind
            ctl = {"kind": k}
            if c.get("label") and first:
                ctl["label"] = c["label"]
            if msg:
                for part in msg.split("+"):
                    seen.add(part)
                ctl["midi"] = msg
                if msg.split("+")[0] in lit:
                    ctl["light"] = {"midi": msg.split("+")[0]}
            elif hid:
                ctl["hid"] = hid
            if not first:
                ctl["of"] = base
            if layer:
                ctl["mode"] = layer
            controls[n] = ctl
            first = False
        parts[base] = [c["x"], c["y"], c["w"], c["h"]]
    dev = {
        "format": "opendj-device",
        "version": 2,
        "name": name,
        "generated": True,
    }
    if category in CATEGORIES:
        dev["category"] = category
    match = {}
    if ports:
        match["midi_ports"] = ports
    if match:
        dev["match"] = match
    if channel:
        dev["channel"] = channel
    dev["mapping"] = layout["file"]
    controls.update(EXTRA_CONTROLS.get(layout["file"], {}))
    dev["controls"] = controls
    dev["drawing"] = {
        "width": layout["width"],
        "height": layout["height"],
        "parts": parts,
    }
    return dev


def s4_mk3_screen(n):
    """A Kontrol S4 MK3 deck screen (spec 2.1 `display`): 320 x 240, BGR565
    high byte first, on USB bulk interface 4, endpoint 03, as Mixxx's
    Traktor Kontrol S4 MK3.bulk.xml and its screens' QML send it."""
    return {
        "kind": "display", "label": "SCREEN", "width": 320, "height": 240,
        "pixels": "bgr565be",
        "frame": {
            "via": "usb", "interface": 4, "endpoint": "03",
            "header": f"84 00 0{n} 21 00 00 00 00 {{x}} {{y}} {{w}} {{h}}",
            "footer": f"40 00 0{n} 00", "partial": True,
        },
    }


# Controls a drawing doesn't have (pixel screens), by mapping file; added
# after the drawn ones.
EXTRA_CONTROLS = {
    "Traktor Kontrol S4 MK3.opendj-mapping": {
        "deck1.screen": s4_mk3_screen(0),
        "deck2.screen": s4_mk3_screen(1),
    },
}


def dump(dev):
    """Two-space JSON with one line per control and per drawing part."""
    def one(v):
        return json.dumps(v, ensure_ascii=False)

    def block(d, indent):
        pad = " " * indent
        rows = [f"{pad}  {one(k)}: {one(v)}" for k, v in d.items()]
        return "{\n" + ",\n".join(rows) + f"\n{pad}}}" if rows else "{}"

    lines = []
    for k, v in dev.items():
        if k == "controls":
            lines.append(f'  "controls": {block(v, 2)}')
        elif k == "drawing":
            rest = ", ".join(f"{one(a)}: {one(b)}" for a, b in v.items() if a != "parts")
            lines.append(f'  "drawing": {{ {rest}, "parts": {block(v["parts"], 4)} }}')
        else:
            lines.append(f"  {one(k)}: {one(v)}")
    return "{\n" + ",\n".join(lines) + "\n}\n"


def file_name(dev):
    return re.sub(r"[/\\:]", "-", dev["name"]) + ".opendj-device"


def main():
    check = "--check" in sys.argv
    OUT.mkdir(exist_ok=True)
    changed = []
    written = set()
    by_hand = set()
    for path in OUT.glob("*.opendj-device"):
        doc = json.loads(path.read_text())
        if doc.get("generated") is False:
            by_hand.add(doc.get("mapping"))
            written.add(path.name)
    for path in sorted(LAYOUTS.glob("*.json")):
        layout = json.loads(path.read_text())
        if layout["file"] in by_hand:
            continue
        dev = device_for(layout)
        if not dev["controls"]:
            continue
        target = OUT / file_name(dev)
        if target.name in written:
            continue
        written.add(target.name)
        if target.exists():
            old = json.loads(target.read_text())
            if old.get("generated") is False:
                continue
        text = dump(dev)
        assert json.loads(text) == dev
        if not target.exists() or target.read_text() != text:
            changed.append(target.name)
            if not check:
                target.write_text(text)
    if check and changed:
        print("Device files out of date (run scripts/device_files.py):", *changed, sep="\n  ")
        sys.exit(1)
    print(f"{len(written)} device files, {len(changed)} {'to change' if check else 'written'}")


if __name__ == "__main__":
    main()

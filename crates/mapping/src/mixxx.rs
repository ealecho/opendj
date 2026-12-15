//! Mixxx `.midi.xml` mappings: read as version 2 with nothing lost, and
//! written back from the rows and lights that Mixxx can express.

use serde_json::{json, Value};

use crate::device::Device;
use crate::mapping::{Controller, HidProduct, Light, Mapping, Row, ScriptFile};
use crate::Midi;

/// Mixxx's `<options>` names, lower-cased as mappings write them, and the tag
/// Mixxx files use.
const OPTIONS: &[(&str, &str)] = &[
    ("normal", "Normal"),
    ("invert", "Invert"),
    ("rot64", "Rot64"),
    ("rot64inv", "Rot64Inv"),
    ("rot64fast", "Rot64Fast"),
    ("diff", "Diff"),
    ("button", "Button"),
    ("switch", "Switch"),
    ("hercjog", "HercJog"),
    ("hercjogfast", "HercJogFast"),
    ("spread64", "Spread64"),
    ("selectknob", "SelectKnob"),
    ("soft-takeover", "Soft-takeover"),
];

fn child<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text(n: roxmltree::Node, name: &str) -> Option<String> {
    child(n, name)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
}

fn int(s: &str) -> Option<i64> {
    let s = s.trim();
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => i64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

fn real(s: &str) -> Option<f64> {
    int(s).map(|i| i as f64).or_else(|| s.trim().parse().ok())
}

struct Input {
    midi: Midi,
    group: String,
    key: String,
    options: Vec<String>,
    script: bool,
    msb: bool,
    lsb: bool,
    description: Option<String>,
}

/// A `<product protocol="hid" vendor_id="0x17cc" …/>`; `None` for one that
/// isn't HID or has no ids. Mixxx reads the numbers as hexadecimal.
fn hid_product(p: roxmltree::Node) -> Option<HidProduct> {
    if p.attribute("protocol")
        .is_some_and(|x| !x.eq_ignore_ascii_case("hid"))
    {
        return None;
    }
    let num = |name: &str| {
        let s = p.attribute(name)?.trim();
        let s = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        u32::from_str_radix(s, 16).ok()
    };
    let hex = |name: &str| num(name).map(|v| format!("{v:x}"));
    Some(HidProduct {
        usb: format!("{:04x}:{:04x}", num("vendor_id")?, num("product_id")?),
        usage_page: hex("usage_page"),
        usage: hex("usage"),
        interface: num("interface_number").and_then(|v| u8::try_from(v).ok()),
        keys: p.attribute("keys").map(str::to_string),
    })
}

/// Reads a Mixxx `.midi.xml` or `.hid.xml` mapping.
pub fn read(xml: &str) -> Result<Mapping, String> {
    let doc = roxmltree::Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let info = child(root, "info");
    let controller = child(root, "controller").ok_or("no <controller>")?;
    let mut m = Mapping::new(
        &info
            .and_then(|i| text(i, "name"))
            .unwrap_or_else(|| "Untitled".into()),
    );
    if let Some(i) = info {
        m.author = text(i, "author").filter(|s| !s.is_empty());
        m.description = text(i, "description").filter(|s| !s.is_empty());
        for extra in ["manual", "forums", "wiki"] {
            if let Some(t) = text(i, extra).filter(|s| !s.is_empty()) {
                m.extra.insert(format!("mixxx_{extra}"), Value::String(t));
            }
        }
    }
    m.controller = Some(Controller {
        name: m.name.clone(),
        ports: controller
            .attribute("id")
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
        category: controller.attribute("category").map(str::to_string),
        hid: info
            .and_then(|i| child(i, "devices"))
            .map(|d| {
                d.children()
                    .filter(|p| p.has_tag_name("product"))
                    .filter_map(hid_product)
                    .collect()
            })
            .unwrap_or_default(),
        ..Default::default()
    });
    if let Some(s) = child(controller, "scriptfiles") {
        for f in s.children().filter(|c| c.has_tag_name("file")) {
            if let Some(file) = f.attribute("filename") {
                m.scripts.push(ScriptFile {
                    file: file.into(),
                    prefix: f.attribute("functionprefix").unwrap_or("").into(),
                });
            }
        }
    }
    if let Some(s) = child(root, "settings") {
        m.settings = Some(json!({ "mixxx_xml": xml_of(s) }));
    }

    let mut inputs = Vec::new();
    if let Some(cs) = child(controller, "controls") {
        for c in cs.children().filter(|c| c.has_tag_name("control")) {
            let Some(status) = text(c, "status").as_deref().and_then(int) else {
                continue;
            };
            // SysEx reaches a script's incomingData, never a binding.
            if status >= 0xF0 {
                continue;
            }
            // As in Mixxx: a missing number is 0, and pitch bend's is part
            // of its value, whatever the mapping wrote.
            let number = match status & 0xF0 {
                0xE0 => 0,
                _ => text(c, "midino").as_deref().and_then(int).unwrap_or(0),
            };
            let key = text(c, "key").unwrap_or_default();
            if key.is_empty() {
                continue;
            }
            let mut options = Vec::new();
            let (mut script, mut msb, mut lsb) = (false, false, false);
            if let Some(o) = child(c, "options") {
                for opt in o.children().filter(|n| n.is_element()) {
                    let name = opt.tag_name().name().to_ascii_lowercase();
                    match name.as_str() {
                        "script-binding" => script = true,
                        "fourteen-bit-msb" => msb = true,
                        "fourteen-bit-lsb" => lsb = true,
                        "normal" => {}
                        _ => options.push(name),
                    }
                }
            }
            inputs.push(Input {
                midi: Midi::new(status as u8, number as u8),
                group: text(c, "group").unwrap_or_default(),
                key,
                options,
                script,
                msb,
                lsb,
                description: text(c, "description").filter(|s| !s.is_empty()),
            });
        }
    }
    let mut used = vec![false; inputs.len()];
    for i in 0..inputs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let input = &inputs[i];
        let mut midi = input.midi;
        if input.msb || input.lsb {
            let partner = (0..inputs.len()).find(|&j| {
                !used[j]
                    && inputs[j].group == input.group
                    && inputs[j].key == input.key
                    && if input.msb {
                        inputs[j].lsb
                    } else {
                        inputs[j].msb
                    }
            });
            if let Some(j) = partner {
                used[j] = true;
                let other = inputs[j].midi;
                midi = if input.msb {
                    Midi {
                        lsb: Some((other.status, other.number)),
                        ..midi
                    }
                } else {
                    Midi {
                        status: other.status,
                        number: other.number,
                        lsb: Some((midi.status, midi.number)),
                    }
                };
            }
        }
        let mut row = Row {
            midi: Some(midi.to_string()),
            description: input.description.clone(),
            ..Default::default()
        };
        if input.script {
            row.js = Some(input.key.clone());
            row.group = Some(input.group.clone());
            row.options = input.options.clone();
        } else {
            row.bind = Some(format!("{},{}", input.group, input.key));
            row.options = input.options.clone();
        }
        if (input.msb || input.lsb) && midi.lsb.is_none() {
            row.options.push(
                if input.msb {
                    "fourteen-bit-msb"
                } else {
                    "fourteen-bit-lsb"
                }
                .into(),
            );
        }
        m.rows.push(row);
    }

    if let Some(os) = child(controller, "outputs") {
        for o in os.children().filter(|c| c.has_tag_name("output")) {
            let (Some(status), Some(number)) = (
                text(o, "status").as_deref().and_then(int),
                text(o, "midino").as_deref().and_then(int),
            ) else {
                continue;
            };
            let group = text(o, "group").unwrap_or_default();
            let key = text(o, "key").unwrap_or_default();
            m.lights.push(Light {
                midi: Some(Midi::new(status as u8, number as u8).to_string()),
                bind: Some(format!("{group},{key}")),
                // Mixxx lights from 0 when a file gives no minimum; the
                // format's own default is 0.5.
                min: text(o, "minimum").as_deref().and_then(real).or(Some(0.0)),
                max: text(o, "maximum").as_deref().and_then(real),
                on_value: text(o, "on").as_deref().and_then(int).map(|v| v as u8),
                off_value: text(o, "off").as_deref().and_then(int).map(|v| v as u8),
                note: text(o, "description").filter(|s| !s.is_empty()),
                ..Default::default()
            });
        }
    }
    Ok(m)
}

fn xml_of(n: roxmltree::Node) -> String {
    n.document().input_text()[n.range()].to_string()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Writes a Mixxx `.midi.xml`. Rows with `bind` or `js` and lights with
/// `bind` come across; the rest are returned in the report. Rows that name
/// a control are written with its MIDI message from `device`. A row with a
/// condition can't be expressed in Mixxx and is reported.
pub fn write(m: &Mapping, device: Option<&Device>) -> (String, Vec<String>) {
    let mut report = Vec::new();
    let resolve = |control: &Option<String>,
                   midi: &Option<String>,
                   what: &str,
                   report: &mut Vec<String>|
     -> Option<Midi> {
        if let Some(t) = midi {
            // Two hex bytes even when they aren't a valid MIDI message, so a
            // Mixxx file's own mistakes come back out unchanged.
            return Midi::parse(t).or_else(|| {
                let mut p = t.split_whitespace().map(|b| u8::from_str_radix(b, 16).ok());
                Some(Midi::new(p.next()??, p.next()??))
            });
        }
        let c = control.as_deref()?;
        let found = device.and_then(|d| d.controls.get(c)).and_then(|ctl| {
            if what == "light" {
                ctl.light
                    .as_ref()
                    .and_then(|l| l.midi.clone())
                    .or(ctl.midi.clone())
            } else {
                ctl.midi.clone()
            }
        });
        if found.is_none() {
            report.push(format!("{c}: no MIDI message for this control"));
        }
        found.as_deref().and_then(Midi::parse)
    };
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<MixxxControllerPreset schemaVersion=\"1\" mixxxVersion=\"2.4\">\n    <info>\n");
    x += &format!("        <name>{}</name>\n", esc(&m.name));
    if let Some(a) = &m.author {
        x += &format!("        <author>{}</author>\n", esc(a));
    }
    if let Some(d) = &m.description {
        x += &format!("        <description>{}</description>\n", esc(d));
    }
    for extra in ["manual", "forums", "wiki"] {
        if let Some(Value::String(t)) = m.extra.get(&format!("mixxx_{extra}")) {
            x += &format!("        <{extra}>{}</{extra}>\n", esc(t));
        }
    }
    let hid = m
        .controller
        .as_ref()
        .map(|c| c.hid.as_slice())
        .unwrap_or(&[]);
    if !hid.is_empty() {
        x += "        <devices>\n";
        for p in hid {
            let (vendor, product) = p.usb.split_once(':').unwrap_or((&p.usb, ""));
            x += &format!("            <product protocol=\"hid\" vendor_id=\"0x{vendor}\" product_id=\"0x{product}\"");
            if let Some(v) = &p.usage_page {
                x += &format!(" usage_page=\"0x{v}\"");
            }
            if let Some(v) = &p.usage {
                x += &format!(" usage=\"0x{v}\"");
            }
            if let Some(v) = p.interface {
                x += &format!(" interface_number=\"0x{v:x}\"");
            }
            if let Some(v) = &p.keys {
                x += &format!(" keys=\"{}\"", esc(v));
            }
            x += " />\n";
        }
        x += "        </devices>\n";
    }
    x += "    </info>\n";
    if let Some(s) = m
        .settings
        .as_ref()
        .and_then(|s| s.get("mixxx_xml"))
        .and_then(Value::as_str)
    {
        x += &format!("    {s}\n");
    }
    let id = m
        .controller
        .as_ref()
        .and_then(|c| c.ports.first().cloned())
        .unwrap_or_else(|| m.name.clone());
    let category = m
        .category
        .clone()
        .or_else(|| m.controller.as_ref().and_then(|c| c.category.clone()));
    match category {
        Some(c) => {
            x += &format!(
                "    <controller id=\"{}\" category=\"{}\">\n",
                esc(&id),
                esc(&c)
            )
        }
        None => x += &format!("    <controller id=\"{}\">\n", esc(&id)),
    }
    if !m.scripts.is_empty() {
        x += "        <scriptfiles>\n";
        for s in &m.scripts {
            x += &format!(
                "            <file functionprefix=\"{}\" filename=\"{}\"/>\n",
                esc(&s.prefix),
                esc(&s.file)
            );
        }
        x += "        </scriptfiles>\n";
    }
    x += "        <controls>\n";
    for r in &m.rows {
        let label = r.control.clone().or(r.midi.clone()).unwrap_or_default();
        if r.off || r.remove {
            continue;
        }
        if r.condition.is_some() || r.when() != "press" {
            report.push(format!(
                "{label}: rows with `if` or `when` can't be written for Mixxx"
            ));
            continue;
        }
        let (group, key, mut opts) = if let Some(b) = &r.bind {
            let Some((g, k)) = b.split_once(',') else {
                report.push(format!("{label}: bind {b:?} isn't [Group],key"));
                continue;
            };
            (g.to_string(), k.to_string(), r.options.clone())
        } else if let Some(f) = &r.js {
            let mut o = r.options.clone();
            o.push("script-binding".into());
            (
                r.group.clone().unwrap_or_else(|| "[Master]".into()),
                f.clone(),
                o,
            )
        } else {
            report.push(format!(
                "{label}: openDJscript rows can't be written for Mixxx"
            ));
            continue;
        };
        let Some(midi) = resolve(&r.control, &r.midi, "row", &mut report) else {
            continue;
        };
        let mut halves = vec![(midi.status, midi.number, None)];
        if let Some((s, n)) = midi.lsb {
            halves = vec![
                (midi.status, midi.number, Some("fourteen-bit-msb")),
                (s, n, Some("fourteen-bit-lsb")),
            ];
        }
        for (status, number, flag) in halves {
            x += "            <control>\n";
            if let Some(d) = &r.description {
                x += &format!("                <description>{}</description>\n", esc(d));
            }
            x += &format!(
                "                <group>{}</group>\n                <key>{}</key>\n",
                esc(&group),
                esc(&key)
            );
            x += &format!("                <status>0x{status:02X}</status>\n                <midino>0x{number:02X}</midino>\n");
            x += "                <options>\n";
            if let Some(f) = flag {
                opts.retain(|o| !o.starts_with("fourteen-bit"));
                x += &format!("                    <{f}/>\n");
            }
            if opts.is_empty() && flag.is_none() {
                x += "                    <normal/>\n";
            }
            for o in &opts {
                let tag = OPTIONS
                    .iter()
                    .find(|(n, _)| n == o)
                    .map(|(_, t)| t.to_string())
                    .unwrap_or_else(|| o.clone());
                let tag = if tag == "script-binding" {
                    "Script-Binding".to_string()
                } else {
                    tag
                };
                x += &format!("                    <{tag}/>\n");
            }
            x += "                </options>\n            </control>\n";
        }
    }
    x += "        </controls>\n        <outputs>\n";
    for l in &m.lights {
        let label = l.control.clone().or(l.midi.clone()).unwrap_or_default();
        if l.off || l.remove || l.js.is_some() {
            continue;
        }
        let Some(b) = &l.bind else {
            report.push(format!("{label}: script lights can't be written for Mixxx"));
            continue;
        };
        if l.condition.is_some() {
            report.push(format!(
                "{label}: lights with `if` can't be written for Mixxx"
            ));
            continue;
        }
        let Some((group, key)) = b.split_once(',') else {
            continue;
        };
        let Some(midi) = resolve(&l.control, &l.midi, "light", &mut report) else {
            continue;
        };
        x += "            <output>\n";
        x += &format!(
            "                <group>{}</group>\n                <key>{}</key>\n",
            esc(group),
            esc(key)
        );
        if let Some(d) = &l.note {
            x += &format!("                <description>{}</description>\n", esc(d));
        }
        x += &format!("                <status>0x{:02X}</status>\n                <midino>0x{:02X}</midino>\n", midi.status, midi.number);
        if let Some(v) = l.on_value {
            x += &format!("                <on>0x{v:02X}</on>\n");
        }
        if let Some(v) = l.off_value {
            x += &format!("                <off>0x{v:02X}</off>\n");
        }
        // Always written: Mixxx's default (0) isn't the format's (0.5).
        x += &format!(
            "                <minimum>{}</minimum>\n",
            l.min.unwrap_or(0.5)
        );
        if let Some(v) = l.max {
            x += &format!("                <maximum>{v}</maximum>\n");
        }
        x += "            </output>\n";
    }
    x += "        </outputs>\n    </controller>\n</MixxxControllerPreset>\n";
    (x, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<MixxxControllerPreset schemaVersion="1" mixxxVersion="2.4">
  <info><name>Test &amp; Co</name><author>Someone</author><description>A test</description><forums>https://x</forums></info>
  <settings><option variable="jog" type="real" default="1" label="Jog speed"/></settings>
  <controller id="TEST" category="decks">
    <scriptfiles><file functionprefix="Test" filename="Test-scripts.js"/></scriptfiles>
    <controls>
      <control><group>[Channel1]</group><key>play</key><status>0x90</status><midino>0x0B</midino><options><Button/></options></control>
      <control><group>[Channel1]</group><key>Test.jog</key><status>0xB0</status><midino>0x21</midino><options><Script-Binding/></options></control>
      <control><group>[Channel1]</group><key>rate</key><status>0xB0</status><midino>0x00</midino><options><fourteen-bit-msb/></options></control>
      <control><group>[Channel1]</group><key>rate</key><status>0xB0</status><midino>0x20</midino><options><fourteen-bit-lsb/></options></control>
      <control><group>[Channel1]</group><key>volume</key><status>0xB0</status><midino>0x13</midino><options><Soft-takeover/><Invert/></options></control>
    </controls>
    <outputs>
      <output><group>[Channel1]</group><key>play_indicator</key><status>0x90</status><midino>0x0B</midino><on>0x7F</on><minimum>0.5</minimum></output>
    </outputs>
  </controller>
</MixxxControllerPreset>"#;

    #[test]
    fn reads_everything() {
        let m = read(SAMPLE).unwrap();
        assert_eq!(m.name, "Test & Co");
        assert_eq!(m.controller.as_ref().unwrap().ports, ["TEST"]);
        assert_eq!(m.scripts[0].prefix, "Test");
        assert_eq!(m.rows.len(), 4);
        assert_eq!(m.rows[0].bind.as_deref(), Some("[Channel1],play"));
        assert_eq!(m.rows[0].options, ["button"]);
        assert_eq!(m.rows[1].js.as_deref(), Some("Test.jog"));
        assert_eq!(m.rows[1].group.as_deref(), Some("[Channel1]"));
        assert_eq!(m.rows[2].midi.as_deref(), Some("B0 00+B0 20"));
        assert_eq!(m.rows[3].options, ["soft-takeover", "invert"]);
        assert_eq!(m.lights[0].min, Some(0.5));
        assert_eq!(m.lights[0].on_value, Some(0x7F));
        assert!(m.settings.unwrap()["mixxx_xml"]
            .as_str()
            .unwrap()
            .contains("Jog speed"));
    }

    #[test]
    fn a_light_without_minimum_lights_from_zero_as_in_mixxx() {
        let xml = SAMPLE.replace("<minimum>0.5</minimum>", "<maximum>0.09</maximum>");
        let m = read(&xml).unwrap();
        assert_eq!(m.lights[0].min, Some(0.0));
        // And back: a light with the format's default keeps it in Mixxx.
        let mut m = m;
        m.lights[0].min = None;
        let (xml, _) = write(&m, None);
        assert!(xml.contains("<minimum>0.5</minimum>"), "{xml}");
    }

    #[test]
    fn hid_devices_read_and_written() {
        let xml = r#"<MixxxControllerPreset><info><name>F1</name><devices>
            <product protocol="hid" vendor_id="0x17cc" product_id="0x1120" usage_page="0x1ff" usage="0x1" interface_number="0x1" />
            <product protocol="hid" vendor_id="0x17CC" product_id="0x1860" keys="midi"/>
            <product protocol="bulk" vendor_id="0x1" product_id="0x2"/>
          </devices></info><controller id="F1"><scriptfiles><file filename="F1.js" functionprefix="F1"/></scriptfiles></controller></MixxxControllerPreset>"#;
        let m = read(xml).unwrap();
        let hid = &m.controller.as_ref().unwrap().hid;
        assert_eq!(hid.len(), 2);
        assert_eq!(hid[0].usb, "17cc:1120");
        assert_eq!(hid[0].usage_page.as_deref(), Some("1ff"));
        assert_eq!(hid[0].interface, Some(1));
        assert_eq!(hid[1].usb, "17cc:1860");
        assert_eq!(hid[1].keys.as_deref(), Some("midi"));
        let (out, _) = write(&m, None);
        assert_eq!(read(&out).unwrap().controller, m.controller);
    }

    #[test]
    fn round_trips_through_mixxx() {
        let m = read(SAMPLE).unwrap();
        let (xml, report) = write(&m, None);
        assert!(report.is_empty(), "{report:?}");
        let again = read(&xml).unwrap();
        assert_eq!(again.rows, m.rows);
        assert_eq!(again.lights, m.lights);
        assert_eq!(again.scripts, m.scripts);
        assert_eq!(again.settings, m.settings);
        assert_eq!(again.name, m.name);
    }

    #[test]
    fn reports_what_mixxx_cant_hold() {
        let mut m = Mapping::new("x");
        m.rows.push(Row {
            midi: Some("90 0B".into()),
            script: Some("deck 1 play".into()),
            ..Default::default()
        });
        m.rows.push(Row {
            midi: Some("90 0C".into()),
            condition: Some("shift".into()),
            bind: Some("[Channel1],start".into()),
            ..Default::default()
        });
        m.rows.push(Row {
            control: Some("deck1.cue".into()),
            bind: Some("[Channel1],cue_default".into()),
            ..Default::default()
        });
        let (_, report) = write(&m, None);
        assert_eq!(report.len(), 3, "{report:?}");
    }
}

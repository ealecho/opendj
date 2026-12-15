//! Overrides: a mapping `based_on` another holds only its changes.

use std::collections::HashSet;

use crate::mapping::Mapping;

/// Applies `over` on top of `base`, as the spec's Overrides section says:
///
/// - a row replaces the base's rows with the same target, condition and
///   `when`; any other row is added;
/// - a `remove` row deletes the base's rows with that key;
/// - an `off` row replaces nothing, so the base keeps working underneath;
/// - modifiers, layers and settings with the same name replace the base's;
/// - lights merge like rows (target and condition);
/// - in an imported mapping (`imported` set) the rows say everything a
///   control does, so a row replaces the base's rows for that control on
///   every condition.
pub fn apply(base: &Mapping, over: &Mapping) -> Mapping {
    let mut out = base.clone();
    out.name = over.name.clone();
    for (field, value) in [
        (&mut out.author, &over.author),
        (&mut out.description, &over.description),
        (&mut out.licence, &over.licence),
        (&mut out.device, &over.device),
        (&mut out.category, &over.category),
    ] {
        if value.is_some() {
            *field = value.clone();
        }
    }
    if over.controller.is_some() {
        out.controller = over.controller.clone();
    }
    if over.imported.is_some() {
        out.imported = over.imported.clone();
    }
    if over.tested_with.is_some() {
        out.tested_with = over.tested_with.clone();
    }
    if let Some(s) = &over.settings {
        out.settings = Some(match (out.settings.take(), s) {
            (Some(serde_json::Value::Object(mut b)), serde_json::Value::Object(o)) => {
                for (k, v) in o {
                    if k == "values" {
                        let mut values = b
                            .remove("values")
                            .and_then(|v| v.as_object().cloned())
                            .unwrap_or_default();
                        if let Some(ov) = v.as_object() {
                            values.extend(ov.clone());
                        }
                        b.insert(k.clone(), serde_json::Value::Object(values));
                    } else {
                        b.insert(k.clone(), v.clone());
                    }
                }
                serde_json::Value::Object(b)
            }
            (_, s) => s.clone(),
        });
    }
    if over.decks.is_some() {
        out.decks = over.decks;
    }
    if over.deck_order.is_some() {
        out.deck_order = over.deck_order;
    }
    for s in &over.scripts {
        if !out.scripts.iter().any(|b| b.file == s.file) {
            out.scripts.push(s.clone());
        }
    }
    // An override's set-up messages replace the base's.
    if !over.on_connect.is_empty() {
        out.on_connect = over.on_connect.clone();
    }
    if !over.on_disconnect.is_empty() {
        out.on_disconnect = over.on_disconnect.clone();
    }
    if over.clock.is_some() {
        out.clock = over.clock;
    }
    for (k, v) in &over.modifiers {
        out.modifiers.insert(k.clone(), v.clone());
    }
    for (k, v) in &over.layers {
        out.layers.insert(k.clone(), v.clone());
    }
    for (k, v) in &over.sources {
        out.sources.insert(k.clone(), v.clone());
    }
    for (k, v) in &over.extra {
        out.extra.insert(k.clone(), v.clone());
    }

    // Rows.
    let imported = over.imported.is_some();
    let whole: HashSet<String> = if imported {
        over.rows
            .iter()
            .filter(|r| !r.off)
            .map(|r| r.target())
            .collect()
    } else {
        HashSet::new()
    };
    let replaced: HashSet<_> = over
        .rows
        .iter()
        .filter(|r| !r.off)
        .map(|r| r.key())
        .collect();
    out.rows
        .retain(|r| !whole.contains(&r.target()) && !replaced.contains(&r.key()));
    out.rows
        .extend(over.rows.iter().filter(|r| !r.remove).cloned());

    // Lights.
    let replaced: HashSet<_> = over
        .lights
        .iter()
        .filter(|l| !l.off)
        .map(|l| l.key())
        .collect();
    out.lights.retain(|l| !replaced.contains(&l.key()));
    out.lights
        .extend(over.lights.iter().filter(|l| !l.remove).cloned());

    out.based_on = base.based_on.clone();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::{Light, Row};

    fn row(control: &str, cond: Option<&str>, when: Option<&str>, script: &str) -> Row {
        Row {
            control: Some(control.into()),
            condition: cond.map(str::to_string),
            when: when.map(str::to_string),
            script: Some(script.into()),
            ..Default::default()
        }
    }

    #[test]
    fn replaces_adds_removes_and_keeps_under_off() {
        let mut base = Mapping::new("Base");
        base.rows = vec![
            row("deck1.sync", None, None, "deck 1 sync"),
            row("deck1.sync", None, Some("long"), "deck 1 master_deck"),
            row("deck1.pad8", Some("hotcues"), None, "deck 1 hotcue 8"),
            row(
                "deck1.pad8",
                Some("hotcues & shift"),
                None,
                "deck 1 hotcue_clear 8",
            ),
            row("deck1.play", None, None, "deck 1 play"),
        ];
        base.lights = vec![Light {
            control: Some("deck1.play".into()),
            script: Some("on".into()),
            ..Default::default()
        }];
        let mut over = Mapping::new("Mine");
        over.based_on = Some("Base".into());
        over.rows = vec![
            row("deck1.sync", None, Some("long"), "deck 1 rate_reset"),
            row(
                "deck1.pad8",
                Some("hotcues"),
                Some("press"),
                "deck 1 censor 1",
            ),
            Row {
                remove: true,
                ..row("deck1.pad8", Some("hotcues&shift"), None, "")
            },
            Row {
                off: true,
                original: Some("x".into()),
                ..row("deck1.play", None, None, "")
            },
            row("deck1.cue", None, None, "deck 1 cue"),
        ];
        let m = apply(&base, &over);
        let scripts: Vec<_> = m
            .rows
            .iter()
            .map(|r| r.script.clone().unwrap_or_default())
            .collect();
        assert_eq!(
            scripts,
            [
                "deck 1 sync",
                "deck 1 play",
                "deck 1 rate_reset",
                "deck 1 censor 1",
                "",
                "deck 1 cue"
            ]
        );
        // The base's play row still acts under the off row.
        let state = std::collections::BTreeMap::new();
        assert_eq!(
            m.rows_for("deck1.play", "press", &state)[0]
                .script
                .as_deref(),
            Some("deck 1 play")
        );
        assert_eq!(m.lights.len(), 1);
    }

    #[test]
    fn imported_rows_replace_every_condition() {
        let mut base = Mapping::new("Base");
        base.rows = vec![
            Row {
                midi: Some("90 0B".into()),
                bind: Some("[Channel1],play".into()),
                ..Default::default()
            },
            Row {
                midi: Some("90 0B".into()),
                condition: Some("shift".into()),
                bind: Some("[Channel1],start".into()),
                ..Default::default()
            },
        ];
        let mut over = Mapping::new("From VirtualDJ");
        over.imported = Some(serde_json::json!({ "app": "VirtualDJ" }));
        over.rows = vec![Row {
            midi: Some("90 0b".into()),
            script: Some("deck 1 play_pause".into()),
            ..Default::default()
        }];
        let m = apply(&base, &over);
        assert_eq!(m.rows.len(), 1);
        assert_eq!(m.rows[0].script.as_deref(), Some("deck 1 play_pause"));
    }
}

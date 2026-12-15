//! Checking a skin (add-skin-format 2.6): what `opendj skin validate` and
//! Settings report. Problems are `file:line: message`; only a skin that
//! can't load at all is an error, everything else is a warning and the
//! skin still applies.

use crate::{palette, resolve_in, Palette, Scheme, Skin, LILAC};
use slint::Color;
use std::path::Path;

/// Tokens renamed since skin API 1, old name first. A scheme using an old
/// name still works (for one major skin API version) and gets a warning.
pub const RENAMED: &[(&str, &str)] = &[];

/// The token a renamed one is called now.
pub fn renamed(old: &str) -> Option<&'static str> {
    RENAMED.iter().find(|(o, _)| *o == old).map(|(_, n)| *n)
}

/// Text checked against its background, by token name: body text on every
/// surface it sits on, and text in fields.
pub const CONTRAST_PAIRS: [(&str, &str); 6] = [
    ("text", "background"),
    ("text", "panel"),
    ("text", "card"),
    ("text", "panel-raised"),
    ("text", "pill"),
    ("text", "field-active"),
];

/// The least contrast text may have against its background.
pub const MIN_CONTRAST: f32 = 4.5;

/// A preview picture bigger than this gets a warning.
pub const MAX_PREVIEW: u64 = 2 * 1024 * 1024;

fn luminance(c: Color) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.red()) + 0.7152 * lin(c.green()) + 0.0722 * lin(c.blue())
}

/// `top` laid over `under` by its alpha.
fn over(top: Color, under: Color) -> Color {
    let a = top.alpha() as f32 / 255.0;
    let m = |t: u8, u: u8| (t as f32 * a + u as f32 * (1.0 - a)).round() as u8;
    Color::from_rgb_u8(
        m(top.red(), under.red()),
        m(top.green(), under.green()),
        m(top.blue(), under.blue()),
    )
}

/// The WCAG contrast ratio of two colours, 1 to 21.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The text pairs under [`MIN_CONTRAST`] in resolved colours ([`NAMES`]
/// order): `(text, background, ratio)`. See-through colours are laid over
/// the window background first.
pub fn low_contrast(colors: &[Color]) -> Vec<(&'static str, &'static str, f32)> {
    low_contrast_in(&palette("opendj"), colors)
}

/// [`low_contrast`] for an app's colours, in its palette's order.
pub fn low_contrast_in(p: &Palette, colors: &[Color]) -> Vec<(&'static str, &'static str, f32)> {
    let at = |n: &str| p.names.iter().position(|x| *x == n).map(|i| colors[i]);
    let Some(window) = at(p.bases[0].1) else {
        return Vec::new();
    };
    let window = over(window, Color::from_rgb_u8(0, 0, 0));
    p.contrast
        .iter()
        .filter_map(|(t, b)| {
            let bg = over(at(b)?, window);
            let fg = over(at(t)?, bg);
            let r = contrast(fg, bg);
            (r < MIN_CONTRAST).then_some((*t, *b, r))
        })
        .collect()
}

/// Contrast warnings for one scheme, without file or line: one per text
/// colour, naming each background it's too faint on.
pub fn scheme_contrast(p: &Palette, scheme: &Scheme) -> Vec<String> {
    let colors = resolve_in(p, scheme.light && p.light, LILAC, &scheme.over);
    let low = low_contrast_in(p, &colors);
    let mut texts: Vec<&str> = low.iter().map(|(t, _, _)| *t).collect();
    texts.dedup();
    texts
        .into_iter()
        .map(|t| {
            let on: Vec<String> = low
                .iter()
                .filter(|(x, _, _)| *x == t)
                .map(|(_, b, r)| format!("{b} {r:.1}:1"))
                .collect();
            format!(
                "{t} is under {MIN_CONTRAST}:1 against {}; make one lighter or darker",
                on.join(", ")
            )
        })
        .collect()
}

/// The line a key is set on (1-based) in a TOML file, inside `[section]`
/// when given; 0 when it can't be found.
pub fn line_of(text: &str, section: Option<&str>, key: &str) -> usize {
    let mut current: Option<String> = None;
    for (i, line) in text.lines().enumerate() {
        let l = line.trim();
        if let Some(h) = l.strip_prefix('[').and_then(|h| h.split(']').next()) {
            current = Some(h.trim().trim_matches('"').to_string());
            continue;
        }
        let Some((k, _)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim().trim_matches('"');
        if k == key && current.as_deref() == section {
            return i + 1;
        }
    }
    // A section header itself (`[colors]` names the section's line).
    if section.is_none() {
        let header = format!("[{key}]");
        if let Some(i) = text.lines().position(|l| l.trim() == header) {
            return i + 1;
        }
    }
    0
}

/// What `opendj skin validate` found: errors stop the skin loading.
#[derive(Debug, Default)]
pub struct Report {
    pub skin: Option<Skin>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Checks a skin folder or `.opendjskin` file.
pub fn validate(path: &Path) -> Report {
    match crate::load(path) {
        Ok(skin) => Report {
            warnings: skin.warnings.clone(),
            skin: Some(skin),
            errors: Vec::new(),
        },
        Err(e) => Report {
            skin: None,
            errors: vec![e],
            warnings: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{builtin, resolve, resolve_with, NAMES};

    #[test]
    fn built_in_looks_pass() {
        for light in [false, true] {
            let low = low_contrast(&resolve(builtin(), light, LILAC));
            assert!(low.is_empty(), "light {light}: {low:?}");
        }
    }

    #[test]
    fn ratio_matches_wcag() {
        let black = Color::from_rgb_u8(0, 0, 0);
        let white = Color::from_rgb_u8(255, 255, 255);
        assert!((contrast(black, white) - 21.0).abs() < 0.01);
        assert!((contrast(white, white) - 1.0).abs() < 0.01);
    }

    #[test]
    fn finds_lines() {
        let t = "name = \"x\"\n\n[colors]\ntext = \"#fff\"\n\"panel\" = \"#000\"\n[style]\nradius = 4\n";
        assert_eq!(line_of(t, None, "name"), 1);
        assert_eq!(line_of(t, Some("colors"), "text"), 4);
        assert_eq!(line_of(t, Some("colors"), "panel"), 5);
        assert_eq!(line_of(t, Some("style"), "radius"), 7);
        assert_eq!(line_of(t, Some("style"), "text"), 0);
        assert_eq!(line_of(t, None, "colors"), 3);
    }

    #[test]
    fn validate_reports_lines_and_contrast() {
        let dir = std::env::temp_dir().join(format!("skin-check-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("schemes")).unwrap();
        std::fs::write(
            dir.join("skin.toml"),
            "id = \"t.x\"\nname = \"X\"\nlicense = \"CC0-1.0\"\nskin_api = 1\nschemes = [\"schemes/a.toml\"]\ncolour = 1\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("schemes/a.toml"),
            "name = \"A\"\n\n[colors]\ntxt = \"#ffffff\"\ntext = \"#2a2a2a\"\n",
        )
        .unwrap();
        let r = validate(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let w = r.warnings.join("\n");
        assert!(w.contains("skin.toml:6: unknown field colour"), "{w}");
        assert!(w.contains("schemes/a.toml:4: unknown token txt"), "{w}");
        assert!(
            w.contains("schemes/a.toml:5: A: text is under 4.5:1 against background"),
            "{w}"
        );
    }

    #[test]
    fn validate_refuses_a_skin_with_no_licence() {
        let dir = std::env::temp_dir().join(format!("skin-check-nl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("skin.toml"),
            "id = \"t.y\"\nname = \"Y\"\nskin_api = 1\n",
        )
        .unwrap();
        let r = validate(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(r.errors, vec!["skin.toml: no license".to_string()]);
    }

    #[test]
    fn sample_skins_load_clean() {
        let skins = crate::bundled();
        assert_eq!(skins.len(), 5);
        for s in &skins {
            assert!(s.warnings.is_empty(), "{}: {:?}", s.id, s.warnings);
            assert!(crate::bundled_files(&s.id).is_some());
        }
        assert_eq!(skins.iter().map(|s| s.schemes.len()).sum::<usize>(), 12);
        let circuit = skins.iter().find(|s| s.id == "opendj.circuit").unwrap();
        assert!(circuit.icons.len() >= 10, "{:?}", circuit.icons.len());
        assert_eq!(circuit.faces.len(), 1);
        assert_eq!(circuit.number_font.as_deref(), Some("Share Tech Mono"));
        assert_eq!(circuit.fonts.len(), 1);
        assert_eq!(circuit.layouts.len(), 1);
        assert_eq!(circuit.layouts[0].name, "Circuit Stage");
        assert_eq!(circuit.layouts[0].options.len(), 3);
    }

    #[test]
    fn an_unset_base_keeps_its_colour() {
        let before = resolve(builtin(), false, LILAC);
        let mut over = crate::Overrides::default();
        over.base
            .insert("deck-2".into(), Color::from_rgb_u8(0x7a, 0xa2, 0xff));
        let after = resolve_with(builtin(), false, LILAC, &over);
        let at = |n: &str| NAMES.iter().position(|x| *x == n).unwrap();
        assert_eq!(after[at("danger")], before[at("danger")]);
        assert_eq!(after[at("health-clear")], before[at("health-clear")]);
    }
}

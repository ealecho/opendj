//! Macro controls: `[InstrumentN],macro1..8` are the eight knobs of the
//! page the instrument deck shows (`knob_page`), so a controller's knobs
//! follow the Map Macros page; `macro9..16` are the next page's, and so on.
//! `macroK` is `parameter{page*8+K}`, and its name and value text are that
//! parameter's.

use opendj_control::ControlRegistry;

/// Knobs on a macro page.
pub const PER_PAGE: usize = 8;
/// The most macro knobs (an instrument's parameters).
pub const MOST: usize = 32;

/// The colour of each macro page, in turn (page 1 Electric Lilac), for a
/// controller's `color: page` lights.
pub const PAGE_COLORS: [[u8; 3]; 8] = [
    [0xB6, 0x9C, 0xFF],
    [0x4F, 0xC3, 0xF7],
    [0x5E, 0xE0, 0x8C],
    [0xFF, 0xD2, 0x4A],
    [0xFF, 0x8A, 0x3D],
    [0xFF, 0x5C, 0x6C],
    [0xFF, 0x7E, 0xD8],
    [0x6C, 0x7B, 0xFF],
];

/// `macroK` and what follows it (`""`, `_name`, `_text`): (K, the rest).
pub fn split(key: &str) -> Option<(usize, &str)> {
    let rest = key.strip_prefix("macro")?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let k: usize = rest[..digits].parse().ok()?;
    (1..=MOST).contains(&k).then_some((k, &rest[digits..]))
}

fn is_instrument(group: &str) -> bool {
    group
        .strip_prefix("[Instrument")
        .and_then(|r| r.strip_suffix(']'))
        .is_some_and(|n| n.parse::<usize>().is_ok())
}

/// The page instrument `group` shows, from 0.
pub fn page(registry: &ControlRegistry, group: &str) -> usize {
    registry
        .get(group, "knob_page")
        .map_or(0, |c| c.get().round().max(0.0) as usize)
}

/// `[InstrumentN],macroK` (or `macroK_name`, `macroK_text`) as the
/// parameter key it stands for now; None for any other control.
pub fn key(registry: &ControlRegistry, group: &str, key: &str) -> Option<String> {
    if !is_instrument(group) {
        return None;
    }
    let (k, rest) = split(key)?;
    let n = page(registry, group) * PER_PAGE + k;
    Some(format!("parameter{n}{rest}"))
}

/// The colour of the page `group` shows.
pub fn page_color(registry: &ControlRegistry, group: &str) -> [u8; 3] {
    PAGE_COLORS[page(registry, group) % PAGE_COLORS.len()]
}

/// The colour of the page an instrument control sits on: `parameterN`'s
/// page, else the page the instrument shows.
pub fn color_of(registry: &ControlRegistry, group: &str, key: &str) -> [u8; 3] {
    match key
        .strip_prefix("parameter")
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| *n >= 1)
    {
        Some(n) => PAGE_COLORS[((n - 1) / PER_PAGE) % PAGE_COLORS.len()],
        None => page_color(registry, group),
    }
}

/// The pages every instrument shows: a change moves the macro controls.
pub fn pages(registry: &ControlRegistry) -> Vec<usize> {
    (1..=8)
        .map_while(|n| {
            registry
                .get(&format!("[Instrument{n}]"), "knob_page")
                .map(|c| c.get().round().max(0.0) as usize)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_control::Behavior;

    #[test]
    fn macro_knobs_follow_the_page() {
        let reg = ControlRegistry::new();
        reg.create("[Instrument1]", "knob_page", 0.0, 0.0, 3.0, Behavior::Free);
        assert_eq!(key(&reg, "[Instrument1]", "macro3").unwrap(), "parameter3");
        reg.get("[Instrument1]", "knob_page").unwrap().set(2.0);
        assert_eq!(key(&reg, "[Instrument1]", "macro3").unwrap(), "parameter19");
        assert_eq!(
            key(&reg, "[Instrument1]", "macro8_name").unwrap(),
            "parameter24_name"
        );
        assert_eq!(key(&reg, "[Instrument1]", "macro9").unwrap(), "parameter25");
        assert_eq!(key(&reg, "[Instrument1]", "macro33"), None);
        assert_eq!(
            color_of(&reg, "[Instrument1]", "parameter25"),
            PAGE_COLORS[3]
        );
        assert_eq!(key(&reg, "[Channel1]", "macro1"), None);
        assert_eq!(page_color(&reg, "[Instrument1]"), PAGE_COLORS[2]);
        assert_eq!(pages(&reg), vec![2]);
    }
}

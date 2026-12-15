//! Get skins (openspec/changes/add-skin-gallery, 2.1 and 2.2): the gallery
//! on opendj.app in Settings › Appearance › Skins, and `opendj://skin/<slug>`
//! links. Nothing is asked of the site until Show skins is pressed or a link
//! is opened.
//!
//! A skin is downloaded on a worker thread, checked like the Skins folder
//! checks it, and written as `<Skins>/<slug>.opendjskin` (an update replaces
//! the zip it came in; a folder, someone's own copy, is never replaced).
//! Preview downloads it the same way but only shows it, until the preview
//! ends or a choice is picked (see `skins::set_preview`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use opendj_plugins::{encode, USER_AGENT};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, GallerySkin, SkinLook, SkinsUi};

/// The biggest skin the gallery takes (and the Skins folder reads).
const MAX_BYTES: u64 = 20 << 20;

/// The site: opendj.app, or `OPENDJ_SITE` (a local copy, for testing).
fn site() -> String {
    std::env::var("OPENDJ_SITE")
        .ok()
        .filter(|s| s.starts_with("http"))
        .map(|s| s.trim_end_matches('/').to_string())
        .unwrap_or_else(|| "https://opendj.app".into())
}

/// A slug as the site makes them: lower-case words joined by `-`.
pub fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.split('-').all(|w| {
            !w.is_empty()
                && w.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// One skin of the list, as the site gave it.
#[derive(Clone, Debug, Default)]
struct Item {
    slug: String,
    skin_id: String,
    name: String,
    description: String,
    version: String,
    byline: String,
    /// What it brings: "Full skin", "Dark + Light", "Icons" …
    chips: Vec<String>,
    /// "Updated Dec 9, 2026"; empty when the site didn't say.
    updated: String,
    /// (light, colours by token) per scheme.
    looks: Vec<(bool, Vec<(String, slint::Color)>)>,
}

#[derive(Default)]
struct State {
    items: Vec<Item>,
    status: String,
    /// The order asked for: 0 popular, 1 new, 2 updated.
    sort: i32,
    /// Slugs being downloaded.
    getting: Vec<String>,
    previewing: Option<String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// The newest search; older answers are dropped.
static ASKED: AtomicU64 = AtomicU64::new(0);

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// Whether version `a` is newer than `b`: numbers between `.`, `-` and
/// `+`, compared in turn (the site's own rule).
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        let v = if v.is_empty() { "0" } else { v };
        v.split(['.', '+', '-'])
            .map(|x| x.parse().unwrap_or(0))
            .collect()
    };
    let (x, y) = (parts(a), parts(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (
            x.get(i).copied().unwrap_or(0),
            y.get(i).copied().unwrap_or(0),
        );
        if p != q {
            return p > q;
        }
    }
    false
}

fn short_count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}K", n as f64 / 1e3).replace(".0K", "K"),
        _ => format!("{:.1}M", n as f64 / 1e6).replace(".0M", "M"),
    }
}

fn item(v: &Value) -> Option<Item> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let slug = s("slug");
    if !valid_slug(&slug) {
        return None;
    }
    let mut by = Vec::new();
    if let Some(login) = v.pointer("/author/login").and_then(Value::as_str) {
        by.push(format!("by {login}"));
    }
    if let Some(avg) = v.pointer("/rating/average").and_then(Value::as_f64) {
        by.push(format!("★ {avg:.1}"));
    }
    let downloads = v.get("downloads").and_then(Value::as_u64).unwrap_or(0);
    by.push(match downloads {
        1 => "1 download".into(),
        n => format!("{} downloads", short_count(n)),
    });
    by.push(s("license"));
    let looks = v
        .get("look")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|l| {
            let light = l.get("base").and_then(Value::as_str) == Some("light");
            let colors = l
                .get("preview")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(k, c)| Some((k.clone(), opendj_skin::parse_color(c.as_str()?)?)))
                .collect();
            (light, colors)
        })
        .collect();
    Some(Item {
        slug,
        skin_id: s("skin_id"),
        name: s("name"),
        description: s("description"),
        version: s("version"),
        byline: by.join(" · "),
        chips: v
            .get("chips")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| Some(c.as_str()?.to_string()))
            .take(12)
            .collect(),
        updated: updated_text(&s("updated")),
        looks,
    })
}

/// "Updated Dec 9, 2026" from the site's ISO time; empty when unreadable.
fn updated_text(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = iso.get(..10).unwrap_or("").split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return String::new();
    };
    let (Ok(m), Ok(d)) = (m.parse::<usize>(), d.parse::<u32>()) else {
        return String::new();
    };
    match MONTHS.get(m.wrapping_sub(1)) {
        Some(name) if y.len() == 4 => format!("Updated {name} {d}, {y}"),
        _ => String::new(),
    }
}

/// The list for a search: (skins, status line).
fn fetch(query: &str, sort: i32) -> (Vec<Item>, String) {
    // openDJ's skins only: Studio's are for openDJ Studio.
    let order = match sort {
        1 => "new",
        2 => "updated",
        _ => "downloads",
    };
    let mut url = format!("{}/api/skins?app=opendj&sort={order}", site());
    if !query.trim().is_empty() {
        url.push_str(&format!("&q={}", encode(query.trim())));
    }
    let got = agent()
        .get(&url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| e.to_string())
        .and_then(|mut r| r.body_mut().read_json::<Value>().map_err(|e| e.to_string()));
    match got {
        Ok(v) => {
            let items: Vec<Item> = v
                .get("skins")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(item)
                .collect();
            let status = if items.is_empty() {
                if query.trim().is_empty() {
                    "No skins in the gallery yet.".into()
                } else {
                    "No skins match.".into()
                }
            } else {
                String::new()
            };
            (items, status)
        }
        Err(e) => {
            eprintln!("gallery: {url}: {e}");
            (
                Vec::new(),
                "Couldn't reach opendj.app. Check the connection and try again.".into(),
            )
        }
    }
}

/// Downloads a skin and checks it: its bytes and what it is. A preview
/// isn't counted as a download.
fn download(slug: &str, preview: bool) -> Result<(Vec<u8>, opendj_skin::Skin), String> {
    let mut url = format!("{}/api/skins/{slug}/download", site());
    if preview {
        url.push_str("?preview=1");
    }
    let bytes = agent()
        .get(&url)
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => "it isn't in the gallery any more".to_string(),
            e => format!("couldn't download it ({e})"),
        })?
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .map_err(|e| format!("couldn't download it ({e})"))?;
    let skin = opendj_skin::load_zip_bytes(&bytes)?;
    if skin.app != "opendj" {
        return Err(format!("it's a skin for openDJ {}", skin.app));
    }
    Ok((bytes, skin))
}

/// Writes a downloaded skin into the Skins folder: over the zip it updates,
/// else as `<slug>.opendjskin`. Returns where.
fn write(slug: &str, id: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = crate::skins::dir().ok_or("no settings folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = crate::skins::zip_of(id).unwrap_or_else(|| dir.join(format!("{slug}.opendjskin")));
    // Written beside it first, so a half-written zip is never read.
    let part = dir.join(format!(".{slug}.part"));
    std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &to).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        e.to_string()
    })?;
    Ok(to)
}

/// 0 Get, 1 installed, 2 an update, as GallerySkin's `state`.
fn state_of(item: &Item, installed: &[(String, String, bool)]) -> i32 {
    match installed.iter().find(|(id, ..)| *id == item.skin_id) {
        None => 0,
        Some((_, _, true)) => 1,
        Some((_, v, false)) if newer(&item.version, v) => 2,
        Some(_) => 1,
    }
}

fn thumb(item: &Item, light: bool) -> SkinLook {
    let colors = item
        .looks
        .iter()
        .find(|(l, _)| *l == light)
        .or(item.looks.first())
        .map(|(_, c)| c.as_slice())
        .unwrap_or_default();
    let at = |n: &str| {
        colors
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, c)| *c)
            .unwrap_or_default()
    };
    SkinLook {
        background: at("background"),
        panel: at("panel"),
        raised: at("panel-raised"),
        line: at("border"),
        text: at("text"),
        deck1: at("deck1"),
        deck2: at("deck2"),
        accent: at("accent"),
    }
}

/// Shows the list as it stands.
fn show(app: &AppWindow) {
    let light = app.global::<crate::Theme>().get_light();
    let installed = crate::skins::installed();
    let rows: Vec<GallerySkin> = STATE.with_borrow(|s| {
        s.items
            .iter()
            .map(|it| GallerySkin {
                slug: it.slug.as_str().into(),
                skin_id: it.skin_id.as_str().into(),
                name: it.name.as_str().into(),
                chips: ModelRc::new(VecModel::from(
                    it.chips
                        .iter()
                        .map(|c| c.as_str().into())
                        .collect::<Vec<slint::SharedString>>(),
                )),
                updated: it.updated.as_str().into(),
                byline: it.byline.as_str().into(),
                description: it.description.as_str().into(),
                look: thumb(it, light),
                state: if s.getting.contains(&it.slug) {
                    3
                } else {
                    state_of(it, &installed)
                },
                previewing: s.previewing.as_deref() == Some(it.slug.as_str()),
            })
            .collect()
    });
    let ui = app.global::<SkinsUi>();
    ui.set_gallery(ModelRc::new(VecModel::from(rows)));
    ui.set_gallery_status(STATE.with_borrow(|s| s.status.clone()).into());
}

fn set_status(app: &AppWindow, text: impl Into<String>) {
    STATE.with_borrow_mut(|s| s.status = text.into());
    show(app);
}

fn search(app: &AppWindow, query: String) {
    let asked = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    let sort = STATE.with_borrow(|s| s.sort);
    set_status(app, "Loading…");
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let (items, status) = fetch(&query, sort);
        let _ = weak.upgrade_in_event_loop(move |app| {
            if ASKED.load(Ordering::Relaxed) != asked {
                return;
            }
            STATE.with_borrow_mut(|s| {
                s.items = items;
                s.status = status;
            });
            show(&app);
        });
    });
}

/// Shows the list again, e.g. after a skin was uninstalled.
pub fn refresh(app: &AppWindow) {
    show(app);
}

/// The preview ended because a choice was picked.
pub fn preview_ended(app: &AppWindow) {
    if STATE.with_borrow_mut(|s| s.previewing.take()).is_some() {
        show(app);
    }
}

/// Gets a skin into the Skins folder. With `link`, asks afterwards whether
/// to switch to it (an `opendj://skin` link).
pub fn get(app: &AppWindow, slug: String, link: bool) {
    if STATE.with_borrow(|s| s.getting.contains(&slug)) {
        return;
    }
    STATE.with_borrow_mut(|s| s.getting.push(slug.clone()));
    if link {
        set_status(app, "Getting the skin from opendj.app…");
    } else {
        show(app);
    }
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let got = download(&slug, false);
        let _ = weak.upgrade_in_event_loop(move |app| {
            STATE.with_borrow_mut(|s| s.getting.retain(|g| *g != slug));
            let done = got.and_then(|(bytes, skin)| write(&slug, &skin.id, &bytes).map(|_| skin));
            match done {
                Ok(skin) => {
                    let (id, name) = (skin.id.clone(), skin.name.clone());
                    STATE.with_borrow_mut(|s| s.status.clear());
                    crate::skins::reload(&app);
                    let ui = app.global::<SkinsUi>();
                    if link {
                        let light = app.global::<crate::Theme>().get_light();
                        ui.set_link_id(id.into());
                        ui.set_link_question(link_question(&skin, &name, light).into());
                    } else {
                        // Install loads it, like Load in Your skins.
                        STATE.with_borrow_mut(|s| s.previewing = None);
                        crate::skins::load(&app, &id);
                    }
                }
                Err(e) => {
                    eprintln!("gallery: get {slug}: {e}");
                    STATE.with_borrow_mut(|s| s.status = format!("Couldn't get the skin: {e}."));
                }
            }
            show(&app);
        });
    });
}

fn preview(app: &AppWindow, slug: String) {
    set_status(app, "Getting a preview…");
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let got = download(&slug, true);
        let _ = weak.upgrade_in_event_loop(move |app| {
            match got {
                Ok((_, skin)) => {
                    let name = skin.name.clone();
                    if crate::skins::set_preview(&app, Some(skin)) {
                        STATE.with_borrow_mut(|s| {
                            s.previewing = Some(slug);
                            s.status.clear();
                        });
                    } else {
                        let other = if app.global::<crate::Theme>().get_light() {
                            "Dark"
                        } else {
                            "Light"
                        };
                        STATE.with_borrow_mut(|s| {
                            s.status = format!("{name} is a {other} skin: switch Appearance to {other} to preview it.")
                        });
                    }
                }
                Err(e) => {
                    eprintln!("gallery: preview {slug}: {e}");
                    STATE.with_borrow_mut(|s| s.status = format!("Couldn't preview the skin: {e}."));
                }
            }
            show(&app);
        });
    });
}

/// What the link's banner asks: switch now, or (for a skin made only for
/// the other appearance) use it for that one.
fn link_question(skin: &opendj_skin::Skin, name: &str, light: bool) -> String {
    if skin.schemes.iter().any(|sc| sc.light == light) {
        format!("{name} is in your Skins folder now. Switch to it?")
    } else {
        let other = if light { "Dark" } else { "Light" };
        format!("{name} is in your Skins folder now. It's a {other} skin: use it for {other}?")
    }
}

/// Opens an `opendj://skin/<slug>` link: Settings › Appearance, the skin
/// downloaded and checked, then a question before switching. Other
/// `opendj://` links are ignored (logged).
pub fn open_link(app: &AppWindow, url: &str) {
    // openDJ Lite has no skin gallery (see skins.slint).
    if crate::edition::LITE {
        eprintln!("links: openDJ Lite doesn't get skins from links: {url}");
        return;
    }
    let Some(slug) = link_slug(url) else {
        eprintln!("links: not a link openDJ opens: {url}");
        return;
    };
    app.global::<crate::Preferences>()
        .invoke_show_tab(crate::prefs::APPEARANCE_PAGE, crate::prefs::SKINS_PAGE_TAB);
    get(app, slug, true);
}

/// The slug of an `opendj://skin/<slug>` link.
pub fn link_slug(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("opendj://skin/")?;
    let slug = rest.split(['?', '#']).next()?.trim_end_matches('/');
    valid_slug(slug).then(|| slug.to_string())
}

pub fn install_ui(app: &AppWindow) {
    let ui = app.global::<SkinsUi>();
    let weak = app.as_weak();
    ui.on_open_gallery(move || {
        let Some(app) = weak.upgrade() else { return };
        app.global::<SkinsUi>().set_gallery_open(true);
        search(&app, String::new());
    });
    let weak = app.as_weak();
    ui.on_gallery_search(move |text| {
        if let Some(app) = weak.upgrade() {
            search(&app, text.to_string());
        }
    });
    let weak = app.as_weak();
    ui.on_gallery_order(move |sort, text| {
        let Some(app) = weak.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.sort = sort);
        search(&app, text.to_string());
    });
    let weak = app.as_weak();
    ui.on_close_gallery(move || {
        let Some(app) = weak.upgrade() else { return };
        if STATE.with_borrow_mut(|s| s.previewing.take()).is_some() {
            crate::skins::set_preview(&app, None);
        }
        app.global::<SkinsUi>().set_gallery_open(false);
        show(&app);
    });
    let weak = app.as_weak();
    ui.on_gallery_get(move |slug| {
        if let Some(app) = weak.upgrade() {
            get(&app, slug.to_string(), false);
        }
    });
    let weak = app.as_weak();
    ui.on_gallery_preview(move |slug| {
        if let Some(app) = weak.upgrade() {
            preview(&app, slug.to_string());
        }
    });
    let weak = app.as_weak();
    ui.on_gallery_end_preview(move || {
        let Some(app) = weak.upgrade() else { return };
        STATE.with_borrow_mut(|s| s.previewing = None);
        crate::skins::set_preview(&app, None);
        show(&app);
    });
    ui.on_gallery_page(|slug| {
        if valid_slug(&slug) {
            crate::sandbox::open_url(&format!("{}/skins/{slug}/", site()));
        }
    });
    let weak = app.as_weak();
    ui.on_link_use(move || {
        let Some(app) = weak.upgrade() else { return };
        let ui = app.global::<SkinsUi>();
        let id = ui.get_link_id().to_string();
        ui.set_link_question("".into());
        crate::skins::use_skin(&app, &id);
        preview_ended(&app);
    });
    let weak = app.as_weak();
    ui.on_link_dismiss(move || {
        if let Some(app) = weak.upgrade() {
            app.global::<SkinsUi>().set_link_question("".into());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_like_the_site() {
        assert!(newer("1.1.0", "1.0.9"));
        assert!(newer("2", "1.9.9"));
        assert!(newer("1.0.1", ""));
        assert!(!newer("1.0", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.1"));
    }

    #[test]
    fn links_name_a_skin() {
        assert_eq!(
            link_slug("opendj://skin/sunset-drive").as_deref(),
            Some("sunset-drive")
        );
        assert_eq!(
            link_slug("opendj://skin/sunset/?x=1").as_deref(),
            Some("sunset")
        );
        assert_eq!(link_slug("opendj://skin/../etc"), None);
        assert_eq!(link_slug("opendj://skin/"), None);
        assert_eq!(link_slug("opendj://deck/1"), None);
        assert_eq!(link_slug("https://opendj.app/skins/x/"), None);
    }

    #[test]
    fn a_listed_skin_reads() {
        let v = serde_json::json!({
            "slug": "ember-night", "skin_id": "someone.ember", "name": "Ember night",
            "description": "Warm", "author": {"login": "someone"}, "license": "CC0-1.0",
            "rating": {"average": 4.5, "count": 2}, "downloads": 1234, "version": "1.2.0",
            "chips": ["Colors", "Dark only"], "updated": "2026-12-09T10:00:00.000Z",
            "look": [{"name": "Dark", "base": "dark", "preview": {"background": "#101010", "accent": "#ff8800"}}]
        });
        let it = item(&v).unwrap();
        assert_eq!(it.byline, "by someone · ★ 4.5 · 1.2K downloads · CC0-1.0");
        assert_eq!(it.chips, ["Colors", "Dark only"]);
        assert_eq!(it.updated, "Updated Dec 9, 2026");
        assert_eq!(updated_text("soon"), "");
        let look = thumb(&it, true);
        assert_eq!(look.accent, slint::Color::from_rgb_u8(0xff, 0x88, 0x00));
        let installed = vec![("someone.ember".to_string(), "1.0.0".to_string(), false)];
        assert_eq!(state_of(&it, &installed), 2);
        let mine = vec![("someone.ember".to_string(), "1.0.0".to_string(), true)];
        assert_eq!(state_of(&it, &mine), 1);
        assert!(item(&serde_json::json!({"slug": "../x"})).is_none());
    }
}

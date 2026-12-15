//! Where controller mappings added from a file live (Settings ›
//! Controllers › Add mapping from file…; see `opendj_controllers::added`),
//! and the page on opendj.app to find them.

use std::path::PathBuf;

/// The controllers page on opendj.app, where each mapping's zip is.
pub const FIND_URL: &str = "https://opendj.app/docs/controllers.html";

/// The controller's page in the community mapping directory on opendj.app,
/// for a mapping file: the same name as its docs and Gear page
/// (website/tools/controllers.py `slug`).
pub fn directory_url(file: &str) -> String {
    let name = file
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file)
        .to_lowercase();
    let name = [".midi.xml", ".hid.xml", ".opendj-mapping", ".xml"]
        .iter()
        .find_map(|ext| name.strip_suffix(ext))
        .unwrap_or(&name);
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    format!("https://opendj.app/gear/{}/", slug.trim_end_matches('-'))
}

/// The folder added mappings live in, in openDJ's settings folder (in
/// openDJ Lite, the app's container).
pub fn dir() -> Option<PathBuf> {
    crate::settings::config_dir().map(|d| d.join("added-mappings"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn directory_url_matches_the_gear_page() {
        assert_eq!(
            super::directory_url("/x/res/controllers/Pioneer-DDJ-FLX4.opendj-mapping"),
            "https://opendj.app/gear/pioneer-ddj-flx4/"
        );
        assert_eq!(
            super::directory_url("Allen & Heath Xone K2 (2 decks).opendj-mapping"),
            "https://opendj.app/gear/allen-heath-xone-k2-2-decks/"
        );
    }
}

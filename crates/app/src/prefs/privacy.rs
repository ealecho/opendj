//! Settings › Help & Privacy: about openDJ, quitting, help, and what openDJ sends
//! over the network on its own with the switches that stop it.

use super::*;

/// Shows or hides the next usage stats payload.
const SHOW_USAGE: &str = "usage_show";
/// Opens opendj.app.
const OPEN_WEBSITE: &str = "open_website";

/// The row under usage stats that shows or hides the next send. A button
/// row draws its button only with a label in `action`.
fn see_whats_sent(shown: bool) -> PrefItem {
    PrefItem {
        action: if shown { "Hide" } else { "Show" }.into(),
        ..item(
            SHOW_USAGE,
            BUTTON,
            "See what's sent",
            "The exact text of the next weekly send.",
        )
    }
}

impl Prefs {
    /// Settings › Privacy: the update check and usage stats, each with a
    /// switch, and "See what's sent" under usage stats.
    pub(super) fn privacy_items(&self) -> Vec<PrefItem> {
        let mut items = vec![
            item("", HEADING, "openDJ", ""),
            PrefItem {
                action: "Website".into(),
                ..item(
                    OPEN_WEBSITE,
                    BUTTON,
                    &format!("openDJ {}", env!("CARGO_PKG_VERSION")),
                    "Free and open source under the GPL, version 2 or later. \
                     Built with love in Oakland, CA by DJ Nahuel.",
                )
            },
            PrefItem {
                choices: strings(&crate::quit_prompt::LABELS),
                chosen: crate::quit_prompt::chosen() as i32,
                ..item(
                    crate::quit_prompt::KEY,
                    MENU,
                    "Ask before quitting",
                    "Closing openDJ or picking Quit asks first, naming the decks \
                     playing and any recording or broadcast that would stop. \
                     Cancel is the default, so a stray Return keeps playing.",
                )
            },
            item("", HEADING, "Help", ""),
            PrefItem {
                action: "Report…".into(),
                ..item(
                    "report_bug",
                    BUTTON,
                    "Report a bug",
                    "Opens a bug report on GitHub with your system filled in.",
                )
            },
            PrefItem {
                action: "Suggest…".into(),
                ..item(
                    "suggest_feature",
                    BUTTON,
                    "Suggest a feature",
                    "Opens a feature request on GitHub.",
                )
            },
            PrefItem {
                action: "Show".into(),
                ..item(
                    "show_logs",
                    BUTTON,
                    "Logs and crash reports",
                    "Opens the folder to attach to a bug report.",
                )
            },
            item("", HEADING, "Privacy", ""),
            switch(
                crate::app_menu::UPDATE_CHECK,
                "Check for updates",
                "Once at start, openDJ asks GitHub whether a newer release is out. \
                 Nothing about you or your music is sent.",
                settings::flag(crate::app_menu::UPDATE_CHECK, true),
            ),
            switch(
                crate::usage::KEY,
                "Share usage stats",
                "Once a week, anonymous totals go to opendj.app: version, system, \
                 minutes played, layouts, controller models and features used, \
                 and audio dropouts and crashes. Never track names, file paths, \
                 searches or anything that identifies you or this computer. The \
                 totals help decide what to fix and build next, and are public at \
                 opendj.app/stats.",
                crate::usage::enabled(),
            ),
        ];
        if !crate::usage::allowed() {
            items.push(item(
                "",
                NOTE,
                "",
                "Usage stats are off in this build or by DO_NOT_TRACK.",
            ));
        } else if crate::usage::enabled() {
            items.push(see_whats_sent(self.usage_shown));
            if self.usage_shown {
                items.push(item("", NOTE, "", &crate::usage::payload()));
            }
        }
        items
    }

    /// A press on Settings › Privacy; true when it was one.
    pub(super) fn privacy_pressed(&mut self, id: &str) -> bool {
        if id == OPEN_WEBSITE {
            crate::spotify::open_in_browser("https://opendj.app");
            return true;
        }
        if id != SHOW_USAGE {
            return false;
        }
        self.usage_shown = !self.usage_shown;
        self.refresh();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn see_whats_sent_has_a_button_to_press() {
        for shown in [false, true] {
            let row = see_whats_sent(shown);
            assert_eq!(row.kind, BUTTON);
            assert_eq!(row.title, "See what's sent");
            assert_eq!(row.action, if shown { "Hide" } else { "Show" });
        }
    }
}

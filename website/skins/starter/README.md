# openDJ's gallery skins

Skins made by openDJ that don't come with the app: they are shared in the
skin gallery (opendj.app/skins) for download. The ones that come with the
app are in `crates/skin/samples`.

Each folder is a skin. Check one with `opendj skin validate <folder>`.

The site's build packs them (`website/tools/official_skins.py`) and the
gallery publishes any that are missing or newer under the "openDJ" author
on its first list after a deploy (`functions/api/skins/_official.js`). To
update one, change it and raise its `version`. Ids starting with `opendj.`
are kept for these. `scripts/pack_starter_skins.sh` packs them by hand into
`target/starter-skins/`.

All are CC0-1.0, except Phosphor's font, Share Tech Mono, which keeps its
licence (`phosphor/fonts/OFL.txt`).

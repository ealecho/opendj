// openDJ's own gallery skins: website/skins/starter, packed by the site's
// build (tools/official_skins.py) into /skins/official/*.opendjskin with an
// index.json. The first gallery list after a deploy publishes any that are
// missing or newer, under the "openDJ" author, so they show in the gallery
// and in openDJ's Get skins without anyone uploading them.

import { now } from "../mappings/_lib.js";
import { check, newer } from "./_lib.js";
import { publish } from "./_publish.js";
import { refusals } from "./index.js";

// The gallery author for openDJ's own skins. GitHub ids start at 1, so 0
// never belongs to a person who signs in.
export const OFFICIAL_AUTHOR = 0;
export const OFFICIAL_LOGIN = "openDJ";

// Checked once per index.json per running copy of the Functions.
let synced = null;

export async function syncOfficial(env, request) {
  if (!env.ASSETS) return;
  const res = await env.ASSETS.fetch(new URL("/skins/official/index.json", request.url));
  if (!res.ok) return;
  const text = await res.text();
  if (synced === text) return;
  const list = JSON.parse(text);
  const d = env.MAPPINGS_DB;
  await d
    .prepare("INSERT OR IGNORE INTO users (id, login, avatar, role, created) VALUES (?, ?, '/favicon.ico', 'user', ?)")
    .bind(OFFICIAL_AUTHOR, OFFICIAL_LOGIN, now())
    .run();
  for (const s of list.skins || []) {
    const existing = await d.prepare("SELECT * FROM skins WHERE skin_id = ?").bind(s.id).first();
    // Someone else's skin with that id, taken down, or already this version.
    if (existing && (existing.author !== OFFICIAL_AUTHOR || existing.status === "hidden")) continue;
    if (existing && !newer(s.version, existing.version)) continue;
    const file = await env.ASSETS.fetch(new URL(`/skins/official/${s.file}`, request.url));
    if (!file.ok) continue;
    const bytes = new Uint8Array(await file.arrayBuffer());
    const report = await check(env, bytes);
    if (refusals(report).length) continue;
    await publish(env, d, existing, OFFICIAL_AUTHOR, report, bytes, s.notes || "", []);
  }
  synced = text;
}

// For tests: forget what was synced.
export function resetOfficial() {
  synced = null;
}

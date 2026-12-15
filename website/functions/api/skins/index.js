// GET /api/skins: published skins.
//   ?q=<words>      in the name, description or author
//   ?tag=<tag>      one of SKIN_TAGS
//   ?author=<login> one author's
//   ?app=opendj|studio one app's skins
//   ?sort=stars|downloads|new|updated (default stars)
//   ?page=N (48 a page)
// POST /api/skins: a skin or a new version of one (multipart: file (the
//   .opendjskin), notes, tags (comma-separated, from AUTHOR_TAGS),
//   action=check|publish, cf-turnstile-response). A skin whose manifest id
//   is already in the gallery is a new version of it, for its author only.
//   action=check only answers the checker's report. Skins hold no code, so
//   a skin that loads is published straight away; warnings are shown.

import { HttpError, db, handle, json, requireUser, spend, text, turnstile } from "../mappings/_lib.js";
import { publish } from "./_publish.js";
import { syncOfficial } from "./_official.js";
import {
  MAX_NOTES,
  MAX_SKIN,
  SKIN_COLUMNS,
  SKIN_FROM,
  SKIN_TAGS,
  check,
  namesAnotherApp,
  newer,
  openLicence,
  shape,
} from "./_lib.js";

const PAGE = 48;

const ORDER = {
  stars: "rating_avg IS NULL, rating_avg DESC, rating_count DESC, s.downloads DESC",
  downloads: "s.downloads DESC, s.updated DESC",
  new: "s.created DESC",
  updated: "s.updated DESC",
};

export const onRequestGet = handle(async ({ request, env }) => {
  // openDJ's own gallery skins (website/skins/starter) join the list as the
  // site's build packs them; a failure there never blocks the list.
  await syncOfficial(env, request).catch(() => {});
  const url = new URL(request.url);
  const where = ["s.status = 'published'"];
  const binds = [];
  const q = text(url.searchParams.get("q"), 80);
  if (q) {
    where.push("(s.name LIKE ? OR s.description LIKE ? OR u.login LIKE ?)");
    const like = `%${q.replace(/[%_]/g, "")}%`;
    binds.push(like, like, like);
  }
  const tag = url.searchParams.get("tag");
  if (tag) {
    if (!SKIN_TAGS.includes(tag)) throw new HttpError(400, "That isn't a tag.");
    where.push("EXISTS (SELECT 1 FROM json_each(s.tags) WHERE value = ?)");
    binds.push(tag);
  }
  // ?app=opendj or ?app=studio: skins for one app (Studio's carry the studio tag).
  const app = url.searchParams.get("app");
  if (app) {
    if (app !== "opendj" && app !== "studio") throw new HttpError(400, "app is opendj or studio.");
    where.push(`${app === "studio" ? "" : "NOT "}EXISTS (SELECT 1 FROM json_each(s.tags) WHERE value = 'studio')`);
  }
  const author = url.searchParams.get("author");
  if (author) {
    where.push("u.login = ? COLLATE NOCASE");
    binds.push(text(author, 40));
  }
  const order = ORDER[url.searchParams.get("sort") || "stars"];
  if (!order) throw new HttpError(400, "Sort by stars, downloads, new or updated.");
  const page = Math.max(0, Number(url.searchParams.get("page")) || 0);
  const rows = await db(env)
    .prepare(
      `SELECT ${SKIN_COLUMNS} ${SKIN_FROM} WHERE ${where.join(" AND ")}
       ORDER BY ${order} LIMIT ${PAGE + 1} OFFSET ${page * PAGE}`,
    )
    .bind(...binds)
    .all();
  return json({ skins: rows.results.slice(0, PAGE).map(shape), more: rows.results.length > PAGE });
});

export const onRequestPost = handle(async ({ request, env }) => {
  const user = await requireUser(request, env);
  const type = request.headers.get("content-type") || "";
  if (!type.includes("multipart/form-data")) throw new HttpError(415, "Send the form as multipart.");
  if (Number(request.headers.get("content-length") || 0) > MAX_SKIN + 64 * 1024) {
    throw new HttpError(413, "The skin is over 20 MB.");
  }
  const form = await request.formData();
  const file = form.get("file");
  if (!file || typeof file === "string") throw new HttpError(400, "Choose a .opendjskin file.");
  if (file.size > MAX_SKIN) throw new HttpError(413, "The skin is over 20 MB.");
  const bytes = new Uint8Array(await file.arrayBuffer());
  const report = await check(env, bytes);
  const problems = refusals(report);
  const action = text(form.get("action"), 10) || "publish";
  if (action === "check") return json({ report, problems });
  if (action !== "publish") throw new HttpError(400, "Use check or publish.");
  if (problems.length) {
    const e = new HttpError(422, problems[0]);
    e.report = report;
    throw e;
  }
  const d = db(env);
  if (report.id.startsWith("opendj.")) {
    throw new HttpError(409, "Ids starting with opendj. are for openDJ's own skins; give yours an id of its own.");
  }
  const existing = await d.prepare("SELECT * FROM skins WHERE skin_id = ?").bind(report.id).first();
  if (existing && existing.author !== user.id) {
    throw new HttpError(409, `Another author's skin already has the id ${report.id}; give yours an id of its own.`);
  }
  if (existing && existing.status === "hidden") throw new HttpError(403, "This skin was taken down.");
  if (existing && !newer(report.version, existing.version)) {
    throw new HttpError(409, `Raise the version in skin.toml: the gallery has ${existing.version}.`);
  }
  await turnstile(env, form.get("cf-turnstile-response"), request);
  await spend(env, user, "submit");
  const picked = text(form.get("tags"), 200).split(",").map((t) => t.trim());
  const { id, slug: skinSlug, number } = await publish(env, d, existing, user.id, report, bytes, text(form.get("notes"), MAX_NOTES), picked);
  return json({ id, slug: skinSlug, number, report }, existing ? 200 : 201);
});

// Why the gallery won't take a skin that loads; empty when it will.
export function refusals(report) {
  if (!report.ok) return report.errors.length ? report.errors : ["The skin can't be read."];
  const out = [];
  if (report.app !== "opendj" && report.app !== "studio") out.push("A skin is for openDJ or openDJ Studio (app = \"opendj\" or \"studio\").");
  if (!/^[a-z0-9][a-z0-9._-]{0,79}$/.test(report.id)) {
    out.push("skin.toml: give the skin an id of lower-case letters, digits, dots and dashes.");
  }
  if (!report.version) out.push("skin.toml: give the skin a version, like 1.0.0.");
  if (!openLicence(report.license)) {
    out.push(`skin.toml: ${report.license} isn't an open licence the gallery takes (CC0, CC BY, CC BY-SA, GPL, MIT, OFL).`);
  }
  if (namesAnotherApp(report.name, report.description, report.id)) {
    out.push("The gallery lists original looks: leave other DJ apps' names out of the skin.");
  }
  return out;
}

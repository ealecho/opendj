// Publishing a checked skin: a new one, or a new version of `existing`.
// Shared by uploads (index.js) and openDJ's own skins (_official.js).

import { HttpError, now, slug, text } from "../mappings/_lib.js";
import { MAX_NOTES, look, tagsFor } from "./_lib.js";

export async function publish(env, d, existing, authorId, report, bytes, notes, picked) {
  const tags = JSON.stringify(tagsFor(report, picked));
  const shown = JSON.stringify(look(report));
  notes = text(notes, MAX_NOTES);
  const t = now();
  let id = existing?.id;
  let skinSlug = existing?.slug;
  const number = existing ? existing.latest + 1 : 1;
  if (!existing) {
    skinSlug = await freeSlug(d, slug(report.name) || "skin");
    const row = await d
      .prepare(
        `INSERT INTO skins (slug, skin_id, name, description, author, license, tags, look, status,
           latest, version, created, updated)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'published', 1, ?, ?, ?) RETURNING id`,
      )
      .bind(
        skinSlug, report.id, text(report.name, 80), text(report.description, 500), authorId,
        report.license, tags, shown, text(report.version, 40), t, t,
      )
      .first();
    id = row.id;
  }
  const key = await store(env, id, number, skinSlug, bytes);
  const batch = [
    d
      .prepare(
        `INSERT INTO skin_versions (skin, number, version, notes, file_key, size, report, created)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .bind(id, number, text(report.version, 40), notes, key, bytes.length, JSON.stringify(report), t),
  ];
  if (existing) {
    batch.push(
      d
        .prepare(
          `UPDATE skins SET name = ?, description = ?, license = ?, tags = ?, look = ?, latest = ?,
             version = ?, updated = ? WHERE id = ?`,
        )
        .bind(
          text(report.name, 80), text(report.description, 500) || existing.description, report.license,
          tags, shown, number, text(report.version, 40), t, id,
        ),
    );
  }
  await d.batch(batch);
  return { id, slug: skinSlug, number };
}

async function freeSlug(d, base) {
  for (let n = 1; n < 100; n++) {
    const s = n === 1 ? base : `${base}-${n}`;
    const taken = await d.prepare("SELECT 1 AS yes FROM skins WHERE slug = ?").bind(s).first();
    if (!taken) return s;
  }
  throw new HttpError(409, "Too many skins with that name.");
}

async function store(env, id, number, skinSlug, bytes) {
  const bucket = env.MAPPING_FILES;
  if (!bucket) throw new HttpError(503, "The skin gallery isn't set up yet.");
  const key = `skins/${id}/${number}/${skinSlug}.opendjskin`;
  await bucket.put(key, bytes, { httpMetadata: { contentType: "application/zip" } });
  return key;
}

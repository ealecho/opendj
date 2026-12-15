// Tests for the skin gallery's Functions, run with
//   node --test website/tests/
// against an in-memory SQLite stand-in for D1, a Map for R2 and the real
// checker (functions/api/skins/_skin.wasm).

import { test, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import * as list from "../functions/api/skins/index.js";
import * as one from "../functions/api/skins/[slug]/index.js";
import * as download from "../functions/api/skins/[slug]/download.js";
import * as rate from "../functions/api/skins/[slug]/rate.js";
import * as comments from "../functions/api/skins/[slug]/comments.js";
import * as flag from "../functions/api/flag.js";
import * as moderate from "../functions/api/moderate.js";
import { openLicence, newer } from "../functions/api/skins/_lib.js";
import { sessionCookie } from "../functions/api/mappings/_lib.js";

const here = (p) => fileURLToPath(new URL(p, import.meta.url));
const ORIGIN = "https://opendj.app";

class D1 {
  constructor() {
    this.db = new DatabaseSync(":memory:");
    this.db.exec(readFileSync(here("../mappings-schema.sql"), "utf8"));
  }
  prepare(sql) {
    const db = this.db;
    const stmt = {
      args: [],
      bind(...a) {
        stmt.args = a;
        return stmt;
      },
      async first() {
        return db.prepare(sql).get(...stmt.args) ?? null;
      },
      async all() {
        return { results: db.prepare(sql).all(...stmt.args) };
      },
      async run() {
        db.prepare(sql).run(...stmt.args);
        return { success: true };
      },
    };
    return stmt;
  }
  async batch(stmts) {
    for (const s of stmts) await s.run();
  }
}

class R2 {
  constructor() {
    this.files = new Map();
  }
  async put(key, value) {
    this.files.set(key, value);
  }
  async get(key) {
    return this.files.has(key) ? { body: this.files.get(key) } : null;
  }
}

// A zip with its files stored (no compression), which the checker reads.
function zip(files) {
  const enc = new TextEncoder();
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (b) => {
    let c = 0xffffffff;
    for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const parts = [];
  const central = [];
  let offset = 0;
  for (const [name, text] of Object.entries(files)) {
    const n = enc.encode(name);
    const data = enc.encode(text);
    const sum = crc(data);
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint16(4, 20, true);
    local.setUint32(14, sum, true);
    local.setUint32(18, data.length, true);
    local.setUint32(22, data.length, true);
    local.setUint16(26, n.length, true);
    parts.push(new Uint8Array(local.buffer), n, data);
    const c = new DataView(new ArrayBuffer(46));
    c.setUint32(0, 0x02014b50, true);
    c.setUint16(4, 20, true);
    c.setUint16(6, 20, true);
    c.setUint32(16, sum, true);
    c.setUint32(20, data.length, true);
    c.setUint32(24, data.length, true);
    c.setUint16(28, n.length, true);
    c.setUint32(42, offset, true);
    central.push(new Uint8Array(c.buffer), n);
    offset += 30 + n.length + data.length;
  }
  const size = central.reduce((a, b) => a + b.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, Object.keys(files).length, true);
  end.setUint16(10, Object.keys(files).length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  return new Blob([...parts, ...central, new Uint8Array(end.buffer)]);
}

const skin = ({ id = "dana.sunset", name = "Sunset", version = "1.0.0", license = "CC-BY-4.0", text = "#f6ece6" } = {}) =>
  zip({
    "skin.toml": `id = "${id}"\nname = "${name}"\nversion = "${version}"\nauthor = "Dana"\ndescription = "Warm."\nlicense = "${license}"\nskin_api = 1\nschemes = ["a.toml", "b.toml"]\n`,
    "a.toml": `name = "Sunset"\n[base-colors]\nbackground = "#120e0c"\naccent = "#ff8a4c"\ntext = "${text}"\n`,
    "b.toml": `name = "Sunset High Contrast"\n[base-colors]\nbackground = "#000000"\ntext = "#ffffff"\n`,
  });

let env;
const WASM = new WebAssembly.Module(readFileSync(here("../functions/api/skins/_skin.wasm")));

beforeEach(() => {
  env = {
    MAPPINGS_DB: new D1(),
    MAPPING_FILES: new R2(),
    SKIN_WASM: WASM,
    SESSION_SECRET: "x".repeat(40),
    TURNSTILE_SECRET: "test",
  };
  globalThis.fetch = async () => Response.json({ success: true });
});

async function addUser(id, login, role = "user") {
  await env.MAPPINGS_DB.prepare("INSERT INTO users (id, login, avatar, role, created) VALUES (?, ?, '', ?, '')")
    .bind(id, login, role)
    .run();
  return (await sessionCookie(env, id)).split(";")[0];
}

function req(path, { method = "GET", cookie, json, form } = {}) {
  const headers = new Headers();
  if (cookie) headers.set("cookie", cookie);
  if (method !== "GET") headers.set("origin", ORIGIN);
  let body;
  if (json) {
    headers.set("content-type", "application/json");
    body = JSON.stringify(json);
  } else if (form) body = form;
  return new Request(ORIGIN + path, { method, headers, body });
}

async function call(handler, request, params = {}) {
  const res = await handler({ request, env, params });
  const text = await res.text();
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    data = text;
  }
  return { status: res.status, data, res };
}

function upload(file, fields = {}) {
  const f = new FormData();
  f.set("file", new File([file], "sunset.opendjskin"));
  for (const [k, v] of Object.entries({ "cf-turnstile-response": "ok", ...fields })) f.set(k, v);
  return f;
}

const submit = (cookie, file = skin(), fields = {}) =>
  call(list.onRequestPost, req("/api/skins", { method: "POST", cookie, form: upload(file, fields) }));

test("licences and versions", () => {
  assert.ok(openLicence("CC0-1.0"));
  assert.ok(openLicence("CC-BY-SA-4.0"));
  assert.ok(openLicence("GPL-3.0-or-later"));
  assert.ok(openLicence("MIT AND OFL-1.1"));
  assert.ok(!openLicence("Proprietary"));
  assert.ok(!openLicence("CC-BY-NC-4.0"));
  assert.ok(newer("1.10.0", "1.9.2"));
  assert.ok(!newer("1.0.0", "1.0.0"));
});

test("a skin is checked, published, listed and downloaded", async () => {
  assert.equal((await submit(null)).status, 401);
  const dana = await addUser(1, "dana");
  let r = await submit(dana, skin(), { action: "check" });
  assert.equal(r.status, 200);
  assert.equal(r.data.report.ok, true);
  assert.deepEqual(r.data.problems, []);
  assert.equal(env.MAPPING_FILES.files.size, 0);

  r = await submit(dana, skin(), { tags: "daylight,bogus" });
  assert.equal(r.status, 201, JSON.stringify(r.data));
  assert.equal(r.data.slug, "sunset");

  r = await call(list.onRequestGet, req("/api/skins"));
  assert.equal(r.data.skins.length, 1);
  const s = r.data.skins[0];
  assert.deepEqual(s.tags, ["dark", "high-contrast", "daylight"]);
  assert.equal(s.look[0].bases.accent, "#ff8a4c");
  assert.equal(s.author.login, "dana");
  assert.deepEqual(s.chips, ["Colors", "Dark only", "High contrast"]);
  assert.equal((await call(list.onRequestGet, req("/api/skins?tag=light"))).data.skins.length, 0);
  assert.equal((await call(list.onRequestGet, req("/api/skins?q=suns"))).data.skins.length, 1);

  r = await call(download.onRequestGet, req("/api/skins/sunset/download"), { slug: "sunset" });
  assert.equal(r.status, 200);
  assert.match(r.res.headers.get("content-disposition"), /sunset\.opendjskin/);
  // openDJ's Preview isn't a download.
  r = await call(download.onRequestGet, req("/api/skins/sunset/download?preview=1"), { slug: "sunset" });
  assert.equal(r.status, 200);
  r = await call(one.onRequestGet, req("/api/skins/sunset"), { slug: "sunset" });
  assert.equal(r.data.skin.downloads, 1);
  assert.equal(r.data.versions[0].schemes.length, 2);
});

test("Studio skins are tagged and kept out of openDJ's list", async () => {
  const dana = await addUser(1, "dana");
  const studio = zip({
    "skin.toml": `id = "dana.ink"\nname = "Ink"\nversion = "1.0.0"\nlicense = "CC0-1.0"\nskin_api = 1\napp = "studio"\nschemes = ["a.toml"]\n`,
    "a.toml": `name = "Ink"\n[base-colors]\nbackground = "#0b0e14"\naccent = "#ff7a6b"\n`,
  });
  const up = await submit(dana, studio);
  assert.equal(up.status, 201, JSON.stringify(up.data));
  assert.equal((await submit(dana, skin())).status, 201);
  let r = await call(list.onRequestGet, req("/api/skins?app=studio"));
  assert.deepEqual(r.data.skins.map((s) => s.slug), ["ink"]);
  assert.ok(r.data.skins[0].tags.includes("studio"));
  assert.equal(r.data.skins[0].look[0].preview.background, "#0b0e14");
  r = await call(list.onRequestGet, req("/api/skins?app=opendj"));
  assert.deepEqual(r.data.skins.map((s) => s.slug), ["sunset"]);
});

test("the gallery refuses what it doesn't list", async () => {
  const dana = await addUser(1, "dana");
  let r = await submit(dana, skin({ license: "All rights reserved" }));
  assert.equal(r.status, 422);
  assert.match(r.data.error, /open licence/);
  r = await submit(dana, skin({ name: "Serato Night" }));
  assert.equal(r.status, 422);
  assert.match(r.data.error, /original looks/);
  r = await submit(dana, new Blob(["not a zip"]));
  assert.equal(r.status, 422);
  // Warnings don't block: low contrast text still publishes.
  r = await submit(dana, skin({ text: "#333333" }));
  assert.equal(r.status, 201);
  r = await call(one.onRequestGet, req("/api/skins/sunset"), { slug: "sunset" });
  assert.ok(r.data.versions[0].schemes[0].low_contrast.length > 0);
});

test("new versions are the author's, and must be newer", async () => {
  const dana = await addUser(1, "dana");
  const eve = await addUser(2, "eve");
  assert.equal((await submit(dana)).status, 201);
  assert.equal((await submit(eve, skin({ version: "2.0.0" }))).status, 409);
  assert.equal((await submit(dana)).status, 409);
  const r = await submit(dana, skin({ version: "1.1.0" }));
  assert.equal(r.status, 200);
  assert.equal(r.data.number, 2);
  const got = await call(one.onRequestGet, req("/api/skins/sunset"), { slug: "sunset" });
  assert.equal(got.data.skin.version, "1.1.0");
  assert.equal(got.data.versions.length, 2);
});

test("stars, comments, reports and taking a skin down", async () => {
  const dana = await addUser(1, "dana");
  const eve = await addUser(2, "eve");
  const mod = await addUser(3, "mod", "maintainer");
  await submit(dana);
  const p = { slug: "sunset" };
  assert.equal((await call(rate.onRequestPost, req("/api/skins/sunset/rate", { method: "POST", cookie: dana, json: { stars: 5 } }), p)).status, 403);
  assert.equal((await call(rate.onRequestPost, req("/api/skins/sunset/rate", { method: "POST", cookie: eve, json: { stars: 4 } }), p)).status, 200);
  let r = await call(comments.onRequestPost, req("/api/skins/sunset/comments", { method: "POST", cookie: eve, json: { body: "Lovely", "cf-turnstile-response": "ok" } }), p);
  assert.equal(r.status, 201);
  r = await call(one.onRequestGet, req("/api/skins/sunset", { cookie: eve }), p);
  assert.equal(r.data.skin.rating.average, 4);
  assert.equal(r.data.comments[0].body, "Lovely");
  assert.equal(r.data.own.stars, 4);

  r = await call(flag.onRequestPost, req("/api/flag", { method: "POST", cookie: eve, json: { kind: "skin", id: r.data.skin.id, reason: "copies an app" } }));
  assert.equal(r.status, 201);
  r = await call(moderate.onRequestGet, req("/api/moderate", { cookie: mod }));
  assert.equal(r.data.flags[0].kind, "skin");
  r = await call(moderate.onRequestPost, req("/api/moderate", { method: "POST", cookie: mod, json: { action: "hide", kind: "skin", id: r.data.flags[0].target } }));
  assert.equal(r.status, 200);
  assert.equal((await call(list.onRequestGet, req("/api/skins"))).data.skins.length, 0);
  assert.equal((await call(one.onRequestGet, req("/api/skins/sunset"), p)).status, 404);
  // Its author still sees it, and can't publish over it.
  assert.equal((await call(one.onRequestGet, req("/api/skins/sunset", { cookie: dana }), p)).status, 200);
  assert.equal((await submit(dana, skin({ version: "2.0.0" }))).status, 403);
});

test("openDJ's own skins are published from the site's files, once", async () => {
  const { execFileSync } = await import("node:child_process");
  const { mkdtempSync, readFileSync: read } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const { resetOfficial } = await import("../functions/api/skins/_official.js");
  const out = mkdtempSync(join(tmpdir(), "official-"));
  execFileSync("python3", [here("../tools/official_skins.py"), here(".."), out]);
  let fetches = 0;
  env.ASSETS = {
    async fetch(url) {
      fetches++;
      const p = new URL(url).pathname.replace("/skins/official/", "");
      try {
        return new Response(read(join(out, "skins", "official", p)));
      } catch {
        return new Response("", { status: 404 });
      }
    },
  };
  resetOfficial();
  // Someone else can't take an opendj. id.
  const dana = await addUser(1, "dana");
  const taken = await submit(dana, skin({ id: "opendj.moss" }));
  assert.equal(taken.status, 409);

  let r = await call(list.onRequestGet, req("/api/skins?sort=new"));
  const names = r.data.skins.map((s) => s.name).sort();
  assert.deepEqual(names, ["Glacier", "Moss", "Phosphor", "Sakura", "Tape"]);
  assert.ok(r.data.skins.every((s) => s.author.login === "openDJ"));
  const moss = r.data.skins.find((s) => s.name === "Moss");
  assert.deepEqual(moss.tags, ["dark", "light"]);
  r = await call(download.onRequestGet, req(`/api/skins/${moss.slug}/download`), { slug: moss.slug });
  assert.equal(r.status, 200);

  // The next list doesn't publish them again.
  const before = fetches;
  r = await call(list.onRequestGet, req("/api/skins"));
  assert.equal(r.data.skins.length, 5);
  assert.equal(fetches, before + 1);
});

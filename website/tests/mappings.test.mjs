// Tests for the mapping directory's Functions, run with
//   node --test website/tests/
// against an in-memory SQLite stand-in for D1, a Map for R2 and the real
// validator (functions/api/mappings/_mapping.wasm).

import { test, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readFileSync, existsSync } from "node:fs";
import { fileURLToPath } from "node:url";

import * as list from "../functions/api/mappings/index.js";
import * as one from "../functions/api/mappings/[id]/index.js";
import * as versions from "../functions/api/mappings/[id]/versions.js";
import * as download from "../functions/api/mappings/[id]/download.js";
import * as rate from "../functions/api/mappings/[id]/rate.js";
import * as works from "../functions/api/mappings/[id]/works.js";
import * as comments from "../functions/api/mappings/[id]/comments.js";
import * as changes from "../functions/api/mappings/[id]/changes.js";
import * as summary from "../functions/api/mappings/summary.js";
import * as flag from "../functions/api/flag.js";
import * as moderate from "../functions/api/moderate.js";
import * as me from "../functions/api/me.js";
import { SESSION_COOKIE, sessionCookie, sign, unsign } from "../functions/api/mappings/_lib.js";
import { safeBack } from "../functions/auth/github/_shared.js";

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

const devices = here("../../res/controllers/devices/");
const GEAR = [{ slug: "pioneer-ddj-flx4", official: "/gear/official/pioneer-ddj-flx4.opendj-mapping" }];
const ASSETS = {
  async fetch(url) {
    const path0 = new URL(url).pathname;
    if (path0 === "/gear/gear.json") return Response.json(GEAR);
    if (path0 === GEAR[0].official) return new Response(readFileSync(here("../../res/controllers/Pioneer-DDJ-FLX4.opendj-mapping"), "utf8"));
    const name = decodeURIComponent(new URL(url).pathname.replace("/gear/devices/", ""));
    const path = devices + name;
    return existsSync(path) ? new Response(readFileSync(path, "utf8")) : new Response("", { status: 404 });
  },
};

let env;
const WASM = new WebAssembly.Module(readFileSync(here("../functions/api/mappings/_mapping.wasm")));

beforeEach(() => {
  env = {
    MAPPINGS_DB: new D1(),
    MAPPING_FILES: new R2(),
    MAPPING_WASM: WASM,
    ASSETS,
    SESSION_SECRET: "x".repeat(40),
    TURNSTILE_SECRET: "test",
  };
  globalThis.fetch = async () => Response.json({ success: true });
});

async function addUser(id, login, role = "user") {
  await env.MAPPINGS_DB.prepare("INSERT INTO users (id, login, avatar, role, created) VALUES (?, ?, '', ?, '')")
    .bind(id, login, role)
    .run();
  const c = await sessionCookie(env, id);
  return c.split(";")[0];
}

function req(path, { method = "GET", cookie, json, form, origin = ORIGIN } = {}) {
  const headers = new Headers();
  if (cookie) headers.set("cookie", cookie);
  if (origin && method !== "GET") headers.set("origin", origin);
  let body;
  if (json) {
    headers.set("content-type", "application/json");
    body = JSON.stringify(json);
  } else if (form) {
    body = form;
  }
  return new Request(ORIGIN + path, { method, headers, body });
}

async function call(handler, request, params = {}) {
  const res = await handler({ request, env, params });
  const text = await res.text();
  let data = null;
  try {
    data = JSON.parse(text);
  } catch {
    data = text;
  }
  return { status: res.status, data, res };
}

const post = (path, cookie, extra) => req(path, { method: "POST", cookie, ...extra });

const MAPPING = JSON.stringify({
  format: "opendj-mapping",
  version: 2,
  name: "My FLX4",
  rows: [{ midi: "90 0B", bind: "[Channel1],play" }],
});

function upload(text, fields = {}, scripts = []) {
  const f = new FormData();
  f.set("file", new File([text], "my.opendj-mapping"));
  for (const [k, v] of Object.entries({
    controller: "pioneer-ddj-flx4",
    controller_name: "Pioneer DDJ-FLX4",
    description: "Pads swapped",
    "cf-turnstile-response": "ok",
    ...fields,
  })) {
    f.set(k, v);
  }
  for (const [name, code] of scripts) f.append("scripts", new File([code], name));
  return f;
}

async function submit(cookie, text = MAPPING, fields = {}, scripts = []) {
  return call(list.onRequestPost, post("/api/mappings", cookie, { form: upload(text, fields, scripts) }));
}

const count = async () => (await call(list.onRequestGet, req("/api/mappings"))).data.mappings.length;

test("signed values and the back path", async () => {
  const s = await sign("y".repeat(40), "42.99");
  assert.equal(await unsign("y".repeat(40), s), "42.99");
  assert.equal(await unsign("y".repeat(40), s.replace("42", "43")), null);
  assert.equal(safeBack("/gear/pioneer-ddj-flx4/"), "/gear/pioneer-ddj-flx4/");
  assert.equal(safeBack("//evil.example"), "/gear/");
  assert.equal(safeBack("https://evil.example"), "/gear/");
});

test("submitting needs sign-in, a valid file and the bot check", async () => {
  let r = await submit(null);
  assert.equal(r.status, 401);
  const cookie = await addUser(1, "alice");
  r = await submit(cookie, "{nope");
  assert.equal(r.status, 422);
  assert.match(r.data.report.issues[0].message, /Can't read/);
  // Only checking stores nothing.
  r = await submit(cookie, MAPPING, { action: "check" });
  assert.equal(r.status, 200);
  assert.equal(r.data.report.ok, true);
  assert.equal(env.MAPPING_FILES.files.size, 0);
  globalThis.fetch = async () => Response.json({ success: false });
  r = await submit(cookie);
  assert.equal(r.status, 400);
  // From another site.
  r = await call(list.onRequestPost, post("/api/mappings", cookie, { form: upload(MAPPING), origin: "https://evil.example" }));
  assert.equal(r.status, 403);
});

test("a mapping publishes, lists, downloads and gets rated", async () => {
  const alice = await addUser(1, "alice");
  const bob = await addUser(2, "bob");
  let r = await submit(alice);
  assert.equal(r.status, 201, JSON.stringify(r.data));
  assert.equal(r.data.status, "published");
  const id = String(r.data.id);
  const p = { id };
  r = await call(list.onRequestGet, req("/api/mappings?controller=pioneer-ddj-flx4"));
  assert.equal(r.data.mappings.length, 1);
  assert.equal(r.data.mappings[0].author.login, "alice");
  r = await call(download.onRequestGet, req(`/api/mappings/${id}/download`), p);
  assert.equal(r.status, 200);
  assert.equal(r.data.licence, "GPL-2.0-or-later");
  assert.equal(r.data.author, "alice");
  assert.match(r.res.headers.get("content-disposition"), /my-flx4\.opendj-mapping/);
  // Own mapping can't be rated; others can, once each.
  r = await call(rate.onRequestPost, post(`/api/mappings/${id}/rate`, alice, { json: { stars: 5 } }), p);
  assert.equal(r.status, 403);
  await call(rate.onRequestPost, post(`/api/mappings/${id}/rate`, bob, { json: { stars: 5 } }), p);
  await call(rate.onRequestPost, post(`/api/mappings/${id}/rate`, bob, { json: { stars: 4 } }), p);
  r = await call(works.onRequestPost, post(`/api/mappings/${id}/works`, bob, { json: { works: true, opendj_version: "0.9.7" } }), p);
  assert.equal(r.status, 200);
  r = await call(one.onRequestGet, req(`/api/mappings/${id}`, { cookie: bob }), p);
  assert.deepEqual(r.data.mapping.rating, { average: 4, count: 1 });
  assert.equal(r.data.mapping.downloads, 1);
  assert.deepEqual(r.data.versions[0].works, { yes: 1, no: 0 });
  assert.equal(r.data.own.stars, 4);
  r = await call(summary.onRequestGet, req("/api/mappings/summary"));
  assert.deepEqual({ ...r.data.controllers["pioneer-ddj-flx4"] }, { name: "Pioneer DDJ-FLX4", count: 1, best: 4 });
  // A new version keeps the rating; reports start over.
  r = await call(versions.onRequestPost, post(`/api/mappings/${id}/versions`, alice, { form: upload(MAPPING, { notes: "Fixed pads" }) }), p);
  assert.equal(r.status, 201, JSON.stringify(r.data));
  r = await call(one.onRequestGet, req(`/api/mappings/${id}`), p);
  assert.equal(r.data.mapping.version, 2);
  assert.equal(r.data.mapping.rating.count, 1);
  assert.equal(r.data.mapping.works, null);
  assert.equal(r.data.versions[0].notes, "Fixed pads");
  // Others can't add versions.
  r = await call(versions.onRequestPost, post(`/api/mappings/${id}/versions`, bob, { form: upload(MAPPING) }), p);
  assert.equal(r.status, 403);
});

test("drafts stay private until published", async () => {
  const alice = await addUser(1, "alice");
  const bob = await addUser(2, "bob");
  let r = await submit(alice, MAPPING, { action: "draft" });
  const id = String(r.data.id);
  const p = { id };
  assert.equal(r.data.status, "draft");
  assert.equal(await count(), 0);
  assert.equal((await call(one.onRequestGet, req(`/api/mappings/${id}`, { cookie: bob }), p)).status, 404);
  assert.equal((await call(download.onRequestGet, req(`/api/mappings/${id}/download`), p)).status, 404);
  assert.equal((await call(one.onRequestGet, req(`/api/mappings/${id}`, { cookie: alice }), p)).status, 200);
  r = await call(one.onRequestPatch, req(`/api/mappings/${id}`, { method: "PATCH", cookie: alice, json: { publish: true } }), p);
  assert.equal(r.data.status, "published");
  assert.equal(await count(), 1);
});

test("mappings with scripts wait for a maintainer", async () => {
  const alice = await addUser(1, "alice");
  const mod = await addUser(3, "maintainer", "maintainer");
  const withScript = JSON.stringify({ ...JSON.parse(MAPPING), scripts: [{ file: "my.js", prefix: "My" }] });
  let r = await submit(alice, withScript);
  assert.equal(r.status, 400);
  assert.match(r.data.error, /my\.js/);
  r = await submit(alice, withScript, {}, [["my.js", "var My = {};"]]);
  assert.equal(r.data.status, "review", JSON.stringify(r.data));
  const id = String(r.data.id);
  assert.equal(await count(), 0);
  assert.equal((await call(moderate.onRequestGet, req("/api/moderate", { cookie: alice }))).status, 403);
  r = await call(moderate.onRequestGet, req("/api/moderate", { cookie: mod }));
  assert.equal(r.data.review.length, 1);
  assert.deepEqual(r.data.review[0].scripts, ["my.js"]);
  r = await call(moderate.onRequestPost, post("/api/moderate", mod, { json: { action: "approve", kind: "mapping", id, version: 1 } }));
  assert.equal(r.status, 200);
  r = await call(list.onRequestGet, req("/api/mappings"));
  assert.equal(r.data.mappings[0].has_script, true);
  r = await call(download.onRequestGet, req(`/api/mappings/${id}/download?file=my.js`), { id });
  assert.equal(r.data, "var My = {};");
});

test("reports, hiding and comments", async () => {
  const alice = await addUser(1, "alice");
  const bob = await addUser(2, "bob");
  const mod = await addUser(3, "maintainer", "maintainer");
  const id = String((await submit(alice)).data.id);
  const p = { id };
  const say = (cookie, json) =>
    call(comments.onRequestPost, post(`/api/mappings/${id}/comments`, cookie, { json: { "cf-turnstile-response": "ok", ...json } }), p);
  let r = await say(bob, { body: "  Nice <b>work</b> " });
  assert.equal(r.status, 201);
  const cid = r.data.id;
  r = await say(alice, { body: "Thanks", parent: cid });
  assert.equal(r.status, 201);
  r = await call(one.onRequestGet, req(`/api/mappings/${id}`), p);
  assert.equal(r.data.comments.length, 2);
  assert.equal(r.data.comments[0].body, "Nice <b>work</b>");
  assert.equal(r.data.comments[1].parent, cid);
  r = await call(flag.onRequestPost, post("/api/flag", bob, { json: { kind: "mapping", id: Number(id), reason: "Spam" } }));
  assert.equal(r.status, 201);
  const queue = async () => (await call(moderate.onRequestGet, req("/api/moderate", { cookie: mod }))).data;
  assert.equal((await queue()).flags.length, 1);
  const act = (json) => call(moderate.onRequestPost, post("/api/moderate", mod, { json }));
  await act({ action: "hide", kind: "mapping", id });
  assert.equal(await count(), 0);
  assert.equal((await queue()).flags.length, 0);
  await act({ action: "restore", kind: "mapping", id });
  assert.equal(await count(), 1);
  await act({ action: "hide", kind: "comment", id: cid });
  r = await call(one.onRequestGet, req(`/api/mappings/${id}`), p);
  assert.equal(r.data.comments.length, 1);
});

test("daily limits", async () => {
  const alice = await addUser(1, "alice");
  for (let i = 0; i < 5; i++) assert.equal((await submit(alice)).status, 201);
  assert.equal((await submit(alice)).status, 429);
});

test("a bundled device file is found for a mapping that names it", async () => {
  const alice = await addUser(1, "alice");
  const k2 = JSON.stringify({
    format: "opendj-mapping",
    version: 2,
    name: "K2 test",
    device: "Allen & Heath Xone K2",
    rows: [],
  });
  let r = await submit(alice, k2, { action: "check" });
  assert.equal(r.data.report.ok, true, JSON.stringify(r.data));
  r = await submit(alice, k2.replace("Allen & Heath Xone K2", "No Such Device"), { action: "check" });
  assert.equal(r.data.report.ok, false);
  // The download carries the device file.
  r = await submit(alice, k2);
  const id = String(r.data.id);
  r = await call(download.onRequestGet, req(`/api/mappings/${id}/download`), { id });
  assert.ok(r.data.sources["Allen & Heath Xone K2.opendj-device"].includes("opendj-device"));
});

test("deleting an account keeps mappings under former user", async () => {
  const alice = await addUser(1, "alice");
  const id = String((await submit(alice)).data.id);
  let r = await call(me.onRequestGet, req("/api/me", { cookie: alice }));
  assert.equal(r.data.user.login, "alice");
  assert.equal(r.data.mappings.length, 1);
  r = await call(me.onRequestDelete, req("/api/me", { method: "DELETE", cookie: alice }));
  assert.match(r.res.headers.get("set-cookie"), new RegExp(`${SESSION_COOKIE}=;`));
  r = await call(me.onRequestGet, req("/api/me", { cookie: alice }));
  assert.equal(r.data.user, null);
  r = await call(one.onRequestGet, req(`/api/mappings/${id}`), { id });
  assert.equal(r.data.mapping.author.login, null);
});

test("changes against the official mapping", async () => {
  const alice = await addUser(1, "alice");
  const id = String((await submit(alice)).data.id);
  const r = await call(changes.onRequestGet, req(`/api/mappings/${id}/changes`), { id });
  assert.equal(r.status, 200, JSON.stringify(r.data));
  assert.equal(r.data.official, GEAR[0].official);
  // 90 0B plays deck 1 in both, so it isn't listed; the rest is removed.
  assert.ok(!r.data.changes.some((c) => c.midi === "90 0B"));
  assert.ok(r.data.changes.some((c) => c.kind === "removed"));
});

test("promote to official opens a pull request", async () => {
  const alice = await addUser(1, "alice");
  const mod = await addUser(3, "maintainer", "maintainer");
  const id = String((await submit(alice)).data.id);
  const act = () => call(moderate.onRequestPost, post("/api/moderate", mod, { json: { action: "promote", kind: "mapping", id } }));
  assert.equal((await act()).status, 503);
  env.GITHUB_PROMOTE_TOKEN = "t";
  const calls = [];
  globalThis.fetch = async (url, init = {}) => {
    calls.push([init.method || "GET", String(url), init.body ? JSON.parse(init.body) : null]);
    if (String(url).endsWith("/git/ref/heads/main")) return Response.json({ object: { sha: "abc" } });
    if (String(url).endsWith("/pulls")) return Response.json({ html_url: "https://github.com/x/y/pull/1" });
    return Response.json({});
  };
  const r = await act();
  assert.equal(r.status, 200, JSON.stringify(r.data));
  assert.equal(r.data.pull_request, "https://github.com/x/y/pull/1");
  const put = calls.find(([m, u]) => m === "PUT" && u.includes("/contents/res/controllers/"));
  assert.match(decodeURIComponent(put[1]), /Pioneer DDJ-FLX4 \(My FLX4\)\.opendj-mapping$/);
  assert.match(Buffer.from(put[2].content, "base64").toString(), /"licence": "GPL-2.0-or-later"/);
  const pr = calls.find(([, u]) => u.endsWith("/pulls"));
  assert.match(pr[2].body, /@alice/);
});

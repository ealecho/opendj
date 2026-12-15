#!/usr/bin/env python3
"""Writes the feature pages from website/features/features.json:
/features/ (every area as a tile) and /features/<id>/ (one page per area).

    python3 tools/features.py           # write the pages in website/features/
    python3 tools/features.py dist      # write them into dist/features/

The pages get the shared top bar and footer from tools/partials.py.
"""
import html
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import partials  # noqa: E402

SITE = pathlib.Path(__file__).resolve().parent.parent
E = html.escape


def head(title, desc, path):
    t = f"{title} · openDJ"
    return f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{E(t)}</title>
  <meta name="description" content="{E(desc)}">
  <meta name="color-scheme" content="dark">
  <meta name="theme-color" content="#0e0d17">
  <link rel="icon" href="/favicon.ico" sizes="48x48">
  <link rel="icon" href="/assets/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/assets/apple-touch-icon.png">
  <meta property="og:title" content="{E(t)}">
  <meta property="og:description" content="{E(desc)}">
  <meta property="og:image" content="https://opendj.app/assets/og.png?v=2">
  <meta property="og:url" content="https://opendj.app{path}">
  <meta name="twitter:card" content="summary_large_image">
  <link rel="stylesheet" href="/style.css?v=202612051">
  <link rel="stylesheet" href="/site.css?v=202612141">
</head>
<body>
<a class="skip" href="#main">Skip to content</a>

<header class="nav"></header>

<main id="main">
"""


TAIL = """</main>

<footer class="footer"></footer>
</body>
</html>
"""


def img(i, cls="", eager=False):
    load = "" if eager else ' loading="lazy"'
    c = f' class="{cls}"' if cls else ""
    return f'<img{c} src="{E(i["src"])}" width="{i["w"]}" height="{i["h"]}"{load} alt="{E(i["alt"])}">'


def area_nav(pages, here):
    links = "".join(
        f'<a class="app-chip" href="/features/{p["id"]}/"{" aria-current=\"page\"" if p["id"] == here else ""}>{E(p["title"])}</a>'
        for p in pages)
    return f'<nav class="filters feat-nav" aria-label="Feature areas">{links}<a class="app-chip" href="/gear/">Controllers and gear</a></nav>'


def area(page, pages):
    i = [p["id"] for p in pages].index(page["id"])
    nxt = pages[(i + 1) % len(pages)]
    shots = ""
    if page.get("portrait"):
        pics = [page["image"]] + ([page["extra"]] if page.get("extra") else [])
        shots = '<div class="feat-phones">' + "".join(img(p, eager=True) for p in pics) + "</div>"
    elif page.get("image"):
        shots = f'<div class="feat-shot">{img(page["image"], eager=True)}</div>'
    points = "".join(f'<div><h3>{E(p["h"])}</h3><p>{E(p["p"])}</p></div>' for p in page["points"])
    extra = ""
    if page.get("extra") and not page.get("portrait"):
        extra = f'<div class="feat-shot feat-extra">{img(page["extra"])}</div>'
    docs = " · ".join(f'<a href="{E(u)}">{E(label)}</a>' for label, u in page["docs"])
    return head(page["title"], page["summary"], f"/features/{page['id']}/") + f"""  <div class="wrap page-end">
    <header class="ph">
      <p class="kicker"><a href="/features/">Features</a> · {E(page["title"])}</p>
      <h1>{E(page["title"])}</h1>
      <p class="lede">{E(page["lede"])}</p>
      <div class="btn-row feat-cta"><a class="btn btn-primary btn-sm" href="/download/">Download</a><a class="btn btn-ghost btn-sm" href="{E(page["docs"][0][1])}">Read the guide</a></div>
    </header>
    {shots}
    <section class="more-feats feat-points">{points}</section>
    {extra}
    <section class="sec">
      <div class="band">
        <div><h2>In the docs</h2><p class="feat-docs">{docs}</p></div>
        <div class="btn-row"><a class="btn btn-ghost btn-sm" href="/features/{nxt["id"]}/">Next: {E(nxt["title"])} →</a></div>
      </div>
    </section>
    <section class="sec feat-more">
      <h2>More features</h2>
      {area_nav(pages, page["id"])}
    </section>
  </div>
""" + TAIL


def overview(pages):
    tiles = []
    for p in pages:
        pic = img(p.get("tile") or p["image"]) if p.get("image") and not p.get("portrait") else ""
        if p.get("portrait"):
            pic = '<span class="feat-tile-phones">' + img(p["image"]) + (img(p["extra"]) if p.get("extra") else "") + "</span>"
        tiles.append(f'      <a class="shot-tile" href="/features/{p["id"]}/">{pic}<h3>{E(p["title"])}</h3><p>{E(p["summary"])}</p></a>')
    tiles.append('      <a class="shot-tile" href="/gear/"><img src="/assets/home/controller-editor-k2.webp" width="2400" height="1322" loading="lazy" alt="">'
                 '<h3>Controllers and gear</h3><p>Hundreds of controllers load their mapping when you plug them in, and the Controller Editor maps the rest.</p></a>')
    desc = "Everything openDJ does: decks and mixing, library and Health, grids and keys, stems, effects and plugins, Jam, Automix and more."
    return head("Features", desc, "/features/") + f"""  <div class="wrap page-end">
    <header class="ph">
      <p class="kicker">Features</p>
      <h1>Everything a set needs</h1>
      <p class="lede">Free, with every feature, no subscription and no account. Pick an area to see what openDJ does.</p>
    </header>
    <div class="tile-grid cols-3">
{chr(10).join(tiles)}
    </div>
    <section class="sec">
      <div class="band band-deep">
        <div><h2>Try it on your music</h2><p>openDJ runs on macOS, Windows and Linux, and brings in your library from the app you use now.</p></div>
        <div class="btn-row"><a class="btn btn-primary btn-sm" href="/download/">Download</a><a class="btn btn-ghost btn-sm" href="/docs/">Read the docs</a></div>
      </div>
    </section>
  </div>
""" + TAIL


def main(argv):
    root = SITE / argv[0] if argv else SITE
    pages = json.loads((SITE / "features/features.json").read_text())["pages"]
    out = root / "features"
    out.mkdir(parents=True, exist_ok=True)
    written = [out / "index.html"]
    written[0].write_text(overview(pages))
    for p in pages:
        (out / p["id"]).mkdir(exist_ok=True)
        f = out / p["id"] / "index.html"
        f.write_text(area(p, pages))
        written.append(f)
    for f in written:
        _, new = partials.render(root, f)
        f.write_text(new)


if __name__ == "__main__":
    main(sys.argv[1:])

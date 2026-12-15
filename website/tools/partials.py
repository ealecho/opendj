#!/usr/bin/env python3
"""Puts the shared header and footer (website/partials/) into every site page.

Every page keeps its own copy of the top bar and footer so it can be opened
as a file, and this script rewrites those copies from the partials:

    python3 tools/partials.py            # rewrite the pages in website/
    python3 tools/partials.py dist       # rewrite the built pages in dist/
    python3 tools/partials.py --check    # fail if a page is out of date

The nav link for the page's own section gets aria-current="page". The docs
(Starlight) draw their own header from docs/src/site-nav.json, which this
script writes from the same header partial so both bars list the same links.
"""
import json
import pathlib
import re
import sys

SITE = pathlib.Path(__file__).resolve().parent.parent
HEADER = re.compile(r'<header class="nav">.*?</header>', re.S)
FOOTER = re.compile(r'<footer class="footer">.*?</footer>', re.S)
# First path segment -> the nav item it belongs to.
SECTIONS = {"features": "features", "gear": "gear", "docs": "learn", "tutorials": "learn", "faq": "learn",
            "make": "make", "skins": "make", "apps": "community", "credits": "community", "community": "community", "about": "community", "story": "community"}


def section(rel):
    first = rel.parts[0] if len(rel.parts) > 1 else ""
    return SECTIONS.get(first)


def render(root, page):
    header = (SITE / "partials/header.html").read_text().rstrip("\n")
    footer = (SITE / "partials/footer.html").read_text().rstrip("\n")
    sec = section(page.relative_to(root))
    if sec:
        header = header.replace(f'data-nav="{sec}"', f'data-nav="{sec}" aria-current="page"')
    text = page.read_text()
    new = FOOTER.sub(lambda _: footer, HEADER.sub(lambda _: header, text, count=1), count=1)
    return text, new


def nav_json():
    header = (SITE / "partials/header.html").read_text()
    links = re.findall(r'<a href="([^"]+)" data-nav="([^"]+)">([^<]+)</a>', header)
    discord = re.search(r'nav-discord" href="([^"]+)"', header).group(1)
    download = re.search(r'href="([^"]+)">Download</a>', header).group(1)
    data = {"links": [{"href": h, "id": i, "label": l} for h, i, l in links],
            "discord": discord, "download": download}
    return json.dumps(data, indent=2) + "\n"


def pages(root):
    for page in sorted(root.rglob("*.html")):
        rel = page.relative_to(root)
        if rel.parts[0] in ("docs", "partials", "node_modules", "dist") or "node_modules" in rel.parts:
            continue
        if '<header class="nav">' in page.read_text():
            yield page


def main(argv):
    check = "--check" in argv
    args = [a for a in argv if not a.startswith("--")]
    root = (SITE / args[0]) if args else SITE
    stale = []
    for page in pages(root):
        old, new = render(root, page)
        if old != new:
            if check:
                stale.append(str(page.relative_to(SITE)))
            else:
                page.write_text(new)
    if not args:
        nav = SITE / "docs/src/site-nav.json"
        want = nav_json()
        if not nav.exists() or nav.read_text() != want:
            if check:
                stale.append(str(nav.relative_to(SITE)))
            else:
                nav.write_text(want)
    if stale:
        print("Out of date with website/partials (run python3 tools/partials.py):", *stale, sep="\n  ")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

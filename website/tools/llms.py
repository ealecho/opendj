#!/usr/bin/env python3
"""Writes /llms.txt and /llms-full.txt (https://llmstxt.org) into the built site.

    python3 tools/llms.py dist

llms.txt is a short map of the site for AI tools: what openDJ is, then a link
and one line for every docs page, in sidebar order, and for the Make, FAQ,
apps and community pages. llms-full.txt holds the whole text of the user and
developer guides, the mapping spec, the Make guide and the FAQ in one file.
The per-controller pages are left out of both (one link covers them).
"""
import html
import html.parser
import pathlib
import posixpath
import re
import sys

SITE = pathlib.Path(__file__).resolve().parent.parent
DOCS = SITE / "docs/src/content/docs"
URL = "https://opendj.app"
REPO = "https://github.com/openwave-studio/opendj"

SUMMARY = (
    "openDJ is a free, open-source DJ app for macOS, Linux and Windows, written in "
    "Rust with a Slint UI (GPL-2.0-or-later). It plays and mixes tracks on up to "
    "four decks, with stems, FX, Automix, instrument decks, controller mappings "
    "and imports from other DJ apps. It is also a kit: its crates, controller "
    "mapping format, skins and scripts are meant to be reused and forked."
)


def front_matter(text):
    meta, body = {}, text
    if text.startswith("---\n"):
        end = text.index("\n---", 4)
        for line in text[4:end].splitlines():
            if ":" in line:
                key, value = line.split(":", 1)
                meta[key.strip()] = value.strip().strip("'\"")
        body = text[end + 4:].lstrip("\n")
    return meta, body


def page_url(slug):
    return f"{URL}/docs/" if slug == "index" else f"{URL}/docs/{slug}.html"


def plain(md):
    md = re.sub(r"!\[[^\]]*\]\([^)]*\)", "", md)
    md = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", md)
    return re.sub(r"[*_`]", "", md).strip()


def first_sentence(body):
    for para in re.split(r"\n\s*\n", body):
        para = para.strip()
        if not para or para[0] in "#!|<:-`>" or para.startswith("import "):
            continue
        text = " ".join(plain(para).split())
        m = re.match(r"(.+?[.!?])(\s|$)", text)
        return (m.group(1) if m else text).rstrip(":")
    return ""


def absolute_links(body, slug):
    """Relative .md links become full opendj.app addresses; pictures go."""
    here = posixpath.dirname(slug)

    def fix(m):
        path = posixpath.normpath(posixpath.join(here, m.group(1)))
        return f"]({page_url(path)}{m.group(2) or ''})"

    body = re.sub(r"!\[[^\]]*\]\([^)]*\)\n?", "", body)
    return re.sub(r"\]\((?!https?:|/|#)([^)#\s]+)\.md(#[^)\s]*)?\)", fix, body)


def sidebar():
    """Docs slugs in sidebar order (guide, dev and spec pages)."""
    config = (SITE / "docs/astro.config.mjs").read_text()
    seen, order = set(), ["index"]
    for slug in re.findall(r"'((?:guide|dev|spec)/[\w/-]+)'", config):
        if slug not in seen and (DOCS / f"{slug}.md").exists():
            seen.add(slug)
            order.append(slug)
    return order


class Text(html.parser.HTMLParser):
    """The readable text of a page's <main>, as rough Markdown."""
    BLOCK = {"p", "li", "div", "summary", "h1", "h2", "h3", "h4", "dt", "dd"}

    def __init__(self):
        super().__init__()
        self.depth, self.out, self.skip, self.links = 0, [], 0, []

    def handle_starttag(self, tag, attrs):
        if tag == "main":
            self.depth += 1
        if tag in ("script", "style", "svg", "form"):
            self.skip += 1
        if self.depth and not self.skip:
            if tag in ("h1", "h2", "h3", "h4"):
                self.out.append("\n\n" + "#" * (int(tag[1]) + 1) + " ")
            elif tag == "summary":
                self.out.append("\n\n### ")
            elif tag == "a":
                href = dict(attrs).get("href") or ""
                self.links.append(href if href.startswith("http") else URL + href if href.startswith("/") else "")
                if self.links[-1]:
                    self.out.append("[")
            elif tag == "span" and "badge" in (dict(attrs).get("class") or ""):
                self.out.append(" (")
                self.links.append(")")
            elif tag in self.BLOCK:
                self.out.append("\n\n")

    def handle_endtag(self, tag):
        if self.depth and not self.skip and tag in ("a", "span") and self.links:
            if tag == "a" and self.links[-1] != ")":
                href = self.links.pop()
                if href:
                    self.out.append(f"]({href})")
            elif tag == "span" and self.links[-1] == ")":
                self.out.append(self.links.pop())
        if tag in ("script", "style", "svg", "form") and self.skip:
            self.skip -= 1
        if tag == "main":
            self.depth -= 1

    def handle_data(self, data):
        if self.depth and not self.skip:
            self.out.append(re.sub(r"\s+", " ", data))

    def text(self):
        lines = [" ".join(l.split()) for l in "".join(self.out).splitlines()]
        return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).strip()


def main_text(page):
    parser = Text()
    parser.feed((SITE / page).read_text())
    return html.unescape(parser.text())


SITE_PAGES = [
    ("Features", "/features/", None, "Everything openDJ does, one page per area: decks, library, analysis, stems, effects, Jam, Automix, imports."),
    ("Make it yours", "/make/", "make/index.html",
     "Customize openDJ (skins, scripts, mappings) or build your own DJ app from its crates."),
    ("Making a skin with AI", "/skins/llms.md", None,
     "Instructions for AI assistants that write openDJ skins: files, colours, icons, faces, fonts, rules."),
    ("Writing a controller mapping with AI", "/make/mapping-standard/llms.md", None,
     "A one-file brief of the controller mapping format v2 for AI assistants: rules, control names, app controls, a full example."),
    ("Questions", "/faq/", "faq/index.html", "Frequently asked questions about openDJ."),
    ("Open-source apps", "/apps/", None, "A directory of other open-source DJ, DAW and music apps."),
    ("Community", "/community/", None, "Discord, GitHub Discussions and ways to help out."),
    ("DJ controllers and gear", "/gear/", None, "Every controller openDJ has a mapping for."),
    ("Download", "/download/", None, "Stable and nightly builds for macOS, Windows and Linux."),
]


def build(out):
    pages = []
    for slug in sidebar():
        meta, body = front_matter((DOCS / f"{slug}.md").read_text())
        pages.append((slug, meta.get("title", slug), meta.get("description") or first_sentence(body), body))

    def section(prefix):
        return [p for p in pages if p[0].startswith(prefix)]

    short = [f"# openDJ\n\n> {SUMMARY}\n",
             f"Source code: {REPO}. Contributor and agent notes: {REPO}/blob/main/CONTRIBUTING.md "
             f"and {REPO}/blob/main/AGENTS.md. The whole guide in one file: {URL}/llms-full.txt\n"]
    for title, prefix in (("User guide", "guide/"), ("Developer guide", "dev/"), ("Specs", "spec/")):
        short.append(f"## {title}\n")
        if prefix == "guide/":
            short.append(f"- [Introduction]({page_url('index')}): {pages[0][2]}")
        for slug, name, desc, _ in section(prefix):
            short.append(f"- [{name}]({page_url(slug)})" + (f": {desc}" if desc else ""))
        if prefix == "guide/":
            short.append(f"- [Supported controllers]({URL}/docs/controllers.html): one page per mapped controller, with its controls.")
        short.append("")
    short.append("## Site\n")
    for title, path, _, desc in SITE_PAGES:
        short.append(f"- [{title}]({URL}{path}): {desc}")
    short.append("")

    full = [f"# openDJ\n\n> {SUMMARY}\n\nSource code: {REPO}\n"]
    for slug, name, _, body in pages:
        full.append(f"\n---\n\n# {name}\n\nSource: {page_url(slug)}\n\n{absolute_links(body, slug).strip()}\n")
    for title, path, page, _ in SITE_PAGES:
        if page:
            full.append(f"\n---\n\n# {title}\n\nSource: {URL}{path}\n\n{main_text(page)}\n")

    (out / "llms.txt").write_text("\n".join(short))
    (out / "llms-full.txt").write_text("".join(full))
    return len(pages)


if __name__ == "__main__":
    root = SITE / (sys.argv[1] if len(sys.argv) > 1 else "dist")
    root.mkdir(parents=True, exist_ok=True)
    n = build(root)
    print(f"Wrote llms.txt and llms-full.txt ({n} docs pages) into {root}")

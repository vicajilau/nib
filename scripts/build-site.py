#!/usr/bin/env python3
"""Builds the website: one page per language from a single template.

Usage: build-site.py <output-dir>

The static files (stylesheet, script, images) are copied from site/. The page text lives in
site-src/strings/<code>.json, with English as the reference: every language must define every
English key, and keep the same inline tags (links, bold, code) in each text. English is served
at the root and every other language under its own folder, e.g. /es/.
"""
import html
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASE = "https://vicajilau.github.io/nib/"

# code (folder), html lang tag, writing direction, name shown in the picker
LANGUAGES = [
    ("en", "en", "ltr", "English"),
    ("es", "es", "ltr", "Español"),
    ("ca", "ca", "ltr", "Català"),
    ("fr", "fr", "ltr", "Français"),
    ("de", "de", "ltr", "Deutsch"),
    ("pt", "pt-BR", "ltr", "Português (Brasil)"),
    ("it", "it", "ltr", "Italiano"),
    ("ar", "ar", "rtl", "العربية"),
    ("zh", "zh-Hans", "ltr", "简体中文"),
    ("ja", "ja", "ltr", "日本語"),
    ("ru", "ru", "ltr", "Русский"),
    ("ko", "ko", "ltr", "한국어"),
]


def url(code):
    return BASE if code == "en" else f"{BASE}{code}/"


def tags(text):
    """The inline tags of a text, to check translations keep them (order may differ)."""
    return re.findall(r"<[^>]+>", text)


def load(code, reference):
    strings = json.loads((ROOT / "site-src/strings" / f"{code}.json").read_text("utf-8"))
    if reference is not None:
        missing = set(reference) - set(strings)
        extra = set(strings) - set(reference)
        if missing or extra:
            sys.exit(f"{code}: missing {sorted(missing)} extra {sorted(extra)}")
        for key, text in strings.items():
            if sorted(tags(text)) != sorted(tags(reference[key])):
                sys.exit(f"{code}: {key} does not keep the tags of the English text")
    return strings


def switcher(current):
    prefix = "./" if current == "en" else "../"
    items = []
    for code, tag, _, name in LANGUAGES:
        href = prefix if code == "en" else f"{prefix}{code}/"
        if code == "en" and current != "en":
            href = "../"
        mark = ' aria-current="page"' if code == current else ""
        items.append(f'<li><a href="{href}" hreflang="{tag}" lang="{tag}"{mark}>{name}</a></li>')
    label = next(n for c, _, _, n in LANGUAGES if c == current)
    return f'<details class="langs"><summary>{label}</summary><ul>{"".join(items)}</ul></details>'


def hreflangs():
    lines = [
        f'  <link rel="alternate" hreflang="{tag}" href="{url(code)}">'
        for code, tag, _, _ in LANGUAGES
    ]
    lines.append(f'  <link rel="alternate" hreflang="x-default" href="{url("en")}">')
    return "\n".join(lines)


def render(template, code, tag, direction, strings):
    values = dict(strings)
    values.update(
        html_lang=tag,
        dir=direction,
        root="" if code == "en" else "../",
        canonical=url(code),
        hreflangs=hreflangs(),
        switcher=switcher(code),
    )
    # Attribute values are escaped; body texts are trusted markup written in the JSON files.
    for key in ("title", "description", "og_description", "hero_alt", "copied", "nav_label"):
        values[key] = html.escape(values[key], quote=True)
    out = re.sub(r"\{\{(\w+)\}\}", lambda m: values[m.group(1)], template)
    return out


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    shutil.copytree(ROOT / "site", out, dirs_exist_ok=True)
    template = (ROOT / "site-src/template.html").read_text("utf-8")
    reference = load("en", None)
    for code, tag, direction, _ in LANGUAGES:
        strings = reference if code == "en" else load(code, reference)
        page = render(template, code, tag, direction, strings)
        target = out if code == "en" else out / code
        target.mkdir(parents=True, exist_ok=True)
        (target / "index.html").write_text(page, "utf-8")
    print(f"Built {len(LANGUAGES)} languages into {out}")


if __name__ == "__main__":
    main()

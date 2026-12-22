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
import os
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


def detection_script():
    """Sends a first-time visitor of the English root to the language of their browser.

    It runs inline in the head so the page is replaced before it is drawn. A language chosen
    by hand in the picker is remembered (see main.js) and wins over the browser's.
    """
    folders = {code: f"{code}/" for code, _, _, _ in LANGUAGES if code != "en"}
    return (
        "  <script>\n"
        "  (function () {\n"
        f"    var folders = {json.dumps(folders)};\n"
        "    var wanted = [];\n"
        "    try { wanted.push(localStorage.getItem('nib-lang')); } catch (e) {}\n"
        "    if (!wanted[0]) wanted = navigator.languages || [navigator.language];\n"
        "    for (var i = 0; i < wanted.length; i++) {\n"
        "      var code = String(wanted[i] || '').toLowerCase().split('-')[0];\n"
        "      if (code === 'en') return;\n"
        "      if (folders[code]) { location.replace(folders[code] + location.hash); return; }\n"
        "    }\n"
        "  })();\n"
        "  </script>"
    )


def release_values():
    """The download link of the newest Android app, passed in by the Pages workflow.

    Without it (a local build, or a release that has no app) the button points to the page of
    the latest release, which always works.
    """
    url = os.environ.get("NIB_APK_URL") or "https://github.com/vicajilau/nib/releases/latest"
    version = os.environ.get("NIB_APK_VERSION", "")
    label = f" · {html.escape(version)}" if version else ""
    return {"apk_url": html.escape(url, quote=True), "apk_version_label": label}


def render(template, code, tag, direction, strings):
    values = dict(strings)
    values.update(
        html_lang=tag,
        dir=direction,
        root="" if code == "en" else "../",
        canonical=url(code),
        hreflangs=hreflangs(),
        switcher=switcher(code),
        head_script=detection_script() if code == "en" else "",
        **release_values(),
    )
    # Attribute values are escaped; body texts are trusted markup written in the JSON files.
    for key in ("title", "description", "og_description", "hero_alt", "window_alt", "copied", "nav_label"):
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

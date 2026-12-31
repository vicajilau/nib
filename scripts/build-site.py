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
import posixpath
import re
import shutil
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASE = "https://vicajilau.github.io/nib/"
METAINFO = ROOT / "data" / "dev.victorcarreras.Nib.metainfo.xml"
RELEASES_URL = "https://github.com/vicajilau/nib/releases/tag/v"
CHANGELOG = "changelog/"
FAQ = "faq/"

# The questions: the id that links to one answer, the strings of the question and of the answer,
# and whether the home page keeps it (the rest are only on the page of questions).
FAQ_ITEMS = [
    ("desktops", "which_desktops_does_it", "nib_is_built_for", True),
    ("usb-debugging", "do_i_need_to", "no_over_the_cable", True),
    ("ios", "does_it_work_with", "ios_answer", True),
    ("computer-as-display", "computer_display_faq", "computer_display_answer", False),
    ("several-devices", "can_i_use_more", "yes_each_device_gets", False),
    ("internet", "is_my_screen_sent", "no_the_picture_goes", True),
    ("cost", "what_does_it_cost", "nothing_nib_is_free", True),
    ("lock-and-sleep", "what_happens_when_lock", "lock_answer", False),
    ("not-found-cable", "device_not_found", "device_not_found_answer", False),
    ("not-found-wifi", "no_wifi_device", "no_wifi_device_answer", False),
    ("black-picture", "faq_black", "faq_black_answer", False),
    ("decoder", "faq_decoder", "faq_decoder_answer", False),
    ("pointer-back", "faq_pointer", "faq_pointer_answer", False),
    ("report-a-bug", "i_found_a_bug", "open_an_issue_on", False),
]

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


def url(code, page=""):
    return (BASE if code == "en" else f"{BASE}{code}/") + page


def folder(code, page=""):
    """Where a page lives, relative to the site's root: English at the root, the rest in folders."""
    return posixpath.join("" if code == "en" else code, page).rstrip("/")


def link(from_code, to_code, page="", to_page=None):
    """The link from one page to another, relative so the site works from any address.

    Without `to_page` it leads to the same page in another language."""
    to_page = page if to_page is None else to_page
    target = posixpath.relpath(folder(to_code, to_page) or ".", folder(from_code, page) or ".")
    return "./" if target == "." else target + "/"


def root_of(code, page=""):
    """The way up from a page to the site's root, where the stylesheet and images are."""
    depth = len([part for part in folder(code, page).split("/") if part])
    return "../" * depth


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


def switcher(current, page=""):
    items = []
    for code, tag, _, name in LANGUAGES:
        mark = ' aria-current="page"' if code == current else ""
        items.append(
            f'<li><a href="{link(current, code, page)}" hreflang="{tag}" lang="{tag}"{mark}>{name}</a></li>'
        )
    label = next(n for c, _, _, n in LANGUAGES if c == current)
    return f'<details class="langs"><summary>{label}</summary><ul>{"".join(items)}</ul></details>'


def hreflangs(page=""):
    lines = [
        f'  <link rel="alternate" hreflang="{tag}" href="{url(code, page)}">'
        for code, tag, _, _ in LANGUAGES
    ]
    lines.append(f'  <link rel="alternate" hreflang="x-default" href="{url("en", page)}">')
    return "\n".join(lines)


def detection_script(page=""):
    """Sends a first-time visitor of the English root to the language of their browser.

    It runs inline in the head so the page is replaced before it is drawn. A language chosen
    by hand in the picker is remembered (see main.js) and wins over the browser's.
    """
    folders = {code: f"{code}/{page}" for code, _, _, _ in LANGUAGES if code != "en"}
    return (
        "  <script>\n"
        "  (function () {\n"
        f"    var folders = {json.dumps(folders)};\n"
        f"    var root = {json.dumps(root_of('en', page))};\n"
        "    var wanted = [];\n"
        "    try { wanted.push(localStorage.getItem('nib-lang')); } catch (e) {}\n"
        "    if (!wanted[0]) wanted = navigator.languages || [navigator.language];\n"
        "    for (var i = 0; i < wanted.length; i++) {\n"
        "      var code = String(wanted[i] || '').toLowerCase().split('-')[0];\n"
        "      if (code === 'en') return;\n"
        "      if (folders[code]) { location.replace(root + folders[code] + location.hash); return; }\n"
        "    }\n"
        "  })();\n"
        "  </script>"
    )


def faq_items(strings, only_home):
    """The questions as folding sections. On the page of questions each has an id, so that a link
    can lead to one answer (see main.js, which opens it)."""
    out = []
    for key, question, answer, on_home in FAQ_ITEMS:
        if only_home and not on_home:
            continue
        ident = "" if only_home else f' id="{key}"'
        out.append(
            f"        <details{ident}><summary>{strings[question]}</summary>"
            f"<p>{strings[answer]}</p></details>"
        )
    return "\n".join(out)


def plain(text):
    """A text of the translations without its markup, for the data that search engines read."""
    return html.unescape(re.sub(r"<[^>]+>", "", text)).strip()


def faq_jsonld(strings):
    """The questions as schema.org FAQPage data."""
    data = {
        "@context": "https://schema.org",
        "@type": "FAQPage",
        "mainEntity": [
            {
                "@type": "Question",
                "name": plain(strings[question]),
                "acceptedAnswer": {"@type": "Answer", "text": plain(strings[answer])},
            }
            for _, question, answer, _ in FAQ_ITEMS
        ],
    }
    # A "</" inside the data could close the script element early.
    return json.dumps(data, ensure_ascii=False).replace("</", "<\\/")


def release_values():
    """The download link of the newest Android app, passed in by the Pages workflow.

    Without it (a local build, or a release that has no app) the button points to the page of
    the latest release, which always works.
    """
    url = os.environ.get("NIB_APK_URL") or "https://github.com/vicajilau/nib/releases/latest"
    version = os.environ.get("NIB_APK_VERSION", "")
    label = f" · {html.escape(version)}" if version else ""
    return {"apk_url": html.escape(url, quote=True), "apk_version_label": label}


ALLOWED = {"p", "ul", "ol", "li", "em", "code"}


def markup(element):
    """An AppStream description element as HTML, keeping only the tags the format allows."""
    if element.tag not in ALLOWED:
        sys.exit(f"metainfo: <{element.tag}> is not allowed in a release description")
    inner = html.escape(element.text or "", quote=False)
    for child in element:
        inner += markup(child) + html.escape(child.tail or "", quote=False)
    return f"<{element.tag}>{inner}</{element.tag}>"


def releases():
    """The releases in the metainfo, newest first: (version, date, HTML of what changed)."""
    found = []
    for release in ET.parse(METAINFO).getroot().iter("release"):
        description = release.find("description")
        body = "".join(markup(child) for child in description) if description is not None else ""
        found.append((release.get("version"), release.get("date"), body))
    if not found:
        sys.exit("metainfo: no releases to build the changelog from")
    return found


def timeline(strings):
    """The changelog as a timeline: the version and date on one side, what changed on the other."""
    entries = []
    for at, (version, date, body) in enumerate(releases()):
        anchor = "v" + version.replace(".", "-")
        latest = f'<span class="tag">{strings["changelog_latest"]}</span>' if at == 0 else ""
        entries.append(
            f'<article class="release" id="{anchor}">'
            f'<div class="when"><h2><a href="#{anchor}">{html.escape(version)}</a>{latest}</h2>'
            f'<time datetime="{html.escape(date)}">{html.escape(date)}</time></div>'
            f'<div class="what card">{body}'
            f'<p class="more"><a href="{RELEASES_URL}{html.escape(version)}">'
            f'{strings["changelog_on_github"]}</a></p></div>'
            "</article>"
        )
    return "\n".join(entries)


ATTRIBUTES = (
    "distro_label",
    "title", "description", "og_description", "hero_alt", "window_alt", "copied", "nav_label",
    "changelog_title", "changelog_description", "faq_page_title", "faq_page_description",
)


def render(template, code, tag, direction, strings, page=""):
    values = dict(strings)
    values.update(
        html_lang=tag,
        dir=direction,
        root=root_of(code, page),
        canonical=url(code, page),
        social_card=BASE + "assets/social-card.png",
        hreflangs=hreflangs(page),
        switcher=switcher(code, page),
        head_script=detection_script(page) if code == "en" else "",
        home=link(code, code, page, ""),
        changelog_href=link(code, code, page, CHANGELOG),
        faq_href=link(code, code, page, FAQ),
        faq_home_items=faq_items(strings, True),
        faq_items=faq_items(strings, False),
        faq_jsonld=faq_jsonld(strings) if page == FAQ else "",
        timeline=timeline(strings) if page == CHANGELOG else "",
        latest_version=html.escape(releases()[0][0]),
        **release_values(),
    )
    # Attribute values are escaped; body texts are trusted markup written in the JSON files.
    for key in ATTRIBUTES:
        values[key] = html.escape(values[key], quote=True)
    out = re.sub(r"\{\{(\w+)\}\}", lambda m: values[m.group(1)], template)
    # The Fedora instructions point at the dnf repository, which only exists once a release
    # carries an .rpm, so until then they are left out (the Pages workflow says when).
    if os.environ.get("NIB_RPM"):
        out = out.replace("<!--rpm-->", "").replace("<!--/rpm-->", "")
    else:
        out = re.sub(r"[ \t]*<!--rpm-->.*?<!--/rpm-->\n?", "", out, flags=re.S)
    return out


def sitemap():
    """Every page of every language, each saying where its translations are."""
    pages = []
    for page in ("", CHANGELOG, FAQ):
        for code, _, _, _ in LANGUAGES:
            alternates = "".join(
                f'<xhtml:link rel="alternate" hreflang="{tag}" href="{url(other, page)}"/>'
                for other, tag, _, _ in LANGUAGES
            )
            alternates += f'<xhtml:link rel="alternate" hreflang="x-default" href="{url("en", page)}"/>'
            pages.append(f"<url><loc>{url(code, page)}</loc>{alternates}</url>")
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" '
        'xmlns:xhtml="http://www.w3.org/1999/xhtml">\n' + "\n".join(pages) + "\n</urlset>\n"
    )


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    shutil.copytree(ROOT / "site", out, dirs_exist_ok=True)
    template = (ROOT / "site-src/template.html").read_text("utf-8")
    changelog = (ROOT / "site-src/changelog.html").read_text("utf-8")
    faq = (ROOT / "site-src/faq.html").read_text("utf-8")
    reference = load("en", None)
    for code, tag, direction, _ in LANGUAGES:
        strings = reference if code == "en" else load(code, reference)
        for page, source in (("", template), (CHANGELOG, changelog), (FAQ, faq)):
            target = out / folder(code, page)
            target.mkdir(parents=True, exist_ok=True)
            (target / "index.html").write_text(
                render(source, code, tag, direction, strings, page), "utf-8"
            )
    (out / "sitemap.xml").write_text(sitemap(), "utf-8")
    (out / "robots.txt").write_text(
        f"User-agent: *\nAllow: /\n\nSitemap: {BASE}sitemap.xml\n", "utf-8"
    )
    print(f"Built {len(LANGUAGES)} languages into {out}")


if __name__ == "__main__":
    main()

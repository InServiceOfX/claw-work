#!/usr/bin/env python3
"""Check web UI source for generated-looking patterns and missed UI craft.

Reads .html/.css/.jsx/.tsx/.vue/.svelte/.astro files. Standard library only, no
network, never edits a file. It reads source, not a rendered page, so a clean
result is not a design review: see BY_EYE for what a person or a
vision-capable agent still has to look at.
"""
import argparse
import colorsys
import json
import os
import re
import sys

EXTS = {".html", ".htm", ".css", ".scss", ".jsx", ".tsx", ".vue", ".svelte", ".astro"}
SKIP_DIRS = {"node_modules", ".git", "dist", "build", ".next", "target", "vendor", ".venv"}
DEFAULT_MAX_TELLS = 3

BY_EYE = [
    "fake-dashboard: is a hero 'product shot' built from divs or invented data?",
    "dreamy-photo: do stock or generated photos say anything about this product?",
    "three-cards: if three equal cards are there, do the items really weigh the same?",
    "gaze: does a person in a photo look toward the headline or the button?",
    "optical-center: do play icons and asymmetric glyphs look centered, not just measure so?",
    "affordance: can you tell what is clickable with no hover?",
    "microcopy: does the small text by a commit button answer the worry (charge, spam, undo)?",
]

HEX = r"#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b"
EMOJI = re.compile("[\U0001F300-\U0001FAFF\u2600-\u2668\u2670-\u26FF\u2705\u274C\u2B50]")
IMG = re.compile(r"<img\b[^>]*>", re.I | re.S)


def hls(value):
    h = value.lstrip("#")
    if len(h) in (3, 4):
        h = "".join(c * 2 for c in h)
    r, g, b = (int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))
    hue, light, sat = colorsys.rgb_to_hls(r, g, b)
    return hue * 360, light, sat


def is_cream(value):
    hue, light, sat = hls(value)
    return 25 <= hue <= 65 and 0.88 <= light < 0.99 and sat >= 0.15


def is_purple(value):
    hue, light, sat = hls(value)
    return 240 <= hue <= 300 and sat >= 0.4 and 0.2 <= light <= 0.85


def blank(match):
    """Erase a span but keep its newlines, so line numbers stay true."""
    return re.sub(r"[^\n]", " ", match.group())


def split_source(src, ext):
    """Return (markup, css, text_runs); text_runs is [(offset, visible text)]."""
    if ext in (".css", ".scss"):
        return "", re.sub(r"/\*.*?\*/", blank, src, flags=re.S), []
    src = re.sub(r"<!--.*?-->", blank, src, flags=re.S)
    if ext in (".jsx", ".tsx"):
        src = re.sub(r"/\*.*?\*/|(?m:^\s*//.*$)", blank, src, flags=re.S)
    css = re.sub(r"(?is)(\A|</style>).*?(<style\b[^>]*>|\Z)", blank, src)
    css = re.sub(r"/\*.*?\*/", blank, css, flags=re.S)
    markup = re.sub(r"(?is)<style\b.*?</style>", blank, src)
    if ext not in (".jsx", ".tsx"):
        markup = re.sub(r"(?is)<script\b.*?</script>", blank, markup)
    runs = []
    for m in re.finditer(r">([^<>]+)<", markup):
        text = m.group(1)
        if text.strip() and not re.search(r"[{};]|=>|&&", re.sub(r"&#?\w+;", "", text)):
            runs.append((m.start(1), text))
    return markup, css, runs


def check_source(src, ext):
    """Return findings as dicts: kind (tell|craft), id, line, detail."""
    markup, css, runs = split_source(src, ext)
    found = []

    def add(kind, rule, pos, detail):
        found.append({"kind": kind, "id": rule, "line": src.count("\n", 0, pos) + 1,
                      "detail": " ".join(detail.split())[:110]})

    def scan(kind, rule, pattern, where, flags=re.I):
        for m in re.finditer(pattern, where, flags):
            add(kind, rule, m.start(), m.group())

    def scan_text(rule, pattern, flags=re.I):
        for pos, text in runs:
            for m in re.finditer(pattern, text, flags):
                add("tell", rule, pos + m.start(), text.strip())

    # --- tells: color and surface
    for where in (css, markup):
        for m in re.finditer(r"(?:background(?:-color)?\s*:[^;}\"]*?|--[\w-]*(?:bg|background|paper|"
                             r"surface|canvas|cream)[\w-]*\s*:\s*|bg-\[)(" + HEX + ")", where, re.I):
            if is_cream(m.group(1)):
                add("tell", "cream-background", m.start(1), m.group(1))
        for m in re.finditer(r"(?:linear|radial|conic)-gradient\([^;}\"]*", where, re.I):
            if any(is_purple(h) for h in re.findall(HEX, m.group())):
                add("tell", "purple-gradient", m.start(), m.group())
        scan("tell", "frosted-glass", r"(?<!-webkit-)backdrop-filter\s*:\s*[^;]*blur[^;]*|\bbackdrop-blur[\w-]*", where)
    scan("tell", "purple-gradient", r"\b(?:from|via|to)-(?:purple|violet|indigo|fuchsia)-\d+", markup)
    scan("tell", "pulsing-dot", r"\banimate-(?:pulse|ping)\b", markup)
    scan("tell", "pulsing-dot", r"@keyframes\s+[\w-]*(?:pulse|ping|blink)[\w-]*", css)
    scan("tell", "glowing-lines", r"<feGaussianBlur\b", markup)
    scan("tell", "procedural-art", r"<feTurbulence\b|<canvas\b", markup)
    scan("tell", "bento-grid", r"\bbento\b", markup + "\n" + css)
    # --- tells: icons and type
    for pos, text in runs:
        for m in EMOJI.finditer(text):
            add("tell", "emoji-icon", pos + m.start(), text.strip())
    scan("tell", "sparkle-icon", r"<Sparkles?\b|[\u2726\u2727\u2728]", markup, 0)
    for m in re.finditer(r"<h[12]\b[^>]*>(.*?)</h[12]>", markup, re.I | re.S):
        parts = re.findall(r"<(?:em|i)\b[^>]*>([^<]*)</|<span\b[^>]*\bitalic\b[^>]*>([^<]*)</", m.group(1), re.I)
        words = [(a or b).strip() for a, b in parts]
        if len(words) == 1 and len(words[0].split()) == 1:
            add("tell", "italic-headline-word", m.start(), words[0])
    # --- tells: copy
    scan_text("em-dash", r"\u2014|&mdash;")
    scan_text("quiet", r"\bquiet(?:ly|er)?\b")
    scan_text("no-x-no-y", r"\bno [\w-]+(?: [\w-]+)?(?:,| and|\.) (?:and )?no [\w-]+")
    scan_text("two-word-sentences", r"(?:^|(?<=[.!?]\s))\s*[A-Z][\w']* [\w']+\. [A-Z][\w']* [\w']+\.", 0)
    scan_text("unsourced-stat", r"(?<![\w.])(?:\d{1,3}(?:\.\d+)?%|<\s?\d+\s?m?s\b|\d+(?:\.\d+)?[x\u00d7](?!\w)|\d[\d,.]*[KkMB]?\+)")
    scan_text("unsourced-stat", r"^\s*&lt;\s?\d+\s?m?s\b")
    scan_text("review-no-surname", r"^\W*[A-Z][a-z]+ [A-Z]\.\s*$", 0)
    scan_text("placeholder-company", r"\b(?:acme|globex|initech|umbrella corp|hooli|northwind|contoso)\b")
    numbered = [(p, t) for p, t in runs if re.fullmatch(r"\s*(?:0\d|i{1,3}|iv)[.)/]?\s*", t)]
    if len(numbered) >= 2:
        add("tell", "numbered-sections", numbered[0][0], ", ".join(t.strip() for _, t in numbered))

    # --- craft
    if re.search(r"<head\b", markup, re.I):
        for prop in ("og:title", "og:image"):
            if not re.search(r"property\s*=\s*[\"']" + prop, markup, re.I):
                add("craft", "open-graph", markup.lower().find("<head"), f"missing {prop}")
    for m in IMG.finditer(markup):
        tag = m.group()
        if not (re.search(r"\bwidth\s*=", tag) and re.search(r"\bheight\s*=", tag)) and "aspect-" not in tag:
            add("craft", "layout-shift", m.start(), "no width/height: " + tag)
        if re.search(r"\.(?:png|jpe?g|webp|avif)\b", tag, re.I) and not re.search(r"srcset", tag, re.I):
            add("craft", "hidpi-image", m.start(), "raster image with no srcset: " + tag)
    scan("craft", "affordance", r"<(?:div|span)\b[^>]*\bonclick\b[^>]*", markup)
    if ":focus-visible" not in css:
        scan("craft", "affordance", r"outline\s*:\s*(?:none|0)\b", css)
        scan("craft", "affordance", r"(?<=style=\")[^\"]*outline\s*:\s*(?:none|0)\b", markup)
    scan("craft", "semantic-token", r"--(?:color-)?(?:red|pink|blue|green|purple|orange|yellow|teal)\s*:", css)
    raw = [m for m in re.finditer(HEX, css) if not re.search(r"--[\w-]+\s*:[^;{}]*$", css[:m.start()][-200:])]
    if len(raw) > 5:
        add("craft", "semantic-token", raw[0].start(), f"{len(raw)} raw hex colors outside custom properties")
    return found


def collect(paths):
    for path in paths:
        if os.path.isfile(path):
            yield path
            continue
        if not os.path.isdir(path):
            raise FileNotFoundError(path)
        for root, dirs, files in os.walk(path):
            dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS)
            for name in sorted(files):
                if os.path.splitext(name)[1].lower() in EXTS:
                    yield os.path.join(root, name)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("paths", nargs="+", help="files or folders; pass one page or site at a time")
    ap.add_argument("--allow", action="append", default=[], metavar="ID",
                    help="ignore a rule the brief asked for (repeatable)")
    ap.add_argument("--max-tells", type=int, default=DEFAULT_MAX_TELLS,
                    help="exit 1 above this many different tells (default %(default)s)")
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)

    findings, count = [], 0
    try:
        for path in collect(args.paths):
            with open(path, encoding="utf-8", errors="replace") as fh:
                src = fh.read()
            count += 1
            for f in check_source(src, os.path.splitext(path)[1].lower()):
                if f["id"] not in args.allow:
                    findings.append({"file": path, **f})
    except FileNotFoundError as e:
        print(f"no such path: {e}", file=sys.stderr)
        return 2
    if not count:
        print("no web source files found", file=sys.stderr)
        return 2

    tells = sorted({f["id"] for f in findings if f["kind"] == "tell"})
    failed = len(tells) > args.max_tells
    if args.json:
        print(json.dumps({"files": count, "distinct_tells": tells, "failed": failed,
                          "findings": findings, "by_eye": BY_EYE}, indent=2))
        return int(failed)
    for kind, title in (("tell", "Generated-looking"), ("craft", "Craft")):
        group = {}
        for f in findings:
            if f["kind"] == kind:
                group.setdefault(f["id"], []).append(f)
        print(f"{title}: {len(group)} kind(s)")
        for rule, items in sorted(group.items()):
            print(f"  {rule} x{len(items)}")
            for f in items[:3]:
                print(f"    {f['file']}:{f['line']}  {f['detail']}")
    print("Look at the rendered page for:")
    for line in BY_EYE:
        print("  " + line)
    print(f"{'FAIL' if failed else 'OK'}: {len(tells)} different tells, limit {args.max_tells}, {count} file(s)")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())

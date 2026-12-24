#!/usr/bin/env python3
"""Writes one HTML page that shows every case beside Faber's rendering of it.

    python3 -I tools/grap/page.py [--ids FILE|ID,...] [--font FAMILY] -o OUT.html [--root DIR]

Each row has the id, the covers list, the source (escaped), our SVG inline and Faber's PNG
when one is in the oracle directory. --font sets font-family on the container of our SVG;
the Text role inherits it, so it simulates a fallback serif. An SVG is inlined only if it
parses as XML and holds only the elements and attributes svg.rs writes.
"""
import argparse
import base64
import html
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops it
import grapcorpus  # noqa: E402


SVG_NS = "http://www.w3.org/2000/svg"

# What figure-base's src/svg.rs (in the eqn-svg repository) emits, and nothing else.
SVG_ELEMENTS = {"svg", "style", "title", "g", "line", "path", "circle", "text"}
SVG_TEXT_ELEMENTS = {"style", "title", "text"}  # the only elements that hold character data
SVG_ATTRIBUTES = {
    "width", "height", "viewBox", "class", "role", "aria-label",
    "x1", "y1", "x2", "y2", "x", "y", "cx", "cy", "r", "d",
    "stroke", "fill", "stroke-width", "stroke-dasharray", "shape-rendering",
    "font-size", "font-style", "font-weight", "font-family", "text-anchor",
}
_STYLE_BAD = re.compile(r"@|url\s*\(|expression|javascript|<", re.I)


def _local(name, what):
    """The local name of an element or attribute; ValueError if it is in a foreign namespace."""
    if name.startswith("{"):
        ns, _, local = name[1:].partition("}")
        if what == "element" and ns == SVG_NS:
            return local
        raise ValueError("%s in a namespace: %s" % (what, name))
    return name


def refusal(svg):
    """None if the SVG may be inlined, else the reason it may not (already cleaned).

    The SVG must parse as XML with one root, <svg>, and every element and attribute must be
    ones svg.rs writes. Handlers, hrefs, foreign content and anything after the root go."""
    try:
        return _refusal(svg)
    except (ET.ParseError, ValueError) as e:
        return grapcorpus.field("parse error or forbidden content: %s" % e)


def _refusal(svg):
    if not svg.startswith("<svg"):
        return "does not start with <svg"
    if "<!" in svg or "<?" in svg:
        return "holds a declaration, comment, CDATA section or processing instruction"
    root = ET.fromstring(svg)  # expat rejects a second root and any text after the root
    if _local(root.tag, "element") != "svg":
        return "root is not <svg>"
    stack = [root]
    while stack:
        el = stack.pop()
        name = _local(el.tag, "element")
        if name not in SVG_ELEMENTS:
            return "element not allowed: %s" % grapcorpus.field(name)
        for attr in el.attrib:
            a = _local(attr, "attribute")
            low = a.lower()
            if low.startswith("on") or "href" in low:
                return "attribute not allowed: %s" % grapcorpus.field(a)
            if a not in SVG_ATTRIBUTES:
                return "attribute not allowed: %s" % grapcorpus.field(a)
        if name == "style":
            if _STYLE_BAD.search(el.text or ""):
                return "style holds forbidden content"
        if name not in SVG_TEXT_ELEMENTS and ((el.text or "").strip() or any(
                (c.tail or "").strip() for c in el)):
            return "text inside <%s>" % name
        if name in SVG_TEXT_ELEMENTS and len(el):
            return "markup inside <%s>" % name
        stack.extend(el)
    return None


def ensure_grapsvg():
    # A no-op when the binary is fresh; rebuilds one a library change left stale. Built
    # with the math feature, which a math-typeset case needs; run_grapsvg turns the
    # typesetting off for the others, as the corpus test does.
    subprocess.run(["cargo", "build", "-q", "-p", "grap-svg", "--features", "math",
                    "--bin", "grapsvg"],
                   cwd=grapcorpus.REPO, check=True)


def run_grapsvg(root, case):
    off = [] if "math-typeset" in case.covers else ["--no-math"]
    r = grapcorpus.run_limited([grapcorpus.GRAPSVG] + off + case.args + [case.file], cwd=root)
    err = r.stderr.decode("utf-8", "replace")
    if r.limit:
        err += "\nlimit: %s\n" % r.limit
    if r.note:
        err += "\n%s\n" % r.note
    return r.returncode, r.stdout.decode("utf-8", "replace"), err


def esc(s):
    return html.escape(grapcorpus.excerpt(s))


def row(case, source, result, png):
    status, svg, err = result
    parts = ['<section class="case" id="%s">' % html.escape(case.id, quote=True),
             "<h2>%s</h2>" % esc(case.id),
             '<p class="meta">covers: %s &middot; expect: %s &middot; oracle: %s</p>'
             % (esc(", ".join(case.covers)), esc(case.expect), esc(case.oracle)),
             '<div class="cols">',
             '<div><h3>Source</h3><pre>%s</pre></div>' % esc(source)]
    if svg.strip():
        why = refusal(svg)
        body = '<p class="note">SVG not inlined: %s</p>' % esc(why) if why else svg
    else:
        body = ""
    diag = '<pre class="diag">exit %d\n%s</pre>' % (status, esc(err)) if (err or status) else ""
    parts.append('<div><h3>Ours</h3>%s%s</div>' % (
        '<div class="ours">%s</div>' % body if body else "", diag))
    if png is None:
        faber = '<p class="note">no Faber image</p>'
    else:
        faber = '<img alt="Faber rendering of %s" src="data:image/png;base64,%s">' % (
            html.escape(case.id, quote=True), base64.b64encode(png).decode("ascii"))
    parts.append("<div><h3>Faber</h3>%s</div></div></section>" % faber)
    return "\n".join(parts)


CSS = """
body { font: 14px/1.4 system-ui, sans-serif; margin: 1em 2em; }
.case { border-top: 2px solid #888; padding: 0.5em 0 1em; }
.cols { display: flex; gap: 1.5em; align-items: flex-start; flex-wrap: wrap; }
pre { background: #f4f4f4; padding: 0.5em; overflow: auto; max-width: 40em; white-space: pre-wrap; }
.ours { background: #fff; outline: 1px dashed #ccc; display: inline-block; }
.meta, .note { color: #555; }
"""


def build(root, ids, font, oracle_dir, render=None):
    """The page's HTML. `render(case)` returns (status, stdout, stderr); the default runs grapsvg."""
    cases = grapcorpus.read_cases(root)
    if ids is not None:
        cases = grapcorpus.select(cases, ids)
    if render is None:
        ensure_grapsvg()

        def render(case):
            return run_grapsvg(root, case)
    style = ""
    if font:
        style = ' style="%s"' % html.escape('font-family: "%s"' % font.replace('"', ""), quote=True)
    rows = []
    for c in cases:
        with open(os.path.join(root, c.file), encoding="utf-8", errors="replace") as f:
            source = f.read()
        png = None
        p = os.path.join(oracle_dir, c.id + ".png")
        if os.path.exists(p):
            with open(p, "rb") as f:
                png = f.read()
        rows.append(row(c, source, render(c), png))
    return ('<!doctype html>\n<html lang="en"><head><meta charset="utf-8">'
            "<title>grap corpus</title><style>%s</style></head>\n<body%s>\n"
            "<h1>grap corpus</h1>\n%s\n</body></html>\n" % (CSS, style, "\n".join(rows)))


def read_ids(spec):
    if os.path.isfile(spec):
        with open(spec, encoding="utf-8") as f:
            return [l.strip() for l in f if l.strip() and not l.startswith("#")]
    return [i for i in spec.split(",") if i]


def main(argv=None):
    ap = argparse.ArgumentParser(description="Write the corpus review page.")
    ap.add_argument("--ids", help="a file of ids, one per line, or a comma list")
    ap.add_argument("--font", help="font-family for our SVG's container")
    ap.add_argument("-o", "--output", required=True)
    ap.add_argument("--root", default=grapcorpus.CORPUS)
    ap.add_argument("--oracle-dir", default=grapcorpus.ORACLE_DIR)
    opts = ap.parse_args(argv)
    try:
        text = build(opts.root, read_ids(opts.ids) if opts.ids else None, opts.font,
                     opts.oracle_dir)
    except grapcorpus.CorpusError as e:
        print(e, file=sys.stderr)
        return 2
    os.makedirs(os.path.dirname(os.path.abspath(opts.output)), exist_ok=True)
    with open(opts.output, "w", encoding="utf-8") as f:
        f.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())

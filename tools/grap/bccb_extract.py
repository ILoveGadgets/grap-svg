#!/usr/bin/env python3
"""Turns the grap pictures of the corpus's BCCB documents into corpus cases.

    python3 -I tools/grap/bccb_extract.py [--check] [--root DIR]

For each DIR/bccb/*.bccb and each `{:pic :lang grap ... :ident ID` verbatim block this
writes DIR/bccb-out/<doc>-<ID>.grap, the block's body as written. A pic with `:data TAB`
also gets <doc>-<ID>.csv: the body rows of table TAB (no [head] or [foot] rows, no
structure records), each cell's inline nodes reduced to their text, as RFC 4180 CSV.
--check writes nothing and exits 1, naming each file that differs, is missing or is
unexpected.
"""
import argparse
import csv
import io
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops it
import grapcorpus  # noqa: E402

# Inline nodes whose text is their body (after any attributes and a `|`).
TEXT_NODES = {"em", "strong", "dfn", "lead", "i", "b", "u", "st"}
VERBATIM_NODES = {"code", "eqn"}
# Block types that are not a block with a prose body: inline-only types stay inline even
# alone on a line, and structural markers take no text.
NOT_BLOCKS = {"ref", "link", "file", "fn", "em", "strong", "dfn", "lead", "i", "b", "u", "st",
              "br", "document", "section", "endsection", "list", "endlist", "li", "p", "toc"}
OPENER = re.compile(r"\{(:+)([a-z][a-z0-9-]*)(?=\s|$)(.*)$")
CLOSER_LINE = re.compile(r":+\}")
INLINE_OPEN = re.compile(r"\{(:+)([a-z][a-z0-9-]*)(?=[\s:|]|$)")


class ExtractError(Exception):
    """A document the extractor cannot handle; the message is a single line."""


def _attrs(text, where):
    """The attributes of an opener line as {key: value}; a flag has the value ''."""
    toks = re.findall(r'"(?:\\.|[^"\\])*"|\S+', text)
    out, i = {}, 0
    while i < len(toks):
        t = toks[i]
        i += 1
        if not re.fullmatch(r":[a-z][a-z0-9-]*", t):
            continue  # not in key position: a stray token
        val = ""
        if i < len(toks) and not toks[i].startswith(":"):
            val = toks[i]
            i += 1
            if val.startswith('"'):
                val = val[1:-1]
        if t[1:] in out:
            raise ExtractError("%s: attribute %s is given twice" % (where, t))
        out[t[1:]] = val
    return out


def _scan(lines, doc):
    """Return ({table ident: Table}, [(attrs, body lines, line number)]) for one document.
    A pic or table inside another block, or a closer longer than its fence, is an error."""
    tables, pics, stack = {}, [], []
    i = 0
    while i < len(lines):
        line = lines[i]
        at = "%s line %d" % (doc, i + 1)
        if line.lstrip().startswith("{;") and ";}" not in line:
            while i < len(lines) and ";}" not in lines[i]:
                i += 1
            if i == len(lines):
                raise ExtractError("%s: comment is not closed" % at)
            i += 1
            continue
        m = OPENER.match(line)
        if CLOSER_LINE.fullmatch(line.rstrip()):
            k = len(line.rstrip()) - 1
            if not stack:
                raise ExtractError("%s: closer with no open block" % at)
            if k > stack[-1][0]:
                raise ExtractError("%s: closer is longer than its fence" % at)
            if k == stack[-1][0]:
                stack.pop()
        elif m and m.group(2) not in NOT_BLOCKS and not re.search(r":+\}", line):
            n, kind, rest = len(m.group(1)), m.group(2), m.group(3)
            if kind in ("table", "pic", "code", "eqn"):
                if stack and kind in ("table", "pic"):
                    raise ExtractError("%s: %s inside a %s block is not handled" % (at, kind, stack[-1][1]))
                attrs = _attrs(rest, at)
                if kind == "table":
                    body_start = i + 1
                    rows, i = _table(lines, body_start, n, doc)
                    ident = attrs.get("ident")
                    if ident:
                        if ident in tables:
                            raise ExtractError("%s: table %s is defined twice" % (at, ident))
                        tables[ident] = rows
                else:
                    j = i + 1
                    while j < len(lines):
                        t = lines[j].rstrip()
                        if t == ":" * n + "}":
                            break
                        if CLOSER_LINE.fullmatch(t) and len(t) - 1 > n:
                            raise ExtractError("%s line %d: closer is longer than its fence" % (doc, j + 1))
                        j += 1
                    if j == len(lines):
                        raise ExtractError("%s: %s block is not closed" % (at, kind))
                    if kind == "pic" and attrs.get("lang") == "grap":
                        pics.append((attrs, lines[i + 1:j], i + 1))
                    i = j
            else:
                stack.append((n, kind, i + 1))
        i += 1
    if stack:
        raise ExtractError("%s line %d: %s block is not closed" % (doc, stack[-1][2], stack[-1][1]))
    return tables, pics


def _table(lines, i, n, doc):
    """Parse a table body starting at line index i. Returns ([(line no, cells)], index of the
    closer). Only body rows are returned; a quoted cell may span lines and hide a closer."""
    closer = ":" * n + "}"
    rows, section, seen, last = [], "body", set(), -1
    rank = {"head": 0, "body": 1, "foot": 2}
    while i < len(lines):
        line = lines[i]
        at = "%s line %d" % (doc, i + 1)
        t = line.rstrip()
        if t == closer:
            return rows, i
        if CLOSER_LINE.fullmatch(t) and len(t) - 1 > n:
            raise ExtractError("%s: closer is longer than its fence" % at)
        if not t.strip():
            i += 1
            continue
        if t.lstrip().startswith("["):
            rec = re.sub(r"\s+", "", t).lower()
            if rec in ("[head]", "[body]", "[foot]"):
                if rec in seen:
                    raise ExtractError("%s: %s given twice" % (at, rec))
                seen.add(rec)
                section = rec[1:-1]
                if rank[section] <= last:
                    raise ExtractError("%s: %s is out of order; the sections are [head], [body], [foot]"
                                       % (at, rec))
                last = rank[section]
            elif section == "body" and not rec.startswith("[group"):
                raise ExtractError("%s: structured row in the body is not handled" % at)
            elif rec.startswith("[group"):
                raise ExtractError("%s: table section [group] is not handled" % at)
            i += 1
            continue
        first, cells, cur, quoted, start_of_cell = i, [], [], False, True
        while True:
            line = lines[i]
            body = line[:-1] if line.endswith("\r") else line
            k = 0
            while k < len(body):
                c = body[k]
                if quoted:
                    if body.startswith('""', k):
                        cur.append('"')
                        k += 2
                        continue
                    if c == '"':
                        quoted = False
                    else:
                        cur.append(c)
                elif c == '"' and start_of_cell:
                    quoted = True
                elif c == ",":
                    cells.append("".join(cur))
                    cur, start_of_cell = [], True
                    k += 1
                    continue
                else:
                    cur.append(c)
                start_of_cell = False
                k += 1
            if not quoted:
                break
            cur.append("\r\n" if line.endswith("\r") else "\n")
            i += 1
            if i == len(lines):
                raise ExtractError("%s: quoted cell is not closed" % ("%s line %d" % (doc, first + 1)))
        cells.append("".join(cur))
        if not seen:
            last = 1  # rows before any section marker are the body
        if section == "body":
            rows.append((first + 1, cells))
        i += 1
    raise ExtractError("%s: table is not closed" % doc)


def _separated(text):
    """An inline node's body without the one space that separates it from its head
    (BCCB D57: one space before the body, none before the closer); every other
    whitespace character is the author's text and is kept."""
    return text[1:] if text[:1] in (" ", "\t", "\n") else text


def _reduce(s, where, i=0, fence=0):
    """Reduce inline nodes of s from i to their text. With fence > 0, stop at its closer.
    Returns (text, index after). Anything not handled is an ExtractError naming `where`."""
    out = []
    while i < len(s):
        c = s[i]
        if c == "\\":
            for esc, lit in (("{:", "{:"), (":}", ":}"), ("{;", "{;"), ("`", "`")):
                if s.startswith(esc, i + 1):
                    out.append(lit)
                    i += 1 + len(esc)
                    break
            else:
                out.append(c)
                i += 1
        elif c == "`":
            m = len(re.match(r"`+", s[i:]).group())
            close = re.compile("(?<!`)`{%d}(?!`)" % m).search(s, i + m)
            if not close:
                raise ExtractError("%s: code span is not closed" % where)
            j = close.start()
            out.append(s[i + m:j])
            i = j + m
        elif s.startswith("{:", i):
            m = INLINE_OPEN.match(s, i)
            if not m:
                raise ExtractError("%s: inline node at %r is not handled" % (where, s[i:i + 12]))
            n, name = len(m.group(1)), m.group(2)
            if name not in TEXT_NODES and name not in VERBATIM_NODES:
                raise ExtractError("%s: inline node %s is not handled" % (where, name))
            j = m.end()
            # the head: attributes (a key and at most one value) and an optional `|`
            while True:
                h = re.compile(r'\s*(:[a-z][a-z0-9-]*)(?:\s+("(?:\\.|[^"\\])*"|[^\s:|][^\s|]*))?').match(s, j)
                if not h:
                    break
                j = h.end()
            bar = re.compile(r"\s*\|").match(s, j)
            if bar:
                j = bar.end()
            if name in VERBATIM_NODES:
                k = re.compile(r":{%d,}\}" % n).search(s, j)
                if not k:
                    raise ExtractError("%s: inline node %s is not closed" % (where, name))
                out.append(_separated(s[j:k.end() - 1 - n]))
                i = k.end()
            else:
                text, i = _reduce(s, where, j, n)
                out.append(_separated(text))
        elif fence and c == ":":
            k = re.compile(r":+\}").match(s, i)
            if k and k.end() - i - 1 >= fence:
                out.append(":" * (k.end() - i - 1 - fence))
                return "".join(out), k.end()
            out.append(c)
            i += 1
        else:
            out.append(c)
            i += 1
    if fence:
        raise ExtractError("%s: inline node is not closed" % where)
    return "".join(out), i


def table_csv(ident, rows, doc):
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    for line, cells in rows:
        w.writerow([_reduce(c, "%s line %d table %s cell %d" % (doc, line, ident, n))[0]
                    for n, c in enumerate(cells, 1)])
    return out.getvalue()


def extract(text, doc):
    """{file name: text} for the grap pictures of one document's text. A .grap body is
    the block's lines as written, each ended by LF, with a CR kept where the file has one."""
    tables, pics = _scan(text.split("\n"), doc)
    out = {}
    for attrs, body, line in pics:
        ident = attrs.get("ident")
        if not ident:
            raise ExtractError("%s line %d: a grap pic has no :ident" % (doc, line))
        name = "%s-%s.grap" % (doc, ident)
        if name in out:
            raise ExtractError("%s line %d: pic %s is defined twice" % (doc, line, ident))
        out[name] = "".join(l + "\n" for l in body)
        data = attrs.get("data")
        if data:
            if data not in tables:
                raise ExtractError("%s line %d: pic %s names no table %s" % (doc, line, ident, data))
            out["%s-%s.csv" % (doc, ident)] = table_csv(data, tables[data], doc)
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description="Extract grap pictures from the corpus's BCCB documents.")
    ap.add_argument("--check", action="store_true", help="write nothing; exit 1 on any difference")
    ap.add_argument("--root", default=grapcorpus.CORPUS, help="the corpus directory")
    opts = ap.parse_args(argv)
    src, dest = os.path.join(opts.root, "bccb"), os.path.join(opts.root, "bccb-out")
    want = {}
    try:
        for name in sorted(os.listdir(src)):
            if name.endswith(".bccb"):
                with open(os.path.join(src, name), encoding="utf-8", newline="") as f:
                    text = f.read()
                want.update(extract(text, name[:-5]))
    except OSError as e:
        print(grapcorpus.field("%s: %s" % (src, e.strerror)), file=sys.stderr)
        return 1
    except ExtractError as e:
        print(grapcorpus.field(str(e)), file=sys.stderr)
        return 1
    if opts.check:
        bad = 0
        have = set(os.listdir(dest)) if os.path.isdir(dest) else set()
        for name in sorted(have - set(want)):
            bad = 1
            print(grapcorpus.field("unexpected: bccb-out/%s" % name), file=sys.stderr)
        for name, text in sorted(want.items()):
            try:
                with open(os.path.join(dest, name), "rb") as f:
                    same = f.read() == text.encode("utf-8")
            except OSError:
                same = False
            if not same:
                bad = 1
                print(grapcorpus.field("differs or missing: bccb-out/%s" % name), file=sys.stderr)
        return bad
    os.makedirs(dest, exist_ok=True)
    for name in os.listdir(dest):
        if name not in want:
            os.remove(os.path.join(dest, name))
    for name, text in want.items():
        with open(os.path.join(dest, name), "wb") as f:
            f.write(text.encode("utf-8"))
    return 0


if __name__ == "__main__":
    sys.exit(main())

"""Write the fuzz seeds and the dictionary.

Each target's seeds go to fuzz/corpus/<target>/, one per case of corpus/grap/cases.tsv
(our own work, but untracked): its source, then, if it reads data, a NUL and the data in
grap's whitespace format (a `-d` file, CSV converted, or the one file a `copy "FILE"`
names, the copy made unnamed). grap_colour's are the fields of the corpus's data
files, each with a form byte, and every CSS name of grap-svg's colour table in all four
forms, in mixed case, with #rrggbb and #rgb forms of each.

fuzz/grap.dict is written from grap-svg's sources: the keywords (lex.rs), the
functions (highlight.rs), the library's names (library.grap) and the colour role words.
It is tracked.

Run from anywhere, with `python3 -I fuzz/seed.py`. `--no-dict` skips the dictionary.
"""
import csv
import io
import os
import re
import struct
import sys

FUZZ = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(FUZZ)
sys.path.insert(0, os.path.join(ROOT, "tools"))
sys.path.insert(0, os.path.join(ROOT, "tools", "grap"))

import toollib  # noqa: E402
import grapcorpus  # noqa: E402

TOOL = "seed.py"
CORPUS = os.path.join(FUZZ, "corpus")
GRAP_CORPUS = os.path.join(ROOT, "corpus", "grap")
GRAP_SRC = os.path.join(ROOT, "grap-svg", "src")
GRAP_DICT = os.path.join(FUZZ, "grap.dict")

# Limits, in the order and defaults of grap_fuzz::limits_from (max_steps as a u32).
LIMIT_FIELDS = [
    ("max_tokens", 100_000),
    ("max_depth", 256),
    ("max_steps", 1_000_000),
    ("max_items", 100_000),
    ("max_output_bytes", 16 * 1024 * 1024),
    ("max_input_bytes", 1024 * 1024),
]

# The fields limits_from holds to their defaults.
CAPPED = {"max_tokens", "max_items", "max_output_bytes"}
# And grap_limits_from: max_steps too.
GRAP_CAPPED = CAPPED | {"max_steps"}


def safe(name):
    return re.sub(r"[^A-Za-z0-9.-]", "_", name)


def utf8(s):
    return s.encode("utf-8")


def whitespace_field(f):
    """A field in grap's whitespace format: in quotes if it is empty or has a blank or
    starts with a quote. A field with a quote inside and a blank, or a line break,
    cannot be written so, and is written as it is: a seed need not be exact."""
    if f == "" or " " in f or "\t" in f or f.startswith('"'):
        return '"' + f + '"'
    return f


def csv_as_whitespace(text):
    rows = csv.reader(io.StringIO(text.lstrip("﻿"), newline=""))
    return "".join(" ".join(whitespace_field(f) for f in row) + "\n" for row in rows if row)


def read_text(path):
    with open(path, encoding="utf-8", newline="") as f:
        return f.read()


COPY_NAMED = re.compile(r'copy\s+"([^"\n]+)"')


class GrapCase:
    """A grap case: its source and, if it reads any, its data in whitespace format."""

    def __init__(self, name, source, rows):
        self.name, self.source, self.rows = name, source, rows


def grap_cases():
    out = []
    for c in grapcorpus.read_cases(GRAP_CORPUS):
        path = os.path.join(GRAP_CORPUS, c.file)
        source = read_text(path)
        rows = None
        if "-d" in c.args:
            text = read_text(os.path.join(GRAP_CORPUS, c.args[c.args.index("-d") + 1]))
            rows = csv_as_whitespace(text) if "--csv" in c.args else text
        else:
            named = set(COPY_NAMED.findall(source))
            if len(named) == 1:
                (name,) = named
                data = os.path.join(os.path.dirname(path), name)
                if os.path.isfile(data):
                    rows = read_text(data)
                    source = COPY_NAMED.sub("copy", source)
        out.append(GrapCase("grap-" + safe(c.id), source, rows))
    return out


def grap_pipeline(case):
    """grap_pipeline: the source, then a NUL and the rows if there are any."""
    data = utf8(case.source)
    return data if case.rows is None else data + b"\0" + utf8(case.rows)


def grap_limits(case):
    """grap_limits: the default limits as grap_limits_from reads them, then a
    grap_pipeline input."""
    values = [default if name in GRAP_CAPPED else 0xFFFF_FFFF for name, default in LIMIT_FIELDS]
    return struct.pack("<6I", *values) + grap_pipeline(case)


GRAP_TARGETS = {
    "grap_pipeline": grap_pipeline,
    "grap_limits": grap_limits,
    "grap_highlight": lambda case: utf8(case.source),
    # Any bytes are a hook; the corpus's give it variety.
    "grap_hook": lambda case: utf8(case.source),
}

# Cells for grap_colour besides the corpus's: valid colours of every kind and hostile ones.
COLOUR_CELLS = ["red", "#abc", "#A1b2C3", "RebeccaPurple", "0.25", "series2", "fg",
                "red;stroke:url(x)", "url(#x)", "<b>", " red\t"]


def grap_colour_cells():
    cells = list(COLOUR_CELLS)
    for root, _, files in os.walk(GRAP_CORPUS):
        for f in sorted(files):
            if f.endswith((".d", ".csv")):
                text = read_text(os.path.join(root, f))
                if f.endswith(".csv"):
                    rows = list(csv.reader(io.StringIO(text.lstrip("﻿"), newline="")))
                else:
                    rows = [line.split() for line in text.splitlines()]
                cells.extend(field for row in rows for field in row)
    seen, out = set(), []
    for c in cells:
        if c not in seen:
            seen.add(c)
            out.append(c)
    return out


def css_colours():
    """The CSS named colours of grap-svg/src/colour.rs's table: (name, (r, g, b))."""
    text = read_text(os.path.join(GRAP_SRC, "colour.rs"))
    rows = re.findall(r'\("([a-z]+)", \(0x([0-9a-f]{2}), 0x([0-9a-f]{2}), 0x([0-9a-f]{2})\)\)', text)
    if len(rows) != 148:
        toollib.die(TOOL, f"found {len(rows)} of the 148 CSS colours in colour.rs")
    return [(n, tuple(int(v, 16) for v in rgb)) for n, *rgb in rows]


def mixed_case(word, k):
    """`word` in the case `k` (mod 4) chooses: lower, Title, UPPER or aLtErNaTe."""
    return [word.lower(), word.title(), word.upper(),
            "".join(c.upper() if i % 2 else c for i, c in enumerate(word))][k % 4]


def colour_seeds():
    """grap_colour seeds of valid colours: every CSS name in all four forms, each form in
    its own case, and per name its #rrggbb, and a #rgb, in one form each."""
    out = []
    for n, (name, (r, g, b)) in enumerate(css_colours()):
        for form in range(4):
            out.append((form, mixed_case(name, form)))
        out.append((n % 4, mixed_case("#%02x%02x%02x" % (r, g, b), n)))
        out.append(((n + 1) % 4, mixed_case("#%x%x%x" % (r >> 4, g >> 4, b >> 4), n + 1)))
    return out


def write_grap_seeds():
    all_cases = grap_cases()
    for target, encode in GRAP_TARGETS.items():
        folder = os.path.join(CORPUS, target)
        os.makedirs(folder, exist_ok=True)
        for case in all_cases:
            with open(os.path.join(folder, case.name), "wb") as f:
                f.write(encode(case))
        toollib.say(f"{TOOL}: {len(all_cases)} seeds in {os.path.relpath(folder, ROOT)}")
    folder = os.path.join(CORPUS, "grap_colour")
    os.makedirs(folder, exist_ok=True)
    seeds = [(n % 4, cell) for n, cell in enumerate(grap_colour_cells())] + colour_seeds()
    for n, (form, cell) in enumerate(seeds):
        with open(os.path.join(folder, "cell-%04d" % n), "wb") as f:
            f.write(bytes([form]) + utf8(cell))
    toollib.say(f"{TOOL}: {len(seeds)} seeds in {os.path.relpath(folder, ROOT)}")


def rust_strings(path, const):
    """The string literals of the `const NAME: &[&str] = &[...]` in a Rust file."""
    text = read_text(path)
    m = re.search(r"const " + const + r": &\[&str\] = &\[(.*?)\];", text, re.S)
    if not m:
        toollib.die(TOOL, f"no {const} in {path}")
    return re.findall(r'"([^"\\]*)"', m.group(1))


# grap's punctuation and the sequences its lexer treats specially, besides the words.
GRAP_TOKENS = ["==", "!=", "<=", ">=", "&&", "||", "$1", "$2", "\"", "#", ";", "{", "}",
               "(", ")", ",", "\\\n", "\n", "\t", "\0", "\"%g\"", "1e3", ".5", "−"]


def write_grap_dict():
    keywords = rust_strings(os.path.join(GRAP_SRC, "lex.rs"), "KEYWORDS")
    functions = rust_strings(os.path.join(GRAP_SRC, "highlight.rs"), "FUNCTIONS")
    library = re.findall(r"^define (\w+)", read_text(os.path.join(GRAP_SRC, "library.grap")), re.M)
    roles = ["fg", "muted", "grid"] + ["series%d" % n for n in range(1, 9)]
    if not (keywords and functions and library):
        toollib.die(TOOL, "a table of grap-svg's sources was not found")
    seen, lines = set(), []
    for w in keywords + functions + library + roles + GRAP_TOKENS:
        if w not in seen:
            seen.add(w)
            lines.append(dict_entry(w))
    with open(GRAP_DICT, "w", encoding="ascii", newline="\n") as f:
        f.write("# Written by fuzz/seed.py from grap-svg's keywords (lex.rs), functions\n")
        f.write("# (highlight.rs), library names (library.grap), the colour role words and\n")
        f.write("# grap's punctuation. Do not edit.\n")
        f.write("\n".join(lines) + "\n")
    toollib.say(f"{TOOL}: {len(lines)} words in {os.path.relpath(GRAP_DICT, ROOT)}")


def dict_entry(word):
    out = []
    for b in utf8(word):
        c = chr(b)
        out.append(c if 0x20 <= b < 0x7F and c not in '\\"' else "\\x%02X" % b)
    return '"' + "".join(out) + '"'


def main(argv):
    parser = toollib.ArgumentParser(prog=TOOL, description=__doc__.split("\n\n")[0])
    parser.add_argument("--no-dict", action="store_true", help="write the seeds only, not the dictionary")
    args = parser.parse_args(argv)
    write_grap_seeds()
    if not args.no_dict:
        write_grap_dict()


if __name__ == "__main__":
    toollib.run(TOOL, main, sys.argv[1:])

#!/usr/bin/env python3
"""Writes the corpus's generated data sets, byte for byte reproducibly.

    python3 -I tools/grap/gen_data.py [--check] [--root DIR]

Each entry of DATASETS is (path relative to the corpus root, generator, seed). The
generator takes a SplitMix64 and returns rows of numbers. --check writes nothing and
exits 1, naming each file that differs or is missing.
"""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops it
import grapcorpus  # noqa: E402

MASK = (1 << 64) - 1


class SplitMix64:
    """The generator of figure-base's rand.rs."""

    def __init__(self, seed):
        self.state = seed & MASK

    def next_u64(self):
        self.state = (self.state + 0x9E3779B97F4A7C15) & MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        return z ^ (z >> 31)

    def float_01(self):
        return (self.next_u64() >> 11) * 2.0 ** -53


# Tasks 3 to 6 add their data sets here: (path under corpus/grap, generator(g) -> rows, seed).
def cloud200(g):
    """200 points round a rising line, with spread that grows to the right."""
    rows = []
    for _ in range(200):
        x = g.float_01() * 20
        y = 0.6 * x + 2 + (g.float_01() + g.float_01() + g.float_01() - 1.5) * (1 + x / 8)
        rows.append((x, y))
    return rows


def cloud30(g):
    """30 points round a falling line; pasted into corpus/grap/bccb/plots.bccb."""
    rows = []
    for _ in range(30):
        x = g.float_01() * 10
        y = 9 - 0.7 * x + (g.float_01() + g.float_01() - 1) * 1.5
        rows.append((x, y))
    return rows


# plots.bccb holds cloud30 with seed 20261110 as a table, not as a file, so it is not listed.
CLOUD30_SEED = 20261110

DATASETS = [("scatter/points200.d", cloud200, 20261109)]


def fmt(x):
    return "%.6g" % x


def render(rows):
    """Rows of numbers as text: one space between fields, LF line ends."""
    return "".join(" ".join(fmt(x) for x in row) + "\n" for row in rows)


def main(argv=None, datasets=None):
    ap = argparse.ArgumentParser(description="Write the corpus's generated data sets.")
    ap.add_argument("--check", action="store_true", help="write nothing; exit 1 on any difference")
    ap.add_argument("--root", default=grapcorpus.CORPUS, help="the corpus directory")
    opts = ap.parse_args(argv)
    table = DATASETS if datasets is None else datasets
    bad = 0
    for path, gen, seed in table:
        text = render(gen(SplitMix64(seed))).encode("ascii")
        full = os.path.join(opts.root, path)
        if opts.check:
            try:
                with open(full, "rb") as f:
                    same = f.read() == text
            except OSError:
                same = False
            if not same:
                bad = 1
                print(grapcorpus.field("differs or missing: %s" % path), file=sys.stderr)
        else:
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "wb") as f:
                f.write(text)
    return bad


if __name__ == "__main__":
    sys.exit(main())

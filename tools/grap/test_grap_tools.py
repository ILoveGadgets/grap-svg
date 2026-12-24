"""Tests for the grap corpus tools. Run as: python3 -I tools/grap/test_grap_tools.py"""
import contextlib
import io
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from unittest import mock
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)  # -I drops the script's directory from sys.path; this is our own code

import bccb_extract  # noqa: E402
import gen_data  # noqa: E402
import grapcorpus  # noqa: E402
import oracle  # noqa: E402
import page  # noqa: E402

REPO = grapcorpus.REPO

# The first 8 values of SplitMix64 from seed 0, from a run of figure_base::rand::SplitMix64.
SPLITMIX_SEED0 = [
    0xE220A8397B1DCDAF, 0x6E789E6AA1B965F4, 0x06C45D188009454F, 0xF88BB8A8724C81EC,
    0x1B39896A51A8749B, 0x53CB9F0C747EA2EA, 0x2C829ABE1F4532E1, 0xC584133AC916AB3C,
]


def make_root(tmp, rows, files=None):
    """A temporary corpus root with a cases.tsv of `rows` and the given {path: text} files."""
    root = os.path.join(tmp, "grap")
    os.makedirs(root)
    with open(os.path.join(root, "cases.tsv"), "w") as f:
        f.write("# id\tfile\targs\texpect\toracle\tcovers\n")
        for r in rows:
            f.write("\t".join(r) + "\n")
    for path, text in (files or {}).items():
        p = os.path.join(root, path)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)
    return root


class Generator(unittest.TestCase):
    def test_splitmix_matches_figure_base(self):
        g = gen_data.SplitMix64(0)
        self.assertEqual([g.next_u64() for _ in range(8)], SPLITMIX_SEED0)

    def test_float_01(self):
        g = gen_data.SplitMix64(0)
        self.assertEqual(g.float_01(), (0xE220A8397B1DCDAF >> 11) * 2.0**-53)

    def test_format(self):
        self.assertEqual(gen_data.render([[1.0, 0.1234567, 1e-7, 123456789.0]]),
                         "1 0.123457 1e-07 1.23457e+08\n")

    def table(self):
        def gen(g):
            return [[i, g.float_01()] for i in range(5)]
        return [("sub/t.d", gen, 7)]

    def test_check_detects_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = os.path.join(tmp, "grap")
            os.makedirs(root)
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(gen_data.main(["--check", "--root", root], self.table()), 1)
            self.assertEqual(gen_data.main(["--root", root], self.table()), 0)
            self.assertEqual(gen_data.main(["--check", "--root", root], self.table()), 0)
            path = os.path.join(root, "sub/t.d")
            with open(path, "rb") as f:
                data = bytearray(f.read())
            data[2] ^= 1
            with open(path, "wb") as f:
                f.write(data)
            out = io.StringIO()
            with contextlib.redirect_stderr(out), contextlib.redirect_stdout(out):
                code = gen_data.main(["--check", "--root", root], self.table())
            self.assertEqual(code, 1)
            self.assertIn("sub/t.d", out.getvalue())

    def test_committed_data_is_current(self):
        self.assertEqual(gen_data.main(["--check"]), 0)


class Cases(unittest.TestCase):
    ROW = ["a-b", "a/b.grap", "-", "ok", "faber", "line"]

    def read(self, rows):
        with tempfile.TemporaryDirectory() as tmp:
            return grapcorpus.read_cases(make_root(tmp, rows))

    def test_cases_parse(self):
        cases = self.read([self.ROW, ["a-c", "a/c.grap", "-d x/y.d --csv --header 2 -D N=3",
                                      "error:grap.x", "none:csv", "line,label"]])
        self.assertEqual([c.id for c in cases], ["a-b", "a-c"])
        self.assertEqual(cases[1].args, ["-d", "x/y.d", "--csv", "--header", "2", "-D", "N=3"])
        self.assertEqual(cases[1].covers, ["line", "label"])

    def test_defs_is_an_allowed_argument(self):
        grapcorpus.check_args(["--defs", "math/m.defs"])
        for bad in (["--defs"], ["--defs", "/etc/x"], ["--defs", "../x"], ["--defs", "-d"], ["--no-math"]):
            with self.assertRaises(ValueError, msg=bad):
                grapcorpus.check_args(bad)

    def test_rejects_duplicate_id(self):
        with self.assertRaisesRegex(grapcorpus.CorpusError, "duplicate"):
            self.read([self.ROW, self.ROW])

    def test_rejects_bad_tag(self):
        with self.assertRaisesRegex(grapcorpus.CorpusError, "unknown tag"):
            self.read([self.ROW[:5] + ["line,nonsense"]])

    def test_rejects_bad_args(self):
        for bad in ("--resolved", "-d ../x", "-d /abs", "-o out", "-D"):
            with self.assertRaisesRegex(grapcorpus.CorpusError, "not allowed"):
                self.read([self.ROW[:2] + [bad] + self.ROW[3:]])

    def test_rejects_id_not_from_file(self):
        with self.assertRaisesRegex(grapcorpus.CorpusError, "id"):
            self.read([["other"] + self.ROW[1:]])

    def test_real_index_reads(self):
        ids = [c.id for c in grapcorpus.read_cases()]
        self.assertIn("basic-line", ids)

    def test_tags_match_corpus_rs(self):
        with open(os.path.join(REPO, "grap-svg/tests/corpus.rs"), encoding="utf-8") as f:
            text = f.read()
        m = re.search(r"const TAGS: &\[&str\] = &\[(.*?)\];", text, re.S)
        self.assertIsNotNone(m)
        self.assertEqual(re.findall(r'"([^"]+)"', m.group(1)), list(grapcorpus.TAGS))


def png_gray(path):
    """(width, height, rows of 0-255 luma) of a non-interlaced 8-bit RGB/RGBA/gray PNG."""
    with open(path, "rb") as f:
        data = f.read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    pos, idat, w = 8, b"", None
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        pos += 12 + n
        if kind == b"IHDR":
            w, h, depth, ctype, _, _, inter = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and inter == 0 and ctype in (0, 2, 6)
        elif kind == b"IDAT":
            idat += body
    bpp = {0: 1, 2: 3, 6: 4}[ctype]
    raw, stride = zlib.decompress(idat), w * bpp
    rows, prev = [], bytearray(stride)
    for y in range(h):
        base = y * (stride + 1)
        ft, line = raw[base], bytearray(raw[base + 1:base + 1 + stride])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if ft == 1:
                line[i] = (line[i] + a) & 255
            elif ft == 2:
                line[i] = (line[i] + b) & 255
            elif ft == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif ft == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if pa <= pb and pa <= pc else b if pb <= pc else c
                line[i] = (line[i] + pr) & 255
        rows.append([line[x * bpp] for x in range(w)])
        prev = line
    return w, h, rows


def longest_dark_run(lines):
    """The longest run of consecutive dark pixels in any of the rows (or columns) given.
    The frame's edges are the longest such runs; tick labels beside them are not."""
    best = 0
    for values in lines:
        run = 0
        for v in values:
            run = run + 1 if v < 160 else 0
            best = max(best, run)
    return best


def quiet_oracle(argv):
    with contextlib.redirect_stdout(io.StringIO()):
        return oracle.main(argv)


@unittest.skipUnless(shutil.which("grap") and shutil.which("gs") and shutil.which("groff"),
                     "grap, groff or gs is not installed")
class Oracle(unittest.TestCase):
    def test_oracle_scale(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["sq", "sq.grap", "-", "ok", "faber", "line"]],
                             {"sq.grap": "frame ht 1 wid 1\nticks off\n"})
            out = os.path.join(tmp, "out")
            self.assertEqual(quiet_oracle(["sq", "--root", root, "--out", out]), 0)
            w, h, rows = png_gray(os.path.join(out, "sq.png"))
            self.assertAlmostEqual(longest_dark_run(rows), 96, delta=2)
            self.assertAlmostEqual(longest_dark_run(zip(*rows)), 96, delta=2)

    def run_bad(self, files, rows=None):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, rows or [["sq", "sq.grap", "-", "ok", "faber", "line"]], files)
            err = io.StringIO()
            with contextlib.redirect_stderr(err), contextlib.redirect_stdout(io.StringIO()):
                code = oracle.main(["sq", "--root", root, "--out", os.path.join(tmp, "out")])
            return code, err.getvalue()

    def test_missing_source_file(self):
        code, err = self.run_bad({})
        self.assertEqual(code, 1)
        self.assertIn("sq.grap", err)
        self.assertNotIn("Traceback", err)

    def test_invalid_utf8_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["sq", "sq.grap", "-", "ok", "faber", "line"]], {})
            with open(os.path.join(root, "sq.grap"), "wb") as f:
                f.write(b"label \xff\xfe\x1b[31m\n")
            err = io.StringIO()
            with contextlib.redirect_stderr(err), contextlib.redirect_stdout(io.StringIO()):
                code = oracle.main(["sq", "--root", root, "--out", os.path.join(tmp, "out")])
            self.assertEqual(code, 1)
            self.assertIn("not valid UTF-8", err.getvalue())
            self.assertNotIn("\x1b", err.getvalue())

    def test_sh_command_refused(self):
        for src in ("sh X touch /tmp/x X\n", "frame\n  sh \"x\"\n"):
            code, err = self.run_bad({"sq.grap": src})
            self.assertEqual(code, 1, src)
            self.assertIn("sh command", err)
        # inside a string it is only text
        code, _ = self.run_bad({"sq.grap": 'label top "sh"\ndraw solid\n1 1\n2 2\n'})
        self.assertEqual(code, 0)

    def test_missing_tool(self):
        real = shutil.which
        with unittest.mock.patch("shutil.which", lambda t: None if t == "pic" else real(t)):
            code, err = self.run_bad({"sq.grap": "frame\n"})
        self.assertEqual(code, 1)
        self.assertIn("missing tool: pic", err)

    def test_none_oracle_is_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["sq", "sq.grap", "-", "ok", "none:csv", "line"]],
                             {"sq.grap": "frame ht 1 wid 1\n"})
            out = os.path.join(tmp, "out")
            self.assertEqual(quiet_oracle(["sq", "--root", root, "--out", out]), 0)
            self.assertFalse(os.path.exists(os.path.join(out, "sq.png")))

    def test_failing_grap_exits_1(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["sq", "sq.grap", "-", "ok", "faber", "line"]],
                             {"sq.grap": "this is not grap (\n"})
            out = os.path.join(tmp, "out")
            self.assertEqual(quiet_oracle(["sq", "--root", root, "--out", out]), 1)
            self.assertTrue(os.path.exists(os.path.join(out, "sq.err")))


class Page(unittest.TestCase):
    GOOD = '<svg xmlns="http://www.w3.org/2000/svg" width="1"><line x1="0"/></svg>'

    def test_page_escapes_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["x", "x.grap", "-", "ok", "none:csv", "line"]],
                             {"x.grap": "# </pre><script>alert(1)</script>\n"})
            html = page.build(root, ["x"], None, os.path.join(tmp, "o"),
                              render=lambda case: (0, self.GOOD, ""))
            self.assertNotIn("<script>alert", html)
            self.assertIn("&lt;/pre&gt;&lt;script&gt;", html)

    def inlined(self, svg):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["x", "x.grap", "-", "ok", "none:csv", "line"]],
                             {"x.grap": "frame\n"})
            return page.build(root, ["x"], None, os.path.join(tmp, "o"),
                              render=lambda case: (0, svg, ""))

    def test_page_refuses_hostile_svg(self):
        NS = 'xmlns="http://www.w3.org/2000/svg"'
        hostile = {
            "script": "<svg %s><script>alert(1)</script></svg>" % NS,
            "SCRIPT": "<svg %s><SCRIPT>alert(1)</SCRIPT></svg>" % NS,
            "onload": '<svg %s onload="alert(1)"></svg>' % NS,
            "foreignObject": "<svg %s><foreignObject><p>x</p></foreignObject></svg>" % NS,
            "iframe": "<svg %s><iframe src='x'/></svg>" % NS,
            "javascript href": '<svg %s><a href="javascript:alert(1)"><g/></a></svg>' % NS,
            "href on allowed element": '<svg %s><g href="javascript:alert(1)"/></svg>' % NS,
            "xlink href": '<svg %s xmlns:xlink="http://www.w3.org/1999/xlink">'
                          '<g xlink:href="x"/></svg>' % NS,
            "after root": "<svg %s></svg><script>alert(1)</script>" % NS,
            "text after root": "<svg %s></svg>hello" % NS,
            "second root": "<svg %s></svg><svg %s></svg>" % (NS, NS),
            "parse error": "<svg %s><g></svg>" % NS,
            "foreign namespace": '<svg %s><g xmlns="http://www.w3.org/1999/xhtml"/></svg>' % NS,
            "wrong root namespace": '<svg xmlns="http://example.com/"></svg>',
            "doctype": '<svg %s><!DOCTYPE x></svg>' % NS,
            "style url": "<svg %s><style>a{background:url(x)}</style></svg>" % NS,
            "text in g": "<svg %s><g>hi</g></svg>" % NS,
        }
        for name, svg in hostile.items():
            with self.subTest(name):
                self.assertIsNotNone(page.refusal(svg))
                html = self.inlined(svg)
                self.assertNotIn("alert(1)", html)
                self.assertIn("not inlined", html)

    def test_real_grapsvg_output_passes(self):
        if not os.path.exists(grapcorpus.GRAPSVG):
            self.skipTest("target/debug/grapsvg is not built")
        case = grapcorpus.select(grapcorpus.read_cases(), ["basic-line"])[0]
        status, svg, _ = page.run_grapsvg(grapcorpus.CORPUS, case)
        self.assertEqual(status, 0)
        self.assertIsNone(page.refusal(svg))
        self.assertIn("<svg", self.inlined(svg))

    def test_page_refuses_non_svg(self):
        self.assertIsNotNone(page.refusal("<html></html>"))
        self.assertIsNone(page.refusal(self.GOOD))

    def test_font_applies_to_container(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [["x", "x.grap", "-", "ok", "none:csv", "line"]],
                             {"x.grap": "frame\n"})
            html = page.build(root, ["x"], "DejaVu Serif", os.path.join(tmp, "o"),
                              render=lambda case: (0, self.GOOD, ""))
            self.assertIn("font-family: &quot;DejaVu Serif&quot;", html)

    def test_terminal_controls_cleaned_in_messages(self):
        self.assertNotIn("\x1b", grapcorpus.field("a\x1bb"))


DOC = """{:document :title "T":}
{:section :level 1 :title "S":}

{:table :ident tab-x :columns 2
[head]
t,v
[body]
1,{:em 2.5:}
"3,5",4
:}

{:pic :lang grap :data tab-x :ident fig-x
draw solid
copy thru { next at $1, $2 }
:}
{:pic :lang grap :ident fig-y
frame
:}
"""


class Bccb(unittest.TestCase):
    def write_doc(self, tmp, text=DOC):
        root = os.path.join(tmp, "grap")
        os.makedirs(os.path.join(root, "bccb"))
        with open(os.path.join(root, "bccb", "d.bccb"), "w") as f:
            f.write(text)
        return root

    def test_extract_table_rows(self):
        out = bccb_extract.extract(DOC, "d")
        self.assertEqual(out["d-fig-x.csv"], '1,2.5\n"3,5",4\n')
        self.assertEqual(out["d-fig-x.grap"], "draw solid\ncopy thru { next at $1, $2 }\n")
        self.assertEqual(out["d-fig-y.grap"], "frame\n")
        self.assertNotIn("d-fig-y.csv", out)

    def test_extract_check_detects_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.write_doc(tmp)
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(bccb_extract.main(["--check", "--root", root]), 1)
            self.assertEqual(bccb_extract.main(["--root", root]), 0)
            self.assertEqual(bccb_extract.main(["--check", "--root", root]), 0)
            path = os.path.join(root, "bccb-out", "d-fig-x.csv")
            with open(path, "a") as f:
                f.write("9,9\n")
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(bccb_extract.main(["--check", "--root", root]), 1)

    def test_unhandled_inline_node_is_an_error(self):
        bad = DOC.replace("{:em 2.5:}", "{:ref :ident fig-y:}")
        with self.assertRaises(bccb_extract.ExtractError) as cm:
            bccb_extract.extract(bad, "d")
        self.assertIn("tab-x", str(cm.exception))
        self.assertIn("ref", str(cm.exception))

    def test_pic_without_ident_is_an_error(self):
        bad = DOC.replace(" :ident fig-y", "")
        with self.assertRaises(bccb_extract.ExtractError):
            bccb_extract.extract(bad, "d")

    def test_committed_output_is_current(self):
        self.assertEqual(bccb_extract.main(["--check"]), 0)

    def test_plots_table_is_cloud30(self):
        rows = gen_data.cloud30(gen_data.SplitMix64(gen_data.CLOUD30_SEED))
        want = "".join(",".join(gen_data.fmt(x) for x in r) + "\n" for r in rows)
        with open(os.path.join(grapcorpus.CORPUS, "bccb-out", "plots-fig-cloud.csv")) as f:
            self.assertEqual(f.read(), want)

    def doc(self, table_body="1,2", pic_head=":lang grap :ident fig-z", extra=""):
        return ("{:table :ident tab-z\n[head]\nt,v\n[body]\n" + table_body + "\n:}\n\n"
                "{:pic " + pic_head + "\nframe\n:}\n" + extra)

    def fails(self, text, *words):
        with self.assertRaises(bccb_extract.ExtractError) as cm:
            bccb_extract.extract(text, "d")
        for w in words:
            self.assertIn(w, str(cm.exception))

    def test_closer_inside_quoted_cell_does_not_end_table(self):
        out = bccb_extract.extract(self.doc('"a\n:}\nb",2'), "d").get("d-fig-z.grap")
        self.assertEqual(out, "frame\n")
        out = bccb_extract.extract(self.doc('"a\n:}\nb",2', ":lang grap :data tab-z :ident fig-z"), "d")
        self.assertEqual(out["d-fig-z.csv"], '"a\n:}\nb",2\n')

    def test_unclosed_quoted_cell_is_an_error(self):
        self.fails("{:table :ident t\n\"a,1\n:}\n", "quoted cell", "line 2")

    def test_crlf_body_is_kept_byte_for_byte(self):
        text = self.doc().replace("\n", "\r\n")
        out = bccb_extract.extract(text, "d")
        self.assertEqual(out["d-fig-z.grap"], "frame\r\n")
        text = self.doc(pic_head=":lang grap :data tab-z :ident fig-z").replace("\n", "\r\n")
        self.assertEqual(bccb_extract.extract(text, "d")["d-fig-z.csv"], "1,2\n")

    def test_grapsvg_accepts_crlf_source(self):
        if not os.path.exists(grapcorpus.GRAPSVG):
            self.skipTest("target/debug/grapsvg is not built")
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "x.grap")
            with open(path, "wb") as f:
                f.write(b"frame\r\ndraw solid\r\nnext at 1, 2\r\nnext at 2, 3\r\n")
            r = grapcorpus.run_limited([grapcorpus.GRAPSVG, path])
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertIn(b"<svg", r.stdout)

    def test_attribute_only_in_key_position(self):
        out = bccb_extract.extract(self.doc(pic_head=':lang grap :caption "x :ident evil" :ident fig-z'), "d")
        self.assertEqual(list(out), ["d-fig-z.grap"])

    def test_duplicate_pic_ident_is_an_error(self):
        self.fails(self.doc(extra="{:pic :lang grap :ident fig-z\nframe\n:}\n"), "fig-z", "twice")

    def test_closer_longer_than_fence_is_an_error(self):
        self.fails("{:pic :lang grap :ident a\nframe\n::}\n", "line 3", "longer")
        self.fails(self.doc("1,2\n::}"), "longer")
        self.fails("{:quote\ntext\n::}\n", "longer")

    def test_inline_node_cases(self):
        r = lambda s: bccb_extract._reduce(s, "w")[0]
        self.assertEqual(r("`x`"), "x")
        self.assertEqual(r("``a`b``"), "a`b")
        self.assertEqual(r("\\{:em x\\:}"), "{:em x:}")
        self.assertEqual(r("{:lead and::}"), "and:")
        self.assertEqual(r("{:em {:strong 3:}:}"), "3")
        self.assertEqual(r("{:em :class c | 4:}"), "4")
        self.assertEqual(r("a :} b"), "a :} b")
        for bad in ("{: :}", "{:ref :ident x:}", "{:em 3", "`x"):
            with self.assertRaises(bccb_extract.ExtractError, msg=bad) as cm:
                bccb_extract._reduce(bad, "cell 7")
            self.assertIn("cell 7", str(cm.exception))

    def test_pic_or_table_inside_another_block_is_an_error(self):
        self.fails("{:quote\n{:pic :lang grap :ident a\nframe\n:}\n:}\n", "line 2", "pic", "quote")
        self.fails("{:exercise :title \"t\"\n{:table :ident t\n1,2\n:}\n:}\n", "table", "exercise")

    def test_prose_block_then_pic_is_found(self):
        out = bccb_extract.extract("{:quote\ntext\n:}\n{:pic :lang grap :ident a\nframe\n:}\n", "d")
        self.assertEqual(list(out), ["d-a.grap"])

    def test_inline_node_at_line_start_is_not_a_block(self):
        out = bccb_extract.extract("{:em x:} and more\n{:pic :lang grap :ident a\nframe\n:}\n", "d")
        self.assertEqual(list(out), ["d-a.grap"])

    def test_table_sections_not_handled_are_errors(self):
        self.fails(self.doc("[group \"G\"]\n1,2"), "group", "line 5")
        self.fails(self.doc("[1, 2]"), "structured row")
        self.fails(self.doc("1,2\n[body]"), "twice")

    def test_closer_looking_body_lines(self):
        out = bccb_extract.extract("{::pic :lang grap :ident a\nframe\n  :}\n:}\n::}\n", "d")
        self.assertEqual(out["d-a.grap"], "frame\n  :}\n:}\n")

    def test_stray_closer_is_an_error(self):
        self.fails("text\n:}\n{:pic :lang grap :ident a\nframe\n:}\n", "line 2", "no open block")
        self.fails("{:quote\nx\n:}\n:}\n", "line 4", "no open block")
        self.fails("{:pic :lang grap :ident a\nframe\n:}\n:}\n", "line 4", "no open block")

    def test_table_section_order_is_enforced(self):
        def table(body):
            return "{:table :ident t\n" + body + "\n:}\n"
        self.fails(table("[body]\n1,2\n[head]\nt,v"), "[head]", "out of order", "line 4")
        self.fails(table("[foot]\n9,9\n[body]\n1,2"), "[body]", "out of order")
        self.fails(table("[foot]\n9,9\n[head]\nt,v"), "[head]", "out of order")
        self.fails(table("1,2\n[head]\nt,v"), "[head]", "out of order")
        self.fails(table("[head]\nt,v\n[foot]\n9,9\n[body]\n1,2"), "[body]", "out of order")
        # the right order, and either section left out, still extract
        for ok in ("[head]\nt,v\n[body]\n1,2\n[foot]\n9,9", "[head]\nt,v\n[foot]\n9,9",
                   "[body]\n1,2\n[foot]\n9,9", "t,v\n[foot]\n9,9"):
            tables, _ = bccb_extract._scan(table(ok).split("\n"), "d")
            self.assertEqual(list(tables), ["t"])

    def test_inline_text_keeps_its_whitespace(self):
        r = lambda s: bccb_extract._reduce(s, "w")[0]
        # one space separates the body from its head; the rest is the author's text
        self.assertEqual(r("{:em  two  :}"), " two  ")
        self.assertEqual(r("{:em x :}"), "x ")
        self.assertEqual(r("{:em :class c |  x :}"), " x ")
        self.assertEqual(r("{:code  a  b :}"), " a  b ")
        self.assertEqual(r("{:em x:}"), "x")
        out = bccb_extract.extract(self.doc('1,{:em  a :}', ":lang grap :data tab-z :ident fig-z"), "d")
        self.assertEqual(out["d-fig-z.csv"], "1, a \n")

    def test_attribute_keys_may_hold_digits(self):
        self.fails(self.doc(pic_head=":lang grap :ident fig-z :h2 a :h2 b"), ":h2", "twice")
        out = bccb_extract.extract(self.doc(pic_head=":lang grap :h2 a :ident fig-z"), "d")
        self.assertEqual(list(out), ["d-fig-z.grap"])
        out = bccb_extract.extract(self.doc('1,{:em :h2 x | v:}', ":lang grap :data tab-z :ident fig-z"), "d")
        self.assertEqual(out["d-fig-z.csv"], "1,v\n")


class LimitTests(unittest.TestCase):
    """The resource limits on child processes. Small limits, so the tests are safe."""
    MEM = 256 << 20

    def test_memory_cap(self):
        r = grapcorpus.run_limited(
            [sys.executable, "-I", "-c", "b = bytearray(2**31)"], mem=self.MEM, timeout=20)
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(r.limit, "memory", r.stderr)

    def test_cpu_cap(self):
        r = grapcorpus.run_limited(
            [sys.executable, "-I", "-c", "while True: pass"], cpu=1, timeout=20, mem=self.MEM)
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(r.limit, "cpu")
        self.assertIn("SIGXCPU", r.note)

    def test_wall_clock_kills_the_group(self):
        t = time.monotonic()
        r = grapcorpus.run_limited(["sh", "-c", "sleep 120 & sleep 120"], timeout=2)
        self.assertLess(time.monotonic() - t, 10)
        self.assertEqual(r.limit, "time")
        self.assertNotEqual(r.returncode, 0)

    def test_stray_grandchild_holding_the_pipe_cannot_hang(self):
        t = time.monotonic()
        r = grapcorpus.run_limited(["sh", "-c", "setsid sleep 30 & sleep 30"], timeout=1)
        self.assertLess(time.monotonic() - t, 15)
        self.assertEqual(r.limit, "time")

    def test_normal_run_is_unaffected(self):
        r = grapcorpus.run_limited(["cat"], input=b"hi")
        self.assertEqual((r.returncode, r.stdout, r.limit, r.note), (0, b"hi", None, ""))

    def test_output_cap_bounds_the_parent(self):
        import resource
        before = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        t = time.monotonic()
        r = grapcorpus.run_limited(["yes"], max_output=1 << 20, timeout=20)
        self.assertEqual(r.limit, "output")
        self.assertLess(time.monotonic() - t, 10)
        self.assertLessEqual(len(r.stdout), 1 << 20)
        self.assertLess(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss - before, 50 << 10)

    def test_both_streams_filling_do_not_deadlock(self):
        r = grapcorpus.run_limited(
            ["sh", "-c", "yes >&2 & yes"], max_output=1 << 20, timeout=20)
        self.assertEqual(r.limit, "output")

    def test_file_size_cap(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "big")
            code = "f = open(%r, 'wb'); f.write(bytes(2 << 20)); f.flush()" % path
            r = grapcorpus.run_limited([sys.executable, "-I", "-c", code], fsize=1 << 20,
                                       mem=self.MEM, timeout=20)
            self.assertNotEqual(r.returncode, 0)
            self.assertLessEqual(os.path.getsize(path), 1 << 20)
            self.assertEqual(r.limit, "fsize")

    def test_crash_is_reported_with_signal_and_stderr_tail(self):
        code = "import os, sys; sys.stderr.write('boom\\x07\\n'); sys.stderr.flush(); os.abort()"
        r = grapcorpus.run_limited([sys.executable, "-I", "-c", code], mem=self.MEM)
        self.assertIsNone(r.limit)  # a crash is not a limit
        self.assertIn("SIGABRT", r.note)
        self.assertIn("boom", r.note)
        self.assertNotIn("\x07", r.note)

    def test_one_deadline_covers_both_calls(self):
        deadline = time.monotonic() + 2
        t = time.monotonic()
        first = grapcorpus.run_limited(["sleep", "1"], deadline=deadline)
        self.assertIsNone(first.limit)
        second = grapcorpus.run_limited(["sleep", "120"], deadline=deadline)
        self.assertEqual(second.limit, "time")
        self.assertLess(time.monotonic() - t, 6)

    def test_pipeline_time_limit(self):
        t = time.monotonic()
        with tempfile.TemporaryFile() as err:
            statuses, ps, limit = oracle.pipeline(
                "x\n", None, err, deadline=time.monotonic() + 2,
                stages=[["sleep", "120"], ["cat"]])
        self.assertLess(time.monotonic() - t, 10)
        self.assertEqual(limit, "time")
        self.assertTrue(all(s != 0 for s in statuses))

    def test_pipeline_output_limit(self):
        with tempfile.TemporaryFile() as err:
            statuses, ps, limit = oracle.pipeline(
                "x\n", None, err, stages=[["yes"], ["cat"]], max_output=1 << 20)
        self.assertEqual(limit, "output")
        self.assertLessEqual(len(ps), 1 << 20)

    def test_case_hitting_a_limit_is_recorded_and_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = make_root(tmp, [("a", "a.grap", "-", "ok", "faber", "line")],
                             {"a.grap": "frame\n"})
            out = os.path.join(tmp, "out")
            real = oracle.pipeline
            with mock.patch.object(oracle, "pipeline", lambda src, cwd, err, deadline: real(
                    src, cwd, err, time.monotonic() + 2, stages=[["sleep", "120"]])), \
                    contextlib.redirect_stdout(io.StringIO()):
                code = oracle.main(["a", "--root", root, "--out", out])
            self.assertEqual(code, 1)
            with open(os.path.join(out, "a.err"), "rb") as f:
                self.assertIn(b"limit: time", f.read())


def _alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def _capture_threads():
    import threading
    return [t for t in threading.enumerate() if isinstance(t, grapcorpus._Capture)]


class HardeningTests(unittest.TestCase):
    """Task 6: bounded stdin, exact kill labels, joined readers, classification by status.
    Fake children only; each test is a few seconds at most and leaves no process behind."""
    MEM = 256 << 20

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.pids = []
        self.addCleanup(self.reap_strays)

    def reap_strays(self):
        for pid in self.pids:
            try:
                os.kill(pid, 9)
            except OSError:
                pass

    def script(self, name, body):
        path = os.path.join(self.tmp.name, name)
        with open(path, "w") as f:
            f.write("#!/bin/sh\n" + body)
        os.chmod(path, 0o755)
        return path

    def pidfile(self, name):
        return os.path.join(self.tmp.name, name)

    def read_pid(self, name):
        with open(self.pidfile(name)) as f:
            pid = int(f.read().split()[0])
        self.pids.append(pid)
        return pid

    # 1. stdin
    def test_stdin_to_a_child_that_never_reads_is_bounded_by_the_deadline(self):
        # A stray in a session of its own keeps the read end of the pipe open after the kill.
        # (dash points a background command's stdin at /dev/null, hence the copy on fd 3.)
        stray = self.script("stray", 'echo $$ > %s; exec sleep 20\n' % self.pidfile("stray.pid"))
        s = self.script("c", "exec 3<&0\nsetsid %s <&3 3<&- &\nsleep 20\n" % stray)
        t = time.monotonic()
        r = grapcorpus.run_limited([s], input=bytes(8 << 20), timeout=1, mem=self.MEM)
        took = time.monotonic() - t
        try:
            self.read_pid("stray.pid")
        except OSError:
            pass
        self.assertLess(took, 1 + 5)  # deadline + 5 s, not the stray's 20 s
        self.assertEqual(r.limit, "time")

    def test_large_stdin_to_a_reader_still_arrives_whole(self):
        data = os.urandom(3 << 20)
        r = grapcorpus.run_limited(["cat"], input=data, timeout=20)
        self.assertEqual((r.returncode, r.stdout, r.limit), (0, data, None))

    # 2. kill labels
    def test_deadline_after_eof_is_labelled_time(self):
        s = self.script("c", "exec >&- 2>&-\nexec sleep 30\n")
        t = time.monotonic()
        r = grapcorpus.run_limited([s], timeout=1)
        self.assertLess(time.monotonic() - t, 8)
        self.assertEqual(r.limit, "time")
        self.assertIn("SIGKILL", r.note)

    def test_child_still_running_after_eof_is_waited_for_until_the_deadline(self):
        s = self.script("c", "exec >&- 2>&-\nsleep 1\nexit 3\n")
        r = grapcorpus.run_limited([s], timeout=10)
        self.assertEqual((r.returncode, r.limit), (3, None))

    def test_limit_signal_after_eof_gives_its_own_name(self):
        code = "import os; os.close(1); os.close(2)\nwhile True: pass"
        r = grapcorpus.run_limited([sys.executable, "-I", "-c", code], cpu=1, timeout=20,
                                   mem=self.MEM)
        self.assertEqual(r.limit, "cpu")
        self.assertIn("SIGXCPU", r.note)

    # 3. readers
    def test_reader_threads_are_joined(self):
        before = len(_capture_threads())
        s = self.script("c", "setsid sh -c 'echo $$ > %s; exec sleep 20' &\nsleep 30\n"
                        % self.pidfile("stray.pid"))
        r = grapcorpus.run_limited([s], timeout=1)
        try:
            self.read_pid("stray.pid")
        except OSError:
            pass
        self.assertEqual(r.limit, "time")
        deadline = time.monotonic() + 1.5
        while len(_capture_threads()) > before and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertEqual(len(_capture_threads()), before)

    # 4. classification
    def test_classify_by_signal_beats_stderr_words(self):
        sig = __import__("signal")
        self.assertEqual(grapcorpus.classify_limit(-sig.SIGXCPU, b"out of memory"), "cpu")
        self.assertEqual(grapcorpus.classify_limit(-sig.SIGXFSZ, b"MemoryError"), "fsize")

    def test_classify_stderr_words_are_only_a_hint(self):
        sig = __import__("signal")
        self.assertIsNone(grapcorpus.classify_limit(0, b"out of memory"))
        self.assertIsNone(grapcorpus.classify_limit(-sig.SIGTERM, b"out of memory"))
        self.assertIsNone(grapcorpus.classify_limit(-sig.SIGKILL, b"file too large"))
        self.assertEqual(grapcorpus.classify_limit(1, b"MemoryError"), "memory")
        self.assertEqual(grapcorpus.classify_limit(-sig.SIGABRT, b"std::bad_alloc"), "memory")

    def test_classify_uses_rusage(self):
        sig = __import__("signal")
        ru = lambda cpu, rss: mock.Mock(ru_utime=cpu, ru_stime=0.0, ru_maxrss=rss)  # noqa: E731
        # The hard CPU limit kills with SIGKILL: only the CPU time says why.
        self.assertEqual(grapcorpus.classify_limit(-sig.SIGKILL, b"", ru(21.0, 100), cpu=20), "cpu")
        self.assertIsNone(grapcorpus.classify_limit(-sig.SIGKILL, b"", ru(1.0, 100), cpu=20))
        # A SIGKILL with the resident set at the cap is a memory kill.
        self.assertEqual(grapcorpus.classify_limit(
            -sig.SIGKILL, b"", ru(1.0, (1 << 30) // 1024), mem=1 << 30), "memory")

    def test_classify_treats_124_and_137_as_ordinary_exit_codes(self):
        # These tools exec their children directly: 124 and 137 are ordinary exit codes.
        ru = mock.Mock(ru_utime=30.0, ru_stime=0.0, ru_maxrss=1)
        self.assertIsNone(grapcorpus.classify_limit(124))
        self.assertIsNone(grapcorpus.classify_limit(137, b"", ru, cpu=20))
        self.assertIsNone(grapcorpus.classify_limit(0, b"", ru, cpu=20))

    def test_final_limit_lets_a_limit_signal_beat_the_deadline(self):
        sig = __import__("signal")
        f = grapcorpus.final_limit
        self.assertEqual(f("time", -sig.SIGXCPU, b"", None, 20, 1 << 30), "cpu")
        self.assertEqual(f("time", -sig.SIGXFSZ, b"", None, 20, 1 << 30), "fsize")
        self.assertEqual(f("time", -sig.SIGKILL, b"", None, 20, 1 << 30), "time")
        # A stderr hint never overrules the deadline, and neither does rusage after SIGKILL.
        self.assertEqual(f("time", -sig.SIGABRT, b"File too large", None, 20, 1 << 30), "time")
        ru = mock.Mock(ru_utime=20.5, ru_stime=0.0, ru_maxrss=1)
        self.assertEqual(f("time", -sig.SIGKILL, b"", ru, 20, 1 << 30), "time")
        self.assertEqual(f("output", -sig.SIGXCPU, b"", None, 20, 1 << 30), "output")
        self.assertEqual(f(None, 0, b"", None, 20, 1 << 30), None)

    def test_run_limited_classifies_a_failed_allocation_by_the_memoryerror_hint(self):
        code = "b = bytearray(2**31)"
        r = grapcorpus.run_limited([sys.executable, "-I", "-c", code], mem=self.MEM, timeout=20)
        self.assertEqual(r.limit, "memory")  # hint: MemoryError on stderr, status 1

    # 5. the whole pipeline
    def test_fake_pipeline_deadline_spans_all_four_tools_and_kills_the_group(self):
        def stage(name, body):
            return [self.script(name, 'echo $$ > %s\n%s' % (self.pidfile(name + ".pid"), body))]
        stages = [stage("grap", "cat\n"),
                  stage("pic", "sleep 0.5; while :; do :; done\n"),
                  stage("groff", "sleep 60 & sleep 60\n")]
        t = time.monotonic()
        deadline = t + 3
        with tempfile.TemporaryFile() as err:
            statuses, ps, limit = oracle.pipeline("x\n", None, err, deadline=deadline,
                                                  stages=stages)
            gs = self.script("gs", 'echo $$ > %s\nsleep 60\n' % self.pidfile("gs.pid"))
            r = grapcorpus.run_limited([gs], input=b"%!", deadline=deadline)
        took = time.monotonic() - t
        self.assertEqual(limit, "time")
        self.assertEqual(r.limit, "time")
        self.assertLess(took, 3 + 5)
        self.assertTrue(all(s != 0 for s in statuses[1:]))
        pids = []
        for n in ("grap", "pic", "groff", "gs"):
            try:
                pids.append(self.read_pid(n + ".pid"))
            except OSError:
                pass
        self.assertGreaterEqual(len(pids), 3)
        time.sleep(0.3)
        for pid in pids:
            self.assertFalse(_alive(pid), pid)
            with self.assertRaises(ProcessLookupError):
                os.killpg(pid, 0)
        out = subprocess.run(["pgrep", "-f", self.tmp.name], capture_output=True)
        self.assertEqual(out.stdout, b"")


if __name__ == "__main__":
    unittest.main()

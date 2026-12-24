#!/usr/bin/env python3
"""Renders cases with Faber's grap 1.47, as a visual oracle only.

    python3 -I tools/grap/oracle.py ID... [--out DIR] [--root DIR]

For each case whose oracle is `faber` this runs `grap | pic | groff -Tps` with the working
directory set to the case file's directory, crops the page to its ink plus 4 px, and
renders DIR/ID.png at 96 dpi. Standard error of the three programs goes to DIR/ID.err.
A stage that hits a resource limit (1 GiB address space, 20 s CPU, 256 MiB files, 64 MiB of
output per stream, 90 s wall clock for the pipeline and gs together) fails the
case and `limit: memory|cpu|fsize|output|time` goes in its .err.
Exit 1 if a run fails: grap or pic exiting non-zero, and for an `ok` case any other stage
too. Nothing here is committed.

Trusted inputs only. Faber's grap runs `sh`, so this is not a sandbox: feed it only cases
committed in corpus/grap, which are our own text. The check that refuses a source with the
word `sh` is a tripwire against accident, and macros or `copy` get past it.
"""
import argparse
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I drops it
import grapcorpus  # noqa: E402

DPI = 96
PAD_PT = 4 * 72 / DPI  # 4 px, in points


class OracleError(Exception):
    """A case that cannot be run; the message is already cleaned."""


TOOLS = ("grap", "pic", "groff", "gs")
# Faber's grap has an `sh` command that runs a shell command. Outside a double-quoted string
# a bare `sh` word is refused. (GRAP_SAFER would also stop sprintf, so it is not used.)
_QUOTED = re.compile(r'"(?:[^"\\\n]|\\.)*"')
_SH = re.compile(r"(?<![\w.])sh(?![\w.])")


def check_source(source):
    if _SH.search(_QUOTED.sub('""', source)):
        raise OracleError("the source uses grap's sh command, which runs a shell command")


def pipeline(source, cwd, err, deadline=None, mem=grapcorpus.LIMIT_MEM,
             cpu=grapcorpus.LIMIT_CPU, stages=None, max_output=grapcorpus.LIMIT_OUTPUT):
    """Run grap | pic -S | groff -Tps on `source` wrapped in .G1/.G2, every stage under the
    resource limits and the whole run under one deadline (absolute time.monotonic(); by
    default LIMIT_TIME from now). Returns (statuses, ps, limit) with limit None, 'memory',
    'cpu', 'fsize', 'output' or 'time'. Each stage's standard error goes to `err` under a
    heading, with the signal and the last 2 KiB for a stage that was killed."""
    stages = stages or [["grap"], ["pic", "-S"], ["groff", "-Tps"]]
    if deadline is None:
        deadline = time.monotonic() + grapcorpus.LIMIT_TIME
    g = grapcorpus.Group(deadline, max_output)
    procs, errs = [], []
    try:
        stdin = subprocess.PIPE
        for argv in stages:
            try:
                p = g.spawn(argv, cwd, stdin=stdin, mem=mem, cpu=cpu)
            except OSError as e:
                raise OracleError("cannot run %s: %s" % (argv[0], e.strerror))
            errs.append(g.capture(p.stderr))
            if procs:
                procs[-1].stdout.close()  # the next stage owns the pipe now
            procs.append(p)
            stdin = p.stdout
        out = g.capture(procs[-1].stdout)
        g.feed(procs[0].stdin, (".G1\n" + source + ".G2\n").encode("utf-8"))
        reason = g.finish()
    except BaseException:
        g.abort()
        raise
    statuses = [p.returncode if p.returncode is not None else -signal.SIGKILL for p in procs]
    limit = reason
    for argv, status, c, p in zip(stages, statuses, errs, procs):
        head = "== %s (exit %d%s)\n" % (argv[0], status,
                                        ", " + grapcorpus.signal_name(status) if status < 0 else "")
        err.write(head.encode())
        err.write(c.data)
        note = grapcorpus.describe(status, c.data)
        if note:
            err.write(("\n" + note + "\n").encode())
        limit = grapcorpus.final_limit(
            limit, status, c.data, getattr(p, "rusage", None), cpu, mem)
    return statuses, out.data, limit


def gs_bbox(ps, deadline=None):
    r = grapcorpus.run_limited(
        ["gs", "-q", "-dSAFER", "-dNOPAUSE", "-dBATCH", "-sDEVICE=bbox", "-"], input=ps,
        deadline=deadline)
    m = re.search(rb"%%HiResBoundingBox: (\S+) (\S+) (\S+) (\S+)", r.stderr)
    if r.limit or r.returncode != 0 or not m:
        return None, r.limit, r.note
    return tuple(float(v) for v in m.groups()), None, ""


def render_png(ps, bbox, out_png, deadline=None):
    x0, y0, x1, y1 = bbox
    w, h = x1 - x0 + 2 * PAD_PT, y1 - y0 + 2 * PAD_PT
    # Whole pixels, so the page is exactly the cropped size.
    wpx, hpx = int(w * DPI / 72 + 0.999), int(h * DPI / 72 + 0.999)
    r = grapcorpus.run_limited(
        ["gs", "-q", "-dSAFER", "-dNOPAUSE", "-dBATCH", "-sDEVICE=png16m", "-r%d" % DPI,
         "-dTextAlphaBits=4", "-dGraphicsAlphaBits=4",
         "-g%dx%d" % (wpx, hpx), "-sOutputFile=" + out_png,
         "-dFIXEDMEDIA",
         # BeginPage, not a bare translate: groff's own setpagedevice resets the matrix.
         "-c", "<< /BeginPage { pop %.4f %.4f translate } >> setpagedevice" % (
             PAD_PT - x0, PAD_PT - y0), "-f", "-"],
        input=ps, deadline=deadline)
    return r.returncode == 0 and os.path.exists(out_png), r.limit, r.note


def run_case(case, root, out):
    """Returns True if the run counts as a success."""
    base = os.path.join(out, case.id)
    path = os.path.join(root, case.file)
    try:
        with open(path, encoding="utf-8") as f:
            source = f.read()
    except OSError as e:
        raise OracleError("%s: %s" % (case.file, e.strerror))
    except UnicodeDecodeError:
        raise OracleError("%s: not valid UTF-8" % case.file)
    check_source(source)
    if not source.endswith("\n"):
        source += "\n"
    with open(base + ".err", "wb") as err:
        deadline = time.monotonic() + grapcorpus.LIMIT_TIME  # one for the pipeline and gs
        statuses, ps, limit = pipeline(source, os.path.dirname(path), err, deadline)
        ok = statuses[0] == 0 and statuses[1] == 0
        bbox = None
        if limit is None and ps.strip():
            bbox, limit, note = gs_bbox(ps, deadline)
            if note:
                err.write(("== gs: %s\n" % note).encode())
        if bbox:
            done, limit, note = render_png(ps, bbox, base + ".png", deadline)
            if note:
                err.write(("== gs: %s\n" % note).encode())
            if not done:
                err.write(b"== gs: png render failed\n")
                bbox = None
        if limit:
            err.write(("limit: %s\n" % limit).encode())
            if os.path.exists(base + ".png"):
                os.remove(base + ".png")
            return False
        if case.expect == "ok":
            ok = ok and statuses[2] == 0 and bbox is not None
        if not bbox:
            err.write(b"== no ink: no PNG written\n")
    return ok


def main(argv=None):
    ap = argparse.ArgumentParser(description="Render cases with Faber's grap.")
    ap.add_argument("ids", nargs="+", metavar="ID")
    ap.add_argument("--out", default=grapcorpus.ORACLE_DIR)
    ap.add_argument("--root", default=grapcorpus.CORPUS)
    opts = ap.parse_args(argv)
    try:
        cases = grapcorpus.select(grapcorpus.read_cases(opts.root), opts.ids)
    except grapcorpus.CorpusError as e:
        print(e, file=sys.stderr)
        return 2
    missing = [t for t in TOOLS if shutil.which(t) is None] if any(
        c.oracle == "faber" for c in cases) else []
    if missing:
        print(grapcorpus.field("missing tool: %s" % ", ".join(missing)), file=sys.stderr)
        return 1
    os.makedirs(opts.out, exist_ok=True)
    failed = 0
    for c in cases:
        if c.oracle != "faber":
            print(grapcorpus.field("%s: skipped (%s)" % (c.id, c.oracle)))
            continue
        for ext in (".png", ".err"):  # no stale image from an earlier run
            try:
                os.remove(os.path.join(opts.out, c.id + ext))
            except FileNotFoundError:
                pass
        try:
            ok = run_case(c, opts.root, opts.out)
        except OracleError as e:
            print(grapcorpus.field("%s: FAILED: %s" % (c.id, e)), file=sys.stderr)
            failed = 1
            continue
        print(grapcorpus.field("%s: %s" % (c.id, "ok" if ok else "FAILED")))
        failed |= not ok
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())

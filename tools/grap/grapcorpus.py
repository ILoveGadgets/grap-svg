"""Shared helpers for the grap corpus tools: paths, the cases.tsv reader and text for a
terminal. Standard library only."""
import collections
import importlib.util
import os
import re
import resource
import select as _select
import signal
import subprocess
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
CORPUS = os.path.join(REPO, "corpus", "grap")
ORACLE_DIR = os.path.join(REPO, "target", "tmp", "grap-oracle")
GRAPSVG = os.path.join(REPO, "target", "debug", "grapsvg")


def _load_toollib():
    # Loaded by path: tools/ is not on sys.path (we run under python3 -I).
    path = os.path.join(REPO, "tools", "toollib.py")
    spec = importlib.util.spec_from_file_location("grap_toollib", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


_toollib = _load_toollib()
field = _toollib.field        # text that stays on its line: ids, paths, messages
excerpt = _toollib.excerpt    # a document shown on a terminal

# Parity with `const TAGS` in grap-svg/tests/corpus.rs; test_tags_match_corpus_rs checks it.
TAGS = (
    "line", "multi-series", "line-style", "scatter", "rand", "log", "loglog", "ticks",
    "grid", "label", "coord", "macro", "math-fallback", "bccb", "degenerate", "injection",
    "layout-path", "diagnostic", "colour", "bar", "math-typeset", "circle",
)


class CorpusError(Exception):
    """A malformed cases.tsv; the message is already cleaned for a terminal."""


class Case:
    def __init__(self, id, file, args, expect, oracle, covers):
        self.id, self.file, self.args = id, file, args
        self.expect, self.oracle, self.covers = expect, oracle, covers


def _plain_path(p):
    return bool(p) and not p.startswith("/") and not any(
        s in ("", ".", "..") for s in p.split("/"))


def check_args(args):
    """Raise ValueError unless every argument is on the allowlist of the README."""
    i = 0
    while i < len(args):
        a = args[i]
        if a == "--csv":
            pass
        elif a in ("-d", "--defs") and i + 1 < len(args) and _plain_path(args[i + 1]) \
                and not args[i + 1].startswith("-"):
            i += 1
        elif a == "--header" and i + 1 < len(args) and args[i + 1].isdigit():
            i += 1
        elif a == "-D" and i + 1 < len(args) and re.fullmatch(r"[A-Za-z_]\w*=\S*", args[i + 1]):
            i += 1
        else:
            raise ValueError("argument %r is not allowed" % a)
        i += 1


def read_cases(root=CORPUS):
    """The cases of root/cases.tsv, in order. Raises CorpusError on a bad row."""
    path = os.path.join(root, "cases.tsv")
    try:
        with open(path, encoding="utf-8", newline="") as f:
            text = f.read()
    except OSError as e:
        raise CorpusError(field("%s: %s" % (path, e.strerror)))
    cases, seen = [], set()
    for n, line in enumerate(text.split("\n"), 1):
        line = line.rstrip("\r")
        if not line or line.startswith("#"):
            continue
        where = "cases.tsv line %d" % n
        cols = line.split("\t")
        if len(cols) != 6:
            raise CorpusError(field("%s: expected 6 fields, found %d" % (where, len(cols))))
        id, file, args, expect, oracle, covers = cols
        who = "%s (%s)" % (where, id)
        if not re.fullmatch(r"[A-Za-z0-9_-]+", id):
            raise CorpusError(field("%s: id may hold only letters, digits, _ and -" % who))
        if not file.endswith(".grap") or id != file[:-5].replace("/", "-"):
            raise CorpusError(field("%s: id does not follow from the file path" % who))
        if id in seen:
            raise CorpusError(field("%s: duplicate id" % who))
        seen.add(id)
        arglist = [] if args == "-" else args.split(" ")
        try:
            check_args(arglist)
        except ValueError as e:
            raise CorpusError(field("%s: %s" % (who, e)))
        if not (expect == "ok" or (expect.startswith("error:") and len(expect) > 6)):
            raise CorpusError(field("%s: expect must be ok or error:CODE" % who))
        if not (oracle == "faber" or (oracle.startswith("none:") and len(oracle) > 5)):
            raise CorpusError(field("%s: oracle must be faber or none:WORD" % who))
        tags = covers.split(",")
        for t in tags:
            if t not in TAGS:
                raise CorpusError(field("%s: unknown tag %s" % (who, t)))
        cases.append(Case(id, file, arglist, expect, oracle, tags))
    return cases


def select(cases, ids):
    """The cases named by ids, in the order given; SystemExit naming an unknown id."""
    by_id = {c.id: c for c in cases}
    out = []
    for i in ids:
        if i not in by_id:
            raise SystemExit(field("no such case: %s" % i))
        out.append(by_id[i])
    return out


# Hard limits for every child process the tools start (Faber's grap once looped to 10 GB).
# RLIMIT_AS is per process, not per pipeline: grap | pic | groff (plus the grops groff
# starts) can reach about 4 GiB together. gs runs afterwards, not alongside them.
LIMIT_MEM = 1 << 30      # RLIMIT_AS, bytes, each process
LIMIT_CPU = 20           # RLIMIT_CPU, seconds, each process
LIMIT_FSIZE = 256 << 20  # RLIMIT_FSIZE, bytes, largest file a child may write
LIMIT_OUTPUT = 64 << 20  # bytes the parent keeps of each of a child's output streams
LIMIT_TIME = 90          # wall clock for a whole case (the pipeline and gs share it)
TAIL = 2048              # bytes of a dying child's stderr that are reported

_MEMORY_WORDS = (b"memoryerror", b"out of memory", b"cannot allocate", b"bad_alloc",
                 b"memory allocation", b"allocation failed", b"vmerror")


def limited_popen_kwargs(mem=LIMIT_MEM, cpu=LIMIT_CPU, fsize=LIMIT_FSIZE):
    """Popen keyword arguments: address space, CPU time, file size and core size capped in
    the child, and a session of its own so that os.killpg reaches everything it starts."""
    def apply():
        resource.setrlimit(resource.RLIMIT_AS, (mem, mem))
        # Soft below hard, so the child gets SIGXCPU (and its own message) before SIGKILL.
        resource.setrlimit(resource.RLIMIT_CPU, (cpu, cpu + 1))
        resource.setrlimit(resource.RLIMIT_FSIZE, (fsize, fsize))
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    return {"preexec_fn": apply, "start_new_session": True}


def signal_name(status):
    try:
        return signal.Signals(-status).name
    except ValueError:
        return "signal %d" % -status


def classify_limit(status, stderr=b"", rusage=None, cpu=LIMIT_CPU, mem=LIMIT_MEM):
    """'cpu', 'memory', 'fsize' or None for a finished child, decided from its exit
    status (negative: killed by a signal), its resource usage (`rusage`, as os.wait4 gives
    it) and the limits it ran under. Standard error is only a hint, used for a child that
    exited with an error or aborted, and it never overrules the status: a child that exited 0,
    or died of a signal that points elsewhere, is not a limit. An address-space limit shows
    only as a failed allocation, so 'memory' from a plain error exit needs the hint.
    The tools exec their children directly, so exit codes 124 and 137 (timeout(1), a killed
    shell: tools/check_platforms.py, tools/snapshot_job.py) are ordinary exit codes here."""
    if status == 0:
        return None
    if status == -signal.SIGXCPU:
        return "cpu"
    if status == -signal.SIGXFSZ:
        return "fsize"
    if rusage is not None:
        used = rusage.ru_utime + rusage.ru_stime
        # The hard CPU limit (soft + 1 s) kills with SIGKILL, so only the CPU time says why.
        if status == -signal.SIGKILL and cpu and used >= cpu:
            return "cpu"
        if status == -signal.SIGKILL and mem and rusage.ru_maxrss * 1024 >= 0.9 * mem:
            return "memory"
    if status < 0 and status not in (-signal.SIGABRT, -signal.SIGSEGV):
        return None  # killed by something else: stderr words cannot say it was a limit
    low = stderr.lower()
    if b"file too large" in low:
        return "fsize"
    if any(w in low for w in _MEMORY_WORDS):
        return "memory"
    return None


def final_limit(reason, status, stderr, rusage, cpu, mem):
    """The limit to report: the group's reason (deadline, output cap) or else the
    classification. A child that died of SIGXCPU or SIGXFSZ was stopped by that limit even
    if the deadline passed in the same moment."""
    found = classify_limit(status, stderr, rusage, cpu, mem)
    if reason == "time" and status in (-signal.SIGXCPU, -signal.SIGXFSZ) and found in ("cpu", "fsize"):
        return found
    return reason or found


def describe(status, stderr=b""):
    """Text for the record of a child killed by a signal: its name and the last 2 KiB of its
    standard error, cleaned for a terminal. Empty for a child that exited."""
    if status >= 0:
        return ""
    tail = stderr[-TAIL:].decode("utf-8", "replace")
    return "killed by %s; last standard error: %s" % (signal_name(status), excerpt(tail))


class _Capture(threading.Thread):
    """Reads one pipe in chunks, keeping at most `cap` bytes. Overflow calls `on_overflow`
    and stops reading; the caller kills the child."""
    def __init__(self, f, cap, on_overflow):
        super().__init__(daemon=True)
        self.f, self.cap, self.on_overflow = f, cap, on_overflow
        self.chunks, self.size, self.overflow = [], 0, False
        self.halt = threading.Event()

    def run(self):
        # Polls with select so that `halt` can end the thread even when a stray holds the
        # pipe open: a thread blocked in read() could not be joined.
        try:
            fd = self.f.fileno()
            while not self.halt.is_set():
                if not _select.select([fd], [], [], 0.1)[0]:
                    continue
                chunk = os.read(fd, 65536)
                if not chunk:
                    return
                self.chunks.append(chunk)
                self.size += len(chunk)
                if self.size > self.cap:
                    self.overflow = True
                    self.on_overflow()
                    return
        except (OSError, ValueError):
            pass  # the pipe was closed under us

    @property
    def data(self):
        return b"".join(self.chunks)[:self.cap]


class _Feed(threading.Thread):
    """Writes `data` to a child's stdin without ever blocking for good: the pipe is
    non-blocking and polled, and the thread ends at `halt` (the child gone, the deadline
    passed) with the pipe closed."""
    def __init__(self, f, data):
        super().__init__(daemon=True)
        self.f, self.data = f, memoryview(data)
        self.halt = threading.Event()

    def run(self):
        try:
            fd = self.f.fileno()
            os.set_blocking(fd, False)
            while self.data and not self.halt.is_set():
                if not _select.select([], [fd], [], 0.1)[1]:
                    continue
                try:
                    n = os.write(fd, self.data[:65536])
                except BlockingIOError:
                    continue
                self.data = self.data[n:]
        except (OSError, ValueError):
            pass  # the child quit early; its status says why
        finally:
            try:
                self.f.close()
            except (OSError, ValueError):
                pass


class Group:
    """Children that run under the limits and one wall-clock deadline (an absolute
    time.monotonic() value). stop() kills every process group; spawn() after a stop kills
    the new child at once. Output streams are read by threads with bounded buffers, so
    two full pipes cannot deadlock the parent."""
    def __init__(self, deadline, max_output=LIMIT_OUTPUT):
        self.max_output = max_output
        self.procs, self.captures, self.feeds = [], [], []
        self.deadline = deadline
        self.stopped_at = None
        self.reason = None
        self.lock = threading.Lock()
        self.timer = threading.Timer(max(0.0, deadline - time.monotonic()), self.stop, ("time",))
        self.timer.daemon = True
        self.timer.start()

    def stop(self, reason):
        with self.lock:
            self.reason = self.reason or reason
            for p in self.procs:
                self._kill(p)

    @staticmethod
    def _kill(p):
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except OSError:
            pass

    def spawn(self, argv, cwd=None, stdin=subprocess.PIPE, mem=LIMIT_MEM, cpu=LIMIT_CPU,
              fsize=LIMIT_FSIZE):
        p = subprocess.Popen(argv, cwd=cwd, stdin=stdin, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, **limited_popen_kwargs(mem, cpu, fsize))
        with self.lock:
            self.procs.append(p)
            if self.reason:
                self._kill(p)
        return p

    def capture(self, f):
        c = _Capture(f, self.max_output, lambda: self.stop("output"))
        self.captures.append(c)
        c.start()
        return c

    def feed(self, f, data):
        """Write `data` to the child's stdin `f` from a thread, then close it."""
        t = _Feed(f, data)
        self.feeds.append(t)
        t.start()
        return t

    def _exited(self, p):
        """Wait until p has exited, without reaping it (so its process group id stays ours
        for the final kill), until the deadline plus a short grace; a child still running at
        the deadline is killed with 'time' as the reason. After an early stop (output cap) the
        wait is at most 5 s. Returns True once p has exited."""
        end = self.deadline + 0.5
        while True:
            try:
                if os.waitid(os.P_PID, p.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT):
                    return True
            except ChildProcessError:
                return True  # already reaped elsewhere
            now = time.monotonic()
            if now >= self.deadline and not self.reason:
                self.stop("time")
            if self.reason:
                self.stopped_at = self.stopped_at or now
                end = min(end, self.stopped_at + 5)
            if now > end:
                return False  # unkillable; nothing more to do
            time.sleep(0.005)

    @staticmethod
    def _reap(p):
        try:
            pid, status, ru = os.wait4(p.pid, os.WNOHANG)
        except ChildProcessError:
            if p.returncode is None:
                p.returncode = -signal.SIGKILL
            return
        if pid:
            p.returncode = os.waitstatus_to_exitcode(status)
            p.rusage = ru

    def finish(self):
        """Wait for the readers and the children (until the deadline), kill what is left and
        reap, never for long. Returns 'time', 'output' or None; a child killed here by the
        deadline after it closed its pipes is 'time' like any other."""
        grace = None  # a stray in a session of its own can hold a pipe open past the kill
        for c in self.captures:
            while c.is_alive():
                c.join(0.1)
                if self.reason and grace is None:
                    grace = time.monotonic() + 1
                if grace is not None and time.monotonic() > grace:
                    break
        for p in self.procs:
            self._exited(p)
        self.timer.cancel()
        if self.timer is not threading.current_thread():
            self.timer.join()
        # Strays are killed while the leaders are still unreaped zombies, so the group ids
        # cannot have been reused.
        self.stop(self.reason or "")
        for p in self.procs:
            self._reap(p)
        for t in self.feeds + self.captures:
            t.halt.set()
        for t in self.feeds + self.captures:
            t.join(1)  # bounded; each polls `halt` every 0.1 s
        busy = {t.f for t in self.feeds + self.captures if t.is_alive()}
        for p in self.procs:
            for f in (p.stdin, p.stdout, p.stderr):
                # Never close an fd a live thread may still poll. The cost is bounded: at
                # most one fd per pipe that a stray still holds, per case, and the file
                # object frees it by refcount once its thread has exited.
                if f and f not in busy:
                    try:
                        f.close()
                    except OSError:
                        pass
        return self.reason or None

    def abort(self):
        self.stop("abort")
        try:
            self.finish()
        except BaseException:
            pass


Result = collections.namedtuple("Result", "returncode stdout stderr limit note")


def run_limited(argv, input=None, cwd=None, timeout=LIMIT_TIME, deadline=None,
                mem=LIMIT_MEM, cpu=LIMIT_CPU, fsize=LIMIT_FSIZE, max_output=LIMIT_OUTPUT):
    """Run argv under the limits. `deadline` (absolute time.monotonic()) wins over `timeout`
    seconds. Returns Result(returncode, stdout, stderr, limit, note): output as bytes, limit
    None, 'memory', 'cpu', 'fsize', 'output' or 'time', note the signal and stderr tail of
    a child that was killed."""
    if deadline is None:
        deadline = time.monotonic() + timeout
    g = Group(deadline, max_output)
    try:
        p = g.spawn(argv, cwd, mem=mem, cpu=cpu, fsize=fsize)
        out, err = g.capture(p.stdout), g.capture(p.stderr)
        g.feed(p.stdin, input or b"")
        reason = g.finish()
    except BaseException:
        g.abort()
        raise
    status = p.returncode if p.returncode is not None else -signal.SIGKILL
    limit = final_limit(reason, status, err.data, getattr(p, "rusage", None), cpu, mem)
    return Result(status, out.data, err.data, limit, describe(status, err.data))

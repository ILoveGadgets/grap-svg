"""Shared helpers for the tools: text for a terminal, the argument parser, and how a
tool reports an error and exits.

Standard library only.
"""
import argparse
import json
import re
import sys


# ---- text for a terminal (BCCB's D67) ---------------------------------------------------
#
# What a person reads carries no control character: a case, a definitions file, a file's
# name and eqnsvg's output are untrusted, and a terminal obeys what it is sent. A control
# character, U+0000 to U+001F or U+007F, is shown as its picture, U+2400 to U+2421, and one
# from U+0080 to U+009F as U+FFFD, one character for one, as eqn_svg::terminal does.

_CONTROL = re.compile("[\x00-\x1f\x7f-\x9f]")
_EXCERPT = re.compile("\r(?!\n)|[\x00-\x08\x0b-\x0c\x0e-\x1f\x7f-\x9f]")
_C1 = re.compile("[\x7f-\x9f]")


def _picture(m):
    c = ord(m.group())
    return chr(0x2400 + c) if c < 0x20 else "\u2421" if c == 0x7f else "\ufffd"


def field(s):
    """Text that must stay on its line: a message, a finding, a file's name, an argument.
    Every control character is pictured, line feeds, carriage returns and tabs too."""
    return _CONTROL.sub(_picture, str(s))


def excerpt(s):
    """A document shown on a terminal: line feeds, tabs and the carriage return of each
    CRLF stay; every other control character is pictured, a carriage return alone too."""
    return _EXCERPT.sub(_picture, s)


def document(s, stream):
    """A document for `stream`: exact on a pipe or a file, an excerpt on a terminal."""
    return excerpt(s) if stream.isatty() else s


def say(*lines, file=None):
    """Print each line of a report or a diagnostic as a field."""
    for line in lines:
        print(field(line), file=file or sys.stdout)


def json_text(value, **kw):
    """JSON with the characters a JSON encoder leaves raw, U+007F to U+009F, escaped too."""
    text = json.dumps(value, ensure_ascii=False, **kw)
    return _C1.sub(lambda m: "\\u%04x" % ord(m.group()), text)


def oserror(e):
    """An OSError as a message: the file's name, then what went wrong."""
    return f"{e.filename}: {e.strerror}" if e.filename is not None else str(e)


class ArgumentParser(argparse.ArgumentParser):
    """argparse, cleaned: the program's name (a file's name) is pictured in the usage
    line, the help and every error, and so is what an error echoes back."""

    def __init__(self, *args, **kw):
        super().__init__(*args, **kw)
        self.prog = field(self.prog)

    def _print_message(self, message, file=None):
        super()._print_message(excerpt(message) if message else message, file)

    def error(self, message):
        self.print_usage(sys.stderr)
        self.exit(2, f"{self.prog}: error: {field(message)}\n")


def die(tool, message, code=2):
    say(f"{tool}: {message}", file=sys.stderr)
    sys.exit(code)


def run(tool, main, *args):
    """Run a tool's `main`: an unreadable file, or any error not foreseen, is one cleaned
    line on standard error and exit 2, never a traceback."""
    try:
        main(*args)
    except OSError as e:
        die(tool, oserror(e))
    except Exception as e:
        die(tool, f"{type(e).__name__}: {e}")


def load_cases(path, tool="toollib"):
    try:
        with open(path, encoding="utf-8") as f:
            return [json.loads(l) for l in f if l.strip()]
    except OSError as e:
        die(tool, oserror(e))

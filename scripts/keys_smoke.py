#!/usr/bin/env python3
"""End-to-end key-binding smoke test for beeswax.

Launches the real binary in a pseudo-terminal, sends keystrokes, and checks the
resulting model by reading the saved .bwx file. Checking the save file rather
than the screen keeps the assertions about behaviour instead of pixels.

    python3 scripts/keys_smoke.py [--bin path/to/beeswax] [-v]

Exits 0 if every check passes, 1 otherwise.

Two things make this harness work, and both are easy to get wrong:

1. beeswax blocks at startup until the terminal answers crossterm's
   `supports_keyboard_enhancement()` probe. It writes `CSI ? u`, then `CSI c`,
   and waits. A harness that never replies captures a blank screen and looks
   like a broken binding rather than a stalled process. Reply with:
     * `\\x1b[?1;2c`             -> plain-terminal path. Alt+<key> arrives as a
                                    raw ESC prefix; Ctrl+H/Ctrl+J collapse to
                                    Backspace/Enter.
     * `\\x1b[?1u\\x1b[?1;2c`     -> enhanced path. Keys go as CSI-u, e.g.
                                    `\\x1b[111;4u` for Alt+Shift+o. Both replies
                                    are needed; the `?1u` alone is not enough.

2. Several dialogs have multi-stage confirms that are tedious to drive, so
   fixtures are built by editing the save file directly: a 9-byte header
   (b"BWX\\0" + u32 LE schema version + plain/encrypted flag) then JSON.
"""

import argparse
import calendar as calmod
import datetime
import fcntl
import io
import json
import os
import pty
import re
import shutil
import signal
import struct
import sys
import tempfile
import termios
import threading
import time
import zoneinfo

SCHEMA_VERSION = 3
REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def crate_version():
    """The version in Cargo.toml.

    Read rather than written down, so that a check which holds the app to its
    own version keeps doing that after the next bump instead of becoming a
    check that the literal has not been edited.
    """
    with io.open(os.path.join(REPO, "Cargo.toml"), encoding="utf-8") as handle:
        for line in handle:
            match = re.match(r'\s*version\s*=\s*"([^"]+)"', line)
            if match:
                return match.group(1)
    raise SystemExit("keys_smoke: no version in Cargo.toml")


VERSION = crate_version()

ENTER = "\r"
ESC = "\x1b"
TAB = "\t"
F1 = "\x1b[11~"
F2 = "\x1b[12~"
F3 = "\x1b[13~"
F4 = "\x1b[14~"
F5 = "\x1b[15~"
F6 = "\x1b[17~"
INS = "\x1b[2~"
DEL = "\x1b[3~"
PGUP = "\x1b[5~"
PGDN = "\x1b[6~"
UP = "\x1b[A"
DOWN = "\x1b[B"
RIGHT = "\x1b[C"
LEFT = "\x1b[D"
F10 = "\x1b[21~"
F8 = "\x1b[19~"
F9 = "\x1b[20~"
CTRL_S = "\x13"
CTRL_P = "\x10"
# Undo and redo, as the terminal sends them: the suite needs both to prove a
# cancelled dialog left no step on either stack.
CTRL_Z = "\x1a"
CTRL_Y = "\x19"
# Shift+Tab, and the two keys that mean "first" and "last" in a dialog.
BACKTAB = "\x1b[Z"
HOME = "\x1b[H"
END = "\x1b[F"
GG = ["g", "g"]


def alt(ch):
    """Alt+<ch> as a plain terminal sends it: ESC prefix."""
    return ESC + ch


def csi_u(code, mods):
    """A key in the enhanced (Kitty) encoding. mods = 1 + shift(1) + alt(2) + ctrl(4)."""
    return "\x1b[%d;%du" % (code, mods)


# Shift+Enter is the one binding in the app a plain terminal cannot send: it has
# no encoding for it, so Shift+Enter and Enter are both "\r" and the modifier is
# lost. Every check that uses it has to run enhanced.
S_ENTER = csi_u(13, 2)


class Beeswax:
    def __init__(self, binary):
        self.binary = binary

    def run(self, path, keys, enhanced=False, keep=False, delay=0.10, boot=0.5,
            rows=40, cols=140, save=True, fresh=False, tz=None):
        """Send `keys`, save, and kill. Returns the raw terminal output.

        `tz` sets TZ for the app only, in the child after the fork, so the
        parent's own idea of the date is left alone. chrono reads TZ, so this
        is how a check pins the clock the app is reading to a known zone.

        `rows`/`cols` size the pty. A page is one window, so anything that
        pages can only be checked against a window of a known height.

        `save=False` leaves off the trailing Ctrl+S, for a screen meant to be
        read half-finished: a save confirms a pending inline edit, so a dialog
        in mid-create cannot be photographed with one.

        `fresh=True` returns one frame instead of all of them. ratatui emits
        only the cells that changed, so replaying the whole stream shows the
        union of every frame -- a dialog that shrank leaves its old rows
        standing, and one that grew reads as if its list had scrolled. A resize
        makes ratatui redraw the lot, so the output after one is a single frame.
        """
        if os.path.exists(path) and not keep:
            os.remove(path)
        pid, fd = pty.fork()
        if pid == 0:                                    # child
            os.environ["TERM"] = "xterm-256color"
            if tz:
                os.environ["TZ"] = tz
            try:
                os.execv(self.binary, [self.binary, path])
            except OSError as exc:                      # pragma: no cover
                os.write(2, str(exc).encode())
                os._exit(1)
        def winsz(r, c):
            fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", r, c, 0, 0))
        winsz(rows, cols)

        chunks = []
        stop = threading.Event()

        def reader():
            while not stop.is_set():
                try:
                    data = os.read(fd, 65536)
                except OSError:
                    break
                if not data:
                    break
                chunks.append(data)

        thread = threading.Thread(target=reader, daemon=True)
        thread.start()
        time.sleep(0.3)
        os.write(fd, b"\x1b[?1u\x1b[?1;2c" if enhanced else b"\x1b[?1;2c")
        time.sleep(boot)
        for key in keys:
            os.write(fd, key.encode() if isinstance(key, str) else key)
            time.sleep(delay)
        if save:
            os.write(fd, CTRL_S.encode())
            time.sleep(0.4)
        mark = 0
        if fresh:
            # One column narrower and back: the width the screen is read at is
            # the width it started with.
            winsz(rows, cols - 1)
            time.sleep(0.25)
            mark = len(chunks)
            winsz(rows, cols)
            time.sleep(0.5)
        stop.set()
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        try:
            os.close(fd)
        except OSError:
            pass
        return b"".join(chunks[mark:])


ANSI = re.compile(
    r"\x1b\[[0-9;?]*[a-zA-Z]|\x1b\][^\x07]*\x07|\x1b[=>()][0-9A-Za-z]?|\x1b[a-zA-Z]")


def screen(data, rows=40, cols=140):
    """Replay the terminal writes into a character grid.

    ratatui only emits the cells that changed, so the visible screen is the
    accumulation of every write in order rather than any single frame.
    """
    text = data.decode("utf-8", "replace")
    grid = [[" "] * cols for _ in range(rows)]
    row = col = 0
    i = 0
    while i < len(text):
        char = text[i]
        if char == "\x1b":
            match = ANSI.match(text, i)
            if match:
                token = match.group(0)
                if token.endswith("H"):          # CSI row;col H -- cursor move
                    parts = token[2:-1].split(";")
                    row = (int(parts[0]) - 1) if parts[0] else 0
                    col = (int(parts[1]) - 1) if len(parts) > 1 and parts[1] else 0
                i = match.end()
                continue
            i += 1
            continue
        if char == "\r":
            col = 0
        elif char == "\n":
            row += 1
            col = 0
        else:
            if 0 <= row < rows and 0 <= col < cols:
                grid[row][col] = char
            col += 1
        i += 1
    return "\n".join("".join(r).rstrip() for r in grid)


def selected(data, needle, rows=40, cols=140):
    """The text of the cells drawn in the selected style, on the row with
    `needle` in it.

    `screen` above keeps characters and throws every attribute away, which is
    enough for nearly everything the suite asks -- but a caret is a style and
    not a character, so to `screen` an open field and a closed one are the
    same row.  This replays the same writes keeping each cell's colour state
    and reports which cells the theme has picked out, so a closed setting
    (the whole value selected) can be told from an open one (a single cell,
    wherever the caret is).

    Selection repaints a cell's background, while a *label's* selection
    repaints only its foreground; so the label's own background is the thing
    to measure every other cell against.  A theme that selects with the
    terminal's reverse attribute instead is caught by the second test.
    """
    text = data.decode("utf-8", "replace")
    grid = [[" "] * cols for _ in range(rows)]
    sgr  = [[""] * cols for _ in range(rows)]
    row = col = 0
    cur = ""
    i = 0
    while i < len(text):
        char = text[i]
        if char == "\x1b":
            match = ANSI.match(text, i)
            if match:
                token = match.group(0)
                if token.endswith("H"):
                    parts = token[2:-1].split(";")
                    row = (int(parts[0]) - 1) if parts[0] else 0
                    col = (int(parts[1]) - 1) if len(parts) > 1 and parts[1] else 0
                elif token.endswith("m") and token.startswith("\x1b["):
                    body = token[2:-1]
                    cur = "" if body in ("", "0") else body
                i = match.end()
                continue
            i += 1
            continue
        if char == "\r":
            col = 0
        elif char == "\n":
            row += 1
            col = 0
        else:
            if 0 <= row < rows and 0 <= col < cols:
                grid[row][col] = char
                sgr[row][col]  = cur
            col += 1
        i += 1

    hit = None
    for r in range(rows):
        if needle in "".join(grid[r]):
            hit = r
    if hit is None:
        return None

    def background(state):
        parts = state.split(";")
        for n in range(len(parts)):
            if parts[n] == "48":
                return ";".join(parts[n:n + 5])
        return ""

    def reversed_(state):
        return "7" in state.split(";")

    start = "".join(grid[hit]).index(needle)
    label = sgr[hit][start]

    def picked(state):
        # A cell nothing ever wrote to carries no state at all, and is not
        # part of the row whatever the comparison would make of it.
        if not state:
            return False
        return (background(state) != background(label)
                or (reversed_(state) and not reversed_(label)))

    return "".join(grid[hit][c] for c in range(cols) if picked(sgr[hit][c]))


def read_save(path):
    raw = open(path, "rb").read()
    if raw[:4] != b"BWX\0":
        raise AssertionError("not a .bwx file: %r" % raw[:16])
    return json.loads(raw[9:].decode("utf-8"))


def write_save(path, data):
    with open(path, "wb") as handle:
        handle.write(b"BWX\0" + struct.pack("<I", SCHEMA_VERSION) + b"\x00")
        handle.write(json.dumps(data).encode("utf-8"))


def box_names(out):
    """The names in a category dialog's list, top to bottom.

    The two pickers draw a row as " <marker>|<indent><kind> <name>" inside a
    bordered box, so a list row is the one shape with two inner bars: the box
    edges, the marker column's bar, and nothing else. Which row the inline
    create row sits on is the whole of what o and O say to the eye, and it is
    not something an indent alone can show.
    """
    names = []
    for line in out.split("\n"):
        parts = line.split("\u2502")
        if len(parts) == 4 and parts[2].strip():
            names.append(parts[2].strip())
    return names


def flat_categories(cats, depth=0, acc=None):
    """The category tree as indented lines, in Category Manager order."""
    if acc is None:
        acc = []
    for cat in cats:
        acc.append("  " * depth + cat["name"])
        flat_categories(cat.get("children", []), depth + 1, acc)
    return acc


class Fixtures:
    """Save files with extra views/sections, built by editing JSON directly."""

    def __init__(self, app, workdir):
        self.app = app
        self.workdir = workdir
        self._base = None
        self._item_base = None

    def base(self):
        if self._base is None:
            path = os.path.join(self.workdir, "_base.bwx")
            self.app.run(path, [])
            self._base = read_save(path)
        return json.loads(json.dumps(self._base))

    def make(self, path, views=1, sections=1):
        data = self.base()
        next_id = data["next_id"]
        view = data["views"][0]
        template = view["sections"][0]
        for i in range(1, sections):
            section = json.loads(json.dumps(template))
            section["id"] = next_id
            next_id += 1
            section["name"] = "Section%d" % (i + 1)
            view["sections"].append(section)
        for i in range(1, views):
            extra = json.loads(json.dumps(view))
            extra["id"] = next_id
            next_id += 1
            extra["name"] = "View%d" % (i + 1)
            data["views"].append(extra)
        data["next_id"] = next_id
        write_save(path, data)
        return data

    def cats(self, path, n):
        """The default tree plus n flat children of MAIN, C00..C(n-1).

        Appended rather than substituted: the view's sections name category
        ids, so replacing MAIN's children leaves them pointing at nothing.
        """
        data = self.base()
        next_id = data["next_id"]
        kids = data["categories"][0]["children"]
        template = kids[0]
        for i in range(n):
            cat = json.loads(json.dumps(template))
            cat["id"] = next_id
            next_id += 1
            cat["name"] = "C%02d" % i
            cat["kind"] = "Standard"
            cat["children"] = []
            kids.append(cat)
        data["next_id"] = next_id
        write_save(path, data)
        return data

    def sections(self, path, nsec, nitem):
        """nsec sections, each showing the same nitem items.

        Paging is measured in screen rows, and a view with one section has no
        rows the cursor does not stop on. The section heads and the blank line
        between sections are exactly what a page has to count correctly, so a
        fixture that has them is the only one that can tell the two apart.
        """
        data = self.item_base()
        next_id = data["next_id"]
        view = data["views"][0]
        template = view["sections"][0]
        for i in range(1, nsec):
            section = json.loads(json.dumps(template))
            section["id"] = next_id
            next_id += 1
            section["name"] = "Section%d" % (i + 1)
            view["sections"].append(section)
        out = []
        for i in range(nitem):
            item = json.loads(json.dumps(data["items"][0]))
            item["id"] = next_id
            next_id += 1
            item["text"] = "I%02d" % i
            out.append(item)
        data["items"] = out
        data["next_id"] = next_id
        write_save(path, data)
        return data

    def std_column(self, path, nkids=4, deep=False):
        """One Standard column over a category with `nkids` children.

        F3 in a Standard column opens Select Category, which lists the column
        head and its descendants; a Date column opens the calendar instead.
        Cloned from a category already in the tree so the fields stay in step
        with the schema.

        `deep` gives the first child a child of its own, so there is a row in
        the list with descendants under it -- which is the only case where
        "the row after the cursor" and "the row the new sibling lands on"
        differ.
        """
        data     = self.item_base()
        next_id  = data["next_id"]
        kids     = data["categories"][0]["children"]
        template = next(c for c in kids if c["kind"] == "Standard")

        def clone(name, children):
            nonlocal next_id
            cat = json.loads(json.dumps(template))
            cat["id"]       = next_id
            cat["name"]     = name
            cat["children"] = children
            next_id += 1
            return cat

        subs = [clone("K%d" % i, []) for i in range(nkids)]
        if deep and subs:
            subs[0]["children"] = [clone("G0", [])]
        head = clone("Topic", subs)
        kids.append(head)
        # Columns live in the sections, one `Column` each, linked so that the
        # set behaves as the single view-wide list it replaced.
        for sec in data["views"][0]["sections"]:
            sec["columns"] = [{
                "id": next_id, "name": "Topic", "cat_id": head["id"],
                "width": 14, "format": "NameOnly", "date_fmt": None,
                "linked": True,
            }]
            sec["left_count"] = 0
        next_id += 1
        # The id the app will hand the next category it creates, which is how a
        # check names a category it has not seen yet.
        data["next_id"] = next_id
        write_save(path, data)
        return data

    def item_base(self):
        """A save holding one item, as the template for cloning many."""
        if self._item_base is None:
            path = os.path.join(self.workdir, "_item.bwx")
            self.app.run(path, ["o", "I", ENTER])
            self._item_base = read_save(path)
        return json.loads(json.dumps(self._item_base))

    def items(self, path, n):
        """n items in the first section, named I00..I(n-1).

        Typing them would cost a second a piece; paging needs more items than
        fit on a screen, so they are cloned into the save instead.
        """
        data = self.item_base()
        next_id = data["next_id"]
        template = data["items"][0]
        out = []
        for i in range(n):
            item = json.loads(json.dumps(template))
            item["id"] = next_id
            next_id += 1
            item["text"] = "I%02d" % i
            out.append(item)
        data["items"] = out
        data["next_id"] = next_id
        write_save(path, data)
        return data


class Checks:
    def __init__(self, verbose=False):
        self.passed = 0
        self.failed = []
        self.verbose = verbose

    def section(self, name):
        print("\n%s" % name)

    def check(self, label, actual, expected):
        ok = actual == expected
        if ok:
            self.passed += 1
        else:
            self.failed.append(label)
        print("  %-44s %s" % (label, "PASS" if ok else "FAIL"))
        if not ok or self.verbose:
            print("      expected: %r" % (expected,))
            print("      actual:   %r" % (actual,))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", default=os.path.join(REPO, "target", "debug", "beeswax"))
    parser.add_argument("-v", "--verbose", action="store_true")
    args = parser.parse_args()

    if not os.path.exists(args.bin):
        sys.exit("binary not found: %s\nrun `cargo build` first" % args.bin)

    app = Beeswax(args.bin)
    checks = Checks(args.verbose)
    workdir = tempfile.mkdtemp(prefix="beeswax-keys-")
    fixtures = Fixtures(app, workdir)
    path = lambda name: os.path.join(workdir, name)

    def cats(keys, enhanced=False):
        target = path("cats.bwx")
        app.run(target, keys, enhanced=enhanced)
        return flat_categories(read_save(target)["categories"])

    # The default tree is MAIN > (Entry, When, Done, Initial Section); `gg`
    # puts the cursor on MAIN, so one `j` reaches Entry and two reach When.
    checks.section("Category Manager -- create (vi o/O, as in VimOutliner)")
    checks.check("o  -> sibling below",
                 cats([F9] + GG + ["j", "j", "o"] + list("ZZ") + [ENTER])[3], "  ZZ")
    checks.check("O  -> sibling above",
                 cats([F9] + GG + ["j", "O"] + list("ZZ") + [ENTER])[1], "  ZZ")
    checks.check("o on a root -> first child",
                 cats([F9] + GG + ["o"] + list("ZZ") + [ENTER])[1], "  ZZ")
    checks.check("O on a root -> first child too",
                 cats([F9] + GG + ["O"] + list("ZZ") + [ENTER])[1], "  ZZ")

    checks.section("Category Manager -- level and order")
    checks.check(">> demote", cats([F9] + GG + ["j", "j", ">", ">"])[2], "    When")
    checks.check("<< after >> round trips",
                 cats([F9] + GG + ["j", "j", ">", ">", "<", "<"])[2], "  When")
    # Level and order are Ctrl+direction here, matching the View screen, where
    # Ctrl moves a column. 0x0c / 0x08 / 0x0a / 0x0b are Ctrl+l/h/j/k.
    checks.check("Ctrl+l demote", cats([F9] + GG + ["j", "j", "\x0c"])[2], "    When")
    checks.check("Ctrl+h after Ctrl+l round trips",
                 cats([F9] + GG + ["j", "j", "\x0c", "\x08"])[2], "  When")
    checks.check("Ctrl+Right demote",
                 cats([F9] + GG + ["j", "j", "\x1b[1;5C"])[2], "    When")
    checks.check("Ctrl+j move down", cats([F9] + GG + ["j", "\x0a"])[1], "  When")
    checks.check("Ctrl+k move up", cats([F9] + GG + ["j", "j", "\x0b"])[1], "  When")
    checks.check("Ctrl+Down move down",
                 cats([F9] + GG + ["j", "\x1b[1;5B"])[1], "  When")
    checks.check("Ctrl+k on the first sibling is inert",
                 cats([F9] + GG + ["j", "\x0b"])[1], "  Entry")
    # Alt no longer reaches these verbs, and must not fall through to the bare
    # keys either: Alt+l once demoted, so a stale habit should do nothing.
    checks.check("Alt+l is inert here",
                 cats([F9] + GG + ["j", "j", alt("l")])[2], "  When")

    # Terminals disagree on how a shifted letter is reported: the shifted
    # codepoint, the base codepoint plus a SHIFT flag, or base:shifted. All
    # three have to reach the same binding.
    checks.section("Category Manager -- shift encodings for O")
    for label, key in [("shifted code  (CSI 79;2u)", csi_u(79, 2)),
                       ("base + SHIFT  (CSI 111;2u)", csi_u(111, 2)),
                       ("base:shifted  (CSI 111:79;2u)", "\x1b[111:79;2u")]:
        checks.check(label,
                     cats([F9] + GG + ["j", key] + list("ZZ") + [ENTER], enhanced=True)[1],
                     "  ZZ")

    checks.section("View screen -- sections and columns")

    def insert_field(keys, enhanced=False):
        out = app.run(path("view.bwx"), keys, enhanced=enhanced)
        for line in screen(out).split("\n"):
            if "Insert:" in line:
                return line.split("Insert:")[1].split()[0]
        return "NO DIALOG"

    def titles(keys):
        """Dialog frame titles currently on screen."""
        text = screen(app.run(path("view.bwx"), keys))
        found = []
        for name in ("Section Add", "Choose Category", "Column Add", "Choices",
                     "Add Column Right", "Add Column Left",
                     "Add Section Below", "Add Section Above"):
            if name in text:
                found.append(name)
        return found

    # Alt+direction is the quick add on that side: a category picker, and the
    # structure appears as soon as a category is chosen. No form either way.
    # Each quick add names its direction in the frame title.
    checks.check("Alt+j opens only the section picker, titled Below",
                 titles([alt("j")]), ["Add Section Below"])
    checks.check("Alt+k opens only the section picker, titled Above",
                 titles([alt("k")]), ["Add Section Above"])
    checks.check("the section picker says what it is selecting",
                 "Select category for section" in screen(
                     app.run(path("view.bwx"), [alt("j")])), True)
    checks.check("Alt+l opens the quick add, right",
                 titles([alt("l")]), ["Add Column Right"])
    checks.check("Alt+h opens the quick add, left",
                 titles([alt("h")]), ["Add Column Left"])
    # Alt+arrow is an alias for each, for hands that reach for the arrows.
    checks.check("Alt+Down adds a section below",
                 titles(["\x1b[1;3B"]), ["Add Section Below"])
    checks.check("Alt+Up adds a section above",
                 titles(["\x1b[1;3A"]), ["Add Section Above"])
    checks.check("Alt+Right adds a column right",
                 titles(["\x1b[1;3C"]), ["Add Column Right"])
    checks.check("Alt+Left adds a column left",
                 titles(["\x1b[1;3D"]), ["Add Column Left"])

    def view_sections(keys):
        target = path("secs2.bwx")
        app.run(target, keys)
        return [sec["name"] for sec in read_save(target)["views"][0]["sections"]]

    checks.check("Alt+j adds a section below",
                 view_sections([alt("j"), "j", ENTER]), ["Initial Section", "Entry"])
    checks.check("Alt+k adds a section above",
                 view_sections([alt("k"), "j", ENTER]), ["Entry", "Initial Section"])
    checks.check("Esc adds nothing",
                 view_sections([alt("j"), "j", ESC]), ["Initial Section"])

    def columns(keys):
        target = path("cols.bwx")
        # Quick add inserts on Enter, with no form to confirm afterwards.
        add = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
        app.run(target, add + keys)
        return [col["name"] for col in read_save(target)["views"][0]["sections"][0]["columns"]]

    checks.check("Alt+l adds columns", columns([]), ["Entry", "When"])
    # Moving is Ctrl+direction. Ctrl+H arrives as 0x08 in a plain terminal,
    # which crossterm still reports as Ctrl+h rather than Backspace.
    checks.check("Ctrl+h moves a column left",
                 columns(["l", "l", "\x08"]), ["When", "Entry"])
    checks.check("Ctrl+Left moves a column left",
                 columns(["l", "l", "\x1b[1;5D"]), ["When", "Entry"])
    checks.check("Ctrl+l moves a column right",
                 columns(["h", "\x0c"]), ["When", "Entry"])
    checks.check("Ctrl+Right moves a column right",
                 columns(["h", "\x1b[1;5C"]), ["When", "Entry"])
    checks.check("Backspace is not Ctrl+h and moves nothing",
                 columns(["l", "l", "\x7f"]), ["Entry", "When"])

    # A column has to cross the main section in both directions.  The split is
    # view.left_count: columns[0..left_count] render left of the item column,
    # so crossing changes that count and leaves the vector alone.
    def layout(keys):
        target = path("cols.bwx")
        add = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
        app.run(target, add + keys)
        v = read_save(target)["views"][0]
        sec0 = v["sections"][0]
        return (sec0["left_count"], [col["name"] for col in sec0["columns"]])

    checks.check("both columns start right of the main section",
                 layout([]), (0, ["Entry", "When"]))
    # The leftmost column has no neighbour to swap with -- crossing is its only
    # move left, and testing "already leftmost" first used to swallow it.
    checks.check("the leftmost column crosses to the left",
                 layout(["h", "\x08"]), (1, ["Entry", "When"]))
    checks.check("and crosses back",
                 layout(["h", "\x08", "\x0c"]), (0, ["Entry", "When"]))
    checks.check("every column can end up on the left",
                 layout(["\x08", "\x08", "l", "l", "\x08"]), (2, ["When", "Entry"]))
    # The mirror: last in the vector and still with the main section to cross.
    checks.check("the last of them crosses back right",
                 layout(["\x08", "\x08", "l", "l", "\x08", "\x0c"]), (1, ["When", "Entry"]))

    checks.section("Column Reposition mode")

    CH, CL, CZ = "\x08", "\x0c", "\x1a"       # Ctrl+h / Ctrl+l / Ctrl+z
    COL_ADD    = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
    MENU_COL_MOVE = [alt("v"), "c", "p"]      # View > Column > Re&position
    BASE_COLS  = (0, ["Entry", "When"])
    SWAPPED    = (0, ["When", "Entry"])

    def col_screen(keys):
        """The whole View screen after `keys`, with two columns and one item."""
        item = ["o"] + list("Buy milk") + [ENTER]
        return screen(app.run(path("cols.bwx"), item + COL_ADD + keys,
                              save=False, cols=100)).split("\n")

    def col_menu_row(label):
        """The open Column panel's line carrying `label`."""
        for r in col_screen([alt("v"), "c"]):
            if "\u2502" in r and label in r:
                return " ".join(r.split("\u2502")[-2].split())
        return ""

    # Ctrl+h and Ctrl+l recorded no undo step whatever, so a u pressed to take a
    # column move back reached past it to the column's creation and deleted the
    # column instead.  Both of these failed as (0, ["Entry"]) before.
    checks.check("Ctrl+h is an undo step of its own, which it was not",
                 layout(["l", "l", CH, "u"]), BASE_COLS)
    checks.check("and so is crossing the main section",
                 layout(["h", CH, "u"]), BASE_COLS)

    # The entry carries the name the Item and Category menus give the same move.
    checks.check("the entry is called Reposition, as the other two are",
                 col_menu_row("eposition"), "Reposition")
    checks.check("the mode takes the status line over while it lasts",
                 (col_screen(["l", "l"] + MENU_COL_MOVE)[0],
                  "View: " in col_screen(["l", "l"] + MENU_COL_MOVE + [ENTER])[0]),
                 (" Moving: h/l or \u2190/\u2192 to place the column,"
                  " Enter to keep it, Esc to put it back.",
                  True))
    # The mark takes the first cell of the header name, a column having no
    # indicator of its own to stand down the way an item has a bullet.
    def head_cell(keys):
        for r in col_screen(keys):
            if "Entry" in r and "When" in r:
                return r.split()[-2:]
        return []
    checks.check("the travelling column wears a mark in its header",
                 (head_cell(["l", "l"] + MENU_COL_MOVE),
                  head_cell(["l", "l"] + MENU_COL_MOVE + [ENTER])),
                 (["Entry", "\u2194When"], ["Entry", "When"]))

    # The walk is one edit held open, as the other two are.
    checks.check("Esc puts the column back where the walk started",
                 (layout(["l", "l"] + MENU_COL_MOVE + ["h"]),
                  layout(["l", "l"] + MENU_COL_MOVE + ["h", ESC])),
                 (SWAPPED, BASE_COLS))
    # Three steps: a swap, then a crossing, then a press with nowhere to go.
    checks.check("the whole walk is a single undo step",
                 [layout(["l", "l"] + MENU_COL_MOVE + ["h", "h", "h", ENTER] + ["u"] * n)
                  for n in (0, 1)],
                 [(1, ["When", "Entry"]), BASE_COLS])
    # These two need the Ctrl+h underneath to be worth anything: the one u has
    # to reach past the walk to a real edit, and finds it only if the walk left
    # nothing of its own on the stack.
    checks.check("a walk that ends in the layout it began in is no edit at all",
                 layout(["l", "l", CH] + MENU_COL_MOVE + ["l", "h", ENTER, "u"]),
                 BASE_COLS)
    checks.check("and an abandoned one leaves the stack as it found it",
                 layout(["l", "l", CH] + MENU_COL_MOVE + ["h", ESC, "u"]), BASE_COLS)
    checks.check("a save mid-walk commits the walk",
                 layout(["l", "l"] + MENU_COL_MOVE + ["h", CTRL_S, ESC]), SWAPPED)
    # Unlike the Category Manager's, this mode is dispatched above the undo
    # chords, so Ctrl+Z cannot be reached from inside it at all -- which is why
    # it needs no guard against undoing the state its Esc would put back.
    checks.check("undo cannot be reached from inside the mode",
                 layout(["l", "l"] + MENU_COL_MOVE + ["h", CZ, ENTER]), SWAPPED)

    # `O` anchors the cursor one row up so confirm() inserts before it. Backing
    # out of the create has to undo that anchor, on both exit paths, or the
    # cursor creeps upward every time.
    checks.section("View screen -- O leaves the cursor where it was")

    THREE = (["o"] + list("AAA") + [ENTER] + ["o"] + list("BBB") + [ENTER]
             + ["o"] + list("CCC") + [ENTER])

    def cursor_after(keys, enhanced=False):
        target = path("above.bwx")
        app.run(target, THREE + keys, enhanced=enhanced)
        view = read_save(target)["views"][0]
        return (view["cursor_section"], view["cursor_item"])

    def items_after(keys):
        target = path("above.bwx")
        app.run(target, THREE + keys)
        return [i["text"] for i in read_save(target)["items"]]

    checks.check("k puts the cursor on the middle item", cursor_after(["k"]), (0, 1))
    checks.check("O then Esc restores it", cursor_after(["k", "O", ESC]), (0, 1))
    checks.check("O then Enter on an empty buffer restores it",
                 cursor_after(["k", "O", ENTER]), (0, 1))
    # The first item anchors on the section head rather than an item.
    checks.check("O then Esc restores it on the first item",
                 cursor_after(["k", "k", "O", ESC]), (0, 0))
    # Confirming still inserts above and lands on the new item.
    checks.check("O then text inserts above",
                 items_after(["k", "O"] + list("NEW") + [ENTER]),
                 ["AAA", "NEW", "BBB", "CCC"])
    checks.check("O then text leaves the cursor on the new item",
                 cursor_after(["k", "O"] + list("NEW") + [ENTER]), (0, 1))

    # Enter is layer 2's twin of j, so it moves wherever there is nothing to
    # confirm. It renamed in the Category Manager until 2c29f2c, which cost the
    # pair and bought nothing: F2 and i already rename.
    checks.section("Enter and Shift+Enter move, where nothing needs confirming")

    BASE = ["MAIN", "  Entry", "  When", "  Done", "  Initial Section"]
    # gg puts the cursor on MAIN, so Enter twice reaches When and three js reach
    # Done. Renaming after the move is what proves where the move landed -- a
    # cursor read would not survive the save.
    checks.check("CatMgr: Enter does not rename",
                 cats([F9] + GG + [ENTER, "Q", ENTER]), BASE)
    checks.check("CatMgr: Enter moves down",
                 cats([F9] + GG + [ENTER, ENTER, F2, "Q", ENTER])[2], "  QWhen")
    checks.check("CatMgr: Shift+Enter moves up",
                 cats([F9] + GG + ["j", "j", "j", S_ENTER, F2, "Q", ENTER],
                      enhanced=True)[2], "  QWhen")
    # Without the Shift+Enter the rename lands a row lower, so the check above
    # is measuring the move and not just the rename.
    checks.check("CatMgr: and one row lower without it",
                 cats([F9] + GG + ["j", "j", "j", F2, "Q", ENTER],
                      enhanced=True)[3], "  QDone")
    checks.check("CatMgr: F2 still renames",
                 cats([F9] + GG + ["j", F2, "Q", ENTER])[1], "  QEntry")
    checks.check("CatMgr: i still renames",
                 cats([F9] + GG + ["j", "i", "Q", ENTER])[1], "  QEntry")
    # The View screen always behaved; the binding is just unreachable in a plain
    # terminal, so only an enhanced run can guard it.
    checks.check("View: Enter moves down", cursor_after(["k", ENTER]), (0, 2))
    checks.check("View: Shift+Enter moves up",
                 cursor_after(["k", S_ENTER], enhanced=True), (0, 0))

    # Ctrl+F was ten calls to the single-step closure, on every list, whatever
    # the window held: handle_vi_list was only ever handed `down`/`up`, and
    # PgDn lived in each caller's own match. Both go through `pgdn` now.
    checks.section("A page is one window, on every list")

    C_F, C_B = "\x06", "\x02"

    def cat_land(keys, rows, enhanced=False):
        """Where the keys leave the Category Manager cursor, by renaming it."""
        target = path("page_cats.bwx")
        fixtures.cats(target, 40)
        app.run(target, [F9] + keys + [F2, "Q", ENTER], keep=True, rows=rows,
                enhanced=enhanced)
        hit = [r.strip() for r in flat_categories(read_save(target)["categories"])
               if r.strip().startswith("Q")]
        return hit[0] if hit else "NONE"

    def item_cursor(keys, rows):
        target = path("page_items.bwx")
        fixtures.items(target, 40)
        app.run(target, keys, keep=True, rows=rows)
        view = read_save(target)["views"][0]
        return (view["cursor_section"], view["cursor_item"])

    def pane(keys, rows, build):
        target = path("page_pane.bwx")
        build(target)
        return screen(app.run(target, keys, keep=True, rows=rows), rows=rows)

    # Expected is what the page key itself does, so these say "the two agree"
    # rather than naming a row, and survive a change to the chrome.
    checks.check("CatMgr: Ctrl+F goes where PgDn goes",
                 cat_land(GG + [C_F], 40), cat_land(GG + [PGDN], 40))
    checks.check("CatMgr: and in a 14-row window too",
                 cat_land(GG + [C_F], 14), cat_land(GG + [PGDN], 14))
    checks.check("CatMgr: Ctrl+B goes where PgUp goes",
                 cat_land(["G", C_B], 40), cat_land(["G", PGUP], 40))
    # The whole point: the distance is the window, not a number. Without this
    # the pair above would still pass if both were hardcoded to the same number.
    checks.check("CatMgr: a short window pages less than a tall one",
                 cat_land(GG + [PGDN], 14) != cat_land(GG + [PGDN], 40), True)
    checks.check("CatMgr: j ten times is still ten rows, not a page",
                 cat_land(GG + ["j"] * 10, 40), "QC05")

    checks.check("View: Ctrl+F goes where PgDn goes",
                 item_cursor(GG + [C_F], 40), item_cursor(GG + [PGDN], 40))
    checks.check("View: and in a 20-row window too",
                 item_cursor(GG + [C_F], 20), item_cursor(GG + [PGDN], 20))
    checks.check("View: a short window pages less than a tall one",
                 item_cursor(GG + [PGDN], 20) != item_cursor(GG + [PGDN], 40), True)

    # A page is a count of screen rows, and the two only differ where the view
    # has rows the cursor does not stop on. One section has none; four sections
    # have three blank lines and four heads. Paging the same distance in both is
    # what says the count is of rows -- counting cursor stops instead moved a
    # window plus one row per section break crossed.
    # Both fixtures must hold more than two windows of rows, or the cursor
    # clamps at the end of the view and the two agree for the wrong reason.
    CHROME, BARE = (8, 10), (1, 100)

    def view_row(keys, rows, shape):
        """The screen row the keys leave the cursor on, from the fixture's shape.

        Each section is a head, then nitem items, then a blank line, so the head
        of section s is on row s * (nitem + 2) and its item i is one below that.
        """
        nsec, nitem = shape
        target = path("page_secs.bwx")
        fixtures.sections(target, nsec, nitem)
        app.run(target, keys, keep=True, rows=rows)
        view = read_save(target)["views"][0]
        sec, item = view["cursor_section"], view["cursor_item"]
        base = sec * (nitem + 2)
        return base if item is None else base + 1 + item

    checks.check("View: a page is rows, not cursor stops",
                 view_row(GG + [PGDN], 20, CHROME), view_row(GG + [PGDN], 20, BARE))
    checks.check("View: and two pages are two windows of rows",
                 view_row(GG + [PGDN, PGDN], 30, CHROME),
                 view_row(GG + [PGDN, PGDN], 30, BARE))
    checks.check("View: Ctrl+F counts rows the same way",
                 view_row(GG + [C_F], 20, CHROME), view_row(GG + [PGDN], 20, CHROME))
    checks.check("View: PgUp retraces PgDn across sections",
                 view_row(GG + [PGDN, PGDN, PGUP, PGUP], 20, CHROME), 0)

    checks.check("View Manager: Ctrl+F goes where PgDn goes",
                 pane([F8, C_F], 20, lambda t: fixtures.make(t, views=25)),
                 pane([F8, PGDN], 20, lambda t: fixtures.make(t, views=25)))
    checks.check("Column-head picker: Ctrl+F goes where PgDn goes",
                 pane([alt("l"), C_F], 20, lambda t: fixtures.cats(t, 40)),
                 pane([alt("l"), PGDN], 20, lambda t: fixtures.cats(t, 40)))

    # gg/G and H/M/L were the same two methods on these three screens, which was
    # invisible while the lists barely scrolled. Now that a page is a window and
    # they do, the pair has to be two things: gg/G the ends of the list, H/M/L
    # the ends of what is on screen.
    checks.section("gg/G are the list; H/M/L are the window")

    def vmgr_land(keys, rows, views=25):
        """Where the keys leave the View Manager cursor, by renaming that view."""
        target = path("page_views.bwx")
        fixtures.make(target, views=views)
        app.run(target, [F8] + keys + [F2, "Q", ENTER], keep=True, rows=rows)
        hit = [v["name"] for v in read_save(target)["views"] if v["name"].startswith("Q")]
        return hit[0] if hit else "NONE"

    def ip_land(keys, rows, n=30):
        """Which assignment the keys land on, read by deleting it with x.

        The Item Properties cursor runs through four fixed fields and then into
        the assigned list, so landing on a fixed field deletes nothing -- which
        is itself the answer for H and gg.
        """
        target = path("page_props.bwx")
        data = fixtures.item_base()
        next_id = data["next_id"]
        kids = data["categories"][0]["children"]
        template = kids[0]
        for i in range(n):
            cat = json.loads(json.dumps(template))
            cat["id"] = next_id
            next_id += 1
            cat["name"] = "C%02d" % i
            cat["kind"] = "Standard"
            cat["children"] = []
            kids.append(cat)
            data["items"][0]["values"][str(cat["id"])] = ""
        data["next_id"] = next_id
        write_save(target, data)
        before = set(data["items"][0]["values"])
        app.run(target, [F6] + keys + ["x"], keep=True, rows=rows)
        gone = before - set(read_save(target)["items"][0]["values"])
        names = {str(c["id"]): c["name"] for c in kids}
        names["3"] = "Entry"
        names["6"] = "Initial Section"
        return ",".join(sorted(names.get(i, i) for i in gone)) or "(a fixed field)"

    # 45 categories: MAIN, Entry, When, Done, Initial Section, C00..C39.
    checks.check("CatMgr: G reaches the end of a scrolled list",
                 cat_land(["G"], 14), "QC39")
    checks.check("CatMgr: gg comes back to the start after paging",
                 cat_land(GG + [PGDN, PGDN] + GG, 14), "QMAIN")
    checks.check("CatMgr: L at the end of the list is the end",
                 cat_land(["G", "L"], 14), "QC39")
    checks.check("CatMgr: H is the window's top, not the list's",
                 cat_land(["G", "H"], 14) != "QMAIN", True)
    checks.check("CatMgr: a short window puts L higher",
                 cat_land(GG + ["L"], 14) != cat_land(GG + ["L"], 40), True)

    checks.check("View Manager: G reaches the last view",
                 vmgr_land(["G"], 20), "QView25")
    checks.check("View Manager: L is the last view when all fit",
                 vmgr_land(["L"], 40), "QView25")
    checks.check("View Manager: and is higher when they do not",
                 vmgr_land(["L"], 20) != vmgr_land(["L"], 40), True)

    checks.check("Item Props: G reaches the last assignment",
                 ip_land(["G"], 20), "Initial Section")
    checks.check("Item Props: gg goes to Item text, deleting nothing",
                 ip_land(GG, 20), "(a fixed field)")
    checks.check("Item Props: H stays on the always-visible fields",
                 ip_land(["H"], 20), "(a fixed field)")
    checks.check("Item Props: L is the window, not the last row",
                 ip_land(["L"], 20) != ip_land(["L"], 40), True)

    # Under REPORT_ALL_KEYS_AS_ESCAPE_CODES every key arrives as CSI-u, and a
    # terminal may report either the base key with a shift modifier (CSI 103;2u
    # for Shift+g) or, if asked for alternate keys, the shifted codepoint too
    # (CSI 103:71;2u). beeswax asks for both now, and handle_vi_list folds Shift
    # itself, so the vi motions work whichever spelling arrives. They did not:
    # G set the `gg` pending state and H, M and L went unclaimed, which is why
    # gg was the only one of them that worked.
    checks.section("Shifted keys under the enhanced protocol")

    def shifted(base, shift_to=None):
        return "\x1b[%d;2u" % base if shift_to is None else "\x1b[%d:%d;2u" % (base, shift_to)

    for name, base, upper in (("G", 103, 71), ("H", 104, 72), ("M", 109, 77), ("L", 108, 76)):
        checks.check("CatMgr: %s works when the base key is reported" % name,
                     cat_land([shifted(base)], 14, enhanced=True), cat_land([name], 14))
        checks.check("CatMgr: %s works when the shifted key is too" % name,
                     cat_land([shifted(base, upper)], 14, enhanced=True), cat_land([name], 14))

    # >> and << are Shift+. and Shift+, -- shift_char only folds letters, so the
    # alternate-key report is what carries these.
    checks.check(">> demotes when the shifted key is reported",
                 cats([F9] + GG + ["j", "j", shifted(46, 62), shifted(46, 62)],
                      enhanced=True)[2], "    When")
    checks.check("and << puts it back",
                 cats([F9] + GG + ["j", "j", shifted(46, 62), shifted(44, 60)],
                      enhanced=True)[2], "  When")

    # The flags beeswax pushes are the only part of the enhanced protocol this
    # harness can check. The flags tell a real terminal how to encode its keys,
    # and here the harness is the thing choosing the encoding -- so it can read
    # what beeswax asks for, but never observe the effect of having asked.
    checks.section("Keyboard-enhancement flags")

    # Kitty protocol bits, as crossterm names them.
    DISAMBIGUATE, EVENT_TYPES, ALTERNATE_KEYS = 1, 2, 4
    ALL_KEYS_AS_ESCAPE_CODES = 8
    WANTED = EVENT_TYPES | ALTERNATE_KEYS | ALL_KEYS_AS_ESCAPE_CODES

    def pushes(keys):
        """Every flag set beeswax asks the terminal for, in order.

        EDITOR is a command that returns at once, so F5 completes its round trip
        through the editor and the app re-pushes on the way back in.
        """
        target = path("flags.bwx")
        write_save(target, fixtures.item_base())
        os.environ["EDITOR"] = "/bin/true"
        try:
            raw = app.run(target, keys, keep=True, enhanced=True, delay=0.6)
        finally:
            os.environ.pop("EDITOR", None)
        return [int(n) for n in re.findall(rb"\x1b\[>(\d+)u", raw)]

    checks.check("startup asks for the three the app needs",
                 pushes([]), [WANTED])
    # Two sites push these, and a flag missing from one leaves the terminal in a
    # different mode for the rest of the session -- which is what happened to
    # ALTERNATE_KEYS, so the resume path dropped it and the shifted punctuation
    # stopped working after the first note edit.
    after_editor = pushes([F5])
    checks.check("F5 round-trips through $EDITOR and pushes again",
                 len(after_editor), 2)
    checks.check("and asks for exactly the same flags both times",
                 after_editor, [WANTED, WANTED])

    # The column-head picker is the Choices overlay on the Column Add form. It
    # carries the affordances the retired quick-add picker had: search, inline
    # create, rename, properties, delete.
    # ── Head settings answer to both F2 and F3 ──────────────────────────────
    # Agenda gives a Head setting two verbs, and they are not alternatives:
    # F2 (EDIT) renames the head, F3 (CHOICES) picks which category it is.
    # Only the Column *Add* form had the picker, so the only way to re-point an
    # existing column was a different menu path that opens a different box of
    # the same name, and a section could not be re-pointed at all.
    checks.section("Column and Section Properties -- F2 renames a head, F3 picks it")

    def hp_setup(name):
        src = path("headpick.bwx")
        fixtures.sections(src, 2, 2)
        target = path(name)
        shutil.copyfile(src, target)
        return target

    # The cursor opens on an item, so k reaches the section head above it.
    SEC_PROPS = ["k", F6]
    ADD_COL   = [alt("l"), "j", ENTER]
    COL_PROPS = ADD_COL + ["l", F6]

    def hp_cols(keys):
        target = hp_setup("hpcol.bwx")
        app.run(target, keys, keep=True)
        return [(c["name"], c["cat_id"]) for c in read_save(target)["views"][0]["sections"][0]["columns"]]

    def hp_secs(keys):
        target = hp_setup("hpsec.bwx")
        app.run(target, keys, keep=True)
        return [(s["name"], s["cat_id"]) for s in read_save(target)["views"][0]["sections"]]

    def hp_screen(keys):
        target = hp_setup("hpscr.bwx")
        return screen(app.run(target, keys, keep=True, save=False))

    checks.check("F3 offers the category list over either box",
                 ("Select category for column head"  in hp_screen(COL_PROPS + [F3]),
                  "Select category for section head" in hp_screen(SEC_PROPS + [F3])),
                 (True, True))

    # The list opens on the category the box already points at, not on the top
    # of it: it is showing a setting, not asking a fresh question.  k walks up
    # from there, so ENTER lands on a different category than the one in place.
    checks.check("ENTER in the list re-points the column and the section",
                 (hp_cols(ADD_COL), hp_cols(COL_PROPS + [F3, "k", ENTER, ENTER]),
                  hp_secs([])[0],  hp_secs(SEC_PROPS + [F3, "k", ENTER, ENTER])[0]),
                 ([("Entry", 3)], [("MAIN", 2)],
                  ("Initial Section", 6), ("Done", 5)))

    # Esc in the list drops the choice; Esc on the box drops it too, because
    # both boxes are buffered -- the picker writes into the box, not through to
    # the column, which is what lets Esc mean cancel.
    checks.check("Esc in the list, and Esc on the box, both leave the head alone",
                 (hp_cols(COL_PROPS + [F3, "k", ESC, ENTER]),
                  hp_cols(COL_PROPS + [F3, "k", ENTER, ESC]),
                  hp_secs(SEC_PROPS + [F3, "k", ESC, ENTER])[0],
                  hp_secs(SEC_PROPS + [F3, "k", ENTER, ESC])[0]),
                 ([("Entry", 3)], [("Entry", 3)],
                  ("Initial Section", 6), ("Initial Section", 6)))

    # The other verb still works, and still means rename rather than re-point:
    # the category id does not move.  A pick does not rename, either -- the two
    # verbs stay apart, or a pick would quietly rename a category the user only
    # meant to point at.
    # F2 first, and two ENTERs: one completes the setting, the next leaves the
    # box.  A typed setting is opened before it takes text, so bare letters no
    # longer reach the head at all -- which is the point of the gate.
    checks.check("typing still renames the head, and does not re-point it",
                 (hp_cols(COL_PROPS + [F2] + list("ZZ") + [ENTER, ENTER]),
                  hp_secs(SEC_PROPS + [F2] + list("ZZ") + [ENTER, ENTER])[0]),
                 ([("ZZEntry", 3)], ("ZZInitial Section", 6)))
    checks.check("and bare letters do not reach a closed head",
                 (hp_cols(COL_PROPS + list("ZZ") + [ENTER]),
                  hp_secs(SEC_PROPS + list("ZZ") + [ENTER])[0]),
                 ([("Entry", 3)], ("Initial Section", 6)))

    # A box names the keys it answers to along its own bottom border, so this
    # is where every check that once read the F-key bar reads now.  The keys
    # come first there and the way out after a `·`; these checks are about
    # which keys a field binds, and leave the tail to the border's own section.
    def box_feet(scr):
        """Every box's bottom border in a screen, innermost first.

        One bottom-left corner starts one border, and a row can hold two of
        them: a narrow box drawn over a wide one shares its border row and
        punches through the middle of it.  Reading a row as a single border is
        what hid the Column Add form naming the keys of the picker over it --
        `F2=edit\u2514\u2500\u2500 F2=edit F6=properties \u2500\u2500\u2518cancel` read as one
        string looks like one odd border rather than two boxes answering.
        """
        out = []
        for r in scr.split("\n"):
            for seg in re.split(r"[\u2514\u255a]", r)[1:]:
                seg = re.split(r"[\u2518\u255d]", seg)[0]
                out.append(" ".join(seg.strip("\u2500\u2550 ").split()))
        return out

    def feet_keys(scr):
        """The F-keys named on a border, without the way out beside them.

        Any border, not the first found: only the box in front names keys at
        all, so there is at most one answer on the screen, and it is not always
        the outermost box whose border a scrape reaches first.
        """
        for f in box_feet(scr):
            head = f.split(" \u00b7 ")[0]
            if re.match(r"F\d+=", head):
                return head
        return ""

    # The border names F3 only where it does something.  Width is a typed
    # setting with no list behind it, and DOWN rather than j to reach it: j on
    # the head is text, not a walk.
    checks.check("the border names Choices on a head and not on Width",
                 (feet_keys(hp_screen(COL_PROPS)),
                  feet_keys(hp_screen(COL_PROPS + [DOWN])),
                  feet_keys(hp_screen(SEC_PROPS))),
                 ("F2=edit F3=choices", "F2=edit F8=default",
                  "F2=edit F3=choices"))

    # And the menu entry goes where the key goes, as it does for the two boxes
    # that already answered for their own F3.
    checks.check("Edit > Choices opens the same list",
                 ("Select category for column head"  in hp_screen(COL_PROPS + [alt("e"), "c"]),
                  "Select category for section head" in hp_screen(SEC_PROPS + [alt("e"), "c"])),
                 (True, True))

    checks.section("Column-head picker (Alt+l quick add)")

    def picker(keys, enhanced=False):
        return screen(app.run(path("pick.bwx"), keys, enhanced=enhanced))

    def picker_cats(keys):
        target = path("pick.bwx")
        app.run(target, keys)
        return flat_categories(read_save(target)["categories"])

    checks.check("offers the category list",
                 "Select category for column head" in picker([alt("l")]), True)
    checks.check("/ opens a search prompt",
                 "Search for: Wh" in picker([alt("l"), "/"] + list("Wh")), True)
    checks.check("Ins creates a category inline",
                 "  TMP" in picker_cats([alt("l"), "G", INS] + list("TMP") + [ENTER]), True)
    checks.check("Del prompts for a deletable category",
                 "Discard Category?" in picker(
                     [alt("l"), "G", INS] + list("TMP") + [ENTER, DEL]), True)
    # Deleting the current section's head category, or a protected one, would
    # pull the view out from under the cursor, so Del is inert there.
    checks.check("Del inert on the section's head category",
                 "Discard Category?" in picker([alt("l"), "G", DEL]), False)
    checks.check("Del inert on a protected category",
                 "Discard Category?" in picker([alt("l"), "j", DEL]), False)
    # Quick add has no form behind it, so Esc leaves outright. The full Column
    # Add form, and its Position chooser, are reachable from Menu > View >
    # Column > Add, so they are not driven from here.
    checks.check("Esc closes the quick add",
                 "Add Column Right" in picker([alt("l"), ESC]), False)

    # ── Select Category (F3 in a Standard column) ───────────────────────────
    # The third window onto the category tree, after the Category Manager and
    # the Assignment Profile.  It shows only the column head's subtree, and
    # numbers its rows from the head, which is where its own bugs come from.
    checks.section("Select Category -- the Category Manager's verbs")

    SUB_OPEN = [DOWN, TAB, F3]

    def sub_run(keys, nkids=4, **kw):
        """Open Select Category on the one item and send `keys`."""
        target = path("subpick.bwx")
        data   = fixtures.std_column(target, nkids)
        raw    = app.run(target, SUB_OPEN + keys, keep=True, **kw)
        return data, target, raw

    def sub_cats(keys, nkids=4):
        _, target, _ = sub_run(keys, nkids)
        return flat_categories(read_save(target)["categories"])

    def sub_screen(keys, nkids=4, **kw):
        return screen(sub_run(keys, nkids, **kw)[2])

    # o / O / i / x / u were unreachable until this commit: every letter fell
    # through to a catch-all that typed it into the search prompt instead.
    checks.check("o  -> sibling below",
                 sub_cats(["j", "o"] + list("ZZ") + [ENTER])[7], "    ZZ")
    checks.check("O  -> sibling above",
                 sub_cats(["j", "O"] + list("ZZ") + [ENTER])[6], "    ZZ")
    checks.check("i  renames", sub_cats(["j", "i", "!", ENTER])[6], "    !K0")
    checks.check("x  discards", sub_cats(["j", "x", ENTER])[6], "    K1")
    checks.check("u  undoes a create",
                 sub_cats([INS] + list("ZZ") + [ENTER, "u"])[6], "    K0")
    # Ins on the head row has to make a child: a sibling of the column head is
    # outside the subtree, so the column could never show it.  Four spaces of
    # indent is a child of Topic, two would be a sibling.
    checks.check("Ins on the head makes a child, not a sibling",
                 sub_cats([INS] + list("ZZ") + [ENTER])[6], "    ZZ")
    # o reads as "below", so on the head row it means the head's first child,
    # as Ins does.  O reads as "above", and above the head there is nothing it
    # could make that this column would ever show -- so it does nothing.  It
    # did exactly what o does until this commit, without saying so.  (The
    # Category Manager differs here: O on the tree's own root falls back to a
    # first child, because there the row above really is the end of the tree.)
    checks.check("o  on the head makes a child too",
                 sub_cats(["o"] + list("ZZ") + [ENTER])[6], "    ZZ")
    checks.check("O  on the head does nothing",
                 sub_cats(["O"] + list("ZZ") + [ENTER]), sub_cats([]))
    # / is the only letter that still reaches the search, as in the Category
    # Manager; a letter with no verb on it does nothing at all.
    checks.check("/ still opens a search prompt",
                 "Search for: K2" in sub_screen(["/"] + list("K2")), True)
    checks.check("a letter with no verb is inert",
                 "Search for:" in sub_screen(["z"]), False)

    # Where the cursor is left after a create.  `cat_confirm` handed the picker
    # a flat-categories index, which the picker reads as an index into the
    # head's subtree, so the highlight landed on an unrelated row -- and on a
    # short list, past the end of it.  Space assigns the highlighted category,
    # so the item's values say where the highlight actually was.
    def sub_assigned(keys, nkids=4):
        data, target, _ = sub_run(keys, nkids)
        return str(data["next_id"]) in read_save(target)["items"][0]["values"]

    checks.check("a new category is the one left highlighted",
                 sub_assigned([INS] + list("ZZ") + [ENTER, " "]), True)
    checks.check("and on a list too short to scroll",
                 sub_assigned([INS] + list("ZZ") + [ENTER, " "], nkids=0), True)

    # The box used to grow a row when the inline create row appeared, and being
    # centred it shifted half a row as well, so Ins moved the dialog out from
    # under the eye.  A half-finished dialog cannot be saved, and the replay of
    # a whole output stream cannot show one shrinking, so this reads one frame.
    def sub_box_h(keys, nkids=4):
        out = sub_screen(keys, nkids, save=False, fresh=True).split("\n")
        top = next((i for i, l in enumerate(out) if "Select Category" in l), None)
        # Without the "Press": a box's border names its own keys now, and the
        # tail is what is left of it once they have been read off.
        bot = next((i for i, l in enumerate(out) if "ENTER to accept" in l), None)
        return None if top is None or bot is None else bot - top + 1

    checks.check("Ins does not resize the box",
                 (sub_box_h([]), sub_box_h([INS] + list("ZZ"))), (8, 8))
    checks.check("nor on a head with no children",
                 (sub_box_h([], nkids=0), sub_box_h([INS] + list("ZZ"), nkids=0)),
                 (5, 5))

    # And the input row is drawn at the depth the category will land at. It was
    # drawn flush with the row above, which on the head row said Ins was making
    # a sibling while it was making a child.
    def sub_name_col(keys, name, nkids=4):
        for line in sub_screen(keys, nkids, save=False, fresh=True).split("\n"):
            if name in line and "\u2502" in line:
                return line.index(name)
        return -1

    checks.check("the input row is indented as a child",
                 sub_name_col([INS] + list("ZZ"), "ZZ"),
                 sub_name_col([], "K0"))
    checks.check("and as a sibling below a child",
                 sub_name_col(["j", INS] + list("ZZ"), "ZZ"),
                 sub_name_col([], "K0"))

    # And drawn where the category will land, which is the whole of what o and
    # O say to the eye.  The row went in after the cursor whatever the
    # direction until this commit, so O read as o on the screen even though it
    # saved the category above -- which is what the indent checks above missed.
    def sub_rows(keys, nkids=4, deep=False):
        target = path("subpick.bwx")
        fixtures.std_column(target, nkids, deep)
        out = screen(app.run(target, SUB_OPEN + keys, keep=True,
                             save=False, fresh=True))
        return box_names(out)

    checks.check("O draws its input row above the cursor",
                 sub_rows(["j", "O"] + list("ZZ")),
                 ["Topic", "ZZ", "K0", "K1", "K2"])
    checks.check("o draws it below",
                 sub_rows(["j", "o"] + list("ZZ")),
                 ["Topic", "K0", "ZZ", "K1", "K2"])
    checks.check("Ins on the head draws a first child",
                 sub_rows([INS] + list("ZZ")),
                 ["Topic", "ZZ", "K0", "K1", "K2"])
    # o makes the cursor's next sibling, which on a row with children of its
    # own is not the row under the cursor.
    checks.check("o below a row with children clears them",
                 sub_rows(["j", "o"] + list("ZZ"), deep=True),
                 ["Topic", "K0", "G0", "ZZ", "K1", "K2"])
    checks.check("and O there is still directly above",
                 sub_rows(["j", "O"] + list("ZZ"), deep=True),
                 ["Topic", "ZZ", "K0", "G0", "K1", "K2"])

    # Confirming a create on the last row left the window a row past the end of
    # the list: a blank row at the bottom, and the top of the list cut off above
    # it.  The scroll had been stored against the create frame's window, which is
    # a row shorter than the frame that then shows the result -- and by then the
    # list is a row longer too.
    checks.check("the list is whole again after a create at the end",
                 sub_rows(["G", "o"] + list("ZZ") + [ENTER]),
                 ["Topic", "K0", "K1", "K2", "K3", "ZZ"])
    # And when the list outgrows the window the window stays full: the new row
    # at the bottom, the list scrolled by exactly the one row it gained.
    checks.check("and the window stays full when the list outgrows it",
                 sub_rows(["G", "o"] + list("ZZ") + [ENTER], nkids=15),
                 ["K%d" % i for i in range(15)] + ["ZZ"])

    # The Assignment Profile is the same tree in a different window, so it
    # takes the same verbs.
    checks.section("Assignment Profile -- the same verbs")

    def prof_cats(keys):
        target = path("prof.bwx")
        write_save(target, fixtures.item_base())
        app.run(target, [DOWN, F3] + keys, keep=True)
        return flat_categories(read_save(target)["categories"])

    checks.check("o  -> sibling below", prof_cats(["j", "o", "Z", ENTER])[2], "  Z")
    checks.check("O  -> sibling above", prof_cats(["j", "O", "Z", ENTER])[1], "  Z")
    checks.check("i  renames", prof_cats(["j", "i", "!", ENTER])[1], "  !Entry")
    checks.check("u  undoes a create",
                 prof_cats(["j", "o", "Z", ENTER, "u"])[2], "  When")

    def prof_rows(keys):
        """The profile's rows, with the Entry timestamp's value row masked.

        A Date category that has a value gets a second row under it carrying
        the value, which is today's date and so cannot be written down here.
        """
        target = path("prof.bwx")
        write_save(target, fixtures.item_base())
        out = screen(app.run(target, [DOWN, F3] + keys, keep=True,
                             save=False, fresh=True))
        return [re.sub(r"^\d{4}-\d\d-\d\d .*", "<date>", n)
                for n in box_names(out)]

    checks.check("O draws its input row above the cursor",
                 prof_rows(["j", "O", "Z"])[:4], ["MAIN", "Z", "* Entry", "<date>"])
    # o makes the next sibling, which is past Entry's own value row.
    checks.check("o draws it below",
                 prof_rows(["j", "o", "Z"])[:4], ["MAIN", "* Entry", "<date>", "Z"])
    # On a root both fall back to a first child, as in the Category Manager.
    checks.check("and on the root it is a first child",
                 prof_rows(["O", "Z"])[:3], ["MAIN", "Z", "* Entry"])

    # Restoring a snapshot cancels every open dialog and used to drop the screen
    # back to the view with them, because a dialog that outlives an undo holds
    # indices that no longer name what they named when it opened.  A window onto
    # a list is not that kind of dialog: undo is one of the verbs it offers, so
    # closing it meant the one key that steps the list backwards also threw away
    # the view of it.  The window is kept and its cursor clamped instead.
    checks.section("A key that does nothing does not spend an undo")

    # `push_undo` has to come after a handler's guards, not before them.  F4 on
    # a section head returns at the first guard in `item_mark_done` -- there is
    # no item to mark -- but the step was already banked, so the Ctrl+Z that
    # came looking for the last real change spent itself putting back nothing.
    # The key does nothing, visibly, and quietly costs an undo.
    #
    # Three k's to reach the head: `o` opens its new row under the cursor, so
    # after typing the text the cursor is on that row, two above it is I00, and
    # the third k reaches `Initial Section`.
    def undo_texts(extra, name):
        target = path(name)
        fixtures.sections(target, 2, 2)
        app.run(target, ["j", "o"] + list("Zed") + [ENTER] + extra,
                keep=True, save=True)
        return [i["text"] for i in read_save(target)["items"]]

    TO_HEAD = ["k"] * 3
    checks.check("F4 on a section head leaves the undo for the real change",
                 (undo_texts(TO_HEAD + [F4, CTRL_Z], "u1.bwx"),
                  undo_texts(TO_HEAD + [CTRL_Z], "u2.bwx")),
                 (["I00", "I01"], ["I00", "I01"]))
    # Non-vacuous twice over: the cursor really is on the head and not an item,
    # and F4 on an item does bank a step, which this must not have taken away.
    # There the Ctrl+Z puts the Done assignment back and the text stays.
    checks.check("and on an item it still banks one of its own",
                 (undo_texts([], "u3.bwx"),
                  undo_texts([F4, CTRL_Z], "u4.bwx")),
                 (["I00", "I01", "Zed"], ["I00", "I01", "Zed"]))

    checks.section("Undo leaves the window it was asked from open")

    checks.check("Select Category stays open",
                 "Select Category" in
                 sub_screen([INS] + list("ZZ") + [ENTER, "u"],
                            save=False, fresh=True), True)

    def win_screen(keys):
        """One frame of whatever window `keys` leaves open."""
        target = path("undowin.bwx")
        write_save(target, fixtures.item_base())
        return screen(app.run(target, keys, keep=True, save=False, fresh=True))

    checks.check("the Category Manager stays open",
                 "Category Manager" in
                 win_screen([F9] + GG + ["j", "o"] + list("ZZ") + [ENTER, "u"]),
                 True)
    # Undo here is of an item created on the view screen first, so there is
    # something on the stack to undo -- an undo with an empty stack returns
    # before it can close anything, and would pass this check for no reason.
    checks.check("and the View Manager does",
                 "View Manager" in
                 win_screen(["o"] + list("AAA") + [ENTER, F8, "u"]), True)
    # Keeping the window is not the same as not undoing.
    checks.check("and the undo still happened",
                 cats([F9] + GG + ["j", "o"] + list("ZZ") + [ENTER, "u"]),
                 cats([F9]))

    # Space steps a field with a fixed list of options to the next one, and
    # opens the picker where the "options" are the whole category tree.
    checks.section("Space cycles a fixed-option field")

    # The full Add forms live on the menu.  Alt+v opens the View panel on its
    # first entry and DOWN walks it, stepping over Browse and Discard because
    # neither does anything yet: Properties, Add, Column, Section.
    SP   = " "
    RGT  = "\x1b[C"
    MENU_COL_ADD = [alt("v")] + [DOWN]*3 + [ENTER, DOWN, ENTER]
    MENU_SEC_ADD = [alt("v")] + [DOWN]*4 + [ENTER, ENTER]

    def field_line(out, label):
        """The dialog row carrying `label`, with box glyphs and runs of
        spaces squeezed out, so a check reads like the screen does."""
        for line in out.split("\n"):
            if label in line:
                return " ".join(line.replace("║", " ").split())
        return "(not found)"

    def col_add(keys, label="Position:"):
        return field_line(screen(app.run(path("spc1.bwx"), MENU_COL_ADD + keys)), label)

    checks.check("Position starts at Right",
                 col_add([]), "Position: Right of current column")
    # Three Downs, not two: `Insert in` sits between Width and Position now,
    # where Agenda's box puts it.
    checks.check("Space on Position cycles it",
                 col_add([DOWN, DOWN, DOWN, SP]), "Position: Left of current column")
    checks.check("and cycles back",
                 col_add([DOWN, DOWN, DOWN, SP, SP]), "Position: Right of current column")
    # The head field's options are the category tree, not a short list, so
    # Space opens the picker rather than stepping anything.
    checks.check("Space on the head field opens its picker",
                 "Choices" in screen(app.run(path("spc1.bwx"), MENU_COL_ADD + [SP])), True)
    # Width takes digits only and rejects Space before the navigation match.
    checks.check("Space on Width is inert",
                 col_add([DOWN, SP], "Width:"), "Width: 12")

    def sec_add(keys):
        return field_line(screen(app.run(path("spc2.bwx"), MENU_SEC_ADD + keys)), "Insert:")

    checks.check("Insert starts at Below",
                 sec_add([]), "Insert: Below (Space or Left/Right)")
    checks.check("Space on Insert toggles it",
                 sec_add([DOWN, SP]), "Insert: Above (Space or Left/Right)")

    # Item Sorting, reached with Space on Section Properties' sorting field,
    # is all fixed-option fields.  SortNewItems has three, so it wraps.
    def item_sort(keys):
        out = screen(app.run(path("spc3.bwx"), [F6, DOWN, SP] + keys))
        return field_line(out, "Sort new items:")

    checks.check("Space steps Sort new items",
                 item_sort([SP]), "Sort new items: On demand")
    checks.check("twice steps it again",
                 item_sort([SP, SP]), "Sort new items: When item is entered")
    checks.check("three times wraps to the start",
                 item_sort([SP, SP, SP]), "Sort new items: On leaving a section")

    checks.section("View Manager -- reorder")

    def views(keys):
        target = path("views.bwx")
        fixtures.make(target, views=3)
        app.run(target, [F8] + keys, keep=True)
        return [view["name"] for view in read_save(target)["views"]]

    checks.check("baseline", views([]), ["Initial View", "View2", "View3"])
    checks.check("Ctrl+j move down", views(["\x0a"]),
                 ["View2", "Initial View", "View3"])
    checks.check("Ctrl+Down move down", views(["\x1b[1;5B"]),
                 ["View2", "Initial View", "View3"])
    checks.check("Ctrl+j then Ctrl+k round trips",
                 views(["\x0a", "\x0b"]), ["Initial View", "View2", "View3"])
    checks.check("Alt+j is inert here", views([alt("j")]),
                 ["Initial View", "View2", "View3"])
    # Ctrl chords that nothing claims reach the bare-key match at the end, so
    # Ctrl+x must not reach `x`.  The pair is the point: bare x opens the
    # dialog, Ctrl+x does not.
    def vm_screen(keys):
        target = path("views.bwx")
        fixtures.make(target, views=3)
        return screen(app.run(target, [F8] + keys, keep=True))

    checks.check("x opens the delete dialog",
                 "Delete View" in vm_screen(["j", "x"]), True)
    checks.check("Ctrl+x does not",
                 "Delete View" in vm_screen(["j", "\x18"]), False)

    # vmgr_props_sec_move_* is inert unless the Sections field is active, which
    # is one Tab from the top of the View Properties dialog.
    checks.section("View Properties -- reorder sections")

    def sections(keys):
        target = path("secs.bwx")
        fixtures.make(target, sections=3)
        app.run(target, [F8, F6, TAB] + keys + [ENTER], keep=True)
        return [sec["name"] for sec in read_save(target)["views"][0]["sections"]]

    checks.check("baseline", sections([]),
                 ["Initial Section", "Section2", "Section3"])
    checks.check("Ctrl+j move down", sections(["\x0a"]),
                 ["Section2", "Initial Section", "Section3"])
    checks.check("Ctrl+Down move down", sections(["\x1b[1;5B"]),
                 ["Section2", "Initial Section", "Section3"])
    checks.check("Ctrl+j then Ctrl+k round trips", sections(["\x0a", "\x0b"]),
                 ["Initial Section", "Section2", "Section3"])
    checks.check("Alt+j is inert here", sections([alt("j")]),
                 ["Initial Section", "Section2", "Section3"])

    # h/j/k/l are twins of the arrows in every dialog where no text field is
    # live.  A letter only reaches a dialog's navigation match when line_edit
    # did not consume it, so navigating can never eat typing -- the two checks
    # at the end of this section are the ones that prove it.
    checks.section("vi navigation in dialogs")

    # j moved the selection if the reorder that follows acts on a later row.
    checks.check("j moves down the Sections list",
                 sections(["j", "\x0a"]),
                 ["Initial Section", "Section3", "Section2"])
    checks.check("k moves back up",
                 sections(["j", "k", "\x0a"]),
                 ["Section2", "Initial Section", "Section3"])

    # This used to be the safety property: Category Properties opened with the
    # Name field live, so j and k there were letters and could not navigate.
    # A typed setting now waits for F2, so the exception is gone -- j and k
    # mean the same thing in this box as in every other.
    checks.check("j/k do not type into a closed setting",
                 cats([F9] + GG + ["j", F6] + list("jk") + [ENTER])[1], "  Entry")
    checks.check("and do type once F2 has opened it",
                 cats([F9] + GG + ["j", F6, F2] + list("jk") + [ENTER, ENTER])[1],
                 "  jkEntry")

    # Width takes digits only, so a letter is not text there either and j has
    # to navigate out of it.  The field below Width is "Link with other
    # sections", which Right turns from Yes to No.  Head, above Width, IS a
    # live text field, so the arrow gets us to Width and j has to carry on
    # from there.  (This read the date display setting until `Link` was added
    # between the two, which is the same test one step further down.)
    def col_props(keys):
        return screen(app.run(path("cols.bwx"), [alt("l"), "j", ENTER, F6] + keys))

    RIGHT = "\x1b[C"
    checks.check("Down,Down,Right cycles the field below Width",
                 "sections: No" in col_props([DOWN, DOWN, RIGHT]), True)
    checks.check("Down,j,Right does the same -- Width no longer eats j",
                 "sections: No" in col_props([DOWN, "j", RIGHT]), True)
    checks.check("without the j it stays on Width and cycles nothing",
                 "sections: Yes" in col_props([DOWN, RIGHT]), True)

    # The Calendar overlay shares one key table (cal_step_for) between the
    # column date picker and both Date Filter dialogs, so h/j/k/l reach all
    # three at once.  These read the date the calendar writes back rather than
    # the highlighted cell, which carries no text of its own.
    checks.section("vi navigation in the Calendar")

    # Two columns, the second a date one, with the cursor parked on it: F3 over
    # a date column is what opens the picker's calendar.
    CAL_OPEN = (["o"] + list("AAA") + [ENTER]
                + [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
                + ["l", "l", F3])

    def cal_date(keys):
        """The date the column picker's calendar confirms, as YYYY-MM-DD."""
        target = path("cal.bwx")
        app.run(target, CAL_OPEN + keys + [ENTER])
        data = read_save(target)
        cat = str(data["views"][0]["sections"][0]["columns"][1]["cat_id"])
        return data["items"][0]["values"].get(cat, "(unset)")[:10]

    today = datetime.date.today()

    def off(days):
        return (today + datetime.timedelta(days=days)).isoformat()

    # Month and year steps clamp the day to the target month, as cal_step does.
    def month(n):
        m = today.month - 1 + n
        y, m = today.year + m // 12, m % 12 + 1
        return today.replace(year=y, month=m,
                             day=min(today.day, calmod.monthrange(y, m)[1])).isoformat()

    def year(n):
        y = today.year + n
        return today.replace(year=y,
                             day=min(today.day, calmod.monthrange(y, today.month)[1])).isoformat()

    # Plain-terminal control bytes: Ctrl+h/j/k/l are 0x08/0x0a/0x0b/0x0c.  The
    # calendar bound all four until the move to Shift, and two of them were
    # faults rather than bindings -- 0x08 is Backspace, 0x0a the Enter a
    # terminal may send -- so all four are still sent at the box below, now as
    # keys that must do nothing.  The names stay because later sections use
    # them for what the bytes really are: C_K clears a line, C_H deletes back.
    C_H, C_J, C_K, C_L = "\x08", "\x0a", "\x0b", "\x0c"
    C_LEFT, C_RIGHT = "\x1b[1;5D", "\x1b[1;5C"
    C_UP, C_DOWN = "\x1b[1;5A", "\x1b[1;5B"
    C_PGDN = "\x1b[6;5~"
    # Shift+arrow, and the two bare arrows the letters twin.  Written out here
    # rather than taken from the module's LEFT/RIGHT: `LEFT` is rebound further
    # down main(), which makes the name local to the whole function and so
    # unreadable at this point -- the trap that once cost a run with F4.
    S_LEFT, S_RIGHT = "\x1b[1;2D", "\x1b[1;2C"
    S_UP, S_DOWN = "\x1b[1;2A", "\x1b[1;2B"
    S_HOME, S_END = "\x1b[1;2H", "\x1b[1;2F"
    S_PGUP = "\x1b[5;2~"
    A_LEFT, A_RIGHT = "\x1b[D", "\x1b[C"

    checks.check("the calendar opens on today", cal_date([]), off(0))

    # Two axes rather than one ladder of four.  Vertical runs down the calendar
    # as drawn -- a row of the grid, then a page of it -- and horizontal runs
    # along it: a day, then the same date a year away.  So the units do not
    # climb in order across the four pairs, and are not meant to: this is
    # Agenda's pairing, from the SCROLLING KEYS table of its pop-up calendar,
    # where PGUP/PGDN are the month and CTRL-left/right are the year.
    checks.check("h steps back a day",        cal_date(["h"]), off(-1))
    checks.check("l steps forward a day",     cal_date(["l"]), off(1))
    checks.check("k steps back a week",       cal_date(["k"]), off(-7))
    checks.check("j steps forward a week",    cal_date(["j"]), off(7))
    checks.check("K steps back a month",      cal_date(["K"]), month(-1))
    checks.check("J steps forward a month",   cal_date(["J"]), month(1))
    checks.check("H steps back a year",       cal_date(["H"]), year(-1))
    checks.check("L steps forward a year",    cal_date(["L"]), year(1))

    # The arrows are twins of the letters throughout, Shift tier included.
    checks.check("Left is h",         cal_date([A_LEFT]),  off(-1))
    checks.check("Right is l",        cal_date([A_RIGHT]), off(1))
    checks.check("Shift+Up is K",     cal_date([S_UP]),    month(-1))
    checks.check("Shift+Down is J",   cal_date([S_DOWN]),  month(1))
    checks.check("Shift+Left is H",   cal_date([S_LEFT]),  year(-1))
    checks.check("Shift+Right is L",  cal_date([S_RIGHT]), year(1))

    # PgUp and PgDn step the month beside the letters, being Agenda's own
    # spelling of it.  They were dropped once as "second spellings" of what the
    # Ctrl tier already had; by the manual they were the first spelling, and
    # the chord was the invention.
    checks.check("PgUp steps back a month",    cal_date([PGUP]), month(-1))
    checks.check("PgDn steps forward a month", cal_date([PGDN]), month(1))

    # That table is the whole of it.  Ctrl is gone from the box altogether:
    # the four letters are control bytes with other jobs -- Backspace stepped
    # the month back and the Enter some terminals send stepped the year on --
    # and the four chords were a sixth meaning for chords Ctrl already carried
    # five of.  Ctrl+PgDn never reached the calendar even then, the global
    # view-cycling block claiming it first.
    checks.check("Ctrl+h does nothing now",     cal_date([C_H]),     off(0))
    checks.check("Ctrl+j does nothing now",     cal_date([C_J]),     off(0))
    checks.check("Ctrl+k does nothing now",     cal_date([C_K]),     off(0))
    checks.check("Ctrl+l does nothing now",     cal_date([C_L]),     off(0))
    checks.check("Ctrl+Left does nothing now",  cal_date([C_LEFT]),  off(0))
    checks.check("Ctrl+Right does nothing now", cal_date([C_RIGHT]), off(0))
    checks.check("Ctrl+Up does nothing now",    cal_date([C_UP]),    off(0))
    checks.check("Ctrl+Down does nothing now",  cal_date([C_DOWN]),  off(0))
    checks.check("< does nothing",     cal_date(["<"]),    off(0))
    checks.check("> does nothing",     cal_date([">"]),    off(0))
    checks.check("Ctrl+PgDn does not reach the calendar",
                 cal_date([C_PGDN]), off(0))

    # The hint line named < / > as the year keys, so it went with them.
    cal_screen = screen(app.run(path("cal.bwx"), CAL_OPEN))
    checks.check("the box no longer carries a hint line",
                 "Prev Yr" in cal_screen, False)
    # Shrinking the box by one row must not clip a week: the last day of the
    # month has to survive, whichever row it lands on.
    last_day = calmod.monthrange(today.year, today.month)[1]
    checks.check("and still draws the last day of the month",
                 ("%d" % last_day) in cal_screen, True)

    # The same keys in the Date Filter dialog's calendar, which sits over a live
    # Start-date text field: the overlay is tested before the line editor, so
    # the letters navigate rather than being typed.  Getting there is Section
    # Properties, the Filter field, the date category When, then the Start date.
    DF_CAL = [F6, DOWN, DOWN, F3, DOWN, DOWN, F3, DOWN, F3]

    def df_start(keys):
        out = screen(app.run(path("dfcal.bwx"), DF_CAL + keys + [ENTER]))
        # The Section Properties dialog underneath is wider, so its own clipped
        # label sits in this row's left margin.  Read from the field's label on.
        line = field_line(out, "Start date:")
        return line[line.index("Start date:"):]

    checks.check("the Date Filter calendar takes them too",
                 df_start(["j", "j", "l", "h", "k"]),
                 "Start date: %s" % (today + datetime.timedelta(days=7)).strftime("%m/%d/%y"))

    # Three jumps beside the eight steps.  Home and End are Agenda's, from the
    # scrolling keys its pop-up calendar documents -- the first and last day of
    # the month on show -- and beeswax had neither.  `t` is not Agenda's: its
    # calendar has no key for the current day, ALT-C being the nearest thing,
    # and that is beeswax's Category menu.
    HOME, END = "\x1b[H", "\x1b[F"

    checks.check("Home jumps to the first of the month shown",
                 cal_date([HOME]), today.replace(day=1).isoformat())
    checks.check("End jumps to the last of it",
                 cal_date([END]), today.replace(day=last_day).isoformat())
    # Non-vacuous: the jump is to the month on show, not to today's month, so
    # it has to survive a month step first.
    checks.check("and both follow a month step rather than today",
                 (cal_date(["J", HOME])[:7], cal_date(["J", END])[:7]),
                 (month(1)[:7], month(1)[:7]))
    checks.check("End there is that month's own last day",
                 cal_date(["J", END]),
                 "%s-%02d" % (month(1)[:7],
                              calmod.monthrange(int(month(1)[:4]),
                                                int(month(1)[5:7]))[1]))

    # t comes back from wherever the walk went, by any route.
    checks.check("t returns to today",
                 (cal_date(["t"]), cal_date(["L", "t"]), cal_date(["J", "j", "l", "t"])),
                 (off(0), off(0), off(0)))
    # Bare only: a chord must not move the date by a route nothing names.  The
    # Shift tier is the larger step of a key, so where a key has no larger step
    # Shift means nothing: Shift+Home and Shift+End were tabled for the first
    # and last day of the year and abandoned, Agenda having no year jump, and
    # Shift+PgUp is a month step nothing names -- most terminals keep it for
    # their own scrollback in any case.
    checks.check("and only bare, not under Ctrl",
                 cal_date(["\x14"]), off(0))
    checks.check("nor under Shift, which names no jump",
                 (cal_date([S_HOME]), cal_date([S_END]), cal_date([S_PGUP]), cal_date(["T"])),
                 (off(0), off(0), off(0), off(0)))

    # All three reach the Date Filter calendar as well, that being one table.
    checks.check("the Date Filter calendar takes the jumps too",
                 (df_start([HOME]), df_start([END]), df_start(["L", "t"])),
                 ("Start date: %s" % today.replace(day=1).strftime("%m/%d/%y"),
                  "Start date: %s" % today.replace(day=last_day).strftime("%m/%d/%y"),
                  "Start date: %s" % today.strftime("%m/%d/%y")))

    # The View Properties twin of that dialog once lost its year step to the
    # section reorder, which ran ahead of every sub-layer of the dialog:
    # Ctrl+Left and Ctrl+Right still stepped the month, so three keys of four
    # worked and the fourth did nothing at all, while the Section Properties
    # twin -- which has no reorder of its own -- stepped all four.  The move to
    # Shift takes the calendar out of the reorder's way for good; these keep
    # watch on the dialog all the same, since what went wrong was the order of
    # the layers rather than the choice of chord.
    VDF_CAL = [F8, F6] + [TAB] * 11 + [F3, DOWN, F3, TAB, F3]

    def vdf_start(keys):
        out = screen(app.run(path("vdfcal.bwx"), VDF_CAL + keys + [ENTER]))
        for line in out.split("\n"):
            if "Start date:" in line:
                seg = [q for q in line.split("\u2551") if "Start date:" in q][0]
                return " ".join(seg.split())
        return "(none)"

    checks.check("the View Properties calendar steps the year",
                 (vdf_start([S_RIGHT]), vdf_start([S_LEFT])),
                 ("Start date: %s" % datetime.date.fromisoformat(year(1)).strftime("%m/%d/%y"),
                  "Start date: %s" % datetime.date.fromisoformat(year(-1)).strftime("%m/%d/%y")))
    checks.check("and the month, as it always did",
                 vdf_start([S_UP]),
                 "Start date: %s" % datetime.date.fromisoformat(month(-1)).strftime("%m/%d/%y"))
    checks.check("and takes the letters and the page keys there too",
                 (vdf_start(["L"]), vdf_start([PGUP])),
                 ("Start date: %s" % datetime.date.fromisoformat(year(1)).strftime("%m/%d/%y"),
                  "Start date: %s" % datetime.date.fromisoformat(month(-1)).strftime("%m/%d/%y")))

    # Moving that block down fixes a second thing on the way: the statistics
    # popup took Ctrl too, reordering sections behind a popup any key was meant
    # to shut.  That the reorder itself survived the move is already covered --
    # the five checks under "View Properties -- reorder sections" read the
    # saved order rather than the screen, which is the witness to use here.
    def vp_screen(keys, name):
        target = path(name)
        fixtures.make(target, sections=3)
        return screen(app.run(target, [F8, F6] + keys, save=False))

    checks.check("and the statistics popup shuts on Ctrl rather than reordering",
                 ("View Statistics" in vp_screen([TAB] * 12 + [F3], "vpo1.bwx"),
                  "View Statistics" in vp_screen([TAB] * 12 + [F3, C_DOWN], "vpo2.bwx")),
                 (True, False))

    # Quit sits beside save on Ctrl, where the whole-file commands live.  Both
    # are flow-control bytes in a cooked terminal -- Ctrl+Q is XON (0x11) and
    # Ctrl+S is XOFF (0x13) -- so raw mode clearing IXON is what lets either
    # one arrive.  This check is really about that as much as the binding.
    # One clock, and it is the local one.  `today`, `now_datetime_string` and
    # the calendar's own copy of `today` all read epoch seconds with no zone
    # offset -- UTC -- while the date filters read the local clock.  So in any
    # zone behind UTC, for the last hours of the day, an item was stamped with
    # tomorrow's date, the calendar opened on tomorrow, "tomorrow" in a cell
    # meant the day after, and a filter for "entered today" did not match the
    # item just entered.
    #
    # Pinned to two zones a day apart, because UTC can agree with at most one of
    # them.  The calendar checks above use the machine's own zone, so they only
    # go red during the window; these go red at every hour of every day.
    checks.section("Dates come from the local clock")

    ZONES = ["Pacific/Kiritimati", "Pacific/Midway"]     # UTC+14 and UTC-11

    def zone_today(tz):
        return datetime.datetime.now(zoneinfo.ZoneInfo(tz)).date()

    def entry_stamp(tz):
        """The date a brand-new item's Entry category is stamped with."""
        target = path("tz_entry.bwx")
        app.run(target, ["o"] + list("AAA") + [ENTER], tz=tz)
        data  = read_save(target)
        entry = next(c["id"] for c in data["categories"][0]["children"]
                     if c["name"] == "Entry")
        return data["items"][0]["values"].get(str(entry), "(unset)")[:10]

    def zone_col_value(tz, keys):
        """What the date column ends up holding after `keys`."""
        target = path("tz_col.bwx")
        app.run(target, keys, tz=tz)
        data = read_save(target)
        cat  = str(data["views"][0]["sections"][0]["columns"][1]["cat_id"])
        return data["items"][0]["values"].get(cat, "(unset)")[:10]

    for tz in ZONES:
        want = zone_today(tz)
        checks.check("%s: Entry is stamped today" % tz,
                     entry_stamp(tz), want.isoformat())
        # CAL_OPEN ends with the F3 that opens the calendar; ENTER accepts the
        # day it opened on.  Dropping the F3 leaves the cursor on the cell, so
        # F2 edits it and a typed date goes through parse_date_input instead.
        checks.check("%s: the calendar opens on today" % tz,
                     zone_col_value(tz, CAL_OPEN + [ENTER]), want.isoformat())
        checks.check("%s: \"tomorrow\" means tomorrow" % tz,
                     zone_col_value(tz, CAL_OPEN[:-1] + [F2]
                                        + list("tomorrow") + [ENTER]),
                     (want + datetime.timedelta(days=1)).isoformat())

    # ── Token dates ─────────────────────────────────────────────────────────
    # An anchor letter and a signed offset, typed into a date column: `t` today
    # in days, `w`/`m`/`y` in weeks/months/years, `mb`/`me` the first and last
    # day of a month.  The arithmetic is unit-tested against `today()` in
    # `app.rs`; what is checked here is the whole path -- the cell opens, takes
    # the token, stores a resolved date -- and the orderings a parser change
    # could quietly undo.  `off`, `month` and `year` above are the same
    # expectations the calendar checks are built from.
    checks.section("Token dates resolve when typed into a date column")

    def token_cell(text, name, whole=False):
        """What a When column holds after `text` is typed into item 0's cell.

        Two j's reach When: Entry stamps itself when empty and would show a
        cleared cell as today.  F2 opens the cell and Ctrl+K clears it, the
        caret opening at the start.
        """
        target = path(name)
        fixtures.sections(target, 2, 2)
        app.run(target, [alt("l"), "j", "j", ENTER, "l", F2, C_K]
                        + list(text) + [ENTER], keep=True, save=True)
        data = read_save(target)
        col = data["views"][0]["sections"][0]["columns"][-1]
        got = data["items"][0]["values"].get(str(col["cat_id"]), "(unset)")
        return got if whole or got == "(unset)" else got[:10]

    def month_edge(n, last):
        """The 1st or the last day of the month `n` months from this one."""
        m = today.month - 1 + n
        y, m = today.year + m // 12, m % 12 + 1
        return today.replace(year=y, month=m,
                             day=calmod.monthrange(y, m)[1] if last else 1).isoformat()

    checks.check("t stands for today, and takes days",
                 (token_cell("t", "tk1.bwx"), token_cell("t+1", "tk2.bwx"),
                  token_cell("t-7", "tk3.bwx")),
                 (off(0), off(1), off(-7)))
    checks.check("w takes weeks",
                 (token_cell("w+2", "tk4.bwx"), token_cell("w-1", "tk5.bwx")),
                 (off(14), off(-7)))
    checks.check("m takes months and y takes years",
                 (token_cell("m+5", "tk6.bwx"), token_cell("m-3", "tk7.bwx"),
                  token_cell("y+1", "tk8.bwx"), token_cell("y-1", "tk9.bwx")),
                 (month(5), month(-3), year(1), year(-1)))
    # `mb` and `me` step whole months from the first, so they do not inherit
    # the day-clamping of `month` above: from the 31st, `mb+1` is the 1st.
    checks.check("mb and me are the ends of a month",
                 (token_cell("mb", "tka.bwx"), token_cell("mb+1", "tkb.bwx"),
                  token_cell("mb-1", "tkc.bwx"), token_cell("me", "tkd.bwx"),
                  token_cell("me-1", "tke.bwx")),
                 (month_edge(0, False), month_edge(1, False),
                  month_edge(-1, False), month_edge(0, True),
                  month_edge(-1, True)))
    # The orderings the token block rests on, each of which parsed as something
    # else before it existed and would again if it moved.  `t-7` and `w+2` have
    # no separator the date parser knows, so their digits used to reach the
    # time branch and answer 07:00 and 02:00 today -- a wrong date that looks
    # like a right one.  `tomorrow` has to keep beating `t`, or every word
    # starting with an anchor letter becomes an offset.  A sign is required,
    # so `t7` is still a time, as `+7d` still is.
    checks.check("a token beats the time fallback, a word beats a token",
                 (token_cell("t-7", "tkf.bwx", whole=True),
                  token_cell("w+2", "tkg.bwx", whole=True),
                  token_cell("tomorrow", "tkh.bwx", whole=True),
                  token_cell("t7", "tki.bwx", whole=True)),
                 (off(-7) + " 00:00:00", off(14) + " 00:00:00",
                  off(1) + " 00:00:00", off(0) + " 07:00:00"))
    checks.check("and a time after a token is still a time",
                 token_cell("t+1 3pm", "tkj.bwx", whole=True),
                 off(1) + " 15:00:00")
    # w, m and y mean nothing alone -- t already says today -- so they fall
    # through, match nothing, and clear the cell as any junk does.
    checks.check("w, m and y need an offset to mean anything",
                 [token_cell(c, "tkk%s.bwx" % c) for c in ("w", "m", "y")],
                 ["(unset)"] * 3)

    checks.section("Token dates float when typed into a filter bound")

    # Start and End keep what they recognise as a DateBound and resolve it
    # afresh every time the filter runs; anything else falls through to the cell
    # parser and freezes to one date.  Both kinds look identical on screen, so
    # these read the bound out of the save file -- which is the point of the
    # section: `t+1` parsed in a bound before this went in and landed on
    # Absolute, a field that worked and quietly stopped following the clock.
    DF_START = [F6, DOWN, DOWN, F3, DOWN, DOWN, F3, DOWN]

    def bound(text, name):
        """The `start` bound a Date Filter saves after `text` is typed into it.

        Three Enters: one ends the field edit, one accepts the Date Filter, one
        accepts Section Properties behind it.
        """
        target = path(name)
        app.run(target, DF_START + [F2] + list(text) + [ENTER, ENTER, ENTER])
        df = read_save(target)["views"][0]["sections"][0].get("date_filter")
        return json.dumps((df or {}).get("start"), sort_keys=True)

    def kind(k, value=None):
        return json.dumps({"kind": k} if value is None else
                          {"kind": k, "value": value}, sort_keys=True)

    def offset(n, unit):
        return kind("Offset", {"n": n, "unit": unit})

    checks.check("t is today, and t+n a day offset",
                 (bound("t", "bd1.bwx"), bound("t+1", "bd2.bwx"),
                  bound("t-7", "bd3.bwx")),
                 (kind("Today"), offset(1, "Days"), offset(-7, "Days")))
    checks.check("w, m and y carry their own units",
                 (bound("w-2", "bd4.bwx"), bound("m+5", "bd5.bwx"),
                  bound("y-1", "bd6.bwx")),
                 (offset(-2, "Weeks"), offset(5, "Months"), offset(-1, "Years")))
    # One vocabulary over the two places rather than two: a token stores the
    # bound the signed form already stored, which is also why the field reads
    # back as `+1d` once the dialog is reopened.
    checks.check("a token stores what the signed spelling stores",
                 (bound("t+1", "bd7.bwx"), bound("+1d", "bd8.bwx")),
                 (offset(1, "Days"), offset(1, "Days")))
    # mb and me are left out on purpose: a floating month edge would be two new
    # variants in an enum the save file carries.  They still work in a bound,
    # by the fall-through, as a fixed date.
    checks.check("mb and me freeze instead of floating",
                 (bound("mb", "bd9.bwx"), bound("me-1", "bda.bwx")),
                 (kind("Absolute", month_edge(0, False)),
                  kind("Absolute", month_edge(-1, True))))
    # The words still outrank the tokens -- every one of them opens with an
    # anchor letter -- and a bare unit is no more a bound than it is a date.
    checks.check("words beat tokens, and a bare unit is nothing",
                 (bound("today", "bdb.bwx"), bound("tues", "bdc.bwx"),
                  bound("mon", "bdd.bwx"), bound("w", "bde.bwx")),
                 (kind("Today"), kind("Weekday", "Tue"),
                  kind("Weekday", "Mon"), "null"))
    # And the fall-through is otherwise untouched: a count and a unit freezes
    # in a filter exactly as it did, which is the thing tokens are not.
    checks.check("3 days is still a fixed date in a filter",
                 bound("3 days", "bdg.bwx"),
                 kind("Absolute", off(3)))
    # The help popup is the only place the field says what it takes, so it has
    # to name them; it grew two rows to fit both halves without clipping.
    df_tok = screen(app.run(path("bdh.bwx"), DF_START + [F1]))
    checks.check("and the F1 popup names the tokens on both halves",
                 ("t   t+1  w-2  m+5  y-1" in df_tok,
                  "mb  me  mb-1  me-1" in df_tok,
                  "pick this date from a calendar" in df_tok),
                 (True, True, True))

    checks.section("Sections own their columns")

    # Columns belong to sections, as they do in Agenda: each section holds its
    # own `Column` objects, and `Column::linked` is what keeps the same-headed
    # ones in other sections moving with them.  Nothing unlinks anything yet --
    # `Insert in` and `Link with other sections` are what will -- so every
    # section still holds the same linked set and the screen is what it was.
    # What these watch is that the sets stay equal through the operations that
    # change them, because a section whose list drifts is what the renderer and
    # the printer, both of which now read the section, would fall off first.
    def sec_lists(keys, name, nsec=3):
        """(column names, left_count, every section agrees, section count).

        Read from the first section, since the point of the third element is
        that there is nothing to choose between them.  Ids are not asserted:
        they come from the id counter and would pin this to a fixture.
        """
        target = path(name)
        fixtures.sections(target, nsec, 1)
        add = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
        # keep=True, or `run` deletes the fixture before the app sees it.
        app.run(target, add + keys, keep=True)
        v     = read_save(target)["views"][0]
        secs  = v["sections"]
        first = secs[0]
        def shape(sec):
            return ([(c["name"], c["cat_id"], c["width"], c["linked"])
                     for c in sec["columns"]], sec["left_count"])
        return ([c["name"] for c in first["columns"]],
                first["left_count"],
                all(shape(sec) == shape(first) for sec in secs),
                len(secs))

    checks.check("every section lists both added columns",
                 sec_lists([], "psc1.bwx"), (["Entry", "When"], 0, True, 3))
    # Crossing changes only `left_count`, and only in the cursor's section --
    # the same rule as reposition, so it too is where the sections stop
    # agreeing.  `crossings` below reads the boundaries one by one; this pair
    # is here for the count the cursor's own section ends up with, and for the
    # fact that crossing back makes them agree again because all three land on
    # the same number rather than because the move travelled.
    checks.check("and follows a column across to the left",
                 sec_lists(["h", C_H], "psc2.bwx"), (["Entry", "When"], 1, False, 3))
    checks.check("and back again",
                 sec_lists(["h", C_H, C_L], "psc3.bwx"), (["Entry", "When"], 0, True, 3))
    # Remove takes the id out of every section, not just the view's list.
    checks.check("and drops a removed column from all of them",
                 sec_lists([alt("v"), "c", "r", ENTER], "psc4.bwx"),
                 (["Entry"], 0, True, 3))
    # A section added after the columns exist starts with no list of its own,
    # and would draw no columns at all if nothing filled it in.
    checks.check("a section added afterwards lists them too",
                 sec_lists([alt("j"), "j", ENTER], "psc5.bwx"),
                 (["Entry", "When"], 0, True, 4))
    # Reposition is the one operation that does *not* travel.  Agenda moves a
    # column in the cursor's section only, even when it is linked -- verified
    # in the real program, the help file being silent on it -- so a reposition
    # is where the sections stop agreeing, and the third element says so.
    checks.check("a reposition reorders the cursor's section alone",
                 sec_lists([alt("v"), "c", "p", "h", ENTER], "psc6.bwx"),
                 (["When", "Entry"], 0, False, 3))

    def orders(keys, name, nsec=3):
        """Each section's column order, to see which ones a move touched."""
        target = path(name)
        fixtures.sections(target, nsec, 1)
        add = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
        app.run(target, add + keys, keep=True)
        return [[c["name"] for c in sec["columns"]]
                for sec in read_save(target)["views"][0]["sections"]]

    checks.check("and the other sections keep the order they had",
                 orders([alt("v"), "c", "p", "h", ENTER], "psc8.bwx"),
                 [["When", "Entry"], ["Entry", "When"], ["Entry", "When"]])
    # From a different section, it is that section that reorders -- the move
    # follows the cursor, which is the whole of what "current" means here.
    checks.check("and it is whichever section the cursor is in",
                 orders(["j", "j"] + [alt("v"), "c", "p", "h", ENTER], "psc9.bwx"),
                 [["Entry", "When"], ["When", "Entry"], ["Entry", "When"]])
    # Crossing the item column is the same rule, and was the live bug: it used
    # to move the boundary in every section, dragging columns the user had not
    # touched across the item column in sections they were not looking at.
    def crossings(keys, name, nsec=3):
        target = path(name)
        fixtures.sections(target, nsec, 1)
        add = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
        app.run(target, add + keys, keep=True)
        return [sec["left_count"]
                for sec in read_save(target)["views"][0]["sections"]]

    checks.check("crossing the item column moves one section's boundary",
                 crossings(["h", C_H], "psc10.bwx"), [1, 0, 0])
    checks.check("and from another section, only that one's",
                 crossings(["j", "j", "h", C_H], "psc11.bwx"), [0, 1, 0])

    # The view's own list is where columns used to live.  A file the app has
    # written carries it empty, so nothing is reading it by accident and an
    # older build opening the file still finds the field it expects.
    def legacy(name):
        target = path(name)
        fixtures.sections(target, 2, 1)
        app.run(target, [alt("l"), "j", ENTER], keep=True)
        v = read_save(target)["views"][0]
        return (v["columns"], v["left_count"])

    checks.check("and the view's own column list is left empty",
                 legacy("psc7.bwx"), ([], 0))

    checks.section("Insert in: which sections a new column lands in")

    # Agenda's `Insert in`, "(Only for Column Add)": Current section "only in
    # the highlighted section", All sections "in all sections of current view".
    # It was a fixed line at the foot of the box reading "All sections" and is
    # a setting now, sitting where the manual puts it -- below Width and above
    # Position.  This is the first thing in beeswax that makes two sections
    # show different columns, so it is also where sections stop lining up
    # vertically: a section with fewer columns gets a wider item column.
    ADD  = [alt("v"), "c", "a"]       # View > Column > Add
    PICK = [F3, "j", ENTER]           # Head: take the first category
    TO_INS = [DOWN, DOWN]             # Head -> Width -> Insert in

    def add_box(keys):
        """The Add box's setting rows, label and value, in order."""
        target = path("ins_box.bwx")
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, ADD + keys, keep=True, rows=28), rows=28)
        rows = []
        for line in text.split("\n"):
            body = line.strip().strip("\u2551").strip()
            for label in ("Column head:", "Width:", "Insert in:", "Position:", "Format:"):
                if body.startswith(label):
                    rows.append((label, body[len(label):].strip()))
        return rows

    checks.check("the box lists Insert in between Width and Position",
                 [r[0] for r in add_box([])],
                 ["Column head:", "Width:", "Insert in:", "Position:", "Format:"])
    checks.check("and it starts on Agenda's default",
                 dict(add_box([]))["Insert in:"], "All sections")
    # Space toggles a two-value setting in every other box; it does here too.
    checks.check("Space turns it over, and back",
                 (dict(add_box(PICK + TO_INS + [" "]))["Insert in:"],
                  dict(add_box(PICK + TO_INS + [" ", " "]))["Insert in:"]),
                 ("Current section", "All sections"))
    # F8 is DEFAULT, and the default is the value the box opens on.
    checks.check("and F8 puts the default back",
                 dict(add_box(PICK + TO_INS + [" ", F8]))["Insert in:"],
                 "All sections")
    # F3 opens the same Choices overlay the Position setting uses.  Scraped
    # locally rather than with `panel`, which is defined further down this
    # function and so is unreadable from here -- an assignment anywhere in a
    # function makes the name local to the whole of it.
    def choices_rows(keys):
        target = path("ins_ch.bwx")
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, ADD + keys, keep=True, rows=28), rows=28)
        # The picker is drawn over the form, so each of its rows carries the
        # form's own border too: take what lies between the picker's verticals.
        out, inside = [], False
        for line in text.split("\n"):
            if "Choices" in line and "\u250c" in line:
                inside = True
                continue
            if inside:
                if "\u2514" in line:
                    break
                parts = line.split("\u2502")
                if len(parts) >= 3 and parts[1].strip():
                    out.append(parts[1].strip())
        return out

    checks.check("F3 lists both choices, in the manual's order",
                 choices_rows(PICK + TO_INS + [F3]),
                 ["Current section", "All sections"])
    checks.check("and picking from the list sets it",
                 dict(add_box(PICK + TO_INS + [F3, "j", ENTER]))["Insert in:"],
                 "All sections")

    def added(keys, cursor_to=1, nsec=3, name="ins.bwx"):
        """Which sections hold a column, and whether each copy is linked."""
        target = path(name)
        fixtures.sections(target, nsec, 1)
        app.run(target, ["j"] * (cursor_to * 2) + ADD + PICK + keys + [ENTER],
                keep=True)
        v = read_save(target)["views"][0]
        return [[(c["name"], c["linked"]) for c in sec["columns"]]
                for sec in v["sections"]]

    checks.check("All sections puts the column in every one of them",
                 added([]), [[("Entry", True)]] * 3)
    checks.check("Current section puts it in the highlighted one alone",
                 added(TO_INS + [" "]),
                 [[], [("Entry", True)], []])
    # The highlighted one, not the first one: the setting follows the cursor.
    checks.check("and follows the cursor to whichever section that is",
                 added(TO_INS + [" "], cursor_to=2),
                 [[], [], [("Entry", True)]])
    # The copy is linked even though it is alone, because the two settings are
    # not alternatives: `Insert in` is where it appears, `linked` is whether
    # later edits travel.  A single linked column is a group of one, which is
    # what lets a column added to another section later join it.
    checks.check("and the lone column is still linked, not unlinked",
                 added(TO_INS + [" "])[1], [("Entry", True)])

    checks.section("Where an All sections add puts the column")

    # Agenda states `Position` as "to the right of the highlight", and the
    # highlight is in exactly one section -- so an index read off that section
    # means nothing in a section whose list differs.  Settled by testing the
    # real program: what travels is the *head* the highlight was on, and the
    # *side* of the item column the new column lands on.  Each section keeps
    # its own left_count rather than being handed the cursor section's.
    WHEN = [F3, "j", "j", ENTER]            # the Add box's second category
    DONE = [F3, "j", "j", "j", ENTER]       # and its third

    def sec_layout(keys, name, nsec=2):
        """Each section's column order, and its own left/right split."""
        target = path(name)
        fixtures.sections(target, nsec, 1)
        app.run(target, keys, keep=True)
        return [([c["name"] for c in sec["columns"]], sec["left_count"])
                for sec in read_save(target)["views"][0]["sections"]]

    # `Entry` in both sections, then `When` in section 1 alone and to its
    # left, so the shared head sits at index 0 in one section and index 1 in
    # the other.  That offset is the whole point: it is what makes carrying an
    # index and carrying a head give different answers.
    # The trailing `l` is the slot rule at work: coming back up from `When`,
    # which is section 2's slot 1, lands on section 1's slot 1 -- its item
    # column, section 1 being one slot narrower.  One step right is `Entry`,
    # which is where this wants to add from.
    DIVERGE = ([alt("l"), "j", ENTER]
               + ["j", "j"] + ADD + WHEN + TO_INS + [" "] + [DOWN, " "] + [ENTER]
               + ["k", "k"] + ["l"])

    checks.check("the lists really do diverge first",
                 [cols for cols, _ in sec_layout(DIVERGE, "anc1.bwx")],
                 [["Entry"], ["When", "Entry"]])
    # The transcribed Agenda test.  Adding right of `Entry` from section 0
    # puts it right of `Entry` in section 1 too.  Reusing section 0's index
    # would have given ["When", "Done", "Entry"], which is what this did
    # before -- so the check is not vacuous.
    checks.check("an All sections add lands beside the same head",
                 [cols for cols, _ in sec_layout(DIVERGE + ADD + DONE + [ENTER], "anc2.bwx")],
                 [["Entry", "Done"], ["When", "Entry", "Done"]])

    # The other half: the side carries, the count does not.  Section 0 gets a
    # column left of its item text and section 1 gets none.
    SPLIT = ([alt("l"), "j", ENTER] + ["h"]
             + ADD + WHEN + TO_INS + [" "] + [DOWN, " "] + [ENTER])

    checks.check("one section can hold a left column the other has not",
                 sec_layout(SPLIT, "anc3.bwx"),
                 [(["When", "Entry"], 1), (["Entry"], 0)])
    # Two `l`s, not one: in cursor order the item column sits between the left
    # band and the right one, so stepping right off `When` lands on the items
    # first and on `Entry` second.
    checks.check("a right-side add leaves each section's own split alone",
                 sec_layout(SPLIT + ["l", "l"] + ADD + DONE + [ENTER], "anc4.bwx"),
                 [(["When", "Entry", "Done"], 1), (["Entry", "Done"], 0)])
    # Handing section 1 section 0's count would have made this (..., 1) and
    # dragged its `Entry` across the item column -- a section the user never
    # touched, which is the bug this replaced.

    # Added beside a left-band column instead.  Section 0 has `When` to sit
    # beside and the new column joins its left band; section 1 has no `When`,
    # so there is nothing to sit beside and it goes against the item column on
    # the *right*, with that section's split untouched.  Agenda does exactly
    # this -- the side is carried only as far as the head is.  Reading it as
    # "the side always carries" put the column on section 1's left instead,
    # pushing a column across the item text in a section nobody had touched.
    checks.check("while a left-side add leaves a headless section alone",
                 sec_layout(SPLIT + ADD + DONE + [ENTER], "anc5.bwx"),
                 [(["When", "Done", "Entry"], 2), (["Done", "Entry"], 0)])

    checks.section("A row move carries the column slot, counted from the right")

    # `col_cursor` is one number over a banded space: 0 is the item column,
    # 1..=left_count the left band, left_count+1..=n the right band.  A row
    # move does not carry *that* number -- it carries the visual slot counted
    # from the right edge, the item column being one of the slots.
    #
    # Agenda's, and tested there rather than inferred.  The two sections below
    # are `When Done | item | Entry` and `| item | Done Entry`, four slots
    # against three:
    #
    #     slot      3       2       1        0
    #     sec 1   When    Done    item    Entry
    #     sec 2      -    item    Done    Entry
    #
    # Counting from the left would send the item column to `Entry` and `Done`
    # to `Done`.  Counting from the right sends them to `Done` and to the item
    # column, which is what Agenda does.  The two agree whenever the sections
    # are equally wide, which is why a first test built from two equal-width
    # sections could not tell them apart and wrongly cleared the old
    # behaviour.
    def cur_head(keys, name):
        """Which column the cursor is on, read off its Properties box."""
        target = path(name)
        fixtures.sections(target, 2, 1)
        text = screen(app.run(target, keys + [F6], keep=True, rows=28), rows=28)
        for line in text.split("\n"):
            if "Column head:" in line:
                body = line.strip().strip("\u2551").strip()[len("Column head:"):]
                return body.split("Category type:")[0].strip()
        return "items"          # the item column has no properties box

    # Scenario C: `When` into section 1 alone and to the left, then `Done`
    # beside it for all sections.
    C = SPLIT + ADD + DONE + [ENTER]
    # Where the add leaves the cursor is `Done`; the rest are a step away.
    AT = {"When": ["h"], "Done": [], "items": ["l"], "Entry": ["l", "l"]}

    checks.check("the cursor lands on each of section 1's four slots",
                 tuple(cur_head(C + AT[k], "cs%d.bwx" % n)
                       for n, k in enumerate(["When", "Done", "items", "Entry"])),
                 ("When", "Done", "items", "Entry"))
    checks.check("and a row move carries the slot, not the column",
                 tuple(cur_head(C + AT[k] + ["j", "j"], "cd%d.bwx" % n)
                       for n, k in enumerate(["When", "Done", "items", "Entry"])),
                 ("items", "items", "Done", "Entry"))

    # Two slots of section 1 collapse onto section 2's item column, so the
    # move cannot be undone by reading the screen -- which is why the slot is
    # remembered rather than recomputed.  Down from `When` and back up returns
    # to `When`, not to `Done`.
    checks.check("a slot too far left is kept while out of sight",
                 cur_head(C + AT["When"] + ["j", "j", "k", "k"], "cg1.bwx"),
                 "When")
    checks.check("and an unclamped one round-trips as well",
                 cur_head(C + AT["Done"] + ["j", "j", "k", "k"], "cg2.bwx"),
                 "Done")
    # A deliberate sideways move rewrites the goal, so the same screen
    # position now goes back up to a different column.
    checks.check("while stepping sideways rewrites what is wanted",
                 cur_head(C + AT["Entry"] + ["j", "j"] + ["h", "h"] + ["k", "k"],
                          "cg3.bwx"),
                 "Done")

    checks.section("Link with other sections")

    # Agenda's `Link with other sections`, "(Only for Column Properties)":
    # Yes "link this column to columns in other sections with same head.
    # Linked columns are treated as a unit"; No "unlink this column so changes
    # to it won't affect other columns."  The flag and both ends of its effect
    # were already in the model -- this is the setting that makes it
    # reachable, so until now every column was linked and nothing could prove
    # the unlinked paths were ever taken.
    #
    # It sits between Width and Format, which is the manual's order.  `Insert
    # in` and `Position` occupy that gap on the Add box and are absent here,
    # the two boxes being Add-only and Properties-only respectively.
    LINK_ADD = [alt("l"), "j", ENTER]              # Entry, a Date category
    STD_ADD  = [alt("l")] + ["j"] * 4 + [ENTER]    # Initial Section, a Standard one
    TO_LINK  = [DOWN, DOWN]                        # Head -> Width -> Link
    UNLINK   = [F6] + TO_LINK + [" ", ENTER]
    # The fixture leaves the cursor on section 1's item row.  Remove answers
    # from a column head only, so the heads are a step away in each direction.
    HEAD0, HEAD1 = ["k"], ["j"]

    LABELS = ("Column head:", "Width:", "Link with other sections:",
              "Category type:", "Format:", "Display date and/or time:")

    def props_body(keys, name, add=None):
        """The Properties box's own rows, the view behind it stripped off."""
        target = path(name)
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, (add or LINK_ADD) + keys, keep=True, rows=28),
                      rows=28)
        # The box is drawn over the view, so each row carries the section text
        # too: take what lies between its own verticals.
        return [line.split("\u2551")[1] for line in text.split("\n")
                if line.count("\u2551") >= 2]

    def props_rows(keys, name, add=None):
        """Its settings as (label, value), two to a row where Agenda pairs them."""
        out = []
        for body in props_body(keys, name, add):
            # A row can carry two settings, so every label is looked for
            # anywhere in it, and a value runs to the next label or the end.
            at = sorted((body.index(l), l) for l in LABELS if l in body)
            for n, (i, lab) in enumerate(at):
                end = at[n + 1][0] if n + 1 < len(at) else len(body)
                out.append((lab, body[i + len(lab):end].strip()))
        return out

    # Agenda pairs Width with Link the way it pairs Column head with Category
    # type -- two settings to a row, not one.  These were a flat top-to-bottom
    # list until the layout was matched to the screenshots.
    checks.check("a Standard column pairs them two to a row",
                 [l for l, _ in props_rows([F6], "lk1.bwx", add=STD_ADD)],
                 ["Column head:", "Category type:",
                  "Width:", "Link with other sections:", "Format:"])
    checks.check("and a Date column pairs them the same way",
                 [l for l, _ in props_rows([F6], "lk2.bwx")][:4],
                 ["Column head:", "Category type:",
                  "Width:", "Link with other sections:"])
    # The two right-hand labels are right-aligned on their colon, so their
    # values begin together -- which is the point of pairing them.
    def colon_cols(keys, name, add=None):
        out = []
        for body in props_body(keys, name, add):
            for lab in ("Category type:", "Link with other sections:"):
                if lab in body:
                    out.append(body.index(lab) + len(lab))
        return out

    checks.check("with the colons of the right-hand pair lined up",
                 len(set(colon_cols([F6], "lk1b.bwx", add=STD_ADD))), 1)

    link_of = lambda keys, name: dict(props_rows(keys, name))["Link with other sections:"]
    checks.check("it opens on Yes, which is what a new column is",
                 link_of([F6], "lk3.bwx"), "Yes")
    checks.check("Space turns it over, and back",
                 (link_of([F6] + TO_LINK + [" "], "lk4.bwx"),
                  link_of([F6] + TO_LINK + [" ", " "], "lk5.bwx")),
                 ("No", "Yes"))
    # Two values, so either arrow does what Space does -- as on the box's
    # other two-value settings.  Agenda gives none of them a Choices list.
    checks.check("and so does an arrow, in either direction",
                 (link_of([F6] + TO_LINK + ["h"], "lk6.bwx"),
                  link_of([F6] + TO_LINK + ["l"], "lk7.bwx")),
                 ("No", "No"))
    checks.check("F8 puts Yes back, that being the default",
                 link_of([F6] + TO_LINK + [" ", F8], "lk8.bwx"), "Yes")

    def linkage(keys, name):
        """Each section's one column, as (linked, width)."""
        target = path(name)
        fixtures.sections(target, 3, 1)
        app.run(target, LINK_ADD + keys, keep=True)
        return [(s["columns"][0]["linked"], s["columns"][0]["width"])
                if s["columns"] else None
                for s in read_save(target)["views"][0]["sections"]]

    checks.check("ENTER writes the setting, and Esc does not",
                 (linkage([F6] + TO_LINK + [" ", ENTER], "lk9.bwx")[0],
                  linkage([F6] + TO_LINK + [" ", ESC], "lk10.bwx")[0]),
                 ((False, 12), (True, 12)))

    # The point of the setting.  `propagate_linked` reads the flag at both
    # ends: an unlinked column is not reached, and nothing reaches out of one.
    def WIDTH(n):
        return [F6, DOWN, DEL, F2] + list(str(n)) + [ENTER, ENTER]

    checks.check("an edit elsewhere no longer reaches an unlinked column",
                 linkage(HEAD1 + UNLINK + ["k", "k"] + WIDTH(40), "lk11.bwx"),
                 [(True, 40), (False, 12), (True, 40)])
    checks.check("and an edit to it reaches nobody else",
                 linkage(HEAD1 + UNLINK + WIDTH(33), "lk12.bwx"),
                 [(True, 12), (False, 33), (True, 12)])
    checks.check("while relinking lets both travel again",
                 linkage(HEAD1 + UNLINK + UNLINK + ["k", "k"] + WIDTH(40), "lk13.bwx"),
                 [(True, 40), (True, 40), (True, 40)])

    # Agenda says the same of Remove: "if the column in a section is unlinked,
    # it won't be removed either."  `col_delete` already carried the
    # exception; nothing could reach it before.
    RM = [DEL, ENTER]
    checks.check("removing a linked column takes the whole group",
                 linkage(HEAD0 + RM, "lk14.bwx"), [None, None, None])
    checks.check("but leaves an unlinked one standing",
                 linkage(HEAD1 + UNLINK + ["k", "k"] + RM, "lk15.bwx"),
                 [None, (False, 12), None])
    checks.check("and removing the unlinked one takes only it",
                 linkage(HEAD1 + UNLINK + RM, "lk16.bwx"),
                 [(True, 12), None, (True, 12)])

    checks.section("F3 Choices on the Column Properties settings")

    # Agenda offers a Choices list on every setting in this box, the
    # two-value ones included.  beeswax had none: F3 only opened the head's
    # category picker, and a note in the README said -- wrongly -- that
    # Agenda had none either.
    DATE_ADD = [alt("l"), "j", ENTER]      # 1j = Entry, a Date category

    def box_rows(keys, name, rows=30):
        """The Properties box's own rows."""
        target = path(name)
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, DATE_ADD + keys, keep=True, rows=rows), rows=rows)
        return [l.split("\u2551")[1].rstrip() for l in text.split("\n")
                if l.count("\u2551") >= 2]

    def choices(keys, name, rows=30):
        """(which setting the open Choices list names, its entries)."""
        target = path(name)
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, DATE_ADD + keys, keep=True, rows=rows), rows=rows)
        # The list draws a single-ruled box over the double-ruled one.
        inner = [l.split("\u2502")[1] for l in text.split("\n") if l.count("\u2502") >= 2]
        head = next((r.strip()[len("Select "):] for r in inner
                     if r.strip().startswith("Select ")), None)
        return head, [r.strip() for r in inner
                      if r.strip() and not r.strip().startswith("Select ")]

    def row_with(keys, name, lab):
        return next((r for r in box_rows(keys, name) if lab in r), None)

    def sample(keys, name, rows=30):
        """The Formatted Sample, the box's last row with anything in it."""
        filled = [r.strip() for r in box_rows(keys, name, rows) if r.strip()]
        return filled[-1] if filled else None

    # Settings are paired two to a row, so a row's text runs on into the
    # next setting's label unless it is cut there.
    PAIRED = ("Category type:", "Link with other sections:", "Clock:",
              "Show am/pm:", "Time separator:")

    def val_of(keys, name, lab):
        """One setting's value, with whatever shares its row cut off."""
        row = row_with(keys, name, lab)
        if row is None:
            return None
        val = row.split(lab, 1)[1]
        for other in PAIRED:
            val = val.split(other)[0]
        return val.strip()


    # Field order for a Date column: Head, Width, Link, Display, Show day of
    # week, Clock, Date format, [Show am/pm], Date separator, Time separator.
    TO_LINK  = [F6, DOWN, DOWN]
    TO_CLOCK = [F6] + [DOWN] * 5
    TO_24    = TO_CLOCK + [F3, UP, ENTER]          # pick 24 hr off the list

    checks.check("F3 on Link offers Yes and No",
                 choices(TO_LINK + [F3], "ch1.bwx"),
                 ("Link with other sections", ["Yes", "No"]))
    checks.check("on Show day of week, No and Yes",
                 choices([F6] + [DOWN] * 4 + [F3], "ch2.bwx"),
                 ("Show day of week", ["No", "Yes"]))
    checks.check("on Clock, 24 hr and 12 hr",
                 choices(TO_CLOCK + [F3], "ch3.bwx"),
                 ("Clock", ["24 hr", "12 hr"]))
    checks.check("on Show am/pm, Yes and No",
                 choices([F6] + [DOWN] * 7 + [F3], "ch4.bwx"),
                 ("Show am/pm", ["Yes", "No"]))
    checks.check("and on Date separator, Agenda's six plus (none)",
                 choices([F6] + [DOWN] * 8 + [F3], "ch5.bwx"),
                 ("Date separator", ["/", "-", ".", ",", "(space)", ":", "(none)"]))
    # The two that are not punctuation, which is why this could not stay a
    # char: a space has to be spelt out, and nothing at all cannot be one.
    checks.check("a date separator of a space, and of nothing at all",
                 (sample([F6] + [DOWN] * 8 + [F3] + [DOWN] * 4 + [ENTER], "ch30.bwx"),
                  sample([F6] + [DOWN] * 8 + [F3] + [DOWN] * 6 + [ENTER], "ch31.bwx")),
                 ("03 04 26 3:16pm", "030426 3:16pm"))
    # The three that needed the model widened first.  Agenda's own orders.
    checks.check("on Display date and/or time, Agenda's four plus Custom",
                 choices([F6] + [DOWN] * 3 + [F3], "ch6.bwx"),
                 ("Display date and/or time",
                  ["Date only", "Date time", "Time date", "Time only", "Custom..."]))
    checks.check("on Time separator, Agenda's two and beeswax's two",
                 choices([F6] + [DOWN] * 9 + [F3], "ch8.bwx"),
                 ("Time separator", [":", ".", "hm", "(none)"]))
    # Twenty codes, in the help file's order, and Custom after them.
    # Twenty, and no Custom: a pattern describes the whole cell, so it is a
    # fifth answer to `Display date and/or time` rather than a
    # twenty-first date layout.  Under `Date format` it would have had to
    # override the setting above it.
    checks.check("and on Date format, Agenda's twenty and nothing else",
                 choices([F6] + [DOWN] * 6 + [F3], "ch7.bwx", rows=40),
                 ("Date format",
                  ["MMDDYY", "MMDDYYYY", "DDMMYY", "DDMMYYYY",
                   "YYMMDD", "YYYYMMDD", "YYDDMM", "YYYYDDMM",
                   "MMMDD", "MMMDDYY", "MMMDDYYYY",
                   "DDMMM", "DDMMMYY", "DDMMMYYYY",
                   "<Day>#", "Day#", "<Week>#", "Week#",
                   "Relative", "Relative#"]))

    # The box writes the bare code, as Agenda does.  It used to spell
    # `MM/DD/YY`, baking in a separator that contradicted the setting
    # beside it the moment that setting was anything but a slash.
    checks.check("the Date format row shows the bare code",
                 val_of([F6], "ch23.bwx", "Date format:"), "MMDDYY")
    # The sample is the formatter's own output, so it pins that the code
    # reaches it and that the separator is applied at render time rather
    # than carried in the label.
    PICK_YMD = [F6] + [DOWN] * 6 + [F3] + [DOWN] * 5 + [ENTER]
    checks.check("and picking another code writes it, sample and all",
                 (val_of(PICK_YMD, "ch24.bwx", "Date format:"),
                  sample(PICK_YMD, "ch25.bwx")),
                 ("YYYYMMDD", "2026/03/04 3:16pm"))
    # A code that is not a date layout at all: Relative is told against
    # today, and the sample date is a fixed one.
    PICK_REL = [F6] + [DOWN] * 6 + [F3] + [DOWN] * 18 + [ENTER]
    checks.check("including one that is not a layout but a reckoning",
                 val_of(PICK_REL, "ch26.bwx", "Date format:"), "Relative")
    # Agenda's label, where beeswax said `Date and time`, and the fourth
    # option it could not say at all.
    checks.check("Display date and/or time uses Agenda's wording",
                 val_of([F6], "ch27.bwx", "Display date and/or time:"), "Date time")
    checks.check("and can now put the time before the date",
                 sample([F6] + [DOWN] * 3 + [F3] + [DOWN] + [ENTER], "ch28.bwx"),
                 "3:16pm 03/04/26")
    # `hm` is why the time separator could not stay a char.  It is also the
    # one that takes a space before am/pm, rather than running on.
    checks.check("and the time separator can say hm",
                 sample([F6] + [DOWN] * 9 + [F3] + [DOWN] * 2 + [ENTER], "ch29.bwx"),
                 "03/04/26 3h16m pm")

    checks.check("ENTER on the list writes the choice",
                 "24 hr" in (row_with(TO_24, "ch9.bwx", "Clock:") or ""), True)
    checks.check("and Esc leaves the setting as it was",
                 "12 hr" in (row_with(TO_CLOCK + [F3, UP, ESC], "ch10.bwx", "Clock:") or ""), True)

    # "(Only if Clock set to 12 hr)": the setting leaves the box entirely.
    checks.check("a 24 hr clock takes Show am/pm off the box",
                 ("Show am/pm" in " ".join(box_rows(TO_CLOCK, "ch11.bwx")),
                  "Show am/pm" in " ".join(box_rows(TO_24, "ch12.bwx"))),
                 (True, False))
    # ...so the walk must not stop on it either, in either direction.
    checks.check("and the walk steps over it going down",
                 (choices([F6] + [DOWN] * 6 + [DOWN, F3], "ch13.bwx")[0],
                  choices(TO_24 + [DOWN, DOWN, F3], "ch14.bwx")[0]),
                 ("Show am/pm", "Date separator"))
    checks.check("and going back up",
                 (choices(TO_24 + [DOWN, DOWN] + [UP, UP, F3], "ch15.bwx")[0],
                  choices([F6] + [DOWN] * 8 + [UP, UP, UP, F3], "ch16.bwx")[0]),
                 ("Clock", "Clock"))

    # The heading's parenthetical is a live indicator, not a caption.
    def paren(keys, name):
        return next((r.strip() for r in box_rows(keys, name)
                     if r.strip().startswith("(")), None)

    checks.check("the heading reports the defaults untouched",
                 paren([F6], "ch17.bwx"), "(Global defaults)")
    checks.check("and reports a setting moved off them",
                 paren(TO_24, "ch18.bwx"), "(Local settings)")
    checks.check("and F8 puts both the setting and the heading back",
                 (paren(TO_24 + [F8], "ch19.bwx"),
                  "12 hr" in (row_with(TO_24 + [F8], "ch20.bwx", "Clock:") or "")),
                 ("(Global defaults)", True))

    # The box is buffered: the list writes into its copy, and ENTER on the
    # box is still what reaches the column.
    checks.check("the choice reaches the column through ENTER on the box",
                 "24 hr" in (row_with(TO_24 + [ENTER, F6], "ch21.bwx", "Clock:") or ""), True)
    checks.check("and Esc on the box throws it away",
                 "12 hr" in (row_with(TO_24 + [ESC, F6], "ch22.bwx", "Clock:") or ""), True)

    checks.section("A pattern of one's own")

    # Picking Custom off `Display date and/or time` takes the six settings
    # under it off the box: the clock, both separators, the day of week and
    # the date code are all things the pattern itself spells out.
    TO_DISP  = [F6] + [DOWN] * 3
    PICK_CUS = TO_DISP + [F3] + [DOWN] * 3 + [ENTER]

    # Just `Custom` on this row: the pattern has a row of its own below, and
    # showing it twice meant showing it stale, since the setting only takes
    # the typed pattern on ENTER.
    checks.check("picking Custom seeds a pattern",
                 (val_of(PICK_CUS, "cu1.bwx", "Display date and/or time:"),
                  val_of(PICK_CUS, "cu1b.bwx", "Pattern:")),
                 ("Custom", "yyyy-MM-dd h:mm a"))
    checks.check("and the box shows it on a row of its own",
                 val_of(PICK_CUS, "cu2.bwx", "Pattern:"),
                 "yyyy-MM-dd h:mm a")
    checks.check("and the sample is the pattern's own output",
                 sample(PICK_CUS, "cu3.bwx"), "2026-03-04 3:16 pm")
    checks.check("and the settings it replaces come off the box",
                 [lab for lab in ("Show day of week:", "Clock:", "Date format:",
                                  "Show am/pm:", "Date separator:", "Time separator:")
                  if lab in " ".join(box_rows(PICK_CUS, "cu4.bwx"))],
                 [])
    # ...so the walk must not stop on any of them: one step down from
    # Display reaches the pattern, and one more goes round to the head.
    checks.check("and the walk goes Display, Pattern, round again",
                 (val_of(PICK_CUS + [DOWN, F2, "Z", ENTER], "cu5.bwx", "Pattern:"),
                  val_of(PICK_CUS + [DOWN, DOWN, F2, "Z", ENTER], "cu6.bwx", "Column head:")),
                 ("Zyyyy-MM-dd h:mm a", "ZEntry"))

    # The pattern is typed, so it waits for F2 the way the head and the
    # width do, and ENTER on the box is what writes it to the column.
    TYPE = lambda pat: PICK_CUS + [DOWN, F2] + [DEL] * 20 + list(pat) + [ENTER]
    checks.check("a typed pattern reaches the sample",
                 sample(TYPE("EEE d MMM yyyy"), "cu7.bwx"), "Wed 4 Mar 2026")
    checks.check("and case tells the month from the minute",
                 sample(TYPE("MM:mm"), "cu8.bwx"), "03:16")
    checks.check("and it survives ENTER on the box",
                 val_of(TYPE("yyyy.MM.dd") + [ENTER, F6], "cu9.bwx", "Pattern:"),
                 "yyyy.MM.dd")
    checks.check("but Esc on the box throws it away",
                 val_of(TYPE("yyyy.MM.dd") + [ESC, F6], "cu10.bwx",
                        "Display date and/or time:"),
                 "Date time")
    # A column on a pattern is never on the defaults.
    checks.check("and a pattern always reads as a local setting",
                 paren(PICK_CUS, "cu11.bwx"), "(Local settings)")

    checks.section("Global date settings")

    # Agenda: File Properties > Global date settings > Display format.
    # These are the settings a Date column's `(Global defaults)` heading is
    # measured against, and what a new Date column starts from.  Until they
    # existed the heading could only mean DateFmt::default(), which nothing
    # could change, so it was reporting against a constant.
    FP        = [alt("f"), "i"]
    TO_DATES  = FP + [DOWN, DOWN]
    IN_DATES  = TO_DATES + [" "]
    # The middle box is back now its other rows exist, so the seven display
    # settings sit one further in, behind a `Display format` row.  Space
    # opens a door row; ENTER is kept for accepting the box it is on.
    IN_DISP   = IN_DATES + [" "]
    GD_PAIRED = ("Category type:", "Link with other sections:", "Clock:",
                 "Show am/pm:", "Time separator:")

    def gd_rows(keys, name, rows=34):
        target = path(name)
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, keys, keep=True, rows=rows), rows=rows)
        return [l.split("\u2551")[1].rstrip() for l in text.split("\n")
                if l.count("\u2551") >= 2]

    def gd_cells(keys, name, rows=40):
        """Every box-framed segment of every line, nested boxes included.

        `gd_rows` takes the first segment, which is the outermost box's own
        content -- it cannot see a box drawn inside that one.
        """
        target = path(name)
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, keys, keep=True, rows=rows), rows=rows)
        out = []
        for line in text.split("\n"):
            parts = line.split("\u2551")
            if len(parts) >= 2:
                out.extend(p.rstrip() for p in parts[1:])
        return out

    def gd_val(keys, name, lab, rows=34):
        row = next((r for r in gd_rows(keys, name, rows) if lab in r), None)
        if row is None:
            return None
        val = row.split(lab, 1)[1]
        for other in GD_PAIRED:
            val = val.split(other)[0]
        return val.strip()

    def gd_paren(keys, name, rows=34):
        return next((r.strip() for r in gd_rows(keys, name, rows)
                     if r.strip().startswith("(")), None)

    def gd_input_saved(keys, name):
        target = path(name)
        fixtures.sections(target, 3, 1)
        app.run(target, keys, keep=True)
        return read_save(target).get("date_globals", {}).get("input", {}).get("order")

    def gd_title(keys, name, rows=34):
        target = path(name)
        fixtures.sections(target, 3, 1)
        text = screen(app.run(target, keys, keep=True, rows=rows), rows=rows)
        return [t for t in ("File Properties", "Global Date Settings",
                            "Input Format", "Display Format")
                if t in text]

    checks.check("File Properties offers a way to them",
                 gd_val(FP, "gd1.bwx", "Global date settings:"), "...")
    # Agenda takes two boxes to reach these -- Global date settings, then a
    # Display format row inside it.  That row is the only one of the eight
    # beeswax has, so the box between would have said nothing but "press
    # ENTER again"; Space opens the settings themselves.
    # It covers File Properties rather than nesting inside it, as the
    # password box does: this one is the column box's width, 66, and File
    # Properties is 62.  Matching the column box matters more -- they are
    # the same settings and are drawn off the same tables -- than framing
    # this one inside its parent would.
    checks.check("which opens Agenda's Global Date Settings box",
                 gd_title(IN_DATES, "gd2.bwx"),
                 ["Global Date Settings"])
    checks.check("and the seven display settings sit behind its first row",
                 gd_title(IN_DISP, "gd2b.bwx"),
                 ["Global Date Settings", "Display Format"])
    # The same seven a column has, and none of the three it has that a file
    # has no business holding.
    checks.check("holding the seven date settings and no column ones",
                 ([lab for lab in ("Display date and/or time:", "Show day of week:",
                                   "Clock:", "Date format:", "Show am/pm:",
                                   "Date separator:", "Time separator:")
                   if lab in " ".join(gd_rows(IN_DISP, "gd4.bwx"))],
                  [lab for lab in ("Column head:", "Width:", "Link with other sections:")
                   if lab in " ".join(gd_rows(IN_DISP, "gd5.bwx"))]),
                 (["Display date and/or time:", "Show day of week:", "Clock:",
                   "Date format:", "Show am/pm:", "Date separator:",
                   "Time separator:"], []))

    # Setting one there, then confirming out through all three boxes.
    SET_24 = IN_DISP + [DOWN, DOWN, F3, UP, ENTER] + [ENTER, ENTER, ENTER]
    ADD_DATE = [alt("l"), "j", ENTER]

    checks.check("a setting changed there reaches a new Date column",
                 gd_val(SET_24 + ADD_DATE + [F6], "gd6.bwx", "Clock:"), "24 hr")
    checks.check("and that column reads as on the defaults, not off them",
                 gd_paren(SET_24 + ADD_DATE + [F6], "gd7.bwx"), "(Global defaults)")
    # F8 in a column now means the file's default, where it used to mean the
    # compiled-in one -- which is the whole point of the setting existing.
    OFF = ADD_DATE + [F6] + [DOWN] * 5 + [F3, DOWN, ENTER]
    checks.check("a column moved off them says so",
                 (gd_val(SET_24 + OFF, "gd8.bwx", "Clock:"),
                  gd_paren(SET_24 + OFF, "gd9.bwx")),
                 ("12 hr", "(Local settings)"))
    checks.check("and F8 puts the file's default back, not the built-in one",
                 (gd_val(SET_24 + OFF + [F8], "gd10.bwx", "Clock:"),
                  gd_paren(SET_24 + OFF + [F8], "gd11.bwx")),
                 ("24 hr", "(Global defaults)"))
    checks.check("Esc keeps the file's settings as they were",
                 gd_val(IN_DISP + [DOWN, DOWN, F3, UP, ENTER] + [ESC, ESC, ENTER]
                        + ADD_DATE + [F6], "gd12.bwx", "Clock:"),
                 "12 hr")

    # And they are the file's, so they are written to it.
    def gd_saved(keys, name):
        target = path(name)
        fixtures.sections(target, 3, 1)
        app.run(target, keys, keep=True)
        return read_save(target).get("date_defaults", {}).get("clock")

    checks.check("the settings are saved with the file",
                 gd_saved(SET_24, "gd13.bwx"), "Hr24")

    # ── The box's other fourteen rows ─────────────────────────────────────

    GD_LABELS = ("Display format:", "Input format:", "Morning:", "Afternoon:",
                 "Evening:", "Beginning of week:", "End of week:",
                 "First quarter:", "Beginning of year:", "End of year:",
                 "Month alone means:", "Process done items:", "Done file:")

    def gd_row(keys, name, lab):
        row = next((r for r in gd_rows(keys, name, 40) if lab in r), None)
        return row.split(lab, 1)[1].strip() if row else None

    checks.check("the box carries Agenda's rows",
                 [l for l in GD_LABELS
                  if l in "\n".join(gd_rows(IN_DATES, "gdr.bwx", 40))],
                 list(GD_LABELS))
    checks.check("with the times Agenda's own example gives",
                 (gd_row(IN_DATES, "gdt.bwx", "Morning:"),
                  gd_row(IN_DATES, "gdt2.bwx", "Beginning of week:"),
                  gd_row(IN_DATES, "gdt3.bwx", "End of year:")),
                 ("9:15am", "Sun", "Dec 31"))

    # Two rows are conditional, as `Show am/pm` is on the column box.
    TO_MA = IN_DATES + [DOWN] * 10
    checks.check("Day # is asked for only once a month alone means the Nth",
                 ("Day #:" in "\n".join(gd_rows(IN_DATES, "gdc.bwx", 40)),
                  "Day #:" in "\n".join(gd_rows(TO_MA + [F3, DOWN, DOWN, ENTER],
                                                "gdc2.bwx", 40))),
                 (False, True))
    TO_DA = IN_DATES + [DOWN] * 11
    checks.check("and When only once done items are going somewhere",
                 ("When:" in "\n".join(gd_rows(IN_DATES, "gdw.bwx", 40)),
                  "When:" in "\n".join(gd_rows(TO_DA + [F3, DOWN, ENTER],
                                               "gdw2.bwx", 40))),
                 (False, True))

    # Typed rows take the whole value, and keep what was there if it cannot
    # be read whole -- `9:15amX` used to come back as 9:00.
    BS = "\x7f"
    def gd_typed(nd, text, lab, name):
        return gd_row(IN_DATES + [DOWN] * nd + [F2] + [BS] * 12 + list(text) + [ENTER],
                      name, lab)
    checks.check("a time is typed in whole",
                 (gd_typed(2, "6:30pm", "Morning:", "gdy1.bwx"),
                  gd_typed(2, "1430",   "Morning:", "gdy2.bwx")),
                 ("6:30pm", "2:30pm"))
    checks.check("and one that cannot be read whole leaves the setting alone",
                 (gd_typed(2, "9:15amX", "Morning:", "gdy3.bwx"),
                  gd_typed(2, "25:00",   "Morning:", "gdy4.bwx"),
                  gd_typed(2, "zzz",     "Morning:", "gdy5.bwx")),
                 ("9:15am", "9:15am", "9:15am"))
    checks.check("a month and day reads either spelling",
                 (gd_typed(9, "Mar 31", "End of year:", "gdy6.bwx"),
                  gd_typed(9, "4/1",    "End of year:", "gdy7.bwx")),
                 ("Mar 31", "Apr 1"))

    # Input format is a box of its own, as Agenda has it.
    IN_INPUT = IN_DATES + [DOWN, " "]
    checks.check("Input format opens a box of its own",
                 gd_title(IN_INPUT, "gdi.bwx", 40),
                 ["Global Date Settings", "Input Format"])
    checks.check("holding the three Agenda asks for",
                 [l for l in ("Number order:", "Input date separator:", "Input clock:")
                  if l in "\n".join(gd_cells(IN_INPUT, "gdi2.bwx"))],
                 ["Number order:", "Input date separator:", "Input clock:"])
    checks.check("and offering all six number orders",
                 len([r for r in gd_cells(IN_INPUT + [F3], "gdi3.bwx")
                      if r.strip() in ("MDY", "MYD", "DMY", "DYM", "YDM", "YMD")]),
                 6)
    checks.check("a number order picked there is saved with the file",
                 gd_input_saved(IN_INPUT + [F3, DOWN, DOWN, ENTER] + [ENTER, ENTER, ENTER],
                                "gdi4.bwx"),
                 "DMY")

    checks.section("Quit")

    ASK = "Save changes before quitting?"

    def quit_screen(keys):
        return screen(app.run(path("quit.bwx"), ["o"] + list("AAA") + [ENTER] + keys))

    checks.check("Ctrl+Q reaches the app and asks about unsaved changes",
                 ASK in quit_screen(["\x11"]), True)
    checks.check("Alt+q no longer quits",
                 ASK in quit_screen([alt("q")]), False)
    # File > Exit beeswax does what Ctrl+Q does, and answers to the x of Exit
    # rather than to the E.  The E is what proves the marker is read at all:
    # with the picking letter taken from the front, "e" would quit and "x"
    # would not.
    checks.check("File > Exit beeswax quits, picked by its x",
                 ASK in quit_screen([alt("f"), "x"]), True)
    checks.check("and ENTER on that entry does the same",
                 ASK in quit_screen([alt("f")] + [DOWN] * 3 + [ENTER]), True)
    checks.check("while its first letter picks nothing",
                 ASK in quit_screen([alt("f"), "e"]), False)
    checks.check("and the Category Manager's File menu quits too",
                 ASK in quit_screen([F9, alt("f"), "x"]), True)

    # save() writes self.items, which does not contain a buffer the user is
    # still typing into. Ctrl+S used to persist the pre-edit value and clear
    # dirty, so a following quit asked nothing and the edit went. This suite
    # could not have caught it: app.run ends every single run with Ctrl+S.
    # Alt+F4 called item_remove with no confirmation -- the unconfirmed twin
    # of x and Delete, not of Shift+Delete, which discards from every category
    # instead. It was bound in code and documented nowhere. Both surviving
    # paths ask first.
    checks.section("Removing an item always asks")

    # CSI parameter form: ;3 is Alt.  Proven non-vacuous by the four Add
    # Section / Add Column checks further up, which send the same encoding to
    # bindings that are still live.
    ALT_F4, ALT_F10 = "\x1b[14;3~", "\x1b[21;3~"

    def after(keys):
        target = path("rm.bwx")
        app.run(target, ["o"] + list("AAA") + [ENTER] + keys)
        return [i["text"] for i in read_save(target)["items"]]

    checks.check("Alt+F4 no longer removes an item", after([ALT_F4]), ["AAA"])
    checks.check("x asks instead of removing",
                 "Remove" in screen(app.run(path("rm.bwx"),
                                            ["o"] + list("AAA") + [ENTER, "x"])), True)
    checks.check("and the item survives until the dialog is answered",
                 after(["x"]), ["AAA"])
    # Sorting a section is a verb on the thing under the cursor, so it moved
    # off Alt onto bare s, with S for every section.
    #
    # The fixture is built by hand because the obvious way to get a second
    # section does not separate them: category 3, Entry, is stamped on every
    # item as it is created, so a section on Entry holds the whole file and s
    # looks exactly like S. These two sit on Initial Section (6) and Done (5)
    # and share no items. A section sorts on demand only when primary_on is
    # set and sort_new is NoAutoSort, so the fixture sets both.
    def two_sections(keys):
        target = path("sort.bwx")
        data = fixtures.base()
        view = data["views"][0]
        second = json.loads(json.dumps(view["sections"][0]))
        second.update(id=data["next_id"], name="Done", cat_id=5)
        view["sections"].append(second)
        for sec in view["sections"]:
            sec["primary_on"] = "ItemText"
            sec["sort_new"]   = "NoAutoSort"
        nid = data["next_id"] + 1
        data["items"] = []
        for text, cat in [("CCC", 6), ("AAA", 6), ("FFF", 5), ("DDD", 5)]:
            data["items"].append({"id": nid, "text": text, "values": {str(cat): ""},
                                  "cond_cats": [], "note": "", "note_file": ""})
            nid += 1
        data["next_id"] = nid
        view["cursor_section"], view["cursor_item"] = 0, 0
        write_save(target, data)
        app.run(target, keys, keep=True)
        return [i["text"] for i in read_save(target)["items"]]

    UNSORTED = ["CCC", "AAA", "FFF", "DDD"]

    checks.check("on demand, nothing sorts by itself", two_sections([]), UNSORTED)
    checks.check("s sorts the section under the cursor, and only that one",
                 two_sections(["s"]), ["AAA", "CCC", "FFF", "DDD"])
    checks.check("S sorts every section",
                 two_sections(["S"]), ["AAA", "CCC", "DDD", "FFF"])
    checks.check("Alt+s no longer sorts anything", two_sections([alt("s")]), UNSORTED)
    # One push_undo for the lot, so a single u puts the whole view back.
    checks.check("S is one undo step", two_sections(["S", "u"]), UNSORTED)

    # Shift+Delete had no vi twin, which is backwards: the conventional keys
    # are meant to be the redundant set. X is the larger version of x, as O is
    # of o. Both ask, and item_discard pushes undo.
    SH_DEL = "\x1b[3;2~"

    def discard_screen(keys):
        return screen(app.run(path("rm2.bwx"),
                              ["o"] + list("AAA") + [ENTER] + keys))

    checks.check("X asks before discarding",
                 "Discard" in discard_screen(["X"]), True)
    checks.check("Shift+Delete asks the same thing",
                 "Discard" in discard_screen([SH_DEL]), True)
    checks.check("X leaves the item alone until answered", after(["X"]), ["AAA"])
    # x and X ask different questions, because they do different things: x
    # removes from this section's category, X from every category.
    checks.check("x and X are not the same dialog",
                 "Discard" in discard_screen(["x"]), False)

    # Without this the Alt+F4 check above would pass whether the encoding
    # reaches the app or not. There are no Alt+F-key bindings left to anchor
    # on, so this pins it from the other side: the same keycode without the
    # modifier still marks the item done, adding category 5, which it could
    # not do if the sequence never arrived. Only the ;3 differs between them.
    # (The F4 this uses is the one at the top of the file.  It was rebound here
    # to the same bytes, which made the name local to this whole function and
    # so unreadable in every check above -- a NameError waiting for the first
    # of them to want it.)

    def cats_on(keys):
        target = path("rm.bwx")
        app.run(target, ["o"] + list("AAA") + [ENTER] + keys)
        return sorted(read_save(target)["items"][0]["values"].keys())

    checks.check("F4 alone still marks the item done", "5" in cats_on([F4]), True)
    checks.check("and Alt+F4 does not", "5" in cats_on([ALT_F4]), False)
    # Done is a menu entry now that the bottom bar has stopped naming F4.  Its
    # letter is the o of D&one, D belonging to Discard.  The entry wants what
    # the key wants -- an item, and a Done category to timestamp -- and says so
    # by dimming rather than by firing and doing nothing.
    checks.check("and Item > Done marks the same item",
                 "5" in cats_on([alt("i"), "o"]), True)
    checks.check("but is dimmed on a section head, which has nothing to mark",
                 "5" in cats_on(["k", alt("i"), "o"]), False)

    # Move mode is Menu > Category > Reposition now; Alt+F10 is unbound. Inside
    # it j/k reorder among siblings and h/l change level, so it covers all of
    # moving rather than the half it used to.
    checks.section("Category Reposition mode")

    MENU_CAT_MOVE = [alt("c"), ENTER]
    BASE_CATS = ["MAIN", "  Entry", "  When", "  Done", "  Initial Section"]

    def move_mode(keys):
        target = path("mv.bwx")
        app.run(target, [F9, "G"] + keys)
        return flat_categories(read_save(target)["categories"])

    # save=False, because the trailing Ctrl+S commits a walk in flight and
    # leaves the mode: a screen photographed with one on the end is the screen
    # after the mode, F-key bar and all.
    mm = screen(app.run(path("mv.bwx"), [F9, "G"] + MENU_CAT_MOVE, save=False))
    # The status line is the witness now.  It used to be the F-key bar losing
    # its To View, which says nothing any more: that bar is blank in and out of
    # the mode, the Category menu having taken over naming F9.
    checks.check("the menu opens Move mode",
                 ("Done" in mm, "Moving:" in mm), (True, True))
    checks.check("entering it changes nothing", move_mode(MENU_CAT_MOVE), BASE_CATS)
    checks.check("k moves up among siblings",
                 move_mode(MENU_CAT_MOVE + ["k"]),
                 ["MAIN", "  Entry", "  When", "  Initial Section", "  Done"])
    checks.check("l demotes, which the mode could not do at all before",
                 move_mode(MENU_CAT_MOVE + ["l"]),
                 ["MAIN", "  Entry", "  When", "  Done", "    Initial Section"])
    checks.check("h promotes it back", move_mode(MENU_CAT_MOVE + ["l", "h"]), BASE_CATS)
    # Non-vacuous: if Alt+F10 still opened the mode, the k would move the
    # category instead of the cursor.
    checks.check("Alt+F10 no longer opens it", move_mode([ALT_F10, "k"]), BASE_CATS)

    def cat_screen(keys):
        """The whole Category Manager screen after `keys`."""
        # keep=False so the previous check's saved tree is cleared first and
        # the app rebuilds its defaults; mv.bwx has no fixture of its own.
        return screen(app.run(path("mv.bwx"), [F9, "G"] + keys,
                              save=False, cols=100)).split("\n")

    def cat_menu_row(label):
        """The open panel's line carrying `label`.  panel_row below is this
        with its own fixture, and is defined too late to borrow here."""
        for r in cat_screen([alt("c")]):
            if "\u2502" in r and label in r:
                return " ".join(r.split("\u2502")[1].split())
        return ""

    # The entry carries the Item menu's name for the same move.
    checks.check("the entry is called Reposition, as the Item menu's is",
                 cat_menu_row("Reposition"), "Reposition")

    # The permanent bar names Ctrl+Arrow, which is right everywhere but here:
    # the mode's keys are bare and BareKey::dispatch swallows chords, so until
    # now the only instruction on screen named four keys that all did nothing.
    checks.check("the mode takes the status line over while it lasts",
                 (cat_screen(MENU_CAT_MOVE)[0],
                  "Category Manager" in cat_screen(MENU_CAT_MOVE + [ENTER])[0]),
                 (" Moving: j/k or \u2191/\u2193 reorder,"
                  " h/l or \u2190/\u2192 change level, Enter keeps, Esc reverts.",
                  True))
    # And the row in flight wears a mark in place of its kind indicator, the way
    # an item in flight wears one in place of its bullet -- a four-way one,
    # because a category moves in four directions and an item in two.
    checks.check("the travelling row carries a mark where its kind goes",
                 ([r.strip() for r in cat_screen(MENU_CAT_MOVE) if "Initial Section" in r],
                  [r.strip() for r in cat_screen(MENU_CAT_MOVE + [ENTER])
                   if "Initial Section" in r]),
                 (["\u2725 Initial Section"], ["Initial Section"]))

    # The walk is one edit held open, as the item's is.  Esc abandons it --
    # by restoring the state the mode captured, not by stepping backwards:
    # promote and demote are not inverses.
    checks.check("Esc puts the category back where the walk started",
                 (move_mode(MENU_CAT_MOVE + ["k"]),
                  move_mode(MENU_CAT_MOVE + ["k", ESC])),
                 (["MAIN", "  Entry", "  When", "  Initial Section", "  Done"],
                  BASE_CATS))
    checks.check("however far it wandered on the way",
                 move_mode(MENU_CAT_MOVE + ["k", "l", "h", "k", ESC]), BASE_CATS)
    # Two rows travelled, one u to take them back.
    MOVED_TWO = ["MAIN", "  Entry", "  Initial Section", "  When", "  Done"]
    checks.check("the whole walk is a single undo step",
                 [move_mode(MENU_CAT_MOVE + ["k", "k", ENTER] + ["u"] * n)
                  for n in (0, 1)],
                 [MOVED_TWO, BASE_CATS])
    # These two need the Ctrl+k underneath to be worth anything: the one u has
    # to reach past the walk to a real edit, and finds it only if the walk left
    # nothing of its own on the stack.
    checks.check("a walk that ends in the shape it began in is no edit at all",
                 move_mode([C_K] + MENU_CAT_MOVE + ["l", "h", ENTER, "u"]),
                 BASE_CATS)
    checks.check("and an abandoned one leaves the stack as it found it",
                 move_mode([C_K] + MENU_CAT_MOVE + ["k", ESC, "u"]), BASE_CATS)
    # An undo reached from inside the walk replaces the very state the walk's
    # Esc would put back, so the walk goes with it: the mode closes, and the
    # Esc that follows does nothing rather than undoing the undo.
    C_Z = "\x1a"
    checks.check("an undo inside a walk closes the walk",
                 (move_mode([C_K] + MENU_CAT_MOVE + ["k", C_Z, ESC]),
                  "Category Manager" in
                      cat_screen([C_K] + MENU_CAT_MOVE + ["k", C_Z])[0]),
                 (BASE_CATS, True))
    # A save mid-walk commits it, the way it commits a half-typed item, so the
    # Esc that follows cannot put the category back behind what went to disk.
    checks.check("a save mid-walk commits the walk",
                 move_mode(MENU_CAT_MOVE + ["k", CTRL_S, ESC]),
                 ["MAIN", "  Entry", "  When", "  Initial Section", "  Done"])

    # cat_promote and cat_demote pushed their undo step before the two tests
    # that can refuse the move, so a promote at the top of the tree was a step
    # that undid nothing and the real edit under it took a second u.  Both of
    # these need the Ctrl+k underneath to be worth anything: the one u has to
    # reach past the refusals to it.
    checks.check("a promote with nowhere to go is not an undo step",
                 move_mode([C_K, C_H, C_H, "u"]), BASE_CATS)
    # Demote refuses on a first child, having no previous sibling to go under.
    checks.check("nor is a demote with no previous sibling",
                 move_mode([C_K] + GG + ["j", C_L, C_L, "u"]), BASE_CATS)

    # Reordering siblings changes tree order, and a view sorted by
    # CategoryOrder follows it. Only the exit from Move mode used to re-sort,
    # so a Ctrl+k outside the mode left the section order stale.
    def section_order(keys):
        target = path("resort.bwx")
        data = fixtures.base()
        v = data["views"][0]
        v["section_sort_method"] = "CategoryOrder"
        second = json.loads(json.dumps(v["sections"][0]))
        second.update(id=data["next_id"], name="Done", cat_id=5)
        v["sections"] = [v["sections"][0], second]
        data["next_id"] += 1
        write_save(target, data)
        app.run(target, [F9, "G"] + keys, keep=True)
        return [sec["name"] for sec in read_save(target)["views"][0]["sections"]]

    checks.check("sections start in category order",
                 section_order([]), ["Done", "Initial Section"])
    checks.check("Ctrl+k re-sorts them, which it used not to",
                 section_order(["\x0b"]), ["Initial Section", "Done"])
    checks.check("and Move mode agrees",
                 section_order(MENU_CAT_MOVE + ["k", ENTER]), ["Initial Section", "Done"])

    checks.section("Save commits a pending edit")

    C_S, C_Q = "\x13", "\x11"

    def mid_edit_text(keys):
        target = path("f9a.bwx")
        app.run(target, ["o"] + list("AAA") + [ENTER, F2] + keys + [C_S])
        return [i["text"] for i in read_save(target)["items"]]

    checks.check("Ctrl+S mid-edit saves what is on the screen",
                 mid_edit_text(list("ZZZ")), ["ZZZAAA"])

    # confirm() refuses an unparseable date and stays in edit mode, so the
    # commit does not take and the file is not clean. dirty has to survive
    # that, or the quit below would not ask.
    bad_date = (["o"] + list("AAA") + [ENTER]
                + [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER]
                + ["l", "l", F2] + list("zz"))
    checks.check("a refused commit still counts as unsaved",
                 ASK in screen(app.run(path("f9b.bwx"), bad_date + [C_S, C_Q])), True)

    # A multi-field dialog is left alone: confirming a half-filled Column Add
    # to get it onto disk would create a column nobody asked for.
    def col_form_save(keys):
        target = path("f9c.bwx")
        out = screen(app.run(target, MENU_COL_ADD + keys))
        return (out, [c["name"] for c in read_save(target)["views"][0]["sections"][0]["columns"]])

    form_out, form_cols = col_form_save([C_S, C_Q])
    checks.check("Ctrl+S does not confirm a half-filled Column Add", form_cols, [])
    checks.check("and the file is still unsaved, so quit asks", ASK in form_out, True)

    # Fifteen handlers took `code` only and so could not tell Ctrl+j from j:
    # a chord nothing else claimed ran the bare-key verb, which is how Ctrl+x
    # once opened the delete-view dialog. They take BareKey now, and there is
    # no way to build one without having checked. Each pair is the point --
    # without the bare half, the chord half would pass vacuously.
    checks.section("A chord cannot pose as a bare key")

    C_N, C_L, C_H = "\x0e", "\x0c", "\x08"
    MENU_COL_MOVE = [alt("v")] + [DOWN]*3 + [ENTER] + [DOWN]*3 + [ENTER]

    def confirm_up(keys):
        return "Remove" in screen(app.run(path("bare.bwx"),
                                          ["o"] + list("AAA") + [ENTER, "x"] + keys))

    checks.check("n answers the remove dialog", confirm_up(["n"]), False)
    checks.check("Ctrl+n leaves it standing", confirm_up([C_N]), True)

    def file_print(keys):
        # With the File panel open, a bare letter picks the entry that letter is
        # underlined in -- p for Print...  The chord half is worth more here
        # than elsewhere: Ctrl+P is itself bound to the same box, and the menu
        # dispatch sits above that binding, so this pins the precedence too.
        return "Line width" in screen(app.run(path("bare.bwx"),
                                              [alt("f")] + keys))

    checks.check("p picks a menu entry by its underlined letter",
                 file_print(["p"]), True)
    checks.check("Ctrl+p does not, the open menu outranking it",
                 file_print([CTRL_P]), False)

    def insert_field(keys):
        return field_line(screen(app.run(path("bare.bwx"),
                                         MENU_SEC_ADD + [DOWN] + keys)), "Insert:")

    checks.check("l steps the Insert field",
                 insert_field(["l"]), "Insert: Above (Space or Left/Right)")
    checks.check("Ctrl+l does not",
                 insert_field([C_L]), "Insert: Below (Space or Left/Right)")

    # Column Move mode had no vi keys at all -- h and l are new here, the
    # twins every other dialog already had.
    def col_move(keys):
        target = path("bare.bwx")
        add = [alt("l"), "j", ENTER] + [alt("l"), "j", "j", ENTER] + ["l"]
        app.run(target, add + MENU_COL_MOVE + keys)
        return [c["name"] for c in read_save(target)["views"][0]["sections"][0]["columns"]]

    checks.check("h moves the column left in Move mode",
                 col_move(["h"]), ["When", "Entry"])
    checks.check("l moves it back", col_move(["h", "l"]), ["Entry", "When"])
    checks.check("Ctrl+h does not move it", col_move([C_H]), ["Entry", "When"])

    # The undo/redo/view-cycle chord block used to sit mid-chain, above the
    # three branches that dispatch Customize, View Properties and the View
    # Manager, so those three could not refuse it: Ctrl+PgDn cycled the view
    # behind an open modal, and Ctrl+Z restored a snapshot under a dialog whose
    # cursor then named a different view.  It is last in the chain now.  Each
    # pair carries its own positive half, or a dead binding would pass.
    checks.section("A dialog refuses a global Ctrl chord")

    C_PGDN, C_Z = "\x1b[6;5~", "\x1a"
    MENU_CUSTOMIZE = [alt("t"), ENTER]

    def current_view(keys):
        target = path("cycle.bwx")
        fixtures.make(target, views=3)
        for line in screen(app.run(target, keys, keep=True)).split("\n"):
            if "View:" in line:
                return line[line.index("View:"):].split("  ")[0].strip()
        return ""

    checks.check("Ctrl+PgDn cycles the view", current_view([C_PGDN]), "View: View2")
    checks.check("View Properties swallows it",
                 current_view([F8, F6, C_PGDN]), "View: Initial View")
    checks.check("the View Manager swallows it",
                 current_view([F8, C_PGDN]), "View: Initial View")
    checks.check("Customize swallows it",
                 current_view(MENU_CUSTOMIZE + [C_PGDN]), "View: Initial View")

    def undo_item(keys):
        target = path("undo.bwx")
        app.run(target, ["o"] + list("AAA") + [ENTER] + keys)
        return [i["text"] for i in read_save(target)["items"]]

    checks.check("Ctrl+Z undoes a new item", undo_item([C_Z]), [])
    checks.check("and the item is there without it", undo_item([]), ["AAA"])

    # The sharp one.  Delete a view, open Properties on another, then undo:
    # the deleted view comes back, every ordered index after it shifts, and
    # confirming the dialog wrote its name over whichever view had moved into
    # the slot -- leaving two views called View3 and none called View2.
    def props_through_undo(keys):
        target = path("mistarget.bwx")
        fixtures.make(target, views=3)
        app.run(target, [F8, "j", "x", "y", F6] + keys + [ENTER], keep=True)
        return [v["name"] for v in read_save(target)["views"]]

    checks.check("confirming View Properties renames nothing by itself",
                 props_through_undo([]), ["Initial View", "View3"])
    checks.check("and Ctrl+Z cannot make it rename another view",
                 props_through_undo([C_Z]), ["Initial View", "View3"])

    # Three handlers used to hand-write the Ctrl+U/K/Y/A/E table instead of
    # going through line_edit, and had drifted: the search bar's Char arm had
    # no Ctrl/Alt guard, so any unclaimed chord typed its letter, and it had no
    # Delete arm at all. The hex editor was missing Delete and word motion.
    # All three resolve a TextField now and share the one editor.
    checks.section("One text editor, not four")

    C_A, C_W, C_Y = "\x01", "\x17", "\x19"
    C_LEFT, LEFT = "\x1b[1;5D", "\x1b[D"
    MENU_CUSTOMIZE = [alt("t"), ENTER]

    def search_bar(keys):
        target = path("search.bwx")
        out = app.run(target, ["o"] + list("hello world") + [ENTER, "/"] + keys)
        for line in screen(out).split("\n"):
            if line.strip().startswith("/:"):
                return line.strip()
        return ""

    checks.check("a letter types into the search bar",
                 search_bar(list("abcw")), "/: abcw")
    checks.check("Ctrl+W does not", search_bar(list("abc") + [C_W]), "/: abc")
    checks.check("Delete works there now",
                 search_bar(list("abc") + [LEFT, DEL]), "/: ab")
    checks.check("and Backspace still takes the other side",
                 search_bar(list("abc") + [LEFT, "\x7f"]), "/: ac")

    # F2 on a colour field opens the hex editor over the existing value with the
    # caret on its first character, as F2 does everywhere, so typing goes in at
    # the front; the whole buffer -- '#' included -- is what the keys act on.
    def hex_field(keys):
        target = path("hex.bwx")
        out = app.run(target, MENU_CUSTOMIZE + ["j", F2] + keys)
        for line in screen(out).split("\n"):
            if "view_bg" in line:
                return line.split(":")[1].split()[0]
        return ""

    checks.check("typing goes in at the front of the hex editor",
                 hex_field(list("ff0000")), "ff0000#282828")
    checks.check("Delete works there now",
                 hex_field(list("ff0000") + [LEFT, DEL]), "ff000#282828")
    # Non-vacuous against a single step: one LEFT then DEL would take the
    # character before the caret's six-deep position and leave ff000#282828.
    checks.check("and Ctrl+Left is word motion, not one char",
                 hex_field(list("ff0000") + [C_LEFT, DEL]), "f0000#282828")

    # edit_text_field takes the kill ring out of App to hold it alongside a
    # field that borrows App, and puts it back unconditionally. If it ever put
    # it back only on Handled, a cancelled edit would swallow the ring.
    def kill_ring(keys):
        target = path("kill.bwx")
        app.run(target, ["o"] + list("hello") + [C_A, C_K, ESC, "o"] + keys + [ENTER])
        return [item["text"] for item in read_save(target)["items"]]

    checks.check("the kill ring survives a cancelled edit",
                 kill_ring([C_Y]), ["hello"])
    checks.check("and nothing arrives without the yank",
                 kill_ring(list("x")), ["x"])

    # ── The bars ──────────────────────────────────────────────────────────
    # The menu bar is a fixture along the top and the status line a fixture
    # along the bottom, with the F-key bar above it.  Nothing is reached by F10
    # any more: Alt and the menu's own first letter open it, which is the letter
    # the bar underlines.  Underlining is an attribute, and `screen` keeps only
    # the characters, so what is checked here is the text and the routes.
    checks.section("The menu bar names the menus and Alt opens them")

    def bars(keys, cols=100, name="bars.bwx", **kw):
        """(menu bar, status line) after `keys`.

        The status line is row 0 and the bar row 1: the status line moved above
        the bar, so that the two read as one header and the foot of the screen
        holds nothing but the F-key bar.
        """
        target = path(name)
        fixtures.sections(target, 2, 3)
        rows = screen(app.run(target, keys, keep=True, save=False,
                              cols=cols, **kw)).split("\n")
        return rows[1], rows[0]

    TOP = " File  Edit  Item  Category  View  Tools  Help"

    top, status = bars([])
    checks.check("the bar names every menu", top.startswith(TOP), True)
    # The name came off the bar, where it sat one space past Help and read as a
    # seventh menu.  It is on the status line now, in front of the version it
    # stands for, and the bar is the menu names and nothing else.
    checks.check("and nothing else -- the application name is off it",
                 ("beeswax" in top, top.strip().endswith("Help")),
                 (False, True))
    checks.check("the status line carries the file, the view and the name",
                 ("File:" in status, "View: Initial View" in status,
                  status.endswith("beeswax v" + VERSION)),
                 (True, True, True))
    # Which row each of them is on, and that the foot of the screen no longer
    # holds a third bar: the status line is row 0, the menu bar row 1, and the
    # F-key bar is all that is left under the body.
    def header_and_foot(cols=100):
        target = path("hdr.bwx")
        fixtures.sections(target, 2, 3)
        rows = screen(app.run(target, [], keep=True, save=False,
                              cols=cols)).split("\n")
        return rows[0], rows[1], rows[-1]

    head, bar_row, foot = header_and_foot()
    checks.check("and sits above the bar, the foot keeping only the F-key bar",
                 (head.endswith("beeswax v" + VERSION),
                  bar_row.startswith(TOP),
                  "File:" in foot),
                 (True, True, False))

    # A path too long for the room is cut at the front: the end of it says which
    # file this is, which is the half worth keeping.
    narrow = bars([], cols=60)[1]
    checks.check("a path too long for the line keeps its end",
                 ("\u2026" in narrow, "bars.bwx" in narrow), (True, True))
    checks.check("an unsaved change shows beside the file",
                 "File: *" in bars(["j", "o"] + list("Zed") + [ENTER])[1], True)

    # Alt+p opens Print straight onto its entries rather than stopping at the
    # bar: the bar is already on the screen, so a chord that only moved a
    # highlight along it would be a slower F10.
    def panel(keys, cols=100, name="bars.bwx"):
        """The whole screen with a menu open."""
        target = path(name)
        fixtures.sections(target, 2, 3)
        return screen(app.run(target, keys, keep=True, save=False,
                              cols=cols)).split("\n")

    def panel_x(rows):
        """The column the leftmost open panel's top-left corner sits in."""
        for r in rows:
            if "\u250c" in r:
                return r.index("\u250c")
        return -1

    def is_open(rows):
        return panel_x(rows) >= 0

    rows = panel([alt("f")])
    checks.check("Alt and a letter open that menu's panel",
                 ("Save" in "".join(rows), "Exit beeswax" in "".join(rows)),
                 (True, True))
    # The bar is the panel's anchor, so it stays put and keeps saying what else
    # is there.  It used to hand its row over to the entries instead.
    checks.check("and the bar keeps its names underneath it",
                 rows[1].startswith(TOP), True)
    checks.check("the panel hangs under the name that opened it",
                 panel_x(rows) == rows[1].index("File"), True)
    checks.check("and the status line says what the cursor is on",
                 bars([alt("f")])[1], " Save current work to disk")
    checks.check("ESC shuts the menu", is_open(panel([alt("f"), ESC])), False)

    # Non-vacuous: if either still opened a menu, the ENTER after it would open
    # File's panel.
    checks.check("F10 opens nothing now", is_open(panel([F10, ENTER])), False)
    checks.check("and neither does a letter that names no menu",
                 is_open(panel([alt("z"), ENTER])), False)

    # ── Walking the panels ──────────────────────────────────────────────────
    # DOWN walks the entries and steps over the ones that do nothing yet: View
    # is Manager, Properties, Add, Browse, Discard, Column, Section, and three
    # DOWNs from the top reach Column.
    checks.check("DOWN walks the panel",
                 bars([alt("v"), DOWN])[1], " View or change view properties")
    checks.check("and steps over what does nothing yet",
                 bars([alt("v")] + [DOWN]*3)[1], " Edit view column definitions")
    checks.check("UP comes back the same way",
                 bars([alt("v")] + [DOWN]*3 + [UP])[1], " Add a new view")

    # RIGHT opens a nested panel where there is one, and otherwise moves along
    # the bar; LEFT shuts the nested panel, and otherwise moves the other way.
    # Reposition is the witness that the Column panel is the one open: it is an
    # entry of that panel and of no menu on the bar.  Width used to be, and was
    # dropped -- it opened the Properties form on its own second field, which is
    # one Tab away once the form is up.
    nested = panel([alt("v")] + [DOWN]*3 + [RIGHT])
    checks.check("RIGHT opens a nested panel beside its parent",
                 ("Reposition" in "".join(nested),
                  panel_x(nested) == nested[1].index("View")),
                 (True, True))
    checks.check("and LEFT shuts it again",
                 "Reposition" in "".join(panel([alt("v")] + [DOWN]*3
                                               + [RIGHT, LEFT])), False)
    checks.check("RIGHT on an entry without one moves to the next menu",
                 "Redo" in "".join(panel([alt("f"), RIGHT])), True)
    checks.check("and LEFT moves to the one before, wrapping off the left end",
                 "About beeswax" in "".join(panel([alt("f"), LEFT])), True)

    # An entry that does nothing cannot be chosen, by ENTER or by its letter, so
    # the panel stays where it is.  Its letter is shown on the View screen's
    # Category menu, where Properties, Add and Discard -- Agenda's assignment
    # commands -- are three Noops end to end under the Manager that now heads
    # the panel.
    #
    # ENTER needs a panel with nothing live in it at all, because DOWN steps
    # over the dimmed entries and so cannot park the cursor on one.  The Item
    # menu on a section head is that panel: every verb in it wants an item, and
    # `first_enabled` falls back to the top when nothing qualifies.
    checks.check("a dimmed entry cannot be chosen",
                 "Alarm" in "".join(panel(["k", alt("i"), ENTER])), True)
    checks.check("nor answers to its letter",
                 "Add" in "".join(panel([alt("c"), "a"])), True)
    # Category is Manager, Properties, Add, Discard, Reposition, and on the
    # Category Manager only the last of the five does anything -- Manager being
    # the way in to the screen that is already showing.
    checks.check("a menu opens on the first entry that can be chosen",
                 bars([F9, alt("c")])[1],
                 " Move the category up or down, or in and out a level")

    # ── One bar, entries live or dim by screen ──────────────────────────────
    # The Category Manager used to have a bar of its own: File, Edit, Category,
    # Return, Help.  Alt+r opened the Return menu, whose one entry said what F9
    # and Esc both already do.  There is one bar now and no Return, so Alt+r
    # names nothing and is swallowed, as every unclaimed Alt chord is.
    checks.check("Alt+r opens no menu, Return having gone",
                 (is_open(panel([F9, alt("r")])),
                  "Reposition" in "".join(panel([F9, alt("r")]))),
                 (False, False))
    # Two entries that change hands with the screen.  Each Manager is dim on the
    # screen it opens, where its key shuts that screen instead; Reposition
    # reaches a tree only the Category Manager shows.
    checks.check("Category > Manager is live on the View screen, dim on its own",
                 ("Category Manager" in panel([alt("c"), "m"])[0],
                  "Reposition" in "".join(panel([F9, alt("c"), "m"]))),
                 (True, True))
    checks.check("and Reposition the other way about",
                 (" Moving:" in panel([F9, alt("c"), "p"])[0],
                  " Moving:" in panel([alt("c"), "p"])[0]),
                 (True, False))
    # The whole View menu goes dim on the Category Manager: every entry in it
    # acts on a view that screen is not showing, and not one of the keys beside
    # them does anything there.  Column and Section are in the list because a
    # nested panel is reached through its parent, and the parent is what dims.
    #
    # Read off the bottom line, against the same line with the letter not
    # pressed.  A letter that chose anything shuts the panel or opens another,
    # and either way that line stops being the description of the entry the
    # cursor is on -- where naming a word to look for would have had to guess
    # at what the dialog behind it says.
    def unchanged_by(keys, letters):
        before = panel(keys)[0]
        return [panel(keys + [ch])[0] == before for ch in letters]

    checks.check("the View menu is dim end to end on the Category Manager",
                 unchanged_by([F9, alt("v")], "miacs"), [True] * 5)
    # And so is Item, whose every verb wants an item in the main column of a
    # screen the Category Manager is not.
    checks.check("as is Item, which wants an item in the main column",
                 "Alarm" in "".join(panel([F9, alt("i"), ENTER])), True)
    # Non-vacuous, both of them: the same letters do choose on the View screen,
    # where that menu is the screen's own business.
    checks.check("while on the View screen those same letters choose",
                 unchanged_by([alt("v")], "miacs") + unchanged_by(["j", alt("i")], "db"),
                 [False] * 7)

    # ── The right-hand column ───────────────────────────────────────────────
    # A key goes there only where it does the same thing as the entry, which is
    # true of very few of them; a triangle goes there instead where choosing the
    # entry opens another panel, since no key can do that.
    def panel_row(rows, label):
        """The panel line carrying `label`, squeezed to single spaces."""
        for r in rows:
            if "\u2502" in r and label in r:
                cell = r.split("\u2502")[1] if r.count("\u2502") > 1 else r
                return " ".join(cell.split())
        return ""

    file_panel = panel([alt("f")])
    checks.check("the panel names the key that does the same thing",
                 panel_row(file_panel, "Save"), "Save Ctrl+S")
    checks.check("and leaves the column empty where no key does",
                 panel_row(file_panel, "Properties"), "Properties")
    checks.check("a triangle marks an entry that opens another panel",
                 panel_row(panel([alt("v")]), "Column"), "Column \u25b8")
    checks.check("a nested panel carries keys too",
                 panel_row(panel([alt("v")] + [DOWN]*4 + [RIGHT]), "Remove"),
                 "Remove x")
    checks.check("and the same panel carries it on the Category Manager",
                 panel_row(panel([F9, alt("c")]), "Manager"), "Manager F9")

    # ── Alt re-aims an open menu ────────────────────────────────────────────
    # The chord that opens a menu moves between them too, which is what a menu
    # bar is expected to do.  It has to be caught above BareKey::dispatch,
    # which swallows every chord, so until this went in the bar was the one
    # place in the app where the Alt letters did nothing.
    reaimed = "".join(panel([alt("f"), alt("i")]))
    checks.check("Alt and a letter re-aim an open menu",
                 ("BrkAssign" in reaimed, "Exit beeswax" in reaimed),
                 (True, False))
    # The nested panel belongs to the menu that was open, so it goes with it
    # rather than following the cursor into the new one.
    nested_reaimed = "".join(panel([alt("v")] + [DOWN]*3 + [RIGHT, alt("e")]))
    checks.check("even from inside a nested panel, which shuts with it",
                 ("Redo" in nested_reaimed, "Reposition" in nested_reaimed),
                 (True, False))
    # An unclaimed Alt chord is swallowed rather than falling through to be read
    # as a bare letter: Alt+w must not choose Width the way a bare w would.
    checks.check("and a letter that names no menu leaves the open one alone",
                 bars([alt("v")] + [DOWN]*3 + [alt("z")])[1],
                 " Edit view column definitions")
    checks.check("the Category Manager's bar answers the same way",
                 panel_row(panel([F9, alt("f"), alt("c")]), "Manager"),
                 "Manager F9")

    # View > Column was Properties, Add, Remove, Move, Width.  Remove held the R
    # that Reposition wanted and is Delete now, which is also the verb the entry
    # has always called; Width opened the Properties form on its own second
    # field and is gone, the form being one Tab wide.
    def nested_entries(rows):
        """Entries of the rightmost open panel, read down its own box.

        Rows carry two panels side by side here, and not at the same indices on
        every line, so the nested box is found by where its corner sits.
        """
        x = max((r.index("\u250c") for r in rows if "\u250c" in r), default=-1)
        out = []
        for r in rows:
            cell = r[x:]
            if cell.startswith("\u2502") and cell.count("\u2502") > 1:
                out.append(" ".join(cell.split("\u2502")[1].split()))
        return out

    column_panel = panel([alt("v")] + [DOWN]*3 + [RIGHT])
    # Browse -- "Browse and select among all views" -- was a dimmed Noop sitting
    # directly above the Manager entry that does exactly that.  Read as a panel
    # row, not as text on the screen: the word is still down on the bottom line,
    # in the description Manager inherited from it.
    checks.check("View no longer names Browse",
                 (panel_row(panel([alt("v")]), "Browse"),
                  "Browse" in panel([alt("v")])[0]),
                 ("", True))
    # Properties names F6 now, which it could not while it opened a second box
    # of its own: `SubItem::key` holds only a key that does the same thing, and
    # until the entry was pointed at the box F6 opens, F6 did something else.
    # Width is the half worth keeping: there is no entry for it, the setting
    # living in the Properties box.  The other half used to be "and not Remove",
    # which the entry list above now answers either way.
    checks.check("View > Column is Properties, Add, Remove, Reposition",
                 (nested_entries(column_panel),
                  "Width" in "".join(column_panel)),
                 (["Properties F6", "Add", "Remove", "Reposition"], False))
    # Delete became Remove, the word Agenda indexes for columns and sections
    # alike and the one View > Section was already using -- which wanted the R
    # this panel had given Reposition.  Reposition took the p of Re&position
    # instead, in all three panels that have one, rather than answer to two
    # different letters depending on which panel it was read in.
    # Both open a box now.  Column > Remove used to call `col_delete` and take
    # the column away where it stood, while `x` on that same head asked first
    # and Section > Remove asked too; the entry was labelled Delete then, which
    # went some way to excusing it, and says Remove now, which does not.
    # Section > Remove is dim anywhere but on a section head, hence the k.
    SEC_RM = ["k", alt("v"), "s", "r"]
    COL_RM = [alt("l"), ENTER, "l", alt("v"), "c", "r"]
    checks.check("which lets Remove answer to its R in both panels",
                 ("Remove Column"  in "".join(panel(COL_RM)),
                  "Remove Section" in "".join(panel(SEC_RM))),
                 (True, True))
    checks.check("and the box is the one that does the removing",
                 (layout([alt("v"), "c", "r", ENTER]),
                  layout([alt("v"), "c", "r", ESC])),
                 ((0, ["Entry"]), BASE_COLS))
    # The entry asks from any row; `x` is held to a section head because on an
    # item row it clears that cell, which is a meaning the entry cannot have.
    checks.check("and the entry asks from an item row, where x means the cell",
                 ("Remove Column" in "".join(panel(["j"] + COL_RM)),
                  "Remove Column" in "".join(panel(["j", alt("l"), ENTER,
                                                    "l", "x"])),
                  "Remove Column" in "".join(panel(["k", alt("l"), ENTER,
                                                    "l", "x"]))),
                 (True, False, True))
    checks.check("and Reposition to its p, here and under Item and Category",
                 (" Moving: h/l" in panel([alt("l"), ENTER, "l",
                                           alt("v"), "c", "p"])[0],
                  " Moving:" in panel(["j", alt("i"), "p"])[0],
                  " Moving:" in panel([F9, alt("c"), "p"])[0]),
                 (True, True, True))
    # Non-vacuous: Column's Remove does not still answer to the d it had, and
    # no Reposition answers to the R that is Remove's now.
    checks.check("and neither to the letter it used to take",
                 (layout([alt("v"), "c", "d"]),
                  " Moving:" in panel(["j", alt("i"), "r"])[0],
                  " Moving:" in panel([F9, alt("c"), "r"])[0]),
                 (BASE_COLS, False, False))

    # ── A letter that is not the first ──────────────────────────────────────
    # "E&xit beeswax" is drawn without its marker and picked by the x, which is
    # how a File menu has spelled this since DOS.  The entry it replaced was a
    # whole Quit menu of its own.
    checks.check("Exit beeswax is drawn without its marker",
                 panel_row(file_panel, "Exit"), "Exit beeswax Ctrl+Q")
    checks.check("and the Category Manager has the same File menu now",
                 panel_row(panel([F9, alt("f")]), "Exit"), "Exit beeswax Ctrl+Q")
    checks.check("no bar names a Quit menu any more",
                 ("Quit" in bars([])[0], "Quit" in bars([F9])[0]), (False, False))
    # Print and Properties both want a P: Print has it, as a File menu always
    # gives it to Print, and Properties answers to its i instead.
    checks.check("Print carries the key that does the same thing",
                 panel_row(file_panel, "Print"), "Print Ctrl+P")
    checks.check("and Properties... is picked by its i, not its P",
                 ("File Properties" in "".join(panel([alt("f"), "i"])),
                  "File Properties" in "".join(panel([alt("f"), "r"]))),
                 (True, False))
    checks.check("no bar names a Print menu any more",
                 ("Print" in bars([])[0], "Print" in bars([F9])[0]), (False, False))

    # Ctrl+P reaches every screen the File menu does, and no further: a modal
    # that sits above it in the chain has already returned by then, and a live
    # text field is editing rather than printing.
    checks.check("Ctrl+P opens the box from all three screens",
                 ("Line width" in "".join(panel([CTRL_P])),
                  "Line width" in "".join(panel([F9, CTRL_P])),
                  "Line width" in "".join(panel([F8, CTRL_P]))),
                 (True, True, True))
    # A move mode refuses it too, by being dispatched above the guard and
    # returning first -- the same way the column's does, and the reason the
    # Category Manager's has to be named in the guard instead.
    checks.check("and nothing opens it from under a dialog, mid-edit or mid-move",
                 ("Line width" in "".join(panel([F6, CTRL_P])),
                  "Line width" in "".join(panel(["j", "i"] + list("ab") + [CTRL_P])),
                  "Line width" in "".join(panel(["j", alt("i"), "p", CTRL_P]))),
                 (False, False, False))

    # ── The Edit menu ───────────────────────────────────────────────────────
    # Eight verbs that already worked, seven of them naming the key that does
    # it -- Duplicate has none yet -- and one entry that is only a name so far:
    # Mark, which is F7's and does nothing anywhere.  Properties lives here
    # rather than under Item because the key behind it, F6, is three dialogs on
    # this screen and a fourth in the Category Manager -- an Item menu could
    # only have named one of them honestly.  Mark is here for the same reason:
    # Agenda marked a category as readily as an item, and a section head to
    # mark every item under it.
    edit_panel = panel([alt("e")])
    checks.check("Edit names its verbs and the key that does each one",
                 [panel_row(edit_panel, label) for label in
                  ("Undo", "Redo", "Delete", "Duplicate", "Edit", "Choices",
                   "Note", "Mark", "Find", "Properties")],
                 ["Undo Ctrl+Z", "Redo Ctrl+R", "Delete x", "Duplicate",
                  "Edit F2", "Choices F3", "Note F5", "Mark F7", "Find /",
                  "Properties F6"])
    # Choices is F3, which is three pickers and picks by the column the cursor
    # is in: the Assignment Profile in the main column, the calendar on a date
    # column, the category picker on any other.  Key and entry go through one
    # method, and this pair is what says they have not drifted apart.
    checks.check("Choices opens what F3 opens",
                 ("Assignment Profile" in "".join(panel(["j", alt("e"), "c"])),
                  "Assignment Profile" in "".join(panel(["j", F3]))),
                 (True, True))
    # Dimmed where the key is inert -- a section head has nothing to choose for,
    # and F3 is unbound in both managers -- so the panel stays open on the c.
    checks.check("and is dimmed where F3 does nothing",
                 ["Ctrl+Z" in "".join(panel(keys + [alt("e"), "c"]))
                  for keys in (["k"], [F9], [F8])],
                 [True, True, True])
    checks.check("and the Category Manager has the same one",
                 panel_row(panel([F9, alt("e")]), "Undo"), "Undo Ctrl+Z")

    # ── Edit and Choices inside Item Properties ─────────────────────────────
    # The first dialog to answer for its own F2 and F3.  Everything over a
    # dialog used to dim, because what the menus act on is the view behind the
    # box while the reader is looking at the box; the way out of that is an
    # entry point per dialog, and this is the first of them.  One predicate per
    # verb, read by the key, the bar, the hint line and the menu entry alike.
    checks.section("Item Properties -- Edit and Choices by row")

    IPROW  = ["j", F6]                           # the dialog on item I00
    IPCOL  = [alt("l"), "j", ENTER, "h", "j", F6]   # the same, with a Date column
    IPBAR  = "F2=edit F3=choices"
    NOEDIT = "F3=choices"
    IPNOTE = "F2=edit"

    def ip(keys, name="ip.bwx"):
        return panel(keys, name=name)

    def ip_bar(n, base=None, name="ip.bwx"):
        return feet_keys("\n".join(ip((base or IPROW) + [DOWN] * n, name)))

    def ip_hint(n, base=None, name="ip.bwx"):
        return " ".join(ip((base or IPROW) + [DOWN] * n, name)[0].split())

    # Six rows: the item's text, Note, Note file, Statistics, then one
    # assignment apiece for Entry (a Date category) and the section head.
    # F2 has an editor behind the first two and nothing behind the rest --
    # Entry included, this view carrying no column to hand the calendar.
    #
    # Choices is named on every row but the Note, where it used to open the
    # very editor F2 opens: elsewhere it opens the Assignment Profile, which is
    # a real list.  The Note is an ellipsis setting, and Space opens it.
    checks.check("the border names Edit only where F2 has an editor",
                 [ip_bar(n) for n in range(6)],
                 [IPBAR, IPNOTE, NOEDIT, NOEDIT, NOEDIT, NOEDIT])
    # The same row, once Entry is a column: F2 edits a Date assignment by
    # handing it to the column calendar, so the answer turns on the view as
    # well as on the row.  The section head stays blank, having no calendar.
    checks.check("and names it again once that Date row has a column",
                 (ip_bar(4, IPCOL, "ipc.bwx"), ip_bar(5, IPCOL, "ipc.bwx")),
                 (IPBAR, NOEDIT))
    # The hint line asks the same question, so it cannot promise a key the
    # border below it has gone quiet about.  Three of these said "Press F2".
    checks.check("the hint line agrees with the border",
                 (ip_hint(2), ip_hint(3), ip_hint(4),
                  ip_hint(4, IPCOL, "ipc.bwx")),
                 ("The note file is read-only.",
                  "Item statistics are read-only.",
                  "Del removes this assignment.",
                  "Press F2 for the calendar. Del to remove assignment."))

    # The entry does what the key does, through the one method both reach.
    checks.check("Edit from the menu opens the row F2 opens",
                 ("Type to edit" in "".join(ip(IPROW + [alt("e"), "e"])),
                  "Type to edit" in "".join(ip(IPROW + [F2]))),
                 (True, True))
    # And dims where the key is inert.  A dimmed entry does not answer, so the
    # panel is still open on the e -- Ctrl+Z, the Undo row, says it is.
    checks.check("and dims on the three rows F2 does nothing on",
                 [("Ctrl+Z" in "".join(ip(IPROW + [DOWN] * n + [alt("e"), "e"])))
                  for n in (2, 3, 4)],
                 [True, True, True])
    checks.check("but opens the calendar where F2 does",
                 ("Su Mo Tu" in "".join(ip(IPCOL + [DOWN] * 4 + [alt("e"), "e"],
                                           "ipc.bwx")),
                  "Su Mo Tu" in "".join(ip(IPCOL + [DOWN] * 4 + [F2], "ipc.bwx"))),
                 (True, True))
    # Choices acts on every row here -- the note on the Note row, and the
    # Assignment Profile, which is what Agenda's F3 opens in the main column,
    # on all the others -- so it is live throughout and the bar says so.
    checks.check("Choices over the dialog opens what F3 opens there",
                 ("Assignment Profile" in "".join(ip(IPROW + [alt("e"), "c"])),
                  "Assignment Profile" in "".join(ip(IPROW + [F3]))),
                 (True, True))

    # ── Item Properties: ENTER accepts, ESC cancels ─────────────────────────
    # Agenda's box page promises both of every box: "Press ENTER to leave the
    # box and accept your changes.  Or, press ESC to leave the box and cancel
    # your changes."  This box kept neither.  ENTER opened the text editor, so
    # Esc was the only way out and had to accept; and `Mode::ItemProps` carries
    # no copy of the assignments, so DEL mutated the items on the spot and Esc
    # had nothing to put back.  The item text was buffered and did cancel,
    # which left one box keeping two promises depending on the row.
    # ── A typed setting waits to be asked ───────────────────────────────────
    # Agenda does not let a typed setting take text the moment the cursor
    # reaches it: EDIT opens it first.  beeswax gated three boxes that way
    # already -- Item Properties through `edit_buf`, View Properties through
    # `name_editing`, File Properties through `desc_editing` -- and left the
    # rest live on arrival, which also meant j and k typed letters wherever a
    # text field held the cursor, the one place vi navigation did not reach.
    checks.section("Typed settings -- F2 opens, ENTER completes, Esc puts back")

    def ts_seed(name):
        src = path("typed.bwx")
        fixtures.sections(src, 2, 2)
        target = path(name)
        shutil.copyfile(src, target)
        return target

    TS_SEC  = ["k", F6]                              # cursor starts on an item
    TS_COL  = [alt("l"), "j", ENTER, "l", F6]
    TS_CAT  = [F9, F6]

    def ts_secs(keys):
        target = ts_seed("tssec.bwx")
        app.run(target, keys, keep=True)
        return read_save(target)["views"][0]["sections"][0]["name"]

    def ts_cols(keys):
        target = ts_seed("tscol.bwx")
        app.run(target, keys, keep=True)
        c = read_save(target)["views"][0]["sections"][0]["columns"][0]
        return (c["name"], c["width"])

    def ts_cats(keys):
        target = ts_seed("tscat.bwx")
        app.run(target, keys, keep=True)
        return [c.strip() for c in flat_categories(read_save(target)["categories"])][-1]

    # Bare letters reach nothing; F2 opens the setting and then they do.
    checks.check("bare letters do not reach a closed setting",
                 (ts_secs(TS_SEC + list("ZZ") + [ENTER]),
                  ts_cols(TS_COL + list("ZZ") + [ENTER])[0],
                  ts_cats(TS_CAT + list("ZZ") + [ENTER])),
                 ("Initial Section", "Entry", "Initial Section"))
    checks.check("F2 opens it, and two ENTERs write it",
                 (ts_secs(TS_SEC + [F2] + list("ZZ") + [ENTER, ENTER]),
                  ts_cols(TS_COL + [F2] + list("ZZ") + [ENTER, ENTER])[0],
                  ts_cats(TS_CAT + [F2] + list("ZZ") + [ENTER, ENTER])),
                 ("ZZInitial Section", "ZZEntry", "ZZInitial Section"))
    # `i` is the other way in, as it is in View and File Properties.
    checks.check("and `i` opens it too",
                 ts_secs(TS_SEC + ["i"] + list("ZZ") + [ENTER, ENTER]),
                 "ZZInitial Section")

    # Esc has two meanings, as it does in Item Properties: with the text open it
    # puts the setting back and the box stays; closed, it cancels the box.
    checks.check("Esc puts the setting back and leaves the box standing",
                 (ts_secs(TS_SEC + [F2] + list("ZZ") + [ESC, ENTER]),
                  "Section Properties" in "".join(
                      panel(TS_SEC + [F2] + list("ZZ") + [ESC], name="tsbox.bwx"))),
                 ("Initial Section", True))

    # The caret opens on the first character of the value, not past the last,
    # so a width of 12 and a typed 9 make 912.  Every editor older than these
    # boxes already opened that way -- an item, a column cell, a category
    # rename, View Properties' name -- and these were the ones out of step.
    checks.check("the caret opens on the first character",
                 ts_cols(TS_COL + [DOWN, F2, "9", ENTER, ENTER])[1], 912)

    # And the width's old exception is gone: a letter was never text there, so
    # the handler had to let j and k past the editor.  Nothing is text now
    # until asked, so there is no exception left to make.
    def ts_bar(keys):
        return feet_keys("\n".join(panel(keys, name="tsnav.bwx")))

    # Column Properties walks Head -> Width -> Format, and the border follows:
    # Choices belongs to the head, Default to the two below it.  Tab does the
    # same walk, which that box did not bind at all before.
    checks.check("j and Tab both walk the settings",
                 (ts_bar(TS_COL), ts_bar(TS_COL + ["j"]), ts_bar(TS_COL + [TAB])),
                 ("F2=edit F3=choices", "F2=edit F8=default",
                  "F2=edit F8=default"))
    # ── DEL clears a setting without opening it ─────────────────────────────
    # Agenda's own key for it: "Highlight category in Filter, Condition, or
    # Action setting.  Press DEL."  Note the scope -- the settings that can be
    # absent, not names.  A name's confirm skips an empty value, so blanking
    # one would show a cleared setting that quietly came back on ENTER, which
    # is why DEL is bound on the settings that mean something empty and left
    # off the three required names.
    #
    # No undo step either: the rule agreed for DEL is that it pushes one where
    # a setting writes through to the model and not where it is a dialog
    # buffer, and all of these are buffers.  Esc is the way back.
    def ts_cat_fields(keys):
        target = ts_seed("tsdel.bwx")
        app.run(target, keys, keep=True)
        def walk(cs):
            for c in cs:
                yield c
                yield from walk(c.get("children", []))
        last = list(walk(read_save(target)["categories"]))[-1]
        return (last.get("name"), last.get("short_name"))

    # Round trip: type a short name, save it, then clear it with DEL.
    checks.check("DEL clears a setting that is allowed to be empty",
                 (ts_cat_fields(TS_CAT + [TAB, F2] + list("SN") + [ENTER, ENTER]),
                  ts_cat_fields(TS_CAT + [TAB, F2] + list("SN") + [ENTER, DEL, ENTER])),
                 (("Initial Section", "SN"), ("Initial Section", "")))
    # A width cleared reads as the default, `col_props_confirm` parsing an
    # empty buffer with unwrap_or(12).
    checks.check("and a cleared width falls back to the default",
                 (ts_cols(TS_COL + [DOWN, F2, "9", "9", ENTER, ENTER])[1],
                  ts_cols(TS_COL + [DOWN, F2, "9", "9", ENTER, DEL, ENTER])[1]),
                 (9912, 12))
    # The three required names keep their value: DEL is not bound on them.
    checks.check("DEL leaves a required name alone",
                 (ts_cols(TS_COL + [DEL, ENTER])[0],
                  ts_secs(TS_SEC + [DEL, ENTER]),
                  ts_cat_fields(TS_CAT + [DEL, ENTER])[0]),
                 ("Entry", "Initial Section", "Initial Section"))
    # Esc is what puts a cleared setting back, there being no undo step.  The
    # seed width is itself 12, so clearing it has to be measured against a width
    # that is not the default: write 1299 first, close the box, then reopen it
    # and clear.  ENTER keeps the clear, Esc discards it.
    WIDE = TS_COL + [DOWN, F2, "9", "9", ENTER, ENTER, F6, DOWN]
    checks.check("Esc puts a cleared setting back, ENTER keeps it",
                 (ts_cols(WIDE + [DEL, ESC])[1], ts_cols(WIDE + [DEL, ENTER])[1]),
                 (9912, 12))

    # Section Properties had no backward step: Tab/Down and BackTab/Up all
    # called the one forward function, so Up moved down.
    checks.check("and Up in Section Properties really goes up",
                 ("Sort" in "".join(panel(TS_SEC + ["j", UP, " "], name="tsback.bwx")),
                  "Sort" in "".join(panel(TS_SEC + ["j", " "], name="tsback.bwx"))),
                 (False, True))

    # An open setting has to show where the next character will land, and a
    # closed one has to look like every other selected setting in its box.  The
    # two halves of that were drawn by six boxes and agreed on by two: Column
    # and Section Properties did both, Category Properties and the Column Add
    # form picked out the whole value in either state (so an open field was
    # indistinguishable from a closed one), and Print and the date filter
    # parked a caret at the end of the value in either state (so a box nobody
    # had asked to type in looked like one already being typed in).
    #
    # `selected` is the only thing in the suite that reads colour: a caret is
    # a style, not a character, so `screen` cannot see one at all.
    def ts_caret(keys, needle, name="tscaret.bwx"):
        target = ts_seed(name)
        return selected(app.run(target, keys, keep=True, save=False), needle)

    # Category Properties -- the box that started this.  Short name and Also
    # match are seeded through F2 so there is a value for the caret to sit in.
    TS_SN = TS_CAT + [TAB, F2] + list("SN") + [ENTER]
    TS_AM = TS_CAT + [TAB, TAB, F2] + list("alpha") + [ENTER]
    checks.check("Category Properties picks out the whole name, then the caret",
                 (ts_caret(TS_CAT, "Category name:"),
                  ts_caret(TS_CAT + [F2], "Category name:")),
                 ("Initial Section", "I"))
    checks.check("and does the same on its other two typed settings",
                 (ts_caret(TS_SN, "Short name:"), ts_caret(TS_SN + [F2], "Short name:"),
                  ts_caret(TS_AM, "Also match:"), ts_caret(TS_AM + [F2], "Also match:")),
                 ("SN", "S", "alpha", "a"))
    # Non-vacuous: a caret that cannot move is a highlight by another name.
    checks.check("and the caret moves through the value",
                 (ts_caret(TS_SN + [F2, RIGHT], "Short name:"),
                  ts_caret(TS_SN + [F2, RIGHT, LEFT], "Short name:")),
                 ("N", "S"))

    # The Column Add form, the other box that drew no caret.  Width is its one
    # typed setting and `j` reaches it from the head.
    TS_ADD = [alt("v")] + [DOWN] * 3 + [ENTER, DOWN, ENTER, "j"]
    checks.check("the Column Add form picks out the width, then the caret",
                 (ts_caret(TS_ADD, "Width:"), ts_caret(TS_ADD + [F2], "Width:"),
                  ts_caret(TS_ADD + [F2, RIGHT], "Width:")),
                 ("12", "1", "2"))

    # Print's File name, which parked a caret at the end whether or not F2 had
    # opened it -- and, when the name was empty, showed that caret *instead of*
    # the default name the row shows when the cursor is elsewhere.
    TS_PRN = [alt("f"), "p"] + [TAB] * 4
    TS_OUT = TS_PRN + [F2] + list("out.txt") + [ENTER]
    checks.check("Print picks out the file name, then the caret",
                 (ts_caret(TS_OUT, "  File:"), ts_caret(TS_OUT + [F2], "  File:")),
                 ("out.txt", "o"))
    checks.check("and an empty File still shows the default under the cursor",
                 (ts_caret([alt("f"), "p"] + [TAB] * 3, "  File:"),
                  ts_caret(TS_PRN, "  File:")),
                 ("", "tscaret.prt"))

    # The date filter's Start and End, the same parked caret in the last box
    # that had one.  Both twins are the one renderer, so the View side proves
    # the Section side.
    TS_DF = [F8, F6] + [TAB] * 11 + [F3, DOWN, F3, TAB]
    TS_D1 = TS_DF + [F2] + list("1/1/26") + [ENTER]
    checks.check("the date filter picks out the date, then the caret",
                 (ts_caret(TS_D1, "Start date:"), ts_caret(TS_D1 + [F2], "Start date:"),
                  ts_caret(TS_D1 + [F2, RIGHT], "Start date:")),
                 ("1/1/26", "1", "/"))

    # And the whole of it in one place: F2 opens on the first character in every
    # box that has a typed setting.  The View Manager's name is the control --
    # it is the one that always did, and the one the report measured the rest
    # against.  Each value begins with a different letter from the one before
    # it where the box allows, so a reading cannot be right by accident.
    checks.check("F2 opens on the first character in every box",
                 (ts_caret([F8, F6, F2], "View name:"),                       # control
                  ts_caret([F9, F6, F2], "Category name:"),
                  ts_caret(TS_COL + [F2], "Column head:"),
                  ts_caret(TS_COL + [DOWN, F2], "Width:"),
                  ts_caret(TS_SEC + [F2], "Section head:"),
                  ts_caret(["j", F6, F2], "Item text:")),
                 ("I", "I", "E", "1", "I", "I"))

    # File Properties needs two runs: there is no fixture field for the
    # description, so one run writes and saves it and the next opens F2 over it.
    def ts_desc(keys):
        target = ts_seed("tsdesc.bwx")
        app.run(target, [alt("f"), "i", F2] + list("Ledger") + [ENTER, ENTER], keep=True)
        return selected(app.run(target, keys, keep=True, save=False), "File description:")

    checks.check("and so does File Properties, over a saved description",
                 (ts_desc([alt("f"), "i", F2]),
                  ts_desc([alt("f"), "i", F2, RIGHT])),
                 ("L", "e"))

    # Which is the two ENTERs above: this box used to write and close on the
    # first press, the one gated setting in beeswax whose ENTER did not mean
    # "complete the setting".  Esc always had both meanings here; ENTER did not.
    def fp_desc(keys):
        target = ts_seed("fpdesc.bwx")
        app.run(target, keys, keep=True)
        return read_save(target).get("file_description", "")

    def fp_open(keys):
        return "File Properties" in "".join(panel(keys, name="fpopen.bwx"))

    FP_LEDGER = [alt("f"), "i", F2] + list("Ledger")
    checks.check("ENTER completes the description and the box stays",
                 (fp_open(FP_LEDGER + [ENTER]), fp_open(FP_LEDGER + [ENTER, ENTER])),
                 (True, False))
    checks.check("and the second ENTER is what writes it",
                 (fp_desc(FP_LEDGER + [ENTER]), fp_desc(FP_LEDGER + [ENTER, ENTER])),
                 ("", "Ledger"))
    checks.check("Esc puts the description back, the box standing",
                 (fp_open(FP_LEDGER + [ESC]), fp_desc(FP_LEDGER + [ESC, ENTER])),
                 (True, ""))
    # The decisive one.  Esc used to restore from `file_description`, which is
    # the value the box opened with -- the same thing only while ENTER closed
    # the box on its first press.  Complete the setting once, open it again and
    # cancel: the restore has to be what F2 found, not what the box opened with.
    checks.check("and it puts back what F2 found, not what the box opened with",
                 fp_desc(FP_LEDGER + [ENTER, F2, "X", ESC, ENTER]),
                 "Ledger")

    checks.section("Item Properties -- ENTER accepts, ESC cancels")

    def ip_item(keys):
        """I01's assignments and text after running `keys` and saving."""
        src = path("ipesc.bwx")
        fixtures.items(src, 3)
        target = path("ipescrun.bwx")
        shutil.copyfile(src, target)
        app.run(target, keys, keep=True)
        # `in`, not `startswith`: F2 opens the text on its first character, so
        # what the checks below type lands in front of the name rather than
        # after it.  I00..I02 are the fixture's items, so the name still picks
        # out exactly one of them wherever the typing went.
        item = [i for i in read_save(target)["items"]
                if "I01" in i["text"]][0]
        return (sorted(item["values"].keys()), item["text"])

    ASSIGNED = (["3", "6"], "I01")
    REMOVED  = (["6"], "I01")
    # Row 4 is the Entry assignment, the first row DEL acts on.
    DEL_ROW = IPROW + [DOWN] * 4 + [DEL]

    checks.check("ENTER keeps what DEL did, ESC puts it back",
                 (ip_item([]), ip_item(DEL_ROW + [ENTER]), ip_item(DEL_ROW + [ESC])),
                 (ASSIGNED, REMOVED, ASSIGNED))
    # The undo step DEL pushed goes with it.  Left in place it would be a step
    # whose before and after are the same state -- and a redo could put the
    # removal back after the user had cancelled it, which is worse.
    checks.check("and leaves no undo or redo step behind",
                 (ip_item(DEL_ROW + [ESC, CTRL_Z]), ip_item(DEL_ROW + [ESC, CTRL_Y])),
                 (ASSIGNED, ASSIGNED))
    checks.check("two removals go back together",
                 ip_item(DEL_ROW + [DEL, ESC]), ASSIGNED)

    # A cancelled box changed nothing, so the file must not look edited --
    # `apply_snapshot` is undo's restore and marks it dirty, so the flag is put
    # back by hand.
    def ip_bar_file(keys):
        return panel(keys, name="ipdirty.bwx")[0]

    checks.check("a cancelled box does not leave the file dirty",
                 ("File: *" in ip_bar_file(DEL_ROW + [ESC]),
                  "File: *" in ip_bar_file(DEL_ROW + [ENTER])),
                 (False, True))

    # Esc still has its inner meaning: with an editor open it closes the editor
    # and leaves the box standing.  Two of them to leave the box.
    checks.check("Esc with an editor open cancels only the editor",
                 ("Item Properties" in "".join(ip(IPROW + [F2] + list("ZZ") + [ESC])),
                  "Item Properties" in "".join(ip(IPROW + [F2] + list("ZZ")
                                                  + [ESC, ESC]))),
                 (True, False))
    # ENTER is no longer the editor's key -- F2 and i are, and the text it
    # confirms is kept by ENTER and dropped by ESC like everything else here.
    checks.check("ENTER no longer opens the editor, and F2 still does",
                 ("Type to edit" in "".join(ip(IPROW + [ENTER])),
                  "Type to edit" in "".join(ip(IPROW + [F2]))),
                 (False, True))
    checks.check("text confirmed into the box still answers to ENTER and ESC",
                 (ip_item(IPROW + [F2] + list("ZZ") + [ENTER, ENTER])[1],
                  ip_item(IPROW + [F2] + list("ZZ") + [ENTER, ESC])[1]),
                 ("ZZI01", "I01"))

    # Each entry has to do what its key does, which is the whole of what earns a
    # key that column.  Undo first, non-vacuously: the item is there without it
    # and back again after the Redo.
    added = ["j", "o"] + list("Zed") + [ENTER]
    checks.check("Undo takes the last change back and Redo returns it",
                 ("Zed" in "".join(panel(added)),
                  "Zed" in "".join(panel(added + [alt("e"), ENTER])),
                  "Zed" in "".join(panel(added + [alt("e"), ENTER, alt("e"), "r"]))),
                 (True, False, True))
    # Edit puts the row in the editor with the cursor at its front, so the x
    # lands in the text.  A bare x on an item deletes it instead, which is what
    # this would read if the entry did nothing.
    checks.check("Edit opens the row for editing, here and in the Manager",
                 ("xI01" in "".join(panel(["j", alt("e"), "e", "x", ENTER])),
                  "xInitial Section" in "".join(panel([F9, alt("e"), "e", "x",
                                                       ENTER]))),
                 (True, True))
    # Delete goes through the one dispatch x and Delete now share.  x had a
    # shorter match of its own that never read col_cursor, so in a column it
    # reached the wrong object: on a column head it offered to remove the
    # *section*, and on a cell it did nothing at all.  These check the pair, not
    # just the menu, because the menu entry's key column claims the x.
    def col_screen(keys):
        """One column quick-added to the right, then `keys`."""
        return "".join(panel([alt("l"), ENTER] + keys))

    checks.check("x on a column head removes the column, as Delete does",
                 ("Remove Column" in col_screen(["k", "l", "x"]),
                  "Remove Column" in col_screen(["k", "l", DEL]),
                  "Remove Section" in col_screen(["k", "l", "x"])),
                 (True, True, False))
    # The fixture shows one pool of items under two sections, so clearing one
    # item's cell takes two of the six marks off the screen.
    cells = col_screen([]).count("\u00b7Entry")
    checks.check("and x on a cell clears it, as Delete does",
                 (cells, col_screen(["l", "x"]).count("\u00b7Entry"),
                  col_screen(["l", DEL]).count("\u00b7Entry")),
                 (6, 4, 4))
    checks.check("Edit > Delete asks what the key asks, on each screen",
                 ("Remove this section from the view?"
                  in "".join(panel(["k", alt("e"), "d"])),
                  "Remove this item from the section?"
                  in "".join(panel(["j", alt("e"), "d"])),
                  "Discard the category?" in "".join(panel([F9, alt("e"), "d"]))),
                 (True, True, True))

    # Duplicate: the copy lands straight after the original and the cursor goes
    # with it.  Dimmed wherever a copy would have to be guessed at -- a second
    # section backed by one category, or a category, which Agenda never copied
    # and beeswax has not yet decided its own answer for.
    checks.check("Duplicate copies the item straight after it",
                 ("".join(panel([])).count("I01"),
                  "".join(panel(["j", alt("e"), "l"])).count("I01")),
                 (2, 4))
    checks.check("and is dimmed where a copy is not defined",
                 ["Ctrl+Z" in "".join(panel(keys + [alt("e"), "l"]))
                  for keys in (["k"], [alt("l"), ENTER, "l"], [F9], ["j"])],
                 [True, True, True, False])

    # Find borrows the status line, and the two screens word the prompt
    # differently, so each is checked against its own key rather than a literal.
    checks.check("Find opens the same prompt the slash does",
                 (bars([alt("e"), "f"])[1] == bars(["/"])[1],
                  bars([F9, alt("e"), "f"])[1] == bars([F9, "/"])[1]),
                 (True, True))
    # Properties is the one that justifies the menu: the cursor picks the
    # dialog, exactly as F6 does.
    checks.check("Properties opens the dialog the cursor calls for",
                 ("Item Properties" in "".join(panel(["j", alt("e"), "i"])),
                  "Section Properties" in "".join(panel(["k", alt("e"), "i"])),
                  "Category Properties" in "".join(panel([F9, alt("e"), "i"]))),
                 (True, True, True))
    # Note goes out to $EDITOR and comes back, so it is checked by what the
    # editor left behind: the bullet turns into a note mark and the text shows
    # up in the Item Properties dialog.
    def noted_by_menu(keys):
        target = path("note.bwx")
        fixtures.sections(target, 2, 3)
        script = os.path.join(os.path.dirname(target), "ed.sh")
        with open(script, "w") as fh:
            fh.write("#!/bin/sh\nprintf 'Rang twice.\\n' > \"$1\"\n")
        os.chmod(script, 0o755)
        os.environ["EDITOR"] = script
        try:
            return screen(app.run(target, keys, keep=True, save=False,
                                  cols=100, delay=0.6))
        finally:
            os.environ.pop("EDITOR", None)

    note_screen = noted_by_menu([alt("e"), "n", F6])
    checks.check("Note hands the item to $EDITOR and takes the note back",
                 ("\u266a I00" in note_screen, "Rang twice." in note_screen),
                 (True, True))
    checks.check("and the item carried no note before that",
                 "\u266a I00" in "".join(panel([F6])), False)

    # The View Manager is a popup over the View screen and wears the View
    # screen's bar, so this menu opens from it.  Only two of the six verbs hold
    # there, and they are this screen's own: F2 renames a view, F6 opens its
    # properties.  Both used to fall through to the View screen underneath --
    # Properties drew the Item Properties dialog on top of the still-open popup.
    checks.check("Edit does the View Manager's own verbs, not the View screen's",
                 ("xInitial View" in "".join(panel([F8, alt("e"), "e", "x",
                                                    ENTER])),
                  "View Properties" in "".join(panel([F8, alt("e"), "i"])),
                  "Item Properties" in "".join(panel([F8, alt("e"), "i"]))),
                 (True, True, False))
    # The four that do not hold there are dimmed rather than quietly inert: the
    # popup swallows Ctrl+Z and Ctrl+R, and a view has neither a note nor a
    # search.  Walking the panel is what shows it -- these four descriptions in
    # this order mean Undo, Redo, Note and Find were all stepped over, and Mark
    # with them, which is dimmed on every screen.
    checks.check("and the four that do not hold there are dimmed",
                 [bars([F8, alt("e")] + [DOWN] * i)[1] for i in range(4)],
                 [" Delete whatever the cursor is on",
                  " Make a copy just after this one",
                  " Edit whatever the cursor is on",
                  " View or change properties of this row"])
    # Read by the panel's own Ctrl+Z, not by is_open: the View Manager's frame
    # has the same box corner is_open looks for, so asking whether a box is on
    # the screen there answers yes however the letter was treated.
    checks.check("so u, n and f choose nothing on that screen",
                 ["Ctrl+Z" in "".join(panel([F8, alt("e"), ch])) for ch in "unf"],
                 [True, True, True])
    # Non-vacuous: the same letters do choose on the View screen.  Note is left
    # out of this pair only because choosing it launches $EDITOR; the round trip
    # through it is checked on its own below.
    checks.check("while the same letters choose on the View screen",
                 ["Ctrl+Z" in "".join(panel([alt("e"), ch])) for ch in "uf"],
                 [False, False])
    # Duplicate is live there, a view being the other thing with a plain copy.
    def views_screen(keys, views=3):
        target = path("views.bwx")
        fixtures.make(target, views=views)
        return "".join(screen(app.run(target, keys, keep=True, save=False,
                                      cols=100)).split("\n"))

    checks.check("Duplicate copies the view and the cursor follows it",
                 ("Initial View copy" in views_screen([F8, alt("e"), "l"]),
                  "Initial View copy" in views_screen([F8, alt("e"), "l", F6])),
                 (True, True))
    # F4 was a third binding for this screen's delete and the one key that meant
    # two things on two screens -- Done on the View screen.  Delete and x keep
    # it, as they do for an item, a section and a category.
    checks.check("F4 no longer deletes a view, and Delete and x still do",
                 ("Delete View?" in views_screen([F8, F4]),
                  "Delete View?" in views_screen([F8, DEL]),
                  "Delete View?" in views_screen([F8, "x"]),
                  "Delete View?" in views_screen([F8, alt("e"), "d"])),
                 (False, True, True, True))

    # ── The Item menu ───────────────────────────────────────────────────────
    # Properties left this menu when the Edit menu took it.  Three of what is
    # left are verbs that have worked all along behind keys nothing advertised
    # -- F3, X and x -- one is Reposition, and the last two are names for things
    # beeswax does not do yet, which stay dimmed.
    item_panel = panel([alt("i")])
    # Three entries have left this panel.  Properties went to Edit, where the
    # key behind it lived.  MakeAssign was F3 in the main column, which is the
    # main-column half of Edit > Choices.  Undisc was a name for taking a
    # discard back, which is what Edit > Undo does within a session.
    checks.check("Item names neither Properties, MakeAssign nor Undisc now",
                 [w in "".join(item_panel)
                  for w in ("Properties", "MakeAssign", "Undisc")],
                 [False, False, False])
    checks.check("Item names its live verbs and the keys behind them",
                 [panel_row(item_panel, label) for label in
                  ("Done", "Discard", "BrkAssign", "Reposition", "Alarm")],
                 ["Done F4", "Discard X", "BrkAssign x", "Reposition",
                  "Alarm"])
    # Mark is Edit's, not Item's: Agenda marked a category as readily as an
    # item, and a section head to mark every item under it, which is what the
    # Edit menu is for -- whatever the cursor is on.
    # Read as a panel row, not as text on the screen: "Mark" is still down on
    # the bottom line, in Done's description.
    checks.check("and Mark is not one of them, being Edit's",
                 (panel_row(item_panel, "Mark"),
                  panel_row(panel([alt("e")]), "Mark")),
                 ("", "Mark F7"))

    # Each entry against the key its column claims, both ways round, so that the
    # two have to agree rather than merely both exist.  MakeAssign used to head
    # this group; it was F3 in the main column, which is the main-column half of
    # Edit > Choices, and one key named in two panels is one too many.
    checks.check("Discard asks what X asks",
                 ["Discard this item completely?" in "".join(panel(keys))
                  for keys in (["j", alt("i"), "d"], ["j", "X"])],
                 [True, True])
    # BrkAssign and Edit > Delete are deliberately the same dialog on an item.
    # Agenda split them the same way and beeswax already matched it: DEL broke
    # the assignment to the section head, ALT-F4 discarded the item from the
    # file.  x removes from this section, X from everywhere.
    checks.check("BrkAssign asks what x asks, and what Edit > Delete asks",
                 ["Remove this item from the section?" in "".join(panel(keys))
                  for keys in (["j", alt("i"), "b"], ["j", "x"],
                               ["j", alt("e"), "d"])],
                 [True, True, True])
    # All three want what their keys want: the cursor on an item, in the item
    # column, their verbs all returning early otherwise.  Read by the panel's
    # own Alarm, which no other panel carries and nothing can choose, so a letter
    # that chose nothing leaves it on screen.  The View Manager is in here because it wears
    # the View screen's bar, so this menu opens over it as well, where none of
    # the three mean anything.  The item is the control.
    checks.check("and both are dimmed anywhere but on an item",
                 [["Alarm" in "".join(panel(keys + [alt("i"), ch]))
                   for ch in "db"]
                  for keys in (["k"], [alt("l"), ENTER, "k", "l"],
                               [alt("l"), ENTER, "l"], [F8], ["j"])],
                 [[True] * 2, [True] * 2, [True] * 2, [True] * 2, [False] * 2])

    # Reposition is the one entry here that is new behaviour rather than a name
    # for a verb that already existed.  Its mode is the Category Manager's
    # without left and right, an item having no level to change.
    def item_rows(keys, name="move.bwx"):
        """The item rows, top to bottom, squeezed to single spaces."""
        return [" ".join(r.split()) for r in panel(keys, name=name) if "I0" in r]

    C_J, C_K   = "\x0a", "\x0b"            # Ctrl+j / Ctrl+k as a plain terminal
    C_DN, C_UP = "\x1b[1;5B", "\x1b[1;5A"  # sends them, and the two arrows

    # One pool of items under two sections, so a move shows in both: there is
    # one order and it is the file's.
    PLAIN = ["\u2022 I00", "\u2022 I01", "\u2022 I02"] * 2
    MOVED = ["\u2022 I00", "\u2022 I02", "\u2022 I01"] * 2
    checks.check("the fixture starts in file order", item_rows([]), PLAIN)
    checks.check("Reposition walks the item down its section",
                 item_rows(["j", alt("i"), "p", "j", ENTER]), MOVED)
    # Three UPs from the last item, the third with nowhere to go.
    checks.check("and the arrows move it as j and k do",
                 item_rows(["j", "j", alt("i"), "p", UP, UP, UP, ENTER]),
                 ["\u2022 I02", "\u2022 I00", "\u2022 I01"] * 2)
    checks.check("Esc puts the item back where the walk started",
                 item_rows(["j", alt("i"), "p", "j", ESC]), PLAIN)
    # Up and down again first, so what Esc undoes is a walk and not one swap.
    checks.check("however far it wandered on the way",
                 item_rows(["j", alt("i"), "p", "j", "k", "k", ESC]), PLAIN)
    # While it travels the row says so, and no key is named anywhere: the keys
    # that matter are on the status line, where Agenda's instructions were too.
    checks.check("the travelling row carries a mark of its own",
                 ("\u2195 I01" in "".join(panel(["j", alt("i"), "p", "j"])),
                  "\u2195" in "".join(panel(["j", alt("i"), "p", "j", ENTER]))),
                 (True, False))
    # Only the first half of this pair is left.  What it used to come back to
    # is blank too -- every key on the View screen having been named by a menu
    # -- so there is nothing a Reposition can take away and put back.  What the
    # check still says is that the move picks the empty table rather than a
    # dialog's, which would name keys over a screen with no box open at all.
    checks.check("no key is named while the move is on",
                 feet_keys("\n".join(panel(["j", alt("i"), "p"]))), "")
    checks.check("and the status line names the keys that do work",
                 bars(["j", alt("i"), "p"])[1],
                 " Moving: j/k or \u2191/\u2193 to place the item,"
                 " Enter to keep it, Esc to put it back.")
    # The walk is one edit held open until Enter, so one u takes the item all
    # the way home however many swaps it took to get there -- two here, the
    # third UP having had nowhere to go.
    checks.check("the whole walk is a single undo step",
                 [item_rows(["j", "j", alt("i"), "p", UP, UP, UP, ENTER]
                            + ["u"] * n) for n in (0, 1)],
                 [["\u2022 I02", "\u2022 I00", "\u2022 I01"] * 2, PLAIN])
    # Both of these need a real edit underneath to be worth anything: the u has
    # to reach past the walk to the nudge, which it could not do if the walk had
    # left a step of its own behind.
    checks.check("a walk that ends where it began is no edit at all",
                 item_rows([C_J, alt("i"), "p", "j", "k", ENTER, "u"]), PLAIN)
    checks.check("nor are the steps that had nowhere to go",
                 item_rows([C_J, "k", alt("i"), "p", "k", "k", ENTER, "u"]), PLAIN)

    def lone_panel(keys):
        """Sections holding a single item each, where no move is possible."""
        target = path("lone.bwx")
        fixtures.sections(target, 2, 1)
        return "".join(screen(app.run(target, keys, keep=True, save=False,
                                      cols=100)).split("\n"))

    checks.check("Reposition is dimmed wherever there is nowhere to go",
                 ["Alarm" in s for s in
                  ("".join(panel(["k", alt("i"), "p"])),
                   "".join(panel([alt("l"), ENTER, "l", alt("i"), "p"])),
                   "".join(panel([F8, alt("i"), "p"])),
                   lone_panel(["j", alt("i"), "p"]),
                   "".join(panel(["j", alt("i"), "p"])))],
                 [True, True, True, True, False])

    # ── The nudge: the same move with no mode around it ─────────────────────
    # Ctrl+k and Ctrl+j reorder what is under the cursor in the Category
    # Manager and the View Manager already.  Items were the one reorderable
    # thing in the app without them, which left the Ctrl+K/Ctrl+J row in
    # MODKEYS.tex naming a screen that did not honour it.
    checks.check("Ctrl+j moves the item under the cursor down",
                 item_rows(["j", C_J]), MOVED)
    checks.check("and Ctrl+k moves it back up",
                 item_rows(["j", C_J, C_K]), PLAIN)
    # Ctrl+Up and Ctrl+Down were not spare keys the way Ctrl+k and Ctrl+j were:
    # they fell through to the bare arms, whose Up and Down ignore modifiers, so
    # they used to move the cursor a row.  They move the item now.
    checks.check("the arrows under Ctrl do the same two jobs",
                 (item_rows([C_DN]), item_rows(["j", "j", C_UP])),
                 (["\u2022 I01", "\u2022 I00", "\u2022 I02"] * 2, MOVED))
    # One press, one step -- where the mode's whole walk is one step.
    checks.check("each press is an undo step of its own",
                 [item_rows(["j", C_J, C_K, C_J] + ["u"] * n)
                  for n in (0, 1, 2, 3)],
                 [MOVED, PLAIN, MOVED, PLAIN])
    checks.check("and a press with nowhere to go is not a step",
                 item_rows([C_J, "k", C_K, C_K, "u"]), PLAIN)
    # The same two preconditions the menu entry is dimmed by, because it is the
    # same move.  item_order rather than item_rows: the second of these adds a
    # column, so the rows carry its cells too.
    def item_order(keys):
        """Just the item labels, top to bottom -- survives extra columns."""
        return [r.split()[1] for r in item_rows(keys)]

    ORDER = ["I00", "I01", "I02"] * 2
    checks.check("nothing moves off an item or outside the main column",
                 (item_order(["k", C_J]),
                  item_order(["j", alt("l"), ENTER, "l", C_J])),
                 (ORDER, ORDER))

    # ── The F-key bar, and the screen it gave back ──────────────────────────
    # Two rows at the foot of every screen, ten numbered cells over two, naming
    # what each F-key did.  It emptied a cell at a time as the menus along the
    # top learned to name those keys in words, and the dialogs it still spoke
    # for learned to name their own along their own bottom borders; by the end
    # it drew ten blanks on the three screens and was two rows of frame around
    # nothing.  The keys are bound exactly as they were throughout -- the
    # labels went, and then their last reader went.
    #
    # So the test is the two rows coming back: the body now runs to the final
    # row of the terminal, with no reserved strip under it.
    def last_rows(keys, rows=14, name="nobar.bwx"):
        target = path(name)
        fixtures.sections(target, 2, 3)
        g = screen(app.run(target, keys, keep=True, save=False, rows=rows,
                           cols=76), rows=rows, cols=76).split("\n")
        return g[-2], g[-1]

    def footers(keys, name="footer.bwx", fixture=True, cols=100):
        """`box_feet` for a run of its own, rather than a screen in hand."""
        target = path(name)
        if fixture:
            fixtures.sections(target, 2, 2)
        return box_feet(screen(app.run(target, keys, keep=True, save=False,
                                       cols=cols)))

    def footer(keys, **kw):
        f = footers(keys, **kw)
        return f[0] if f else ""

    # Six items over two sections in fourteen rows reaches row 10, so the two
    # rows the bar held are empty body rather than anything drawn -- and the
    # old bar is what would be there instead, its numbers and pipes.
    checks.check("nothing is drawn under the body any more",
                 [c in "".join(last_rows([])) for c in ("|", "F1", "F10")],
                 [False] * 3)
    # Non-vacuous, and the measurement that says the rows went to the body
    # rather than nowhere: a list long enough to fill the screen reaches both
    # of them.  Twenty items in one section, in fourteen rows: the head takes
    # two and the section head one, so items run from row 3 to row 13.
    def tall(rows=14):
        target = path("tallbar.bwx")
        fixtures.sections(target, 1, 20)
        g = screen(app.run(target, [], keep=True, save=False, rows=rows,
                           cols=76), rows=rows, cols=76).split("\n")
        return g[-2].strip(), g[-1].strip()

    checks.check("and the body reaches the last row of the terminal",
                 tall(), ("\u2022 I09", "\u2022 I10"))
    # All three screens, the dialogs over them, and an open menu: nothing wears
    # a strip at the foot in any state the bar used to draw in.
    checks.check("in every state the bar used to draw in",
                 [c in "".join(last_rows(keys)) for keys in
                  ([], [F9], [F8], [F6], ["j", F6], [alt("i")]) for c in ("|",)],
                 [False] * 6)
    # The keys the menus took over still do their job, which is the half of
    # this that is easy to break by reaching for the bindings instead.
    checks.check("F2, F5 and F6 are bound exactly as they were",
                 ("xI01" in "".join(panel(["j", F2, "x", ENTER])),
                  "\u266a I00" in noted_by_menu([F5, F6]),
                  "Item Properties" in "".join(panel(["j", F6]))),
                 (True, True, True))
    checks.check("the menus name those keys instead",
                 [panel_row(panel(keys), label) for keys, label in
                  ((["j", alt("i")], "Done"), ([alt("e")], "Choices"),
                   ([alt("e")], "Mark"), ([alt("v")], "Manager"),
                   ([alt("c")], "Manager"), ([alt("p")], "Context"))],
                 ["Done F4", "Choices F3", "Mark F7", "Manager F8",
                  "Manager F9", "Context F1"])
    # Non-vacuous: the two live ones open what their keys open.  Done has its
    # own check beside F4's, and Mark and Context are names for things beeswax
    # does not do yet -- dimmed entries for keys that do nothing either.
    checks.check("and the two live ones go where their keys go",
                 ("View Manager" in "".join(panel([alt("v"), "m"])),
                  "Category Manager" in "".join(panel([alt("c"), "m"]))),
                 (True, True))
    # Dimmed, both of them, so neither is an entry that can be chosen and then
    # does nothing: the panels stay open on the letter.
    checks.check("Mark and Context are dimmed, their keys being unbound",
                 ("Undo" in "".join(panel([alt("e"), "m"])),
                  "About beeswax" in "".join(panel([alt("p"), "c"]))),
                 (True, True))
    # Done's own pair -- the entry fires, and is dimmed off an item -- is beside
    # F4's check, where the Done category's id is already established.

    # The dialogs do keep theirs, on their own borders.  Alt opens the menus
    # over a dialog, but what hangs under them there is dim, so a border is the
    # only thing naming a dialog's own keys.  `footer([F6])` is Item
    # Properties, the cursor starting on an item: F2 and F3, which that dialog
    # binds, and no F6, which it never did.
    checks.check("a dialog names on its border the keys it binds",
                 ("F2=edit" in footer([F6]), "F3=choices" in footer([F6]),
                  "F6=properties" in footer([F6])),
                 (True, True, False))

    # ── Two labels that named nothing ───────────────────────────────────────
    # Help sat on F1 in fifteen tables.  `F(1)` is bound twice in the whole
    # program, both times in the Date Filter dialog, so fourteen of those
    # fifteen were a label over a dead key -- and a bottom bar that lies is
    # worse than one that says nothing, because the reader cannot tell which
    # of them to trust.  The dialogs here are the ones that carried it
    # furthest.
    checks.check("no dialog's border offers a help key any more",
                 [("F1=" in footer(keys)) for keys in
                  ([F6], ["j", F6], ["j", F3], [F8, F6], [F9, F6])],
                 [False] * 5)
    # The Date Filter is the exception, and keeps it: F1 there opens a popup on
    # what a date field will accept -- today, +7d, next friday, 11/9/26.  It
    # needs a plain file rather than the sections fixture, the route to it being
    # by field position: Section Properties, down to Filter, the date category
    # When, then down again to the Start date.
    DF_HELP = [F6, DOWN, DOWN, F3, DOWN, DOWN, F3, DOWN]

    checks.check("the one dialog where F1 is bound still names it",
                 "F1=help" in footer(DF_HELP, fixture=False, name="dfbar.bwx"),
                 True)
    # Non-vacuous, and the half of this that a thinning pass could quietly
    # break: the key opens the popup it advertises.  That the popup then names
    # no key of its own -- the box having said it in its body -- is checked
    # with the rest of the border nesting, under `however deep the boxes go`.
    df_help = screen(app.run(path("dfhelp.bwx"), DF_HELP + [F1], keep=True,
                             save=False, cols=100))
    checks.check("and the key opens what the label promises",
                 ("Start / End Date" in df_help, "next friday" in df_help),
                 (True, True))

    # InclCat was F7 in the Assignment Profile and named nothing at all: the
    # string occurred in that one label and nowhere else in the program, while
    # F7 there is `cat_search_prev`.  With a search open the search table wins
    # the chain and names F7, which is true; with none open there is nothing to
    # step back through.
    checks.check("the Assignment Profile no longer offers InclCat",
                 ("InclCat" in footer(["j", F3]),
                  "F7=" in footer(["j", F3])),
                 (False, False))
    checks.check("and names F7 once there is a search to step through",
                 feet_keys("\n".join(panel(["j", F3, "/"]))),
                 "F7=previous F8=next")

    # ── One table per column state, and a Props that was never bound ────────
    # COL_FORM_FKEYS served three states that bind three different sets: the
    # Add form binds F3 and only on its Position field, the choices picker
    # binds F2 and F6, and Column Properties binds no F-key whatever -- Enter,
    # Esc, the arrows and Space are all of `handle_col_props`.  One table over
    # three key sets is wrong in two of them whichever set it names, and it
    # named a fourth set: Edit, Choices, Props and Default together.
    def cbar(keys, name="cb.bwx"):
        target = path(name)
        fixtures.sections(target, 2, 3)
        return feet_keys(screen(app.run(target, keys, keep=True, save=False,
                                        cols=100)))

    ADDCOL  = [alt("l"), "j", ENTER]    # quick-add a column to have one at all
    ADDFORM = [alt("v")] + [DOWN] * 3 + [ENTER, DOWN, ENTER]   # View > Column > Add
    # Both rows lost their Default when F8 stopped being a table entry: the Add
    # form opens on its head, a category name with no default, and so does
    # Column Properties.  The two head rows now match, which is the point --
    # the bar follows the *setting*, and a head is a head in either box, so it
    # names Choices in both.  The contrast is with a setting of another kind:
    # Width, one field down, is typed and has a default instead.
    props = ADDCOL + ["l", F6]
    # Both heads now name Edit as well, the key that opens a typed setting for
    # text.  The Add form's head is a picker with no typing behind it, so it
    # names Choices alone -- which is the contrast that still holds.
    checks.check("the bar follows the setting, not the box it is in",
                 (cbar(ADDFORM), cbar(props), cbar(props + [DOWN])),
                 ("F3=choices", "F2=edit F3=choices", "F2=edit F8=default"))
    # Non-vacuous: of the three keys the old shared table named, F3 is the one
    # Column Properties answers to, and it answers by opening the category
    # list.  F2 and F6 still leave the box exactly as it was.
    checks.check("and F3 is the one of the three it answers to",
                 [("Select category for column head" in "".join(panel(props + [k])))
                  for k in (F2, F3, F6)],
                 [False, True, False])

    # ── One box called Column Properties, not two ───────────────────────────
    # View > Column > Properties opened `ColMode::Form { is_add: false }`: a
    # second, smaller box of the same title, with a head that could only be
    # picked and none of the date settings.  Agenda has one box -- "F10 View
    # Column Properties ... SHORTCUT Highlight the column head and press F6
    # (PROPS)" -- so the entry opens the one F6 opens, and `ColMode::Form`
    # serves Column Add alone.
    CPMENU = [alt("v")] + [DOWN] * 3 + [ENTER, ENTER]

    def colbox(keys, name="cbox.bwx"):
        """A bordered dialog's own rows: its title and its settings."""
        return [r.strip() for r in panel(keys, name=name)
                if "\u2551" in r or "\u2554" in r or "\u255a" in r]

    checks.check("the menu's Properties opens the very box F6 opens",
                 colbox(ADDCOL + ["l"] + CPMENU) == colbox(props),
                 True)
    # Non-vacuous twice over: the box that opens has a setting the form never
    # had, and lacks the one setting the form has that it does not.
    checks.check("and it is that box, not the form that shared its name",
                 ("Date separator" in "".join(panel(ADDCOL + ["l"] + CPMENU)),
                  "Position:"      in "".join(panel(ADDCOL + ["l"] + CPMENU))),
                 (True, False))
    checks.check("and the form answers to the other name alone",
                 ("Column Add"        in "".join(panel(ADDFORM)),
                  "Column Properties" in "".join(panel(ADDFORM))),
                 (True, False))
    # The entry can name a key now, which is the whole test of whether two
    # entries do the same thing: `SubItem::key` is documented as holding only
    # a key that does, and this one was empty because it did not.
    checks.check("the entry names F6, being the key that does the same thing",
                 "Properties F6" in " ".join(
                     " ".join(r.split()) for r in panel([alt("v")] + [DOWN] * 3 + [ENTER],
                                                        name="csub.bwx")),
                 True)
    # On the item column there is no column to open, and `col_open_props`
    # refuses rather than opening an empty box.  It used to open the form with
    # a blank head, which `col_form_confirm` then refused on ENTER.
    checks.check("and on the item column it opens nothing at all",
                 "Column Properties" in "".join(panel(CPMENU, name="cnone.bwx")),
                 False)

    # And the picker that form opens is really two pickers, which is where the
    # split first went wrong.  F3 on Head opens the category tree, where F2 and
    # F6 are bound and CAT_PICKER_FKEYS names them.  F3 on Position opens a
    # fixed Right/Left list, where `handle_col_choices` returns at `!on_cats`
    # before it reaches Insert, Delete, F2, F6 or `/` -- so COL_CHOICES_FKEYS,
    # which only that list ever reaches, says nothing at all.  One key, one
    # dialog, two rows.
    POSPICK = ADDFORM + [DOWN, DOWN, DOWN, F3]   # past Width and Insert in
    checks.check("the Position chooser names nothing where the tree names two",
                 (cbar(POSPICK), cbar(ADDFORM + [F3])),
                 ("", "F2=edit F6=properties"))
    # Non-vacuous: that route lands on the Position chooser and not on the form
    # it was opened from, so the blank row above is a picker's row.
    checks.check("and the Position chooser is the list it says it is",
                 [(r in "".join(panel(POSPICK)))
                  for r in ("Right of current column", "Left of current column")],
                 [True, True])

    # Props named F6 in five of the six states that showed it.  None of
    # `handle_item_props`, `handle_catmgr_props` or `handle_vmgr_props` binds
    # it -- two F-keys apiece, F2 and F3 -- and a Props key inside a properties
    # dialog named the box the reader already had open.  It stays in the three
    # pickers, which do bind it and say so in tables of their own.
    checks.check("no properties dialog offers a Props key now",
                 [("Props" in cbar(keys)) for keys in
                  (["j", F6], [F9, F6], [F8, F6])],
                 [False] * 3)
    # The pickers do bind it, and keep it: the quick-add picker, and the
    # sub-picker F3 opens over a standard column.  Over a *date* column F3 is
    # the calendar instead, which is why this route takes the first category
    # rather than ADDCOL's second -- Entry, When and Done are all date ones.
    checks.check("and the pickers that do bind F6 still name it",
                 [("F6=properties" in cbar(keys)) for keys in
                  ([alt("l")], [alt("l"), ENTER, "l", F3])],
                 [True, True])
    # The Assignment Profile had the same phantom: `handle_assign_profile` is
    # F2, F3, F7 and F8, with no F6 among them, and its InclCat went earlier
    # for the same reason.  F2 is what is left there, and F2 is bound.
    checks.check("nor does the Assignment Profile offer one",
                 ("F6=" in cbar(["j", F3]), "F2=edit" in cbar(["j", F3])),
                 (False, True))
    # Non-vacuous: the labels that stayed are the keys that work.  F2 opens the
    # item's text for editing and F3 its category picker, both from inside the
    # box that still names them.
    checks.check("Edit and Choices still do what they say in Item Properties",
                 (panel_row(panel(["j", F6, F2]), "Item text") != ""
                  or "I01" in "".join(panel(["j", F6, F2])),
                  "Assign" in "".join(panel(["j", F6, F3]))
                  or "Entry" in "".join(panel(["j", F6, F3]))),
                 (True, True))

    # ── Alt opens the bar over a dialog ─────────────────────────────────────
    # The bar is drawn across the top of all three screens and stays drawn with
    # a box over them, so a chord that worked on the bare screens and did
    # nothing in any dialog was the bar claiming to be somewhere it was not.
    # The dialogs are also where every F-key beeswax still names lives, and a
    # key cannot be named by a menu that will not open beside it.
    IP = ["j", F6]      # Item Properties, over the View screen

    checks.check("a menu opens from inside a dialog",
                 panel_row(panel(IP + [alt("e")]), "Choices"), "Choices F3")
    # With the dialog still standing.  This broke first and worst:
    # `open_menu_at` set Mode and CatMode back to Normal, commented as
    # cancelling an in-progress edit, which no caller could reach -- each one a
    # handler the dispatcher enters only with both already Normal.  Reached
    # from a dialog, those two lines tore the dialog down.
    checks.check("and the dialog it was opened over is still there",
                 "Item Properties" in "".join(panel(IP + [alt("e")])), True)
    checks.check("Esc shuts the panel and leaves the dialog",
                 ("Item Properties" in "".join(panel(IP + [alt("e"), ESC])),
                  panel_row(panel(IP + [alt("e"), ESC]), "Choices")),
                 (True, ""))

    # Over the box, not under it.  `render_panels` ran before every dialog,
    # which was safe while the two could not be up together.  Squeezed to
    # twenty rows the Edit panel and this dialog want the same lines, and the
    # witness is the count of box borders on those lines: one, the right-hand
    # one, the left having been painted over.  Drawn underneath, the panel
    # would lose its own right border instead and each line would carry two.
    zt = path("zorder.bwx")
    fixtures.sections(zt, 2, 3)
    zrows = screen(app.run(zt, IP + [alt("e")], keep=True, save=False,
                           cols=96, rows=20)).split("\n")
    overlap = [r.count("\u2551") for r in zrows
               if "\u2502" in r and "\u2551" in r]
    checks.check("the panel is drawn over the box, not under it",
                 (len(overlap) > 0, set(overlap)), (True, {1}))

    # What can be chosen from up there was almost nothing, and for one reason:
    # every entry under the bar acted on the view behind the box, and the box is
    # what the reader is looking at.  Three held, being the three that already
    # worked from inside a dialog before a menu would open there -- Ctrl+S and
    # Ctrl+Q are handled above every dialog in the chain, and About is a
    # statement any key dismisses with the dialog still underneath.
    #
    # Five, now that Item Properties answers for its own F2 and F3.  `e` and `c`
    # are the fifth and sixth letters of this panel, and they are live here
    # because the cursor is on the item's text, where both keys are bound; the
    # section above walks every row and watches Edit come and go with the field.
    # The other eight stay dim, and the three menus below stay dim end to end.
    checks.check("the Edit menu is dim over a dialog but for its own two verbs",
                 unchanged_by(IP + [alt("e")], "urdpecnmfi"),
                 [True] * 4 + [False, False] + [True] * 4)
    checks.check("and the Item, View and Category menus with it",
                 (unchanged_by(IP + [alt("i")], "odxr"),
                  unchanged_by(IP + [alt("v")], "miad"),
                  unchanged_by(IP + [alt("c")], "mpad")),
                 ([True] * 4, [True] * 4, [True] * 4))
    # Save is live, and it is the one that would be missed: a dialog is exactly
    # where a reader notices the file wants saving.
    checks.check("File > Save still reaches through",
                 panel_row(panel(IP + [alt("f"), "s"]), "Save"), "")
    checks.check("and Help > About, dismissed back to the dialog",
                 ("beeswax" in "".join(panel(IP + [alt("p"), "a"])),
                  "Item Properties" in "".join(panel(IP + [alt("p"), "a", ESC]))),
                 (True, True))
    # Non-vacuous the other way: a dimmed entry chosen is an entry that does
    # nothing, not one that acts on what is behind the box.  Delete would take
    # the item this dialog is describing.
    checks.check("a dimmed Delete leaves the item alone",
                 "I01" in "".join(panel(IP + [alt("e"), "d"])), True)

    # The bare screens keep their own Alt behaviour, which is not this one:
    # there `open_menu_at`'s answer is used, so a letter naming no menu falls
    # through to the quick adds.  Alt+h has its own check beside the column
    # adds; this is the gate that keeps the two apart.
    checks.check("a dialog-less screen still falls through to the quick adds",
                 bars([alt("h")])[0].startswith(TOP), True)

    # ── The sort and filter sub-dialogs, by field and by row ────────────────
    # Nine handlers audited against the chain.  The sort dialog came out clean
    # -- F3 is bound on all twelve SortFields, both twins, with no fallthrough
    # -- and so did the sort pickers, which bind no F-key and were blank
    # already.  Four things did not.
    SP   = ["k", F6]                     # Section Properties, over a head
    VP   = [F8, F6]                      # View Properties, over the manager
    SFIL = SP + [TAB, TAB, F3]           # ... its Filter field, picker open
    VFIL = VP + [TAB] * 11 + [F3]
    BLANK = ""

    # A silent key, the first found: handle_sec_filter_picker binds F3 to the
    # date filter and the row was blank, commented "self-describing".  Named
    # now -- but only where it does something, sec_filter_date_open returning
    # early unless the highlighted category is a Date one.  Row 0 is MAIN;
    # Entry, When and Done are the three date categories under it.
    checks.check("the filter picker names F3 on a date row and nowhere else",
                 (cbar(SFIL), cbar(SFIL + [DOWN]), cbar(SFIL + [DOWN] * 4)),
                 (BLANK, "F3=choices", BLANK))
    # Non-vacuous: the dialog opens from the row that names it and not from
    # the row that does not.
    checks.check("and F3 opens the date filter from exactly that row",
                 ("Date Filter" in "".join(panel(SFIL + [DOWN, F3])),
                  "Date Filter" in "".join(panel(SFIL + [F3]))),
                 (True, False))
    # The View twin of that same dialog had no arm in the chain at all and
    # fell through to the properties row -- Edit, Choices and Default, over a
    # picker that binds none of the three.
    checks.check("the View filter picker answers the same way",
                 (cbar(VFIL), cbar(VFIL + [DOWN])),
                 (BLANK, "F3=choices"))

    # The statistics popup is the date filter's help popup in every respect --
    # handle_vmgr_props shuts it on any key -- and had no arm either.
    STATS = VP + [TAB] * 12 + [F3]
    checks.check("the statistics popup says nothing, as the help popup does",
                 cbar(STATS), BLANK)
    checks.check("and it is that popup, which any key shuts",
                 ("View Statistics" in "".join(panel(STATS)),
                  "View Statistics" in "".join(panel(STATS + ["z"]))),
                 (True, False))

    # Help and Calendar are both Start/End only.  Neither handler gates them:
    # F1 and F3 are bound for every field and the methods refuse, cal_open
    # returning at "no date to pick on the Show or Items-should-be rows" and
    # help_open writing `help` under the same two.  One guard, two cells, two
    # fields of four.
    DF = VFIL + [DOWN, F3]
    checks.check("the date filter names its two keys on Start and End alone",
                 (cbar(DF), cbar(DF + [TAB]),
                  cbar(DF + [TAB] * 2), cbar(DF + [TAB] * 3)),
                 (BLANK, "F1=help F3=calendar",
                  "F1=help F3=calendar", BLANK))
    checks.check("and F1 raises the help popup on Start, not on Show",
                 ("Start / End Date" in "".join(panel(DF + [TAB, F1])),
                  "Start / End Date" in "".join(panel(DF + [F1]))),
                 (True, False))

    # View Properties resolves by field now, the way Section Properties always
    # has.  F2 is bound on Name and nowhere else of fifteen, F3 on the six
    # fields that open something, and on the seven toggles and View protection
    # neither is -- where one table said both at once.  Space is what works
    # there and the bar has no cell for it.
    # Name and Sections lost their Default here for the same reason: a name and
    # a list of sections hold what the user put there.  The toggle keeps it and
    # View protection, which this file does not store, never had one.
    checks.check("View Properties answers by field, as its twin does",
                 (cbar(VP), cbar(VP + [TAB]), cbar(VP + [TAB] * 5),
                  cbar(VP + [TAB] * 13)),
                 ("F2=edit", "F3=choices", "F8=default", ""))
    # Non-vacuous: F2 opens the name for typing on the field that names it,
    # and does nothing on a toggle, where the bar no longer claims it does.
    def vname(keys):
        for r in panel(keys):
            if "View name:" in r: return " ".join(r.split())
        return ""
    checks.check("and F2 edits the name only where the bar says it does",
                 (vname(VP + [F2, "Z"]), vname(VP + [TAB] * 5 + [F2, "Z"])),
                 ("\u2551 View name: ZInitial View \u2551",
                  "\u2551 View name: Initial View \u2551"))

    # ── F8 (DEFAULT), restoring the highlighted setting ─────────────────────
    # Agenda's dialog-box page: "F8 (DEFAULT) Restore the highlighted setting
    # to its default value", with ALT-F8 (DFLTALL) for the whole box.  The key
    # is scoped to one setting, so the cell is computed from the active field
    # rather than written into a table -- five dialogs would otherwise need a
    # row per class of field, and a row can disagree with a binding.
    CP     = [alt("l"), "j", ENTER, "l", F6]     # Column Properties, date column
    AF     = [alt("v")] + [DOWN] * 3 + [ENTER, DOWN, ENTER]   # Column Add form
    CatP   = [F9, F6]                            # Category Properties
    EDITED = "F2=edit F3=choices"

    # View Properties: the seven toggles and the section sorting have defaults,
    # the name and the lists do not, and View protection this file never stores.
    checks.check("Default follows the field in View Properties",
                 (cbar(VP), cbar(VP + [TAB]), cbar(VP + [TAB] * 3),
                  cbar(VP + [TAB] * 4), cbar(VP + [TAB] * 13)),
                 ("F2=edit",
                  "F3=choices",
                  "F3=choices F8=default",
                  "F8=default",
                  BLANK))
    # Non-vacuous, both ways: F8 puts a flipped toggle back, and does nothing
    # on the name, where the bar does not offer it.
    def vrow(keys, label):
        for r in panel(keys):
            if label in r: return " ".join(r.split("\u2551")[1].split())
        return ""
    checks.check("and F8 restores the setting the cursor is on",
                 (vrow(VP + [TAB] * 4, "Hide empty"),
                  vrow(VP + [TAB] * 4 + [" "], "Hide empty"),
                  vrow(VP + [TAB] * 4 + [" ", F8], "Hide empty")),
                 ("Hide empty sections: No", "Hide empty sections: Yes",
                  "Hide empty sections: No"))
    checks.check("while F8 on the name leaves it alone",
                 vrow(VP + [F2, "Z", F8], "View name:"), "View name: ZInitial View")

    # Column Properties: the head is a category name and has no default; width,
    # format and the seven date settings have one apiece.  The head takes j and
    # k as text, so the fields are walked with the arrow here.  The head's row
    # is not blank any more -- it names the Choices that picks the category --
    # but it still names no Default, which is what this check is about.
    checks.check("Column Properties offers it on every setting but the head",
                 (cbar(CP), cbar(CP + [DOWN]), cbar(CP + [DOWN] * 4)),
                 ("F2=edit F3=choices",
                  "F2=edit F8=default", "F8=default"))
    def crow(keys, label):
        for r in panel(keys):
            if label in r: return " ".join(r.split("\u2551")[1].split())
        return ""
    # Non-vacuous on two settings of different kinds: a number typed into a
    # text buffer and a fixed option stepped with Space.  Five Downs to reach
    # Clock, not four: `Link with other sections` sits between Width and the
    # date block.
    # Width shares its row with Link now, so the row is cut at the second
    # setting: this check is about the first one.
    def wrow(keys):
        return crow(keys, "Width:").split("Link with other sections:")[0].strip()

    checks.check("and restores a width and a clock alike",
                 (wrow(CP + [DOWN, F2, "3", "0"]),
                  wrow(CP + [DOWN, F2, "3", "0", F8]),
                  "24 hr" in "".join(panel(CP + [DOWN] * 5 + [" "])),
                  "24 hr" in "".join(panel(CP + [DOWN] * 5 + [" ", F8]))),
                 ("Width: 3012", "Width: 12", True, False))

    # The Add form: F3 on the head and the position, F8 on the width and the
    # position, so all three of its fields answer differently.
    checks.check("the Add form answers three ways across three fields",
                 (cbar(AF), cbar(AF + [DOWN]), cbar(AF + [DOWN] * 2)),
                 ("F3=choices",
                  "F8=default",
                  "F3=choices F8=default"))

    # Category Properties named Edit and Choices on all eight of its fields and
    # binds them on one: cat_props_open_editor is a single `if` on the Note
    # field.  Default lands on the three match settings.
    #
    # Choices is still the Note field's alone -- nothing else there has a list.
    # Edit is now named on the typed settings too, where it opens the text; the
    # Name field is the first of them, and Note file, which takes no text at
    # all, still names neither.
    EDIT_ONLY = "F2=edit"
    # Choices used to be named on the Note row, where F3 opened the very editor
    # F2 opens -- a key named Choices with nothing to choose.  Nothing in this
    # box offers a list, so the bar names Choices nowhere in it now.
    checks.check("Edit alone on the Note field, and on the typed ones",
                 (cbar(CatP), cbar(CatP + [TAB] * 3), cbar(CatP + [TAB] * 4)),
                 (EDIT_ONLY, EDIT_ONLY, BLANK))
    checks.check("and offers Default on the three match settings",
                 (cbar(CatP + [TAB] * 5), cbar(CatP + [TAB] * 6),
                  cbar(CatP + [TAB] * 7)),
                 ("F8=default",) * 3)

    # The second dialog to answer for its own F2 and F3 from the menu, and the
    # one that proves the mechanism generalised: `edit_field_available` and
    # `choices_field_available` dispatch on which box is open, so an arm per
    # dialog is all a dialog needs to join in.  Two tables and the function that
    # chose between them went when these cells became computed -- the bar
    # checks above are the ones that say the output did not move with them.
    #
    # Choosing Edit on the Note field runs $EDITOR, so this goes through the
    # stub the note checks use.  On every other field the entry does not answer
    # and the panel is still open on the letter, Ctrl+Z being the Undo row.
    def catp_menu(keys):
        return "Ctrl+Z" in noted_by_menu(keys)

    checks.check("the menu's two verbs follow that same Note field",
                 ([catp_menu(CatP + [alt("e"), ch]) for ch in "ec"],
                  [catp_menu(CatP + [TAB] * 3 + [alt("e"), ch]) for ch in "ec"],
                  [catp_menu(CatP + [TAB] * 4 + [alt("e"), ch]) for ch in "ec"]),
                 # True means the panel stayed open, so the entry was dim.  Edit
                 # answers on the Name and the Note; Choices answers on neither,
                 # having been the Note's duplicate of Edit.
                 ([False, True], [False, True], [True, True]))

    # ── SPACE opens the box behind an ellipsis ──────────────────────────────
    # Agenda gives an ellipsis setting Space the way it gives a list setting F3:
    # "If the setting displays an ellipsis, press the Spacebar to display a
    # secondary box."  Both Note rows drew the ellipsis and had no Space; what
    # they had was F3, opening the same external editor F2 opens.
    IPN  = ["j", F6, DOWN]                                    # Item Props, Note
    CATN = CatP + [TAB] * 3                                   # Cat Props, Note
    checks.check("SPACE opens the note, in both boxes that hold one",
                 ([("Rang twice." in noted_by_menu(IPN + [k])) for k in (" ", F2, F3)],
                  [("Rang twice." in noted_by_menu(CATN + [k])) for k in (" ", F2, F3)]),
                 # F2 still opens it and F3 no longer does, in both.
                 ([True, True, False], [True, True, False]))
    # Item Properties keeps Choices where it means something: on every row but
    # the Note, F3 opens the Assignment Profile, which is a real list.
    checks.check("and Choices stays where a list really opens",
                 (cbar(["j", F6]), cbar(["j", F6, DOWN])),
                 ("F2=edit F3=choices", EDIT_ONLY))

    # ── SPACE opens whatever F3 opens ───────────────────────────────────────
    # A head's choices are a whole category tree, and stepping one at a time
    # through it is no use to anybody, so Space opens the picker rather than
    # cycling.  That is not a new rule: both Add forms already read Space this
    # way, `col_form_space` opening the category tree on a Head and cycling
    # Position otherwise, so the Properties boxes follow the precedent that was
    # already in the file.
    COLP6 = [alt("l"), "j", ENTER, "l", F6]      # a column, then its Properties
    SECP6 = ["k", F6]                            # Section Properties
    def opens6(keys, text, name="sp6.bwx"):
        return text in "".join(panel(keys, cols=100, name=name))

    checks.check("SPACE opens a head's picker, the same as F3",
                 ([opens6(COLP6 + [k], "Select category") for k in (F3, " ")],
                  [opens6(SECP6 + [k], "Select category") for k in (F3, " ")]),
                 ([True, True], [True, True]))
    # The filter had F3 and no Space -- the one list-shaped gap the phase-3
    # survey turned up, in both boxes that carry the setting.
    checks.check("and opens the filter picker, which had F3 alone",
                 [opens6(SECP6 + [DOWN, DOWN, k], "\u2500 Filter \u2500")
                  for k in (F3, " ")],
                 [True, True])
    # The password setting draws "..." and opens a secondary box, so Space is
    # its key.  F3 opened it too, naming Choices over a setting with no list --
    # the same duplicate the two Note rows carried.
    FILEP6 = [alt("f"), "i", DOWN]
    checks.check("the file password answers SPACE and F2, and F3 no longer",
                 [opens6(FILEP6 + [k], " Set File Password ") for k in (" ", F2, F3)],
                 [True, True, False])

    # ── HOME and END: the first and last setting ────────────────────────────
    # Every picker answered these already; the settings boxes did not.  An open
    # text field never sees them -- `line_edit` takes Home and End first and
    # moves the caret -- so they only ever run on a closed setting.
    #
    # The bar cannot name which setting the cursor is on (several share a
    # signature), so prove the ends by their wrap instead: END then TAB has to
    # land where HOME lands, and HOME then BackTab where END lands.
    def bar7(keys, name="b7.bwx"):
        return cbar(keys, name=name)

    for label, base in (("Column Properties",   COLP6),
                        ("Category Properties", CatP),
                        ("Section Properties",  SECP6)):
        first, last = bar7(base), bar7(base + [END])
        checks.check("HOME and END reach the ends of %s" % label,
                     (bar7(base + [HOME]), bar7(base + [END, TAB]),
                      bar7(base + [HOME, BACKTAB])),
                     (first, first, last))

    # The real test of END is a box that hides settings: a Date category draws
    # five of its eight, and the three it drops are the ones that own Default.
    # END landing on a blank bar is END having skipped them rather than walked
    # onto one, and TAB from there still wraps to the first.
    DATEP7 = [F9, "k", "k", "k", F6]        # Entry, When and Done are Date
    checks.check("END skips the settings a Date category does not draw",
                 ("Default" in bar7(DATEP7 + [END]),
                  bar7(DATEP7 + [END, TAB]) == bar7(DATEP7)),
                 (False, True))

    # Note file is inert, in both boxes that have one.  Agenda's own Item and
    # Category Properties carry it as a typed setting -- "the source of this
    # item's note", read when the note is displayed and written when it is
    # edited -- so the field is right and its editor comes back with the rest
    # of the typed settings.  What was wrong was having the editor on the
    # category's copy alone while the item's identical row had none.
    #
    # Inert has to mean untouched, not blanked: a file can already carry one,
    # this dialog writes the whole category back on ENTER, and a buffer that
    # quietly emptied would take the value with it.
    def seeded_note_file(keys):
        src = path("nfseed.bwx")
        fixtures.sections(src, 2, 3)
        data = read_save(src)

        def walk(cats, out):
            for c in cats:
                out.append(c)
                walk(c.get("children", []), out)
            return out

        for cat in walk(data["categories"], []):
            cat["note_file"] = "c:\\info\\%s.txt" % cat["name"].split()[0].lower()
        target = path("nfile.bwx")
        write_save(target, data)
        app.run(target, keys, keep=True)
        got = {c["name"]: c["note_file"] for c in walk(read_save(target)["categories"], [])}
        return got["Initial Section"]

    KEPT = "c:\\info\\initial.txt"
    # Tab 4 is the Note file row.  Typing, backspace and delete all used to
    # reach the buffer behind it; none of them reaches anything now.
    checks.check("typing on the Note file row changes nothing",
                 (seeded_note_file([F9, F6, ENTER]),
                  seeded_note_file([F9, F6] + [TAB] * 4 + list("XYZ") + [ENTER]),
                  seeded_note_file([F9, F6] + [TAB] * 4 + ["\x7f", DEL] + [ENTER]),
                  seeded_note_file([F9, F6] + [TAB] * 4 + list("XYZ") + [ESC])),
                 (KEPT, KEPT, KEPT, KEPT))
    # And the row still shows what it holds -- inert is not hidden.
    nf_rows = panel([F9, F6] + [TAB] * 4, name="nfshow.bwx")
    checks.check("and the row still draws the value it holds",
                 any("Note file:" in r for r in nf_rows), True)

    # A sub-layer of the dialog bars the key as well as the field.  The
    # section-sort picker opens from the SectionSorting field and leaves
    # `active_field` pointing at it, so a predicate that asked the field alone
    # would name F8 over a picker that does not bind it.
    SECSORT = VP + [TAB] * 3 + [F3]
    checks.check("a picker over the dialog does not inherit its Default",
                 (cbar(VP + [TAB] * 3), cbar(SECSORT)),
                 ("F3=choices F8=default", BLANK))
    checks.check("and that picker is really open",
                 len([r for r in panel(SECSORT) if "\u2502" in r]) > 0, True)

    # Space on a Yes/No setting, which is what Agenda's dialog-box page gives it
    # and what MODKEYS has claimed for beeswax's Space all along.  These three
    # settings were the dialog that did not do it: the state carried them, the
    # box drew them and cat_props_confirm wrote them back, with no key in
    # between that could move one -- so F8 restored a value that could not have
    # been changed, and the check above could not be made non-vacuous.
    def crow2(keys, label):
        for r in panel(keys):
            if label in r: return " ".join(r.split("\u2551")[1].split())
        return ""
    checks.check("Space moves a match setting and F8 puts it back",
                 (crow2(CatP + [TAB] * 6, "Match cat name"),
                  crow2(CatP + [TAB] * 6 + [" "], "Match cat name"),
                  crow2(CatP + [TAB] * 6 + [" ", F8], "Match cat name")),
                 ("Parent is MAIN Match cat name: Yes",
                  "Parent is MAIN Match cat name: No",
                  "Parent is MAIN Match cat name: Yes"))
    # All three, and in both directions: Exclusive children defaults to No
    # where the two match settings default to Yes, so a toggle that moved the
    # wrong field would show up here.
    checks.check("and the other two with it",
                 ("Exclusive children: Yes" in "".join(panel(CatP + [TAB] * 5 + [" "])),
                  "Exclusive children: No" in "".join(panel(CatP + [TAB] * 5 + [" ", F8])),
                  "Match short name: No" in "".join(panel(CatP + [TAB] * 7 + [" "]))),
                 (True, True, True))

    # Agenda marks each of the three "(Only if Type set to Standard)" and draws
    # none of them otherwise: matching item text against a name means nothing
    # for a category whose values are dates.  Entry, When and Done are the date
    # categories, and the cursor opens on Initial Section below them.
    DATEP = [F9, "k", "k", "k", F6]
    checks.check("a Date category is not offered the three at all",
                 [(t in "".join(panel(DATEP))) for t in
                  ("Type: Date", "Match cat name", "Match short name",
                   "Exclusive children")],
                 [True, False, False, False])
    # The column the right-hand labels sit in does not move with them.
    checks.check("and the labels beside them keep their column",
                 [(t in "".join(panel(DATEP))) for t in
                  ("Assignment conditions:", "Assignment actions:")],
                 [True, True])
    # The tab order skips what is not drawn, so the cursor cannot land on an
    # invisible field: five fields there, and Note file wraps round to Name.
    # The bar cannot tell these rows apart any more -- every one of them names
    # Edit alone, now that Choices is gone from the box -- so ask the rows what
    # they are instead: F2 on the Note hands the file to $EDITOR, while on a
    # typed setting it opens the text in place and no editor runs.
    checks.check("the tab order skips them, forward and back",
                 ("Rang twice." in noted_by_menu(DATEP + [TAB] * 3 + [F2]),
                  "Rang twice." in noted_by_menu(DATEP + [TAB] * 5 + [F2]),
                  "Rang twice." in noted_by_menu(DATEP + [UP, UP] + [F2])),
                 # Five fields, so TAB*5 wraps round to Name, a typed setting.
                 (True, False, True))
    # And F8 is never named on a field the dialog does not draw.
    checks.check("nor is Default offered anywhere in that box",
                 ["Default" in cbar(DATEP + [TAB] * k) for k in range(0, 5)],
                 [False] * 5)

    # Item Properties holds an item's own text, note, dates and assignments --
    # data, not settings -- so there is nothing for F8 to restore and the label
    # has gone from the one bar that is not a settings box.
    checks.check("Item Properties keeps its two keys and offers no Default",
                 (cbar(["j", F6]), "F8=" in cbar(["j", F6])),
                 (EDITED, False))

    # ── Help > About beeswax ────────────────────────────────────────────────
    # The box says what beeswax is, where it lives and which version this is.
    # The version is the line a reader comes here to copy into a bug report, so
    # it is checked against the crate's own, not against a literal.
    about = "".join(panel([alt("p"), ENTER]))
    checks.check("About beeswax says what it is and where it lives",
                 ("About beeswax" in about,
                  "https://waxandwane.org/beeswax/" in about,
                  "https://github.com/rpmohn/beeswax" in about),
                 (True, True, True))
    checks.check("and carries the version at the foot of the box",
                 ("Version " + VERSION) in about, True)
    checks.check("any key dismisses it",
                 "About beeswax" in "".join(panel([alt("p"), ENTER, "z"])), False)
    checks.check("the Category Manager reaches the same box",
                 "About beeswax" in "".join(panel([F9, alt("p"), ENTER])), True)
    # Properties answers to its i wherever it appears on a bar, which is the
    # letter File > Properties had to take and the rest now match.  Two of
    # the five held the P: View > Column, which is the pair below, and
    # Category, which is dim and unimplemented and so cannot be reached by any
    # key at all -- a unit test in src/menu.rs is what holds that one.
    checks.check("View > Properties answers to its i",
                 ("View Properties" in "".join(panel([alt("v"), "i"])),
                  "View Properties" in "".join(panel([alt("v"), "p"]))),
                 (True, False))
    # Told by a setting only the properties box has: the quick-added column is
    # a Date one, and p leaves the panel open over a view that has none.
    COLI = [alt("l"), "j", ENTER, "l", alt("v"), "c"]
    checks.check("and so does the Properties under View > Column",
                 ("Date separator" in "".join(panel(COLI + ["i"])),
                  "Date separator" in "".join(panel(COLI + ["p"]))),
                 (True, False))
    # Help is opened by its p because Alt+h adds a column, and open_menu_at is
    # tried before the quick adds.  Naming it Help took the chord away and
    # nothing said so; a unit test in src/menu.rs holds the bars to it now, and
    # this pair is the behaviour that test protects.  It held the e for two
    # commits and gave it up to the Edit menu, p having come free when Print
    # moved into File.
    checks.check("Alt+h still adds a column rather than opening Help",
                 ("Add Column Left" in "".join(panel([alt("h")])),
                  "About beeswax" in "".join(panel([alt("h")]))),
                 (True, False))

    # Each screen's own bottom line.  The Category Manager's movement keys are
    # Ctrl+Arrow, which an F-key bar has no room to mention.
    cat_top, cat_status = bars([F9])
    # One bar on every screen now, down to the byte: the Category Manager used
    # to carry five menus of its own -- File, Edit, Category, Return, Help --
    # and a bar that changes shape underneath you is one you have to read again.
    # What differs between screens is which entries are live, not which menus
    # exist, and the status line, which is each screen's own.
    checks.check("the Category Manager wears the same bar, with its own status",
                 (cat_top.startswith(" File  Edit  Item  Category  View  Tools  Help"),
                  cat_top == bars([])[0],
                  "Category Manager" in cat_status,
                  "^\u2190Prm" in cat_status),
                 (True, True, True, True))

    # Three things borrow the status line while they are up.
    checks.check("the search prompt borrows the line", bars(["/", "ta"])[1], " /: ta")
    checks.check("and so does the Item Properties field note",
                 bars([F6])[1], " Press F2 to edit the item text.")
    # The View Manager is a popup, so its movement keys go on its own frame.
    target = path("bars.bwx")
    fixtures.sections(target, 2, 3)
    checks.check("the View Manager carries its own movement keys",
                 "^\u2191/^\u2193 move" in screen(app.run(target, [F8], keep=True,
                                                   save=False)),
                 True)

    # ── Printing ──────────────────────────────────────────────────────────
    # Print > Final writes a plain text file: one run of lines, no margins and
    # no page breaks, wrapped at the Line width setting.  These read the file
    # rather than the screen, because the file is the thing being checked.
    # ── A box names its own keys on its own border ──────────────────────────
    # The F-key bar is going: it sits at the far side of the screen from the
    # box it describes, has six characters a cell to say anything in, and says
    # the same thing whether a box is open or not.  Each border reads from
    # `fkeys::labels_for`, the very answer the bar draws, so the two cannot
    # come to disagree -- and when the bar goes, nothing has to be re-derived.
    checks.section("A box names the keys it answers to on its own border")

    # Field by field, because the keys belong to the field and not to the box:
    # the head answers to F2 and F3 both, and Filter to F3 alone.
    checks.check("Section Properties names F2 and F3, by field",
                 (footer(["k", F6]), footer(["k", F6, DOWN, DOWN])),
                 ("F2=edit F3=choices \u00b7 ENTER when done, ESC to cancel",
                  "F3=choices \u00b7 ENTER when done, ESC to cancel"))
    # Print's F2 has been bound since the box was written and was named in
    # neither place: `edit_field_available` had no arm for it, so the bar sat
    # dim and the border read the same silence off it.
    checks.check("Print names the F2 that was always bound there",
                 (footer([alt("f"), "p"] + ["j"] * 4),
                  footer([alt("f"), "p"] + ["j"] * 4 + [F2])),
                 ("F2=edit \u00b7 ENTER to print, ESC to cancel",
                  "ENTER to print, ESC to cancel"))
    # Forty-four columns wide, which does not hold the keys and the way out
    # together.  The way out goes: a reader has already met ENTER and ESC,
    # where `F2=edit` is what the border exists to say.  Clipping is what
    # happened before, and it took `F2=edit` off the front.
    checks.check("a border too narrow for both keeps the keys",
                 (footer([alt("l")]), footer([alt("l"), "/"])),
                 ("F2=edit F6=properties", "F7=previous F8=next"))
    # The calendar is narrower still at twenty-four, and the same call serves
    # two of them: the column calendar has F6 behind it, the date filter's has
    # no F-key at all and spends the room on the way out instead.
    #
    # The second is read as "no F-key anywhere" rather than by its text.  That
    # calendar is drawn over two boxes and its border shares a screen row with
    # theirs, so which fragment a scrape calls "the footer" is a matter of
    # where the punched-through corners fall -- `ENT| |cel` is the date
    # filter's border with the calendar through the middle of it.  What the
    # check is really after survives that: the box binds nothing.
    checks.check("and the calendar, narrower still, says what it has",
                 (footer([alt("l"), "j", ENTER, "l", F3]),
                  [f for f in footers([F6, DOWN, DOWN, F3, DOWN, DOWN, F3,
                                       DOWN, F3],
                                      fixture=False, name="dfcal.bwx")
                   if re.search(r"F\d+=", f)]),
                 ("F6=set time", []))
    # `labels_for` answers for whichever box is innermost -- its chain tests
    # the deepest state first -- so a box underneath that asked unguarded
    # named the keys of the box on top of it.  Section Properties sat under
    # the Date Filter saying F1=help and F3=calendar, which do nothing in it.
    checks.check("a box under another does not name the keys of the box on top",
                 footers([F6, DOWN, DOWN, F3, DOWN, DOWN, F3, DOWN],
                         fixture=False, name="dfnest.bwx"),
                 ["F1=help F3=calendar \u00b7 ENTER to accept, ESC to cancel",
                  "ENTER when done, ESC to cancel"])
    # Every box that can have another drawn over it, swept at once: with the
    # guard in place exactly one border names keys in each of these, and the
    # count is taken per corner rather than per row because the fault this
    # catches put two borders on one row.  The Column Add form failed it --
    # `ColMode::Choices` keeps the form drawn underneath, and unguarded it
    # named the picker's own F2 and F6 along its own bottom edge.
    def two_boxes_naming(keys, fixture=True, name="nest.bwx"):
        target = path(name)
        if fixture:
            fixtures.sections(target, 2, 3)
        scr = screen(app.run(target, keys, keep=True, save=False, cols=100))
        bad = []
        for r in scr.split("\n"):
            named = [g for g in re.split(r"[\u2514\u255a]", r)[1:]
                     if re.search(r"F\d+=", re.split(r"[\u2518\u255d]", g)[0])]
            if len(named) > 1:
                bad.append(" ".join(r.split()))
        return bad

    ADDF = [alt("v")] + [DOWN] * 3 + [ENTER, DOWN, ENTER]
    CPROPS = [alt("l"), "j", ENTER, "l", F6]
    checks.check("one box names keys, however they are stacked",
                 [two_boxes_naming(k, **kw) for k, kw in
                  ((ADDF + [F3], {}), (ADDF + [DOWN, DOWN, F3], {}),
                   (CPROPS + [F3], {}), (["j", F6, F3], {}),
                   (["j", F6, F3, "/"], {}), (["k", F6, DOWN, F3], {}),
                   ([F8, F6, TAB, TAB, F3], {}),
                   ([F6, DOWN, DOWN, F3, DOWN, DOWN, F3, DOWN, F3],
                    {"fixture": False, "name": "nestdf.bwx"}))],
                 [[]] * 8)

    # And one layer deeper: the F1 popup covers the filter, which stops naming
    # F1 and F3 in its turn.  Any F-key, not those two -- this is what stands
    # in for the check on the bar's ten cells being blank here once the bar is
    # gone, and that one would have caught a stale label of any kind where a
    # match on two named keys would let F6 or F8 through.  The offenders are
    # the value, so a failure says which border kept a key.
    checks.check("however deep the boxes go",
                 [f for f in footers([F6, DOWN, DOWN, F3, DOWN, DOWN, F3, DOWN, F1],
                                     fixture=False, name="dfhelp2.bwx")
                  if re.search(r"F\d+=", f)],
                 [])

    checks.section("Printing writes what the view shows")

    PRINT_MENU = [alt("f"), "p"]   # File > Print

    def printed(keys, note=None, name="print.bwx"):
        """Run File > Print... with `keys` in the box; return the file's lines.

        save=False because the box is the last thing up and a save would
        confirm nothing; the print itself is what writes to disk.
        """
        target = path(name)
        fixtures.sections(target, 2, 3)
        data = read_save(target)
        data["items"][0]["text"] = ("Call the plumber about the kitchen tap, "
                                    "which has been dripping since Tuesday")
        if note:
            data["items"][0]["note"] = note
        write_save(target, data)
        out = target[:-4] + ".prt"
        if os.path.exists(out):
            os.remove(out)
        app.run(target, PRINT_MENU + keys, keep=True, save=False)
        if not os.path.exists(out):
            return None
        with open(out) as fh:
            return fh.read().split("\n")

    NOTE = "Rang twice, no answer. Try the mobile on the card."

    checks.check("ENTER prints beside the .bwx file",
                 printed([ENTER]) is not None, True)
    checks.check("ESC prints nothing",
                 printed([ESC]), None)

    def heads(lines):
        """Section heads only: a head is indented one space, an item four."""
        return [l for l in lines if l.startswith(" ") and not l.startswith("  ")]

    lines = printed([ENTER])
    checks.check("the section heads are on the page",
                 heads(lines),
                 [" Initial Section", " Section2"])
    checks.check("and so is every item, in order",
                 [l for l in lines if l.startswith("    ")][:4],
                 ["    - Call the plumber about the kitchen tap, which has been",
                  "      dripping since Tuesday",
                  "    - I01",
                  "    - I02"])
    checks.check("nothing reaches past the page width",
                 max(len(l) for l in lines) <= 65, True)
    # A printed file is read by a printer or an editor that chose its own
    # codepage, so the page says what it has to say in ASCII.
    checks.check("and nothing on the page is outside ASCII",
                 max(ord(c) for l in printed([TAB, " ", ENTER], note=NOTE) + lines
                     for c in l) < 128, True)

    # TAB walks What -> Include -> Print to -> Line width -> File, so one TAB
    # then SPACE steps Include.
    noted = printed([TAB, " ", ENTER], note=NOTE)
    checks.check("Items & notes indents the note under its item",
                 [l for l in noted if "Rang twice" in l],
                 ["     Rang twice, no answer. Try the mobile on the card."] * 2)
    only = printed([TAB, " ", " ", ENTER], note=NOTE)
    checks.check("Notes only leaves the item text out",
                 ("Rang twice" in "\n".join(only), "plumber" in "\n".join(only)),
                 (True, False))

    # SPACE on the first field steps Print: View -> Section -> Current item.
    checks.check("Section prints one section",
                 heads(printed([" ", ENTER])),
                 [" Initial Section"])
    checks.check("and Current item prints the item alone",
                 [l for l in printed([" ", " ", ENTER]) if l.strip()],
                 ["    - Call the plumber about the kitchen tap, which has been",
                  "      dripping since Tuesday"])

    # ── Line width ────────────────────────────────────────────────────────
    # The one thing about the page's shape that is settable: how long a line
    # may be.  Each setting is checked against the file it produces rather than
    # against the box that set it, and the box's own readout against the box.
    checks.section("The Line width setting sets how wide the file is")

    def print_box(keys):
        target = path("pbox.bwx")
        fixtures.sections(target, 1, 1)
        return screen(app.run(target, PRINT_MENU + keys, keep=True, save=False,
                              fresh=True))

    def widest(lines):
        return max(len(l) for l in lines)

    def first_text(lines):
        """(blank lines above the first text, its indent)."""
        i = next(n for n, l in enumerate(lines) if l.strip())
        return i, len(lines[i]) - len(lines[i].lstrip(" "))

    WIDTH = [TAB] * 3   # What -> Include -> Print to -> Line width

    checks.check("the box says where lines wrap",
                 "Lines are wrapped at 65 characters." in print_box([]), True)
    checks.check("and follows the digits as they are typed",
                 "wrapped at 40 characters" in print_box(WIDTH + list("40")), True)
    # + and - step the setting, and a half-typed number is taken first, so 40
    # and then plus is 41 rather than 66.
    checks.check("+ and - step it",
                 ("wrapped at 41" in print_box(WIDTH + list("40") + ["+"]),
                  "wrapped at 39" in print_box(WIDTH + list("40") + ["-"])),
                 (True, True))
    checks.check("and a width below the floor is held at it",
                 "wrapped at 20 characters" in print_box(WIDTH + list("5")), True)

    checks.check("a narrower width wraps the text sooner",
                 widest(printed(WIDTH + list("40") + [ENTER])) <= 40, True)
    checks.check("and a wider one fits more on a line",
                 widest(printed(WIDTH + list("100") + [ENTER])) > 65, True)

    # Nothing is written for paper: no blank lines above the first line, no
    # indent on the left, and no form feed anywhere in the file.
    page = printed([ENTER])
    checks.check("the file starts at the first character",
                 first_text(page), (0, 1))
    checks.check("and nothing in it is a page break",
                 "\x0c" in "\n".join(page), False)

    # ── HTML ──────────────────────────────────────────────────────────────
    # The same document, written for a screen instead of paper: one file, no
    # script, nothing fetched from anywhere, and the real characters, because
    # an HTML file says what encoding it is in.
    def printed_html(keys, note=None, text=None):
        target = path("html.bwx")
        fixtures.sections(target, 1, 2)
        data = read_save(target)
        data["items"][0]["text"] = text or "Call the plumber"
        if note:
            data["items"][0]["note"] = note
        write_save(target, data)
        out = target[:-4] + ".html"
        if os.path.exists(out):
            os.remove(out)
        # TAB TAB reaches Print to, SPACE switches it to HTML.  Anything after
        # that walks on from there: TAB x4 wraps round to Include.
        app.run(target, PRINT_MENU + [TAB, TAB, " "] + keys, keep=True, save=False)
        if not os.path.exists(out):
            return None
        with open(out) as fh:
            return fh.read()

    page = printed_html([ENTER])
    checks.check("the extension follows the destination",
                 page is not None, True)
    checks.check("the page stands on its own",
                 ("<script" in page, "http" in page), (False, False))
    checks.check("and the real characters survive in HTML",
                 "\u2022" in page, True)
    checks.check("what the user typed is escaped",
                 "&lt;tap &amp; sink&gt;" in printed_html([ENTER], text="<tap & sink>"),
                 True)

    # <details> is the whole of the folding: it opens on a phone the same way it
    # opens anywhere, and needs no script to do it.
    NOTED = printed_html([TAB] * 4 + [" ", ENTER], note="Rang twice.")
    checks.check("a note is folded away",
                 ("<details" in NOTED, "<details class=\"note\" open>" in NOTED),
                 (True, False))
    checks.check("and Notes only unfolds it",
                 "open>" in printed_html([TAB] * 4 + [" ", " ", ENTER], note="Rang twice."),
                 True)

    # The File field takes text, and a bare name belongs beside the .bwx file
    # rather than in whatever directory beeswax was started from.
    target = path("named.bwx")
    fixtures.sections(target, 1, 1)
    # What -> Include -> Print to -> Line width -> File.
    # F2 opens the File setting before it takes text, as everywhere else; the
    # first ENTER completes the name and the second leaves the box.
    app.run(target, PRINT_MENU + [TAB] * 4 + [F2] + list("out.txt") + [ENTER, ENTER],
            keep=True, save=False)
    checks.check("a typed File name is used, beside the .bwx",
                 os.path.exists(path("out.txt")), True)

    total = checks.passed + len(checks.failed)
    print("\n%d/%d passed" % (checks.passed, total))
    if checks.failed:
        print("failed: %s" % ", ".join(checks.failed))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())

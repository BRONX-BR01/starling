#!/usr/bin/env python3
"""Change notes agree with the hook declarations they name.

A note (`crates/sunrise-mod-vocab/changes/*.toml`, or `changes/history/*.toml` for an older merge) that names
`hook:<name>` and states a version of that hook in its `why` or `migrate` may not state a version the hook's
declaration (`#[hook(..., version = N)] fn <name>` in `crates/sunrise-mod-vocab/src/hooks/`) has not reached. A
version is stated where the text ties it to the hook, in any case: by the hook's name (`<name>` version 3,
`<name>` v3, `<name>` (bumped from version 2 to 3), bumps `<name>` to version 3, version 3 of `<name>`), or, in a
note naming one hook, by the hook itself (hook version 3, the version 3 hook, the hook moves from version 2 to 3,
rebuild against version 3). Any other version N (a protocol's, a schema's) is not the hook's. A narrative note
(`changes/*.md`, for an internals-only change or one whose ids are unchanged, per AGENTS.md) has no ids: each
declared hook it ties a version to by name is held to the same rule. A hook no declaration has any more (renamed
or removed by a later change, with its own note) is left out: its notes are history; the surface report checks
the ids a new note names. Declarations are read as the mod API generator reads them: doc comments and other
attributes may stand between `#[hook(...)]` and its `fn`, and comments and strings are not code.
`--list` prints every declared hook and its version instead, one `<name>\\t<version>` line each, from the
declarations alone: what a release lists, rather than versions written by hand in notes.
Usage: python3 tools/ci/check_change_note_versions.py [--root DIR] [--list]"""
import argparse
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HOOKS = Path("crates/sunrise-mod-vocab/src/hooks")
NOTES = Path("crates/sunrise-mod-vocab/changes")
IDENT = re.compile(r"[A-Za-z_][A-Za-z_0-9]*")
VERSION_ATTR = re.compile(r"(?<![\w.])version\s*=\s*(\d+)\b")


def code_only(text: str) -> str:
    """`text` with every comment, string, raw string and char literal blanked to spaces (newlines kept), so only
    Rust code is left at the same offsets: a `#[hook(` or a `version =` in a doc comment, a `#[notes = r#"..."#]`
    or a `target` string is not code."""
    out = list(text)
    i, n = 0, len(text)

    def blank(start: int, end: int) -> None:
        for k in range(start, min(end, n)):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            end = text.find("\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
        elif text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif (raw := re.match(r'b?r(#*)"', text[i:i + 300])) and not (i and (text[i - 1].isalnum() or text[i - 1] == "_")):
            close = '"' + raw[1]
            end = text.find(close, i + raw.end())
            end = n if end < 0 else end + len(close)
            blank(i, end)
            i = end
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            blank(i, j + 1)
            i = j + 1
        elif c == "'" and (char := re.match(r"'(?:\\.[^']*|[^\\'])'", text[i:i + 12])):
            blank(i, i + char.end())
            i += char.end()
        else:
            i += 1
    return "".join(out)


def closing(code: str, at: int, open_: str, close: str) -> int:
    """The offset just past the `close` that matches the `open_` at `at`."""
    depth = 0
    for k in range(at, len(code)):
        if code[k] == open_:
            depth += 1
        elif code[k] == close:
            depth -= 1
            if not depth:
                return k + 1
    raise ValueError(f"unclosed {open_!r} at offset {at}")


def declarations(text: str) -> list[tuple[str, int]]:
    """Each `#[hook(...)]` of a Rust source and the `fn` it declares, as `(name, version)` (1 when the attribute
    has no `version`), as the mod API generator reads them: other attributes (`#[notes = ...]`) and doc comments
    may stand between the attribute and the `fn`, and a `version = N` counts only as the attribute's own key."""
    code = code_only(text)
    found = []
    for start in (m.start() for m in re.finditer(r"#\s*\[\s*hook\s*\(", code)):
        attrs_end = closing(code, code.index("(", start), "(", ")")
        at = closing(code, code.index("[", start), "[", "]")
        while True:
            skip = re.match(r"\s*", code[at:]).end()
            at += skip
            if code.startswith("#", at):
                at = closing(code, code.index("[", at), "[", "]")
                continue
            break
        fn = re.match(r"(?:pub(?:\s*\([^)]*\))?\s+)?(?:unsafe\s+)?fn\s+(" + IDENT.pattern + ")", code[at:])
        if not fn:
            line = text.count("\n", 0, start) + 1
            raise ValueError(f"line {line}: a #[hook] attribute that no fn follows")
        version = VERSION_ATTR.search(code[start:attrs_end])
        found.append((fn[1], int(version[1]) if version else 1))
    return found


def declared_versions(root: Path) -> dict[str, int]:
    """Every `#[hook]` declaration's name and version (1 when the attribute has none)."""
    versions = {}
    for path in sorted((root / HOOKS).glob("*.rs")):
        try:
            hooks = declarations(path.read_text(encoding="utf-8"))
        except ValueError as error:
            raise SystemExit(f"{path.relative_to(root)}: {error}") from None
        for name, version in hooks:
            if name in versions:
                raise SystemExit(f"{path.relative_to(root)}: hook {name} is declared twice")
            versions[name] = version
    return versions


# A version tied to a named hook, in any case: the name, then only these words before the version (`name` v3,
# `name` version 3, `name` hook version 3, `name`, version 1, `name` (version 4), `name` is now version 2, `name` is
# bumped from version 1 to version 3, `name` moves from version 1 to 2, `name` is at version 6), a verb before the
# name (bumps `name` from version 3 to 4, pin `name` to version 3), or version 3 of `name`. Another word between
# them (`name` takes the protocol version 3) ties the version to something else.
LINK = r"(?:[,(:]|\b(?:hook|is|now|at|was|bumped|moves|goes|starts|pinned|from|to)\b)"
TO = r"(\d+)(?:\s+to\s+(?:version\s+)?(\d+))?\b"
NAMED = (r"(?<![\w:])`?(?:hook:|\w+::)?{name}\b`?\s*v(\d+)\b",
         r"(?<![\w:])`?(?:hook:|\w+::)?{name}\b`?(?:\s*" + LINK + r")*\s*version\s+" + TO,
         r"\b(?:bumps?|bumped|pins?|pinned)\s+`?(?:hook:|\w+::)?{name}\b`?\s+(?:from\s+version\s+(\d+)\s+)?"
         r"to\s+(?:version\s+)?(\d+)\b",
         r"\bversion\s+(\d+)\s+of\s+(?:the\s+)?`?{name}\b")
# In a note naming one hook, a version the sentence gives the hook itself: hook version 3, the version 3 hook,
# the hook moves from version 2 to (version) 3, rebuild (listeners) against/for (hook) version 3. Any other
# version N (a protocol's, a schema's, another hook's after its name) is not this hook's.
OWN = (r"\bhook\s+version\s+(\d+)\b",
       r"\bhook\s+(?:is\s+(?:now\s+)?|starts\s+at\s+)version\s+(\d+)\b",
       r"\bversion\s+(\d+)\s+hook\b",
       r"\bhook\s+(?:moves|goes|is\s+bumped|was\s+bumped)\s+from\s+version\s+(\d+)\s+to\s+(?:version\s+)?(\d+)\b",
       r"\brebuild\b[^.]{0,60}?\b(?:against|for)\s+(?:hook\s+)?version\s+(\d+)\b")


def stated_versions(text: str, hook: str, only_hook: bool) -> list[int]:
    """The versions `text` states of `hook`, in any case: after or before its name (`hook` version 3, `hook` v3,
    version 3 of `hook`), and, when the note names this one hook, where the sentence gives the hook a version
    (hook version 3, the version 3 hook, the hook moves from version 2 to 3, rebuild against version 3)."""
    name = re.escape(hook)
    found = [int(v) for pattern in NAMED for m in re.finditer(pattern.replace("{name}", name), text, re.I)
             for v in m.groups() if v]
    if only_hook:
        # A `name` hook version 3 (or other_name hook version 3) is that name's (above), not this hook's.
        own_text = re.sub(r"(?:`[^`]*`|\b\w*_\w*)\s+hook\s+version\s+\d+", " ", text, flags=re.I)
        found += [int(v) for pattern in OWN for m in re.finditer(pattern, own_text, re.I) for v in m.groups() if v]
    return found


def check(root: Path) -> list[str]:
    versions = declared_versions(root)
    problems = []
    for path in sorted([*(root / NOTES).glob("*.toml"), *(root / NOTES / "history").glob("*.toml")]):
        note = tomllib.loads(path.read_text(encoding="utf-8"))
        hooks = sorted({i.removeprefix("hook:") for i in note.get("ids", [])
                        if i.startswith("hook:") and "." not in i})
        text = f"{note.get('why', '')}\n{note.get('migrate', '')}"
        for hook in hooks:
            declared = versions.get(hook)
            if declared is None:
                continue
            for stated in stated_versions(text, hook, len(hooks) == 1):
                if stated > declared:
                    problems.append(f"{path.relative_to(root)}: states {hook} version {stated}, but its "
                                    f"declaration is version {declared}")
    for path in sorted((root / NOTES).glob("*.md")):
        text = path.read_text(encoding="utf-8")
        for hook, declared in versions.items():
            if hook not in text:
                continue
            for stated in stated_versions(text, hook, False):
                if stated > declared:
                    problems.append(f"{path.relative_to(root)}: states {hook} version {stated}, but its "
                                    f"declaration is version {declared}")
    return problems


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args(argv)
    if args.list:
        for name, version in sorted(declared_versions(args.root).items()):
            print(f"{name}\t{version}")
        return 0
    problems = check(args.root)
    for problem in problems:
        print(f"::error::{problem}")
    print(f"{len(declared_versions(args.root))} hooks; {len(problems)} change notes disagree with their declarations")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())

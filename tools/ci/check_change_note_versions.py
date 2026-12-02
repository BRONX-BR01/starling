#!/usr/bin/env python3
"""Change notes agree with the hook declarations they name.

A note (`crates/sunrise-mod-vocab/changes/*.toml`, or `changes/history/*.toml` for an older merge) that names `hook:<name>` and states a version of that hook in its
`why` or `migrate` (`<name> version 3`, `` `<name>` v3 ``, `version 3` in a note naming one hook) may not state a
version the hook's declaration (`#[hook(..., version = N)] fn <name>` in `crates/sunrise-mod-vocab/src/hooks/`) has
not reached. A narrative note (`changes/*.md`, for an internals-only change or one whose ids are unchanged, per
AGENTS.md) has no ids: each declared hook it names and states a version of is held to the same rule. A hook no
declaration has any more (renamed or removed by a later change, with its own note) is left
out: its notes are history; the surface report checks the ids a new note names.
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
DECLARATION = re.compile(r"#\[hook\((?P<attrs>.*?)\)\]\s*fn\s+(?P<name>[a-z_][a-z_0-9]*)", re.S)
VERSION_ATTR = re.compile(r"\bversion\s*=\s*(\d+)")


def declared_versions(root: Path) -> dict[str, int]:
    """Every `#[hook]` declaration's name and version (1 when the attribute has none)."""
    versions = {}
    for path in sorted((root / HOOKS).glob("*.rs")):
        for match in DECLARATION.finditer(path.read_text(encoding="utf-8")):
            version = VERSION_ATTR.search(match["attrs"])
            versions[match["name"]] = int(version[1]) if version else 1
    return versions


def stated_versions(text: str, hook: str, only_hook: bool) -> list[int]:
    """The versions `text` states of `hook`: after its name (`hook version 3`, `` `hook` v3 ``, `hook v3`), and, when
    the note names this one hook, a bare `version 3`."""
    name = re.escape(hook)
    found = [int(v) for v in re.findall(rf"`?\b{name}\b`?\s+(?:hook\s+)?(?:version\s*|v)(\d+)\b", text)]
    if only_hook:
        found += [int(v) for v in re.findall(r"\bversion\s+(\d+)\b", text)]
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

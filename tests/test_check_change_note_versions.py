import io
import re
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

from tools.ci import check_change_note_versions as check

HOOK = """pub trait Hooks {{
    /// A doc.
    #[hook(
        target = "sunrise_gameplay::game::Game::tick",
        dispatch = "flat",
        side = "both",{version}
        contract = "listen"
    )]
    fn {name}(dimension: &str);
}}
"""


class ChangeNoteVersionsTests(unittest.TestCase):
    def tree(self, hooks: dict[str, int | None], notes: dict[str, str]) -> Path:
        root = Path(tempfile.mkdtemp())
        (root / check.HOOKS).mkdir(parents=True)
        (root / check.NOTES).mkdir(parents=True)
        for name, version in hooks.items():
            line = "" if version is None else f"\n        version = {version},"
            (root / check.HOOKS / f"{name}.rs").write_text(HOOK.format(name=name, version=line))
        for file, text in notes.items():
            (root / check.NOTES / file).write_text(text)
        return root

    def run_check(self, root: Path) -> tuple[int, str]:
        out = io.StringIO()
        with redirect_stdout(out):
            code = check.main(["--root", str(root)])
        return code, out.getvalue()

    def test_versions_come_from_the_declarations(self):
        root = self.tree({"block_tick": 3, "plain": None}, {})
        self.assertEqual(check.declared_versions(root), {"block_tick": 3, "plain": 1})
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(check.main(["--root", str(root), "--list"]), 0)
        self.assertEqual(out.getvalue(), "block_tick\t3\nplain\t1\n")

    def test_a_note_stating_a_version_the_declaration_has_not_reached_fails(self):
        # Each form alone, in either case: the hook's name tied to the version, or, in a note naming this one
        # hook, a sentence giving the hook itself the version.
        for why in ("`block_tick` version 4 now lends the level.", "block_tick v4 lends the level.",
                    "`block_tick` Version 4 lends the level.", "Adds block_tick, version 4, at the tick.",
                    "`block_tick` (version 4) lends the level.", "`block_tick` (bumped from version 3 to 4).",
                    "block_tick is now version 4.", "`block_tick` is bumped from version 1 to version 4.",
                    "`Hooks::block_tick` is at version 4.", "Bumps block_tick from version 3 to 4.",
                    "Pin `block_tick` to version 4.", "Bumped hook:block_tick from version 3 to 4.",
                    "Read version 4 of `block_tick`.", "Hook Version 4 lends the level.",
                    "Rebuild listeners against the version 4 hook.", "The hook moves from version 3 to 4.",
                    "Rebuild native listeners against version 4.", "The hook is now version 4."):
            with self.subTest(why=why):
                root = self.tree({"block_tick": 3}, {"n.toml": f'ids = ["hook:block_tick"]\nwhy = "{why}"\n'})
                code, out = self.run_check(root)
                self.assertEqual(code, 1, out)
                self.assertIn("states block_tick version 4, but its declaration is version 3", out)

    def test_a_version_the_text_ties_to_something_else_is_not_the_hook_s(self):
        # A protocol's, a schema's or another hook's version N, in a note naming this one hook.
        for why in ("The wire protocol version 9 is unchanged.", "Saves keep schema version 7.",
                    "`block_tick` takes the protocol version 9.", "Like the `other_tick` hook version 9 does.", "Like the other_tick hook version 9 does.",
                    "`block_tick` isolated version 9 of the cache.",
                    "`other_tick` version 9 moved too.", "Both move to version 9 of the host."):
            with self.subTest(why=why):
                note = f'ids = ["hook:block_tick"]\nwhy = "{why}"\n'
                code, out = self.run_check(self.tree({"block_tick": 3, "other_tick": 9}, {"n.toml": note}))
                self.assertEqual(code, 0, out)

    def test_a_note_at_or_below_the_declared_version_passes(self):
        notes = {"old.toml": 'ids = ["hook:block_tick"]\nwhy = "`block_tick` version 2 lends the level."\n',
                 "now.toml": 'ids = ["hook:block_tick"]\nwhy = "x"\nmigrate = "Take block_tick v3."\n'}
        code, out = self.run_check(self.tree({"block_tick": 3}, notes))
        self.assertEqual(code, 0, out)

    def test_a_version_without_the_hook_s_name_counts_only_in_a_note_naming_one_hook(self):
        note = 'ids = ["hook:a", "hook:b"]\nwhy = "Rebuild listeners against hook version 9."\n'
        code, out = self.run_check(self.tree({"a": 1, "b": 1}, {"n.toml": note}))
        self.assertEqual(code, 0, out)

    def test_a_hook_no_declaration_has_any_more_is_history(self):
        note = 'ids = ["hook:renamed_away"]\nwhy = "`renamed_away` version 7 takes a host."\n'
        code, out = self.run_check(self.tree({"block_tick": 1}, {"n.toml": note}))
        self.assertEqual(code, 0, out)

    def test_a_field_id_is_not_a_hook(self):
        note = 'ids = ["hook:block_tick.level"]\nwhy = "version 5 of the field"\n'
        code, out = self.run_check(self.tree({"block_tick": 1}, {"n.toml": note}))
        self.assertEqual(code, 0, out)

    def test_a_declaration_is_read_as_the_generator_reads_it(self):
        # Doc comments and other attributes between `#[hook(...)]` and its `fn`; a `version = N` only as the
        # attribute's own key; a `#[hook(` in a comment or a string is not a declaration.
        source = """//! `Hooks`: `#[hook(side = "...", version = 9)]`, one per moment.
pub trait Hooks {
    /// The first.
    #[hook(
        side = "client",
        target = "x::y::version = 8",
        version = 3
    )]
    /// More docs after the attribute.
    fn play_sound(instance: u64, original: &SoundPlay<'_>);
    /// The second, with no version: 1.
    #[hook(side = "client", contract = "listen", neoforge = "PlaySoundSourceEvent")]
    #[notes = r#"## Notes
A `#[hook(version = 7)]` in the notes, and a ")]" too.
"#]
    fn play_sound_source(sound: &SoundPlay, c: char);
    #[hook(min_version = 5, contract = "listen")]
    fn plain();
}
"""
        self.assertEqual(check.declarations(source), [("play_sound", 3), ("play_sound_source", 1), ("plain", 1)])
        with self.assertRaisesRegex(ValueError, "line 2: a #\\[hook\\] attribute that no fn follows"):
            check.declarations("\n    #[hook(side = \"client\")]\n    const X: u8 = 1;\n")

    def test_every_live_hook_is_read(self):
        # The repository's own declarations: one hook per `#[hook(` attribute line, and the hook after a
        # doc-commented attribute keeps its own version.
        root = Path(__file__).resolve().parents[1]
        attributes = sum(len(re.findall(r"^\s*#\[hook\(", path.read_text(encoding="utf-8"), re.M))
                         for path in (root / check.HOOKS).glob("*.rs"))
        versions = check.declared_versions(root)
        self.assertEqual(len(versions), attributes)
        self.assertGreaterEqual(len(versions), 780)
        self.assertEqual((versions["play_sound"], versions["play_sound_source"]), (3, 1))

    def test_a_note_for_an_older_merge_is_held_to_the_declarations_too(self):
        (root := self.tree({"block_tick": 3}, {})).joinpath(check.NOTES, "history").mkdir()
        root.joinpath(check.NOTES, "history", "n.toml").write_text(
            'ids = ["hook:block_tick"]\nlanded = "0"\nwhy = "`block_tick` version 4 lends the level."\n')
        code, out = self.run_check(root)
        self.assertEqual(code, 1, out)
        self.assertIn("history/n.toml: states block_tick version 4", out)

    def test_a_narrative_note_is_held_to_the_declarations_too(self):
        bad = "# Block ticks\n\n`block_tick` version 5 lends the level.\n"
        code, out = self.run_check(self.tree({"block_tick": 3}, {"n.md": bad}))
        self.assertEqual(code, 1, out)
        self.assertIn("n.md: states block_tick version 5, but its declaration is version 3", out)
        for good in ("# Block ticks\n\n`block_tick` version 3 lends the level; nothing else changed.\n",
                     "# Block ticks\n\n`block_tick` version 2 once took the old host.\n",
                     "# Block ticks\n\n`block_tick` now lends the level; its signature is the same.\n"):
            with self.subTest(good=good):
                code, out = self.run_check(self.tree({"block_tick": 3}, {"n.md": good}))
                self.assertEqual(code, 0, out)


if __name__ == "__main__":
    unittest.main()

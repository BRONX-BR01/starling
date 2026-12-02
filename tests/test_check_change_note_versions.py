import io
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
        for why in ("`block_tick` version 4 now lends the level.", "block_tick v4 lends the level.",
                    "Version 4 lends the level: the hook is at version 4."):
            with self.subTest(why=why):
                root = self.tree({"block_tick": 3}, {"n.toml": f'ids = ["hook:block_tick"]\nwhy = "{why}"\n'})
                code, out = self.run_check(root)
                self.assertEqual(code, 1, out)
                self.assertIn("states block_tick version 4, but its declaration is version 3", out)

    def test_a_note_at_or_below_the_declared_version_passes(self):
        notes = {"old.toml": 'ids = ["hook:block_tick"]\nwhy = "`block_tick` version 2 lends the level."\n',
                 "now.toml": 'ids = ["hook:block_tick"]\nwhy = "x"\nmigrate = "Take block_tick v3."\n'}
        code, out = self.run_check(self.tree({"block_tick": 3}, notes))
        self.assertEqual(code, 0, out)

    def test_a_bare_version_counts_only_in_a_note_naming_one_hook(self):
        note = 'ids = ["hook:a", "hook:b"]\nwhy = "Both move to version 9 of the host."\n'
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

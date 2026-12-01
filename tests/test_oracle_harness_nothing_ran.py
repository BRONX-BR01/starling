"""A harness's Rust side that compares nothing fails (tools/oracle_harness.py `run_logged`)."""
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools import oracle_harness

PASSED = 'running 1 test\ntest mobs::ai::tests::it_turns ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored\n'
EMPTY = 'running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1047 filtered out\n'


class NothingRan(unittest.TestCase):
    def run_with(self, command, output, outputs=(), write=None):
        def run(args, stdout, **kwargs):
            stdout.write(output)
            if write:
                write()
            return subprocess.CompletedProcess(args, 0)

        with tempfile.TemporaryDirectory() as build, patch.object(oracle_harness.subprocess, 'run', side_effect=run):
            oracle_harness.run_logged(command, Path(build), 'rust', outputs=outputs)

    def test_a_filter_that_matches_no_test_fails_though_cargo_exits_0(self):
        command = ['cargo', 'test', '--locked', '-p', 'sunrise-client-lib', '--lib', '--',
                   'mobs::ai::tests::it_turns', '--exact', '--ignored']
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'no Rust test ran'):
            self.run_with(command, EMPTY)
        self.run_with(command, PASSED)

    def test_a_filter_given_to_cargo_itself_counts(self):
        command = ['cargo', 'test', '--locked', '-p', 'sunrise-client-lib', '--lib',
                   'mobs::villager_brain::poi_classification_tests::vanilla_bed_poi_states', '--',
                   '--include-ignored', '--nocapture']
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'no Rust test ran'):
            self.run_with(command, EMPTY)
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'vanilla_bed_poi_states'):
            self.run_with(command, PASSED)

    def test_every_exact_filter_must_run(self):
        command = ['cargo', 'test', '-p', 'sunrise-sim', '--lib', '--', 'mobs::ai::tests::it_turns',
                   'mobs::fox::tests::it_pounces', '--exact', '--test-threads', '1']
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'mobs::fox::tests::it_pounces'):
            self.run_with(command, PASSED)

    def test_a_test_counts_when_its_own_output_comes_before_its_result(self):
        command = ['cargo', 'test', '-p', 'sunrise-sim', '--lib', '--', 'mobs::ai::tests::it_turns', '--exact',
                   '--nocapture', '--test-threads=1']
        self.run_with(command, 'running 1 test\ntest mobs::ai::tests::it_turns ... wrote rust.txt\nok\n\n'
                               'test result: ok. 1 passed; 0 failed; 0 ignored\n')
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'no Rust test ran'):
            self.run_with(command, 'running 1 test\ntest mobs::ai::tests::it_turns ... ignored\n\n'
                                   'test result: ok. 0 passed; 0 failed; 1 ignored\n')

    def test_a_filter_without_exact_must_match_a_test(self):
        self.run_with(['cargo', 'test', '-p', 'sunrise-sim', '--lib', '--', 'mobs::ai'], PASSED)
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'mobs::villager'):
            self.run_with(['cargo', 'test', '-p', 'sunrise-sim', '--lib', '--', 'mobs::ai', 'mobs::villager'], PASSED)

    def test_the_parity_fixtures_program_is_held_to_the_same(self):
        with self.assertRaises(oracle_harness.NothingRan):
            self.run_with(['/target/debug/sunrise-parity-fixtures-client', 'game::fishing::tests::reference',
                           '--exact', '--ignored'], EMPTY)

    def test_a_test_binary_cargo_built_is_held_to_the_same(self):
        binary = '/work/target/debug/deps/sunrise_sim-0123456789abcdef'
        with self.assertRaisesRegex(oracle_harness.NothingRan, 'no Rust test ran'):
            self.run_with([binary, '--ignored', '--exact', 'mobs::ai::tests::it_turns'], EMPTY)
        self.run_with([binary, '--ignored', '--exact', 'mobs::ai::tests::it_turns'], PASSED)

    def test_builds_and_other_programs_are_not_test_runs(self):
        self.run_with(['cargo', 'test', '--no-run', '-p', 'sunrise-sim'], '')
        self.run_with(['cargo', 'build', '-p', 'sunrise-sim'], '')
        self.run_with(['java', '-cp', 'x', 'Oracle'], 'any output\n')

    def test_an_output_the_run_did_not_write_fails(self):
        with tempfile.TemporaryDirectory() as scratch:
            out = Path(scratch) / 'rust.txt'
            with self.assertRaisesRegex(oracle_harness.NothingRan, 'was not written'):
                self.run_with(['cargo', 'test', '-p', 'sunrise-sim'], PASSED, outputs=[out])
            out.write_text('from an earlier run\n')
            with self.assertRaisesRegex(oracle_harness.NothingRan, 'was not written'):
                self.run_with(['cargo', 'test', '-p', 'sunrise-sim'], PASSED, outputs=[out])

            def write():
                import os
                out.write_text('this run\n')
                stat = out.stat()
                os.utime(out, ns=(stat.st_atime_ns, stat.st_mtime_ns + 1_000_000))
            self.run_with(['cargo', 'test', '-p', 'sunrise-sim'], PASSED, outputs=[out], write=write)


if __name__ == '__main__':
    unittest.main()

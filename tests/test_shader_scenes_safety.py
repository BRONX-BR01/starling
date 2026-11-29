"""tools/shader_scenes.py's two safety rules: nothing it writes or removes leaves --out through a symbolic link, and
stopping a game ends every process the launch started within a bounded time (real processes, small scripts standing
in for gamescope and Sunrise; no game is started)."""
import argparse
import contextlib
import io
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import time
import unittest
from unittest import mock

from tests.test_shader_scenes import CliTests, scene
from tools import shader_scenes as ss
from tools import shader_scenes_report as rp


def run_main(argv):
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as printed:
        return ss.main(argv), printed.getvalue()


class OutputLinkTests(unittest.TestCase):
    """Each linked part of OUT is refused as a setup error (exit 3) before anything is written or removed, and what
    the link points at (another run's output) is left exactly as it was."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.out, self.other = self.tmp / "out", self.tmp / "other"
        self.out.mkdir()
        self.other.mkdir()

    def other_run(self, side):
        """Another run's pack folder, made by this tool, with a picture in it."""
        folder = ss.fresh_folder(self.other, self.other / side / "none", False)
        (folder / "a.png").write_bytes(b"theirs")
        return folder

    def capture(self, side):
        scene_file = self.tmp / "scenes.json"
        scene_file.write_text(json.dumps(scene()))
        resources = self.tmp / "res"
        resources.mkdir(exist_ok=True)
        return run_main(["capture", "--scenes", str(scene_file), "--out", str(self.out), "--side", side, "--pack",
                         "none", "--replace", "--resources", str(resources), "--bin-dir", str(self.tmp / "bin")])

    def test_a_linked_side_folder_is_refused_and_replace_removes_nothing_behind_it(self):
        for side in rp.SIDES:
            with self.subTest(side=side):
                theirs = self.other_run(side)
                (self.out / side).symlink_to(self.other / side, target_is_directory=True)
                status, printed = self.capture(side)
                self.assertEqual(status, rp.SETUP_FAILED)
                self.assertIn(f"{self.out / side} is a symbolic link", printed)
                self.assertEqual((theirs / "a.png").read_bytes(), b"theirs")
                self.assertTrue((theirs / rp.RUN_MARK).exists())

    def test_a_linked_pack_folder_is_refused(self):
        theirs = self.other_run("base")
        (self.out / "base").mkdir()
        (self.out / "base" / "none").symlink_to(theirs, target_is_directory=True)
        status, printed = self.capture("base")
        self.assertEqual(status, rp.SETUP_FAILED)
        self.assertIn(f"{self.out / 'base' / 'none'} is a symbolic link", printed)
        self.assertEqual((theirs / "a.png").read_bytes(), b"theirs")

    def test_a_linked_mark_is_refused_and_its_target_kept(self):
        target = self.other / "kept.txt"
        target.write_text("keep")
        folder = self.out / "base" / "none"
        folder.mkdir(parents=True)
        (folder / "a.png").write_bytes(b"ours")
        (folder / rp.RUN_MARK).symlink_to(target)
        with self.assertRaises(SystemExit) as caught:
            ss.fresh_folder(self.out, folder, True)
        self.assertIn("is a symbolic link", str(caught.exception))
        self.assertEqual((folder / "a.png").read_bytes(), b"ours")
        self.assertEqual(target.read_text(), "keep")
        # The world's mark: publishing used to truncate the file it links to.
        world = self.out / "world"
        world.mkdir()
        (world / rp.RUN_MARK).symlink_to(target)
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as caught:
            ss.publish_world(self.out, CliTests.save(self.tmp / "made"), ss.parse_scenes(scene()),
                             CliTests.build(self.tmp))
        self.assertIn(f"{world / rp.RUN_MARK} is a symbolic link", str(caught.exception))
        self.assertEqual(target.read_text(), "keep")
        self.assertEqual(sorted(p.name for p in world.iterdir()), [rp.RUN_MARK])

    def test_a_linked_world_generations_folder_or_pointer_is_refused(self):
        scenes, bins = ss.parse_scenes(scene()), CliTests.build(self.tmp)
        with contextlib.redirect_stdout(io.StringIO()):
            ss.publish_world(self.other, CliTests.save(self.tmp / "made"), scenes, bins)
        theirs = (self.other / "world" / "current.json").read_text()
        their_generations = sorted((self.other / "world" / "generations").iterdir())
        links = {
            "world": lambda: (self.out / "world").symlink_to(self.other / "world", target_is_directory=True),
            "generations": lambda: (self.out / "world" / "generations").symlink_to(
                self.other / "world" / "generations", target_is_directory=True),
            "current.json": lambda: (self.out / "world" / "current.json").symlink_to(
                self.other / "world" / "current.json"),
        }
        for name, link in links.items():
            with self.subTest(link=name):
                if name != "world":
                    (self.out / "world").mkdir()
                    (self.out / "world" / rp.RUN_MARK).write_text("")
                link()
                with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as caught:
                    ss.publish_world(self.out, CliTests.save(self.tmp / f"made-{name}"), scenes, bins)
                self.assertIn("is a symbolic link", str(caught.exception))
                self.assertEqual((self.other / "world" / "current.json").read_text(), theirs)
                self.assertEqual(sorted((self.other / "world" / "generations").iterdir()), their_generations)
                link_path = self.out / "world"
                if link_path.is_symlink():
                    link_path.unlink()
                else:
                    for child in (link_path / "generations", link_path / "current.json"):
                        if child.is_symlink():
                            child.unlink()
                    (link_path / rp.RUN_MARK).unlink()
                    link_path.rmdir()

    def test_a_linked_world_scratch_folder_is_refused(self):
        (self.out / "build").symlink_to(self.other, target_is_directory=True)
        args = argparse.Namespace(out=str(self.out), replace=False, resources=str(self.tmp), display="current")
        with self.assertRaises(SystemExit) as caught:
            ss.run_world(args, ss.parse_scenes(scene()), CliTests.build(self.tmp))
        self.assertIn(f"{self.out / 'build'} is a symbolic link", str(caught.exception))
        self.assertEqual(list(self.other.iterdir()), [])

    def test_a_linked_report_folder_is_refused(self):
        report = self.other / "report"
        report.mkdir()
        (report / rp.REPORT_MARK).write_text("")
        (report / "report.md").write_text("theirs")
        (self.out / "report").symlink_to(report, target_is_directory=True)
        scene_file = self.tmp / "scenes.json"
        scene_file.write_text(json.dumps(scene()))
        status, printed = run_main(["compare", "--scenes", str(scene_file), "--out", str(self.out), "--jobs", "1"])
        self.assertEqual(status, rp.SETUP_FAILED)
        self.assertIn(f"{self.out / 'report'} is a symbolic link", printed)
        self.assertEqual((report / "report.md").read_text(), "theirs")

    def test_a_path_outside_out_is_refused_and_one_inside_is_kept(self):
        with self.assertRaises(SystemExit):
            rp.inside_out(self.out, self.out / ".." / "other" / "x")
        self.assertEqual(rp.inside_out(self.out, self.out / "base" / "none"), self.out / "base" / "none")


CHILD = """import os, signal, sys, time
signal.signal(signal.SIGTERM, signal.SIG_IGN)
path = os.environ["PIDFILE"]
with open(path + ".tmp", "w") as f:
    f.write(str(os.getpid()))
os.replace(path + ".tmp", path)
time.sleep(600)
"""
# gamescope's shape: it forwards SIGTERM to the program it runs and waits for it.
FORWARDING_WRAPPER = """import signal, subprocess, sys
child = subprocess.Popen(sys.argv[1:])
signal.signal(signal.SIGTERM, lambda *_: child.send_signal(signal.SIGTERM))
sys.exit(child.wait())
"""
# A wrapper that exits at once, leaving the program it started running.
LEAVING_WRAPPER = """import subprocess, sys
subprocess.Popen(sys.argv[1:])
"""
CTL_WITHOUT_SOCKET = """import json
print(json.dumps({"error": "no control socket"}))
"""


class ShutdownTests(unittest.TestCase):
    """stop_game ends the whole launch (the started process and everything under it) within its three bounded
    waits, whatever the wrapper does with SIGTERM and whether or not the game ignores it."""
    QUIT, TERM, KILL = 0.3, 0.5, 5.0
    # The time stopping may take: its three waits, and a second for the polling and the interpreter's start.
    BOUND = QUIT + TERM + KILL + 1.0

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.pidfile = self.tmp / "child.pid"
        self.started = []
        self.addCleanup(self.kill_leftovers)

    def kill_leftovers(self):
        """Whatever a failing test left running is killed, so no test leaves a process behind."""
        pids = [int(self.pidfile.read_text())] if self.pidfile.exists() else []
        for proc in self.started:
            pids += ss.live_members(proc.pid)
        for pid in pids:
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.kill(pid, signal.SIGKILL)
        for proc in self.started:
            with contextlib.suppress(Exception):
                proc.wait(timeout=5)

    def script(self, name, text, executable=False):
        path = self.tmp / name
        path.write_text((f"#!{sys.executable}\n" if executable else "") + text)
        path.chmod(0o755)
        return path

    def child_pid(self):
        deadline = time.monotonic() + 10
        while not self.pidfile.exists():
            self.assertLess(time.monotonic(), deadline, "the stand-in game never started")
            time.sleep(0.02)
        return int(self.pidfile.read_text())

    def launch(self, wrapper):
        command = [sys.executable, str(self.script("wrapper.py", wrapper)), sys.executable,
                   str(self.script("child.py", CHILD))]
        proc = ss.start_game(argparse.Namespace(display="current"), None, command,
                             {**os.environ, "PIDFILE": str(self.pidfile)}, self.tmp / "log", self.tmp)
        self.started.append(proc)
        return proc, self.child_pid()

    def assert_all_gone(self, proc, child, started_at):
        self.assertLess(time.monotonic() - started_at, self.BOUND)
        self.assertIsNotNone(proc.returncode)
        self.assertEqual(ss.live_members(proc.pid, [child]), [])
        self.assertEqual(ss.pid_state(child), "gone")

    def test_a_game_that_ignores_sigterm_under_a_wrapper_that_waits_for_it_is_killed(self):
        proc, child = self.launch(FORWARDING_WRAPPER)
        started_at = time.monotonic()
        self.assertEqual(ss.stop_game(proc, self.QUIT, self.TERM, self.KILL), [])
        self.assert_all_gone(proc, child, started_at)
        # SIGTERM reached the wrapper, which forwarded it and kept waiting: only SIGKILL ended it.
        self.assertEqual(proc.returncode, -signal.SIGKILL)

    def test_a_game_left_behind_by_a_wrapper_that_exited_is_stopped_too(self):
        proc, child = self.launch(LEAVING_WRAPPER)
        started_at = time.monotonic()
        self.assertEqual(ss.stop_game(proc, self.QUIT, self.TERM, self.KILL), [])
        self.assert_all_gone(proc, child, started_at)
        self.assertEqual(proc.returncode, 0)

    def test_a_game_whose_socket_never_opened_is_stopped_with_its_pid_unknown(self):
        bins = self.tmp / "bin"
        bins.mkdir()
        self.script("bin/sunrise-client", CHILD, executable=True)
        self.script("bin/sunrise-ctl", CTL_WITHOUT_SOCKET, executable=True)
        wrapper = self.script("gamescope.py", FORWARDING_WRAPPER)
        args = argparse.Namespace(resources=str(self.tmp), display="headless")
        game = ss.Game(args, ss.parse_scenes(scene(load_timeout_seconds=1)), self.tmp / "run", bins,
                       {**os.environ, "PIDFILE": str(self.pidfile)}, [])
        (self.tmp / "run" / "game").mkdir(parents=True)
        real_start = ss.start_game

        def start(*a):
            self.started.append(real_start(*a))
            return self.started[-1]
        with mock.patch.object(ss, "display_command", lambda _a, _s, command: [sys.executable, str(wrapper),
                                                                               *command]), \
                mock.patch.object(ss, "start_game", start), \
                mock.patch.multiple(ss, QUIT_WAIT=self.QUIT, TERM_WAIT=self.TERM, KILL_WAIT=self.KILL), \
                self.assertRaises(RuntimeError) as caught:
            started_at = time.monotonic()
            game.__enter__()
        # The socket wait (load_timeout_seconds, 1 s, and its last half-second poll), then the bounded stop.
        self.assertLess(time.monotonic() - started_at, 1.5 + self.BOUND)
        self.assertIn("did not open its control socket", str(caught.exception))
        child = self.child_pid()
        self.assertIsNone(game.client_pid)
        self.assertEqual(game.after_cleanup["process group"]["state"], "gone")
        self.assertEqual(ss.live_members(game.proc.pid, [child]), [])
        self.assertEqual(ss.pid_state(child), "gone")
        self.assertFalse(game.sock_dir.exists())


if __name__ == "__main__":
    unittest.main()

"""Run with python3 scripts/dev/test_acceptance.py on a Mac. Opens no app and uses no network."""
from argparse import ArgumentTypeError, Namespace
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unicodedata
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import acceptance as kit  # noqa: E402


def second(at, frames, longest=17.0, seconds=1.0, layer=1):
    return {"at": at, "seconds": seconds, "layer": layer, "frames": frames, "intervals": max(frames - 1, 0),
            "total_ms": max(frames - 1, 0) * 1000 / max(frames, 1), "max_ms": longest if frames else 0,
            "pixels": [2560, 1600]}


def gesture(*rows):
    """Seconds 100 to 115, with the given rows in place of steady ones at 60 FPS."""
    changed = {row["at"]: row for row in rows}
    steady = [changed.get(at, second(at, 60)) for at in range(100, 115)]
    return kit.summarize(steady, 100, 115)


class Frames(unittest.TestCase):
    def test_steady_motion_passes_without_its_first_and_last_second(self):
        summary = gesture(second(100, 3, 700), second(114, 2, 900))
        self.assertEqual(summary["recorded_seconds"], 13)
        self.assertEqual(summary["fps_median"], 60)
        self.assertEqual(summary["interval_max_ms"], 17)
        self.assertEqual(kit.judge(summary), "pass")

    def test_one_long_gap_is_allowed_and_a_second_one_is_not(self):
        self.assertEqual(kit.judge(gesture(second(105, 55, 80))), "pass")
        self.assertEqual(kit.judge(gesture(second(105, 55, 50), second(106, 55, 50))), "pass")
        self.assertEqual(kit.judge(gesture(second(105, 55, 80), second(109, 55, 51))),
                         "repeated gaps over 50 ms")

    def test_a_second_without_frames_is_a_gap(self):
        summary = gesture(second(105, 0), second(106, 0))
        self.assertEqual(summary["interval_max_ms"], 1000)
        self.assertEqual(summary["fps_lowest"], 0)
        self.assertEqual(kit.judge(summary), "repeated gaps over 50 ms")

    def test_slow_motion_fails_at_the_agreed_median(self):
        rows = [second(at, 58) for at in range(100, 115)]
        self.assertEqual(kit.judge(kit.summarize(rows, 100, 115)), "median under 59 FPS")
        rows = [second(at, 59) for at in range(100, 115)]
        self.assertEqual(kit.judge(kit.summarize(rows, 100, 115)), "pass")

    def test_missing_rows_are_never_a_pass(self):
        self.assertEqual(kit.judge(kit.summarize([], 100, 115)), "too little data")
        half = [second(at, 60) for at in range(100, 108)]
        self.assertEqual(kit.judge(kit.summarize(half, 100, 115)), "too little data")
        still = [second(at, 0) for at in range(100, 115)]
        self.assertEqual(kit.judge(kit.summarize(still, 100, 115)), "too little data")

    def test_the_hand_moves_for_three_seconds_before_a_gesture_counts(self):
        now, said, asked = [100.0], {}, []

        def wait(seconds):
            now[0] += seconds

        def ask(text):
            asked.append(text)
            return "no"

        with mock.patch.multiple(
                kit, ask=ask, time=Namespace(time=lambda: now[0], sleep=wait),
                subprocess=Namespace(run=lambda command: said.setdefault(command[-1], now[0]))):
            one = kit.gesture("Whole board, pan", "Pan in circles.", 15, [])
        go, start, end = said["Go"], one["start"], one["end"]
        self.assertEqual((start - go, end - start, said["Stop"]), (3, 15, end))
        for text in asked:
            self.assertIn("first 3 seconds", text)

        def rule(*still):
            return kit.judge(kit.summarize(
                [second(go + at, 0 if at in still else 60) for at in range(19)], start, end))
        # A hand that starts a second late, and the 2 seconds the tool misses.
        self.assertEqual(rule(0, 1, 2, 3), "pass")
        self.assertEqual(rule(0, 1, 2, 3, 4, 5), "repeated gaps over 50 ms")

    def test_a_second_window_does_not_disturb_the_one_that_moves(self):
        other = [second(at, 2, 900, layer=2) for at in range(100, 115)]
        moving = [second(at, 60) for at in range(100, 115)]
        summary = kit.summarize(sorted(other + moving, key=lambda row: row["at"]), 100, 115)
        self.assertEqual((summary["recorded_seconds"], kit.judge(summary)), (13, "pass"))

    def test_reads_the_recorded_format(self):
        def layer(name, sizes):
            return {"Layer ID": name, "Stats Timeline": [{
                "Start Date": "2026-12-22T08:00:01.250Z", "Duration MCT Seconds": 1.0,
                "Presented Frame Stats": {"Frame Count": 60},
                "Frame-On-Glass Interval Stats": {"Count": 59, "Total (ms)": 990.0, "Max (ms)": 16.8}}],
                **({"Configuration Timeline": sizes} if sizes else {})}

        def size(minute, width):
            return {"Start Date": f"2026-12-22T08:{minute}:00.000Z", "Width (pixels)": width,
                    "Height (pixels)": 1600}

        self.assertEqual(kit.frame_rows([]), [])
        first, second_layer = kit.frame_rows([{"Layers": [layer(7, [size("00", 2560), size("05", 1)]),
                                                          layer(8, None)]}, {"Layers": []}])
        self.assertEqual(first, {"at": 1797926401.25, "seconds": 1.0, "layer": 7, "frames": 60, "intervals": 59,
                                 "total_ms": 990.0, "max_ms": 16.8, "pixels": [2560, 1600]})
        self.assertIsNone(second_layer["pixels"])


class Board(unittest.TestCase):
    def test_is_the_agreed_fixture(self):
        self.assertEqual(kit.digest(kit.board()), kit.BOARD_SHA)

    def test_a_drag_may_only_move_one_card(self):
        before = json.loads(kit.board())
        after = copy.deepcopy(before)
        after["nodes"][7]["x"] += 40.5
        self.assertEqual(self.moved(before, after), {"only_one_card_moved": True, "changed": ["n7"]})
        self.assertFalse(self.moved(before, before)["only_one_card_moved"])
        for change in (lambda b: b["nodes"][8].update(y=1), lambda b: b["nodes"][7].update(text="x"),
                       lambda b: b["edges"].pop(), lambda b: b["nodes"].pop(), lambda b: b.update(more=1)):
            other = copy.deepcopy(after)
            change(other)
            self.assertFalse(self.moved(before, other)["only_one_card_moved"])

    def moved(self, a, b):
        return kit.moved(json.dumps(a), json.dumps(b))

    def test_the_result_names_every_problem(self):
        good = {"rule": "pass", "seen": "no", **gesture()}
        record = {
            "started": "now", "host": {"mac": "M", "chip": "C", "macos": "27"}, "displays": ["1×"],
            "power": "AC Power", "low_power_mode": False, "trackpad": "built-in", "board_sha256": "b",
            "build": {"version": "1.2.3", "executable_sha256": "e"}, "reopened": "yes",
            "unchanged_by_reopening": True, "installed_app_and_settings_unchanged": True,
            "gestures": [{**good, "name": name} for name, _ in kit.GESTURES],
            "drags": {name: {"only_one_card_moved": True, "changed": ["n1"]} for name, _ in kit.DRAGS}}
        self.assertEqual(kit.canvas_problems(record), [])
        self.assertIn("**Result:** pass", kit.canvas_markdown(record))
        self.assertIn("The first 3 seconds of each gesture are not measured", kit.canvas_markdown(record))
        # An empty first run is settled by a full second one. A failed run is not.
        first = {"name": "Readable, pan", "rule": "too little data", "seen": "no"}
        self.assertEqual(kit.canvas_problems({**record, "gestures": [first, *record["gestures"]]}), [])
        self.assertIn("Readable, pan | – | – | – |",
                      kit.canvas_markdown({**record, "gestures": [first, *record["gestures"]]}))
        slow = {**good, "name": "Readable, pan", "rule": "median under 59 FPS", "seen": "jumped"}
        problems = kit.canvas_problems({**record, "gestures": [slow, *record["gestures"]], "reopened": "no",
                                        "installed_app_and_settings_unchanged": False})
        self.assertEqual(len(problems), 4)

    @unittest.skipUnless(sys.platform == "darwin", "macOS sandbox")
    def test_the_fence_keeps_the_real_home_and_preferences_out_of_reach(self):
        # Use the real home: macOS allows a preference that either rule would allow.
        home = Path.home().resolve()
        name = f"no.ogard.rista-fence-test-{os.getpid()}"
        plist = home / f"Library/Preferences/{name}.plist"

        def tidy():
            if plist.exists() or subprocess.run(["defaults", "read", name], capture_output=True).returncode == 0:
                subprocess.run(["defaults", "delete", name], capture_output=True)
                plist.unlink()

        self.addCleanup(tidy)
        with TemporaryDirectory() as folder:
            run = Path(folder).resolve()
            profile = run / "app.sb"
            profile.write_text(kit.fence(home, run))
            for moved_home in (home, run):
                def fenced(*command):
                    env = dict(os.environ, HOME=str(moved_home), CFFIXED_USER_HOME=str(moved_home))
                    return subprocess.run(["sandbox-exec", "-f", profile, *command], env=env,
                                          capture_output=True).returncode

                self.assertEqual(fenced("/usr/bin/touch", run / "mine"), 0)
                self.assertNotEqual(fenced("/usr/bin/touch", home / name), 0)
                self.assertFalse((home / name).exists())
                fenced("/usr/bin/defaults", "write", name, "probe", "1")
                self.assertNotEqual(subprocess.run(["defaults", "read", name], capture_output=True).returncode, 0)
                self.assertFalse(plist.exists())


class Snapshots(unittest.TestCase):
    def test_scan_finds_marks_placeholders_and_drafts(self):
        with TemporaryDirectory() as folder:
            root, drafts = Path(folder) / "vault", Path(folder) / "recovery"
            for path, text in {
                root / unicodedata.normalize("NFD", "Båt.md"): "EDIT-A and EDIT-AB",
                root / ".rista/history/1.md": "old REPEAT-B-10", root / "Logbook/.Report.md.icloud": "x",
                root / "raw.bin": "", drafts / "00ff/12-0.md": "SAVE-A",
            }.items():
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            (root / "raw.bin").write_bytes(b"\xff\xfe")
            (root / "loop").symlink_to(root, target_is_directory=True)
            files, marks = kit.scan(root, drafts)
            self.assertEqual(set(files), {"Båt.md", ".rista/history/1.md", "Logbook/Report.md", "raw.bin",
                                          "local-recovery/00ff/12-0.md"})
            self.assertEqual(files["Logbook/Report.md"], "pending")
            self.assertEqual(marks, {"EDIT-A": ["Båt.md"], "REPEAT-B-10": [".rista/history/1.md"],
                                     "SAVE-A": ["local-recovery/00ff/12-0.md"]})
            before = kit.folder_digest(files)
            (root / ".rista/history/2.md").write_text("local state")
            self.assertEqual(kit.folder_digest(kit.scan(root, drafts)[0]), before)
            (root / "New.md").write_text("")
            self.assertNotEqual(kit.folder_digest(kit.scan(root, drafts)[0]), before)

    def snapshot(self, client, files, marks=None, written=()):
        return {"client": client, "files": files, "marks": marks or {}, "written": list(written),
                "backlinks": ["Logbook/Report.md"], "search": ["Logbook/Route.md"]}

    def failed(self, *args, **options):
        return [name for name, ok, _ in kit.compare(*args, **options)[1] if not ok]

    def test_compare(self):
        start = {"Report.md": "1", "signal.svg": "2"}
        both = {"Report.md": "3", "lamp.svg": "2", "Report 2.md": "4"}
        marks = {"EDIT-A": ["Report.md"], "EDIT-B": ["Report 2.md"]}
        a = self.snapshot("A", {**both, ".rista/history/1.md": "5"}, marks, ["EDIT-A"])
        b = self.snapshot("B", both, marks, ["EDIT-B"])
        base = self.snapshot("A", start)
        self.assertEqual(self.failed(a, b, base), [])
        broken = [{**one, "backlinks": []} for one in (a, b)]
        self.assertEqual(self.failed(*broken, base), ["Links still lead to the route"])
        self.assertIn(("New or renamed files, for information", True, "Report 2.md, lamp.svg"),
                      kit.compare(a, b, base)[1])
        # A mark typed in the app is only followed when it is named.
        self.assertEqual(self.failed(a, b, expect=["TYPED-B"]), ["TYPED-B is in the folder"])
        lost = {**b, "files": {**both, "Report.md": "9", "lamp.svg": "8"}, "marks": {}}
        self.assertEqual(self.failed(a, lost, base), ["Both Macs hold the same files", "signal.svg kept its bytes"])
        drafted = {"EDIT-A": ["local-recovery/00ff/1-0.md"], "EDIT-B": ["Report 2.md"]}
        rows, checks = kit.compare({**a, "marks": drafted}, {**b, "marks": {}}, base)
        self.assertEqual(rows, [])
        self.assertIn(("EDIT-A is in the folder", False, "only elsewhere, A: local-recovery/00ff/1-0.md"), checks)
        self.assertEqual(self.failed({**a, "marks": {}}, {**b, "marks": {}}),
                         ["EDIT-A is in the folder", "EDIT-B is in the folder"])
        pending = {**b, "files": {**both, "Report.md": "pending"}}
        self.assertIn("Everything is downloaded", self.failed(a, pending))
        self.assertIn("Same search on both", self.failed(a, {**b, "search": []}))

    def test_a_mark_in_a_hidden_file_is_elsewhere(self):
        note = "Logbook/Report.md"
        hidden = ["Logbook/.Report.md.rista-compose-1-2-0.tmp", ".syncthing.Report.md.tmp", ".rista/history/1.md",
                  ".stversions/Report.md", "local-recovery/00ff/1-0.md_saving"]
        self.assertEqual(kit.visible([*hidden, note, note, "A. note.md"]), ["A. note.md", note])
        a = self.snapshot("A", {}, {"EDIT-A": hidden[:1]}, ["EDIT-A"])
        b = self.snapshot("B", {}, {"EDIT-A": hidden[1:2], "EDIT-B": [note]}, ["EDIT-B"])
        self.assertEqual(kit.compare(a, b)[1][2:4], [
            ("EDIT-A is in the folder", False, f"only elsewhere, A: {hidden[0]}, B: {hidden[1]}"),
            ("EDIT-B is in the folder", True, note)])
        # Apart, a mark that waits in such a file has not been saved here, and has travelled there.
        self.assertEqual(kit.compare(a, b, apart=True)[1], [
            ("A has only its own edits", False, f"EDIT-A only in {hidden[0]}"),
            ("B has only its own edits", False, f"EDIT-A only in {hidden[1]}, EDIT-B")])

    def test_two_equal_failures_are_not_a_result(self):
        base = self.snapshot("A", {"Report.md": "1"})
        a, b = (self.snapshot(client, {"Report.md": "1"}) for client in "AB")
        self.assertEqual(self.failed(a, b, base), [])
        gone = {"error": "Could not read note 'Logbook/Route.md'"}
        both = [{**one, "backlinks": gone, "search": gone} for one in (a, b)]
        rows = ["Same backlinks on both", "Same search on both"]
        self.assertEqual(self.failed(*both, base), ["Links still lead to the route", *rows])
        self.assertEqual(self.failed(a, b, {**base, "backlinks": gone}), [])
        self.assertEqual(self.failed(*({**one, "search": []} for one in (a, b))), rows[1:])
        for one in both:
            del one["backlinks"], one["search"]
        self.assertEqual(self.failed(*both), rows)

    def test_finder_leaves_no_difference(self):
        plain = {"Logbook/Report.md": "1"}
        seen = {**plain, ".DS_Store": "2", "Logbook/.DS_Store": "3"}
        self.assertEqual(kit.folder_digest(seen), kit.folder_digest(plain))
        self.assertEqual(self.failed(self.snapshot("A", seen), self.snapshot("B", plain)), [])

    def test_what_a_cut_off_save_left_on_one_mac_is_no_difference(self):
        plain = {"Logbook/Report.md": "1"}
        left = ["Logbook/.Report.md.rista-compose-36667-1798119098123456789-0.tmp", ".rista-cli-7-1.tmp"]
        a, b = self.snapshot("A", plain), self.snapshot("B", {**plain, **dict.fromkeys(left, "2")})
        self.assertEqual(kit.folder_digest(b["files"]), kit.folder_digest(plain))
        rows, checks = kit.compare(a, b)
        self.assertEqual((rows, [name for name, ok, _ in checks if not ok]), ([], []))
        self.assertIn(("Left by a cut-off save, for information", True, f"B: {left[1]}, B: {left[0]}"), checks)
        # Any other hidden file has to be on both.
        for name in ("Logbook/.Report.md.tmp", "rista-compose-1.tmp", ".syncthing.Report.md.tmp"):
            self.assertEqual(self.failed(a, self.snapshot("B", {**plain, name: "2"})),
                             ["Both Macs hold the same files"], name)

    def test_the_report_keeps_paths_out(self):
        text = kit.brief({"ok": False, "file": "/Users/someone/x", "seconds": 2.0, "pending": ["a.md"],
                          "marks": {}, "online": False})
        self.assertEqual(text, "LOOK, seconds 2.0, pending a.md, offline")

    def test_apart_proves_that_no_edit_had_travelled(self):
        a = self.snapshot("A", {}, {"EDIT-A": ["Report.md"]}, ["EDIT-A"])
        b = self.snapshot("B", {}, {"EDIT-B": ["Report.md"]}, ["EDIT-B"])
        self.assertEqual(self.failed(a, b, apart=True), [])
        self.assertEqual(self.failed(a, {**b, "marks": {**a["marks"], **b["marks"]}}, apart=True),
                         ["B has only its own edits"])
        self.assertEqual(self.failed(a, {**b, "written": []}, apart=True), ["B has only its own edits"])

    def test_an_interrupted_save_leaves_a_whole_note(self):
        for now, drafts, good in ((b"old", {"1-0.md": b"old new"}, True), (b"old new", {}, True),
                                  (b"old", {}, False), (b"ol", {"1-0.md": b"old new"}, False)):
            self.assertEqual(kit.saved_state(b"old", now, drafts, b" new")["ok"], good, now)

    def test_the_process_is_stopped_when_it_stages_a_draft(self):
        with TemporaryDirectory() as folder:
            drafts = Path(folder)
            (drafts / "00ff").mkdir()
            (drafts / "00ff/1-0.md").write_text("an earlier draft")
            # Versions after 0.8.0 end the name in _saving until the save is done.
            saving = subprocess.Popen([sys.executable, "-c", "import sys, time; sys.stdin.read(1);"
                                       "open(sys.argv[1], 'w').close(); time.sleep(60)",
                                       drafts / "00ff/2-0.md_saving"],
                                      stdin=subprocess.PIPE)

            def save():
                saving.stdin.write(b"x")
                saving.stdin.flush()

            self.assertTrue(kit.kill_during_save(saving.pid, drafts, save, 20))
            self.assertEqual(saving.wait(10), -9)
            saving.stdin.close()
            self.assertFalse(kit.kill_during_save(saving.pid, drafts, lambda: None, 0.05))


class Runs(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name).resolve()
        self.vault = self.home / "Drive/rista-recovery-test"
        (self.vault / "Logbook").mkdir(parents=True)
        (self.vault / kit.MARKER).write_text("rista-recovery-test\n")
        local = self.home / "rista-recovery-local/rista-recovery-test"
        local.mkdir(parents=True)
        kit.save_json(local / "run.json", {"vault": str(self.vault), "app": "/none/Rista.app", "client": "A",
                                           "written": []})
        real = os.environ["HOME"]
        os.environ["HOME"] = str(self.home)
        self.addCleanup(os.environ.__setitem__, "HOME", real)

    def refused(self, function, *args):
        with self.assertRaises(SystemExit) as stop:
            function(*args)
        self.assertIsInstance(stop.exception.code, str)

    def test_only_reaches_files_in_its_own_folder(self):
        for name in ("Notes", "rista-recovery-", "rista-recovery-a/../b", "rista-recovery-É"):
            self.refused(kit.Run, name)
        run = kit.Run("rista-recovery-test")
        self.assertEqual(run.path("Logbook/Report.md"), self.vault / "Logbook/Report.md")
        (self.vault / "out").symlink_to(self.home)
        for path in ("/etc/hosts", "../other", "out/file", "out"):
            self.refused(run.path, path)
        (self.vault / kit.MARKER).write_text("another run\n")
        self.refused(run.path, "Logbook/Report.md")

    def test_clean_needs_a_snapshot_and_its_own_marker(self):
        run = kit.Run("rista-recovery-test")
        self.refused(kit.clean, run, None)
        (run.local / "evidence").mkdir()
        (run.local / "evidence/end-A.json").write_text("{}")
        run.store(paused=True)
        self.refused(kit.clean, run, None)
        self.assertTrue(self.vault.is_dir())
        run.store(paused=False)
        self.assertTrue(kit.clean(run, None)["ok"])
        self.assertFalse(self.vault.exists())
        self.assertTrue((run.local / "evidence/end-A.json").exists())

    def test_clean_leaves_a_folder_without_its_marker(self):
        # What the second Mac has after clean on the first one, when .rista/ was left out of the sync.
        run = kit.Run("rista-recovery-test")
        for name in ("evidence", "home", "outside", "tmp"):
            (run.local / name).mkdir()
        (run.local / "evidence/end-B.json").write_text("{}")
        (self.vault / kit.MARKER).unlink()
        (self.vault / "Logbook").rmdir()
        (self.vault / ".rista/history").mkdir(parents=True)
        with mock.patch.object(kit.subprocess, "run") as called:
            result = kit.clean(run, None)
        self.assertEqual(called.call_args.args[0], [kit.LSREGISTER, "-u", "/none/Rista.app"])
        self.assertEqual((result["ok"], result["left"]), (False, [".rista"]))
        self.assertIn("In it: .rista.", result["message"])
        self.assertNotIn(str(self.home), kit.brief(result))
        self.assertTrue((self.vault / ".rista/history").is_dir())
        self.assertEqual(sorted(path.name for path in run.local.iterdir()), ["evidence", "run.json"])
        # The step ends with an error until the folder is gone.
        args = Namespace(step="clean", name=run.name, call=kit.clean)
        for code in (True, False):
            with self.assertRaises(SystemExit) as stop, mock.patch("builtins.print"):
                kit.sync(args)
            self.assertEqual(stop.exception.code, code)
            kit.shutil.rmtree(self.vault, ignore_errors=True)

    def test_edit_and_interrupt_open_the_note_first(self):
        run = kit.Run("rista-recovery-test")
        note, log = self.vault / "Logbook/Report.md", self.home / "log"
        note.write_text("old")
        app = self.home / "rista"
        app.write_text('#!/bin/sh\n[ "$1" = --json ] && shift\necho "$1 $3 $HOME" >> "$LOG"\n'
                       '[ "$1" = "$FAIL" ] && { echo "Not here" >&2; exit 1; }\necho \'{"results": []}\'\n')
        app.chmod(0o755)
        run.binary = app
        opened, added = (f"{step} Logbook/Report.md {run.home}" for step in ("open", "append"))
        edit = Namespace(text="EDIT-A", file="Logbook/Report.md", how="app", timeout=1)

        def killed(pid, folder, start, timeout):
            self.assertEqual((pid, log.read_text().splitlines()), (7, [opened]))
            start().wait(10)
            return False

        self.refused(kit.edit, run, edit)  # Rísta is not running.
        with mock.patch.dict(os.environ, LOG=str(log), FAIL="open"), \
                mock.patch.object(kit.Run, "pid", return_value=7), mock.patch.object(kit, "kill_during_save", killed):
            for step in (kit.edit, kit.interrupt):
                with self.assertRaisesRegex(SystemExit, "has to be open in Rísta.*Not here"):
                    step(run, edit)
            self.assertEqual((log.read_text().splitlines(), run.data["written"]), ([opened] * 2, []))
            os.environ["FAIL"] = "none"
            for step in (kit.edit, kit.interrupt):
                log.unlink()
                step(run, edit)
                self.assertEqual(log.read_text().splitlines(), [opened, added])
            log.unlink()
            kit.edit(run, Namespace(**{**vars(edit), "how": "append"}))
            self.assertFalse(log.exists())

    def test_check_says_when_the_account_has_preferences(self):
        args = Namespace(provider="Syncthing", root=self.home / "Drive")
        self.assertNotIn("message", kit.sync_check(args))
        plist = self.home / "Library/Preferences/no.ogard.rista.plist"
        plist.parent.mkdir(parents=True)
        plist.write_text("")
        result = kit.sync_check(args)
        self.assertEqual((result["provider"], result["rista_preferences"], result["problem"]),
                         ("Syncthing", True, None))
        self.assertIn("already has Rísta's preferences", result["message"])

    def test_another_provider_is_recorded_by_its_name(self):
        for text, name in (("Syncthing", "Syncthing"), ("Google Drive", "Google Drive"), ("iCloud", "icloud"),
                           ("Dropbox", "dropbox"), ("local", "local")):
            self.assertEqual(kit.provider_name(text), name)
        for text in ("", "-x", "a|b", "a\nb"):
            self.assertRaises(ArgumentTypeError, kit.provider_name, text)
        (self.home / "Dropbox").mkdir()
        self.assertEqual(kit.provider_root("dropbox"), self.home / "Dropbox")
        for name in ("Syncthing", "local"):
            self.refused(kit.provider_root, name)
        root, app = self.home / "Sync", self.home / "rista-recovery-local/app-9.9.9/Rista.app"
        root.mkdir()
        app.mkdir(parents=True)
        words = ["acceptance.py", "sync", "prepare", "rista-recovery-named", "--client", "A", "--provider", "Syncthing"]
        with mock.patch.multiple(kit, published=lambda version: ("9.9.9", None), verify=lambda app: {}), \
                mock.patch("builtins.print"):
            for more, code in (([], str), (["--root", str(root)], bool)):
                with mock.patch.object(sys, "argv", [*words, *more]), self.assertRaises(SystemExit) as stop:
                    kit.main()
                self.assertIsInstance(stop.exception.code, code)
        self.assertFalse(stop.exception.code)
        run = kit.Run("rista-recovery-named")
        self.assertEqual((run.data["provider"], run.vault), ("Syncthing", root / "rista-recovery-named"))

    def test_waits_for_the_note_and_not_its_history(self):
        run = kit.Run("rista-recovery-test")
        asked = Namespace(mark="EDIT-B", digest=None, file="Logbook/Report.md", gone="Logbook/Route.md", timeout=0)
        (self.vault / ".rista").mkdir()
        (self.vault / ".rista/1.md").write_text("EDIT-B")
        (self.vault / "Logbook/.syncthing.Report.md.tmp").write_text("EDIT-B")
        (self.vault / "Logbook/Report.md").write_text("")
        late = kit.wait(run, asked)
        self.assertEqual((late["ok"], late["elsewhere"]),
                         (False, [".rista/1.md", "Logbook/.syncthing.Report.md.tmp"]))
        self.assertIn("elsewhere .rista/1.md", kit.brief(late))
        (self.vault / "Logbook/Report.md").write_text("EDIT-B")
        here = kit.wait(run, asked)
        self.assertTrue(here["ok"])
        self.assertNotIn("elsewhere", here)
        (self.vault / "Logbook/Route.md").write_text("")
        self.assertFalse(kit.wait(run, asked)["ok"])

    def test_marks_name_their_mac(self):
        run = kit.Run("rista-recovery-test")
        self.assertEqual(kit.own_mark(run, "EDIT-A"), "EDIT-A")
        for text in ("EDIT-B", "hello", "EDIT-A; rm"):
            self.refused(kit.own_mark, run, text)


if __name__ == "__main__":
    unittest.main()

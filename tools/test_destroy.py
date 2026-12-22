"""Destructive command tests use isolated directories and never signal real processes."""
from contextlib import chdir, redirect_stdout
import io
import json
import os
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from .scaffold import destroy
else:
    from scaffold import destroy

services = destroy.pear_services


class Destroy(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.root = self.work / "demo"
        self.private = self.root / "storage/pear-local"
        self.marker = self.root / "pear-project.json"
        for folder in ("tools", "plugins", "src", "tests"):
            (self.root / folder).mkdir(parents=True)
        (self.root / "Cargo.toml").write_text('[package]\nname = "demo"\n')
        (self.root / "src/app.rs").touch()
        (self.root / "tools/pear-local").write_text("exit 1")
        files = {"plugins/mod.rs": "a" * 64, "tests/pear_packages.rs": "b" * 64}
        for file in files:
            (self.root / file).touch()
        self.marker.write_text(json.dumps({"format": 2, "files": files, "dependencies_sha256": "c" * 64}))
        self.output = self.enterContext(redirect_stdout(io.StringIO()))

    def test_preview_cancel_and_eof_leave_services_untouched(self):
        with patch.object(services, "stop_all") as stop:
            self.assertEqual(destroy.run(self.root, dry_run=True), 0)
            self.assertIn(str(self.root), self.output.getvalue())
            for answer in ("", "yes", "demo-other", EOFError()):
                with patch("builtins.input", side_effect=[answer]):
                    self.assertNotEqual(destroy.run(self.root), 0)
            stop.assert_not_called()
        self.assertTrue(self.marker.exists())
        self.assertFalse(self.private.exists())

    def test_confirmed_removal_never_runs_project_code_or_follows_links(self):
        outside = self.work / "backup"
        outside.mkdir()
        (outside / "data").write_text("keep")
        (self.root / "linked").symlink_to(outside)
        with patch("builtins.input", return_value="demo"), patch.object(services.subprocess, "run") as run:
            self.assertEqual(destroy.run(self.root), 0)
            run.assert_not_called()
        self.assertFalse(self.root.exists())
        self.assertEqual((outside / "data").read_text(), "keep")

    def test_yes_cannot_bypass_target_checks(self):
        alias = self.work / "alias"
        alias.symlink_to(self.root)
        plain = self.work / "plain"
        plain.mkdir()
        for target in (alias, plain, Path("/"), Path("."), Path("..")):
            with self.subTest(target=target), self.assertRaises(ValueError):
                destroy.run(target, yes=True)
        with chdir(self.root / "src"):
            with self.assertRaises(ValueError):
                destroy.run(self.root, yes=True)
            upper = Path(str(self.root).upper())
            if upper.exists():
                with self.assertRaises(ValueError):
                    destroy.run(upper, yes=True)
        for name in ("pear-admin-laravel", "tools/scaffold", "tools/reference"):
            (self.root / name).touch()
            with self.assertRaises(ValueError):
                destroy.run(self.root, yes=True)
            (self.root / name).unlink()
        self.marker.write_text('{"format": 2, "files": {}}')
        with self.assertRaises(ValueError):
            destroy.run(self.root, yes=True)
        self.assertTrue(self.root.exists())

    def test_replaced_directory_during_confirmation_is_rejected(self):
        original = self.work / "original"

        def replace(_prompt):
            self.root.rename(original)
            shutil.copytree(original, self.root)
            return "demo"

        with patch("builtins.input", side_effect=replace), patch.object(services, "stop_all") as stop:
            with self.assertRaises(ValueError):
                destroy.run(self.root)
            stop.assert_not_called()
        self.assertTrue(original.exists() and self.root.exists())

    def test_lock_or_shutdown_failure_prevents_removal(self):
        with services.project_lock(self.root), self.assertRaises(RuntimeError):
            destroy.run(self.root, yes=True)
        with patch.object(services, "stop_all", side_effect=RuntimeError), self.assertRaises(RuntimeError):
            destroy.run(self.root, yes=True)
        self.assertTrue(self.marker.exists())

    def test_symlinked_state_and_mismatched_database_paths_are_rejected(self):
        outside = self.work / "outside"
        outside.mkdir()
        for path in (self.root / "storage", self.private, self.private / "pgdata"):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.symlink_to(outside)
            with self.assertRaises(ValueError):
                destroy.run(self.root, yes=True)
            path.unlink()
        data = self.private / "pgdata"
        data.mkdir()
        (data / "PG_VERSION").write_text("14")
        (data / "postmaster.pid").write_text(f"12345\n{outside}\n")
        with patch.object(os, "kill") as signal, self.assertRaises(ValueError):
            destroy.run(self.root, yes=True)
        signal.assert_not_called()
        self.assertTrue(self.marker.exists())

    def test_dangerous_pids_and_reused_pid_block_shutdown(self):
        self.private.mkdir(parents=True)
        record = self.private / "application.json"
        with patch.object(os, "kill") as signal:
            for pid in (0, 1, -1, True, os.getpid(), os.getppid(), 2**32):
                record.write_text(json.dumps({"pid": pid}))
                with self.assertRaises(ValueError):
                    destroy.run(self.root, yes=True)
            signal.assert_not_called()
        record.write_text(json.dumps({"pid": 12345, "started": "old", "command": "wrong"}))
        with patch.object(services, "_running", return_value=True), patch.object(os, "kill") as signal, \
                patch.object(services, "process_field", return_value="new"):
            with self.assertRaises(ValueError):
                destroy.run(self.root, yes=True)
            signal.assert_not_called()
        self.assertTrue(self.marker.exists())


if __name__ == "__main__":
    unittest.main()

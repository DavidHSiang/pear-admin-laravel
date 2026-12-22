"""Check the installed start command using a generated project and a recording launcher."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
STUB = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

Path(os.environ["START_RECORD"]).write_text(json.dumps([
    str(Path(__file__).resolve()), os.getcwd(), sys.argv[1:], os.environ["PEAR_PORT"]
]))
sys.exit(int(os.environ["START_EXIT"]))
"""


class Start(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(cls.enterClassContext(tempfile.TemporaryDirectory(prefix="pear start "))).resolve()
        cls.cli = cls.work / "bin/pear-admin-laravel"
        cls.project = cls.work / "demo-admin"
        cls.launcher = cls.project / "tools/pear-local"
        subprocess.run([ROOT / cls.cli.name, "install", "--bin-dir", cls.cli.parent], cwd=cls.work,
                       check=True, stdout=subprocess.DEVNULL, timeout=90)
        cls.instructions = subprocess.check_output([cls.cli, "init", cls.project.name, "--minimal"],
                                                    cwd=cls.work, text=True, timeout=180)
        cls.launcher.write_text(STUB)
        cls.launcher.chmod(0o755)

    def setUp(self):
        self.record = self.work / self.id()

    def start(self, directory, status=0):
        env = dict(os.environ, START_RECORD=str(self.record), START_EXIT=str(status), PEAR_PORT="19765")
        result = subprocess.run([self.cli, "start"], cwd=directory, env=env, capture_output=True,
                                stdin=subprocess.DEVNULL, text=True, timeout=15)
        self.assertNotIn("Traceback", result.stderr)
        return result

    def test_init_prints_installed_command(self):
        self.assertIn("cd demo-admin\npear-admin-laravel start", self.instructions)

    def test_start_forwards_arguments_environment_and_exit_code(self):
        for status in (0, 37):
            with self.subTest(status=status):
                result = self.start(self.project, status)
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertEqual(json.loads(self.record.read_text()),
                                 [str(self.launcher), str(self.project), ["start"], "19765"])
                self.record.unlink()

    def test_non_project_does_not_execute_a_lookalike_launcher(self):
        rogue = self.work / "other/tools/pear-local"
        rogue.parent.mkdir(parents=True)
        rogue.write_text(STUB)
        rogue.chmod(0o755)
        self.assertNotEqual(self.start(rogue.parents[1]).returncode, 0)
        self.assertFalse(self.record.exists())

    def test_missing_and_linked_launchers_are_rejected(self):
        outside = self.work / "elsewhere"
        self.launcher.rename(outside)
        self.addCleanup(outside.replace, self.launcher)
        self.assertNotEqual(self.start(self.project).returncode, 0)
        self.launcher.symlink_to(outside)
        self.assertNotEqual(self.start(self.project).returncode, 0)
        self.assertFalse(self.record.exists())


if __name__ == "__main__":
    unittest.main()

"""Check server discovery using temporary executables, without initializing clusters."""

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import pear_postgres
else:
    import pear_postgres


class PostgresDiscovery(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.data = self.root / "pgdata"
        self.enterContext(patch.dict(os.environ, {"PATH": ""}, clear=True))
        self.enterContext(patch.object(pear_postgres, "SYSTEM_LOCATIONS", ()))

    def installation(self, location, version="18.6", *, client_only=False):
        directory = self.root / location / "bin"
        directory.mkdir(parents=True)
        for name in ("postgres", "initdb", "pg_ctl", "psql", "createdb"):
            if name == "postgres" and client_only:
                continue
            path = directory / name
            path.write_text(f'#!/bin/sh\n[ "$1" = "--version" ] || exit 1\necho "{name} (PostgreSQL) {version}"\n')
            path.chmod(0o755)
        return directory

    def discover(self):
        return pear_postgres.discover(self.root, self.data)

    def test_libpq_first_and_homebrew_symlinks_point_to_distinct_installations(self):
        client = self.installation("libpq", client_only=True)
        server = self.installation("Cellar/postgresql@14/14.24_1", "14.24 (Homebrew)")
        links = self.root / "bin"
        links.mkdir()
        for file in server.iterdir():
            (links / file.name).symlink_to(client / file.name if file.name != "postgres" else file)
        os.environ["PATH"] = os.pathsep.join(map(str, [client, links]))
        self.assertEqual(self.discover(), server)
        self.assertFalse(self.data.exists())

    def test_explicit_override_wins_but_never_silently_falls_back(self):
        local = self.installation("target/reference-tools/postgresql-18.6")
        custom = self.installation("custom")
        os.environ["PATH"] = str(custom)
        self.assertEqual(self.discover(), local)
        os.environ["PEAR_PG_BIN"] = str(custom)
        self.assertEqual(self.discover(), custom)
        for tool in ("postgres", "initdb", "pg_ctl", "createdb", "psql"):
            with self.subTest(tool=tool):
                (custom / tool).chmod(0o644)
                with self.assertRaisesRegex(ValueError, "PEAR_PG_BIN.*" + tool):
                    self.discover()
                (custom / tool).chmod(0o755)

    def test_existing_cluster_requires_its_own_major_version(self):
        wrong = self.installation("target/reference-tools/postgresql-18.6")
        right = self.installation("server", "14.24")
        self.data.mkdir()
        version = self.data / "PG_VERSION"
        version.write_text("14\n")
        os.environ["PATH"] = str(right)
        self.assertEqual(self.discover(), right)
        os.environ["PEAR_PG_BIN"] = str(wrong)
        with self.assertRaisesRegex(ValueError, "PostgreSQL 14.*18"):
            self.discover()
        self.assertEqual(version.read_text(), "14\n")
        version.write_text("")
        with self.assertRaisesRegex(ValueError, "PG_VERSION"):
            self.discover()

    def test_detects_versioned_installations_outside_path_in_numeric_order(self):
        self.installation("versions/9")
        server = self.installation("versions/18")
        with patch.object(pear_postgres, "SYSTEM_LOCATIONS", [str(self.root / "versions/*/bin")]):
            self.assertEqual(self.discover(), server)

    def test_unusable_servers_are_skipped_and_client_only_error_is_actionable(self):
        broken = self.installation("broken")
        (broken / "postgres").write_text("#!/bin/sh\nexit 1\n")
        client = self.installation("libpq", client_only=True)
        os.environ["PATH"] = os.pathsep.join(map(str, [broken, client]))
        with self.assertRaisesRegex(ValueError, "libpq.*PEAR_PG_BIN"):
            self.discover()
        server = self.installation("working")
        os.environ["PATH"] += os.pathsep + str(server)
        self.assertEqual(self.discover(), server)


if __name__ == "__main__":
    unittest.main()

"""Verify generator and launcher settings without connecting to user databases."""
import json
import os
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from .pear_settings import Settings
else:
    from pear_settings import Settings


class LauncherSettings(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(os.environ, {}, clear=True))
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.private = self.root / "storage/pear-local"
        self.enterContext(patch.object(sys, 'path', [str(Path(__file__).parent), *sys.path]))
        self.cli = runpy.run_path(str(Path(__file__).with_name("pear-local")))

    def test_old_projects_keep_their_original_defaults(self):
        settings = Settings.load(self.private)
        self.assertEqual(settings.url("secret"), "postgres://pear_local:secret@127.0.0.1:15433/pear_app")
        self.assertEqual(settings.http_port, 18082)
        self.assertFalse(self.private.exists())

    def test_private_configuration_and_port_overrides(self):
        data = dict(mode="external", host="::1", username="dev-user", password="a@b#c:/? +字", database="custom")
        config = Settings.parse(data)
        self.assertEqual(config.url(config.password), "postgres://dev-user:a%40b%23c%3A%2F%3F%20%2B%E5%AD%97@[::1]:5432/custom")
        self.assertNotIn(config.password, repr(config))
        config.save(self.root)
        path = self.private / "settings.json"
        self.assertEqual(path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.private.stat().st_mode & 0o777, 0o700)
        self.assertEqual(Settings.load(self.private), config)
        os.environ.update(PEAR_PORT="19085", PEAR_PG_PORT="16540")
        runtime = Settings.load(self.private)
        self.assertEqual((runtime.http_port, runtime.db_port), (19085, 16540))
        self.assertEqual(json.loads(path.read_bytes())["db_port"], 5432)
        path.chmod(0o644)
        with self.assertRaisesRegex(ValueError, "chmod 600"):
            Settings.load(self.private)

    def test_invalid_config_cannot_redirect_or_target_reserved_databases(self):
        for data in [
            {"mode": "unknown"}, {"mode": "external"}, {"username": "pg_reserved"},
            {"username": "-h"}, {"database": "postgres"}, {"database": "template0"},
            {"database": "pear_test_oops"}, {"database": "name' OR '1'='1"}, {"database": None},
            {"host": "localhost:5432"}, {"host": "localhost?host=example"}, {"host": "wrong@host"},
            {"host": "192.0.2.1"}, {"password": "one\ntwo"}, {"password": "a\0b"},
            {"db_port": 18082}, {"db_port": 0}, {"http_port": 65536}, {"http_port": True},
            {"password": 5}, {"db_port": "1 -h host"}, {"extra": "unexpected"},
        ]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                Settings.parse(data)

    def test_external_test_configuration_cannot_use_application_credentials(self):
        external = Settings.parse(dict(mode="external", database="crm", username="user", host="db.local", password="demo"))
        os.environ["PEAR_TEST_PG_PORT"] = "18888"
        setup = self.cli["connection"]
        with patch.dict(setup.__globals__, PRIVATE=self.private):
            test = setup(external, "pear_auth")
        self.assertEqual(test.mode, "local")
        self.assertEqual(test.host, "127.0.0.1")
        self.assertEqual(test.db_port, 18888)
        self.assertTrue(test.database.startswith("pear_test_"))
        self.assertEqual(test.password, "")
        self.assertEqual(test.username, "pear_local")

    def test_unrecognized_existing_data_is_not_initialized(self):
        data = self.private / "pgdata"
        data.mkdir(parents=True)
        path = data / "keep"
        path.write_text("preserve")
        init = self.cli["postgres"]
        with patch.dict(init.__globals__, PRIVATE=self.private), self.assertRaisesRegex(ValueError, "PG_VERSION"):
            init(Settings.parse({}), "test")
        self.assertEqual(path.read_text(), "preserve")


if __name__ == "__main__":
    unittest.main()

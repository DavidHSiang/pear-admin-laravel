"""Run with Python 3.11+, Cargo and a complete clone including the v1.0 baseline."""

import hashlib
import io
import itertools
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import patch
import zipfile

if __package__:
    from .scaffold import catalog, project, registration, source
else:
    from scaffold import catalog, project, registration, source

ROOT = Path(__file__).resolve().parents[1]
DEFAULTS = frozenset({"dict", "photo", "mail", "log", "monitor"})
PACKAGES = DEFAULTS | {"helloworld", "replacePage", "giftManager", "realip"}
CRATES = {"lettre": "mail", "xmlparser": "photo", "libc": "monitor", "sysinfo": "monitor"}
TABLES = {
    "dict": {"admin_dict_type", "admin_dict_data"}, "photo": {"admin_photo"},
    "mail": {"admin_mail"}, "log": {"admin_admin_log"}, "giftManager": {"admin_gift"},
}
POWERS = {
    "dict": {44, 45, 46, 47}, "photo": {17, 18, 31, 32}, "log": {13},
    "mail": {57, 58, 59}, "monitor": {12},
}
ROUTES = {
    "dict": "/system/dict/", "photo": "/system/file/", "mail": "/system/mail/", "log": "/system/log/",
    "monitor": "/system/monitor/", "giftManager": "/system/gift/", "helloworld": "/hello_world/",
}


def archive(ref, *paths):
    data = subprocess.check_output(["git", "archive", "--format=zip", "-0", ref, "--", *paths], cwd=ROOT)
    return zipfile.ZipFile(io.BytesIO(data))


def assets(path):
    return {file.relative_to(path).as_posix(): file.read_bytes()
            for folder in ("resources/views", "public/static")
            for file in (path / folder).rglob("*") if file.is_file() and not catalog.excluded(file.relative_to(path))}


class ScaffoldTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with archive("0c7debc") as starter:
            cls.paths = {name for name in starter.namelist() if not name.endswith("/")}
            cls.instructions = {
                name: starter.read(name) for name in cls.paths
                if name.startswith(".agents/") or name in {"AGENTS.md", "CLAUDE.md"}
            }
        with archive("v1.0", "resources/pear/seed.json") as release:
            cls.seed = json.loads(release.read("resources/pear/seed.json"))
        cls.core = json.loads((ROOT / "resources/pear/seed.json").read_text())
        cls.cargo = (ROOT / "Cargo.toml").read_text()
        cls.library = ROOT / "plugins"
        cls.packages = catalog.discover(cls.library)
        cls.menus, cls.assets, cls.tests, cls.migrations = {}, {}, {}, {}
        for key in PACKAGES:
            path = cls.packages[key].path
            cls.assets[key] = assets(path)
            cls.tests[key] = {file.relative_to(cls.library).as_posix() for file in (path / "tests").glob("*.rs")}
            cls.migrations[key] = {p.name for p in (path / "database/migrations").glob("*.sql")}
            if (path / "permissions/menu.json").exists():
                cls.menus[key] = json.loads((path / "permissions/menu.json").read_text())

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.parent = Path(directory.name).resolve()

    def assert_seed(self, selected):
        # Compare the core + plugin menus with v1, independently of the renderer.
        powers = list(self.core["powers"])
        grants = {role["code"]: list(role["power_ids"]) for role in self.core["roles"]}
        for key in selected & DEFAULTS:
            menu = self.menus[key]
            self.assertEqual({row["id"] for row in menu["powers"]}, POWERS[key])
            powers.extend(menu["powers"])
            for role in menu["roles"]:
                grants[role["code"]].extend(role["power_ids"])
        omitted = set().union(*(POWERS[key] for key in DEFAULTS - selected))
        self.assertEqual(sorted(powers, key=lambda row: row["id"]),
                         sorted((p for p in self.seed["powers"] if p["id"] not in omitted), key=lambda row: row["id"]))
        for role in self.seed["roles"]:
            self.assertEqual(sorted(grants[role["code"]]), sorted(set(role["power_ids"]) - omitted))

    def assert_publication(self, selected, files):
        registry = files["plugins/mod.rs"].decode()
        ids = re.findall(r'\bid: "([^"]+)"', registry)
        self.assertCountEqual(ids, selected)
        self.assertCountEqual(re.findall(r'#\[path = "([^"/]+)/src/mod.rs"\]', registry), selected)
        tests = files["tests/pear_packages.rs"].decode()
        registered_tests = re.findall(r'#\[path = "\.\./plugins/([^"]+)"\]', tests)
        self.assertCountEqual(registered_tests, [name for key in selected for name in self.tests[key]])
        migrations = "\n".join(value.decode() for path, value in files.items() if path.startswith("database/migrations/"))
        for key in PACKAGES:
            menu = f"{key}/permissions/menu.json"
            self.assertEqual(menu in registry, key in selected and key in self.menus, key)
            self.assertEqual(menu in migrations, key in selected and key in self.menus, key)
            for name in self.migrations[key]:
                self.assertEqual(f"{key}/database/migrations/{name}" in migrations, key in selected, key)
        for consumer in selected & {"mail", "realip"}:
            if "log" in selected:
                self.assertLess(ids.index("log"), ids.index(consumer))
        self.assertEqual("plugins.photo.profile_script" in registry, "photo" in selected)
        self.assertEqual("plugins.log.profile_panel" in registry, "log" in selected)
        expected = {path: value for key in selected for path, value in self.assets[key].items()}
        published = {path for path in files if path.startswith(("resources/views/", "public/static/"))}
        self.assertEqual(published, set(expected))
        for path in published:
            self.assertTrue(files[path] == expected[path], path)
        self.assertTrue(self.paths.isdisjoint(files), "a plugin would replace part of the Laravel starter")

    def test_all_combinations(self):
        # Exercise the same renderers as init without resolving Cargo or copying the core 384 times.
        valid = rejected = 0
        keys = sorted(PACKAGES)
        for flags in itertools.product((False, True), repeat=len(keys)):
            selected = frozenset(itertools.compress(keys, flags))
            with self.subTest(modules=sorted(selected)):
                if "realip" in selected and "log" not in selected:
                    with self.assertRaisesRegex(ValueError, "log"):
                        catalog.validate(self.packages, selected)
                    rejected += 1
                    continue
                catalog.validate(self.packages, selected)
                plugins = {key: self.packages[key] for key in selected}
                files = registration.render(plugins)
                self.assert_publication(selected, files)
                self.assert_seed(selected)
                manifest = tomllib.loads(registration.manifest(self.cargo, plugins))
                for crate, owner in CRATES.items():
                    self.assertEqual(crate in manifest["dependencies"], owner in selected, crate)
                valid += 1
        self.assertEqual((valid, rejected), (384, 128))

    def assert_core(self, root):
        self.assertEqual(len(self.paths), 65)
        self.assertEqual({name for name in self.paths if not (root / name).is_file()}, set())
        for name, content in self.instructions.items():
            self.assertEqual((root / name).read_bytes(), content, name)
        self.assertEqual(json.loads((root / "resources/pear/seed.json").read_bytes()), self.core)
        self.assertEqual(self.core["users"], self.seed["users"])
        self.assertEqual(self.core["depts"], self.seed["depts"])
        self.assertIn("/system/user/", (root / "src/http/handlers/pear_policy.rs").read_text())
        self.assertTrue((root / "tools/pear-local").stat().st_mode & 0o111)
        compile((root / "tools/pear-local").read_text(), "pear-local", "exec")
        for path in ("pear-admin-laravel", "tools/scaffold", "tools/reference", "storage/pear-local",
                     "public/build", ".cargo/config.local.toml", "tools/pear-mailbox"):
            self.assertFalse((root / path).exists(), path)
        private = {".env", ".git", ".planning", ".gsd", ".codex", ".impeccable", ".claude",
                   "target", "node_modules", "__pycache__", ".DS_Store"}
        for path in root.rglob("*"):
            self.assertFalse(path.is_symlink(), path)
            self.assertNotIn(path.name, private)
            self.assertFalse(path.name.startswith(".env.") and path.name != ".env.example", path)
            self.assertNotIn(path.suffix, {".log", ".bundle", ".pyc", ".sqlite", ".sqlite3"})

    def generate(self, name, selected, library=None):
        root = project.create(self.parent, name, selected, library or self.library)
        self.assertEqual(root, self.parent / name)
        self.assert_core(root)
        installed = catalog.discover(root / "plugins")
        self.assertEqual(set(installed), selected)
        self.assertEqual(catalog.enabled(root / "plugins", installed), selected & DEFAULTS)
        state = json.loads((root / "pear-project.json").read_bytes())
        self.assertEqual(state["format"], 2)
        published = {path: (root / path).read_bytes() for path in state["files"]}
        self.assert_publication(selected, published)
        for path, data in published.items():
            self.assertEqual(hashlib.sha256(data).hexdigest(), state["files"][path], path)
        for key in PACKAGES - selected:
            self.assertFalse((root / "plugins" / key).exists())
            for path in self.assets[key].keys() - published.keys():
                self.assertFalse((root / path).exists(), path)
        sources = "\n".join(p.read_text() for folder in ("src", "plugins")
                            for p in (root / folder).rglob("*.rs") if "tests" not in p.parts)
        for key, route in ROUTES.items():
            self.assertEqual(route in sources, key in selected, key)
        sql = "\n".join(path.read_text() for path in root.rglob("*.sql"))
        for key, tables in TABLES.items():
            for table in tables:
                self.assertEqual(table in sql, key in selected, table)
        self.assertEqual((root / "plugins/mail/tools/pear-mailbox").exists(), "mail" in selected)
        self.assertEqual(json.loads((root / "package-lock.json").read_text())["name"], name)
        self.assertIn(f"# {name}", (root / "README.md").read_text())
        manifest = tomllib.loads((root / "Cargo.toml").read_text())
        self.assertEqual(manifest["package"]["name"], name)
        self.assertEqual(manifest["package"]["version"], "2.0.0")
        self.assertEqual(manifest["lib"]["name"], "app")
        lock = tomllib.loads((root / "Cargo.lock").read_text())
        app, = [item for item in lock["package"] if item["name"] == name and "source" not in item]
        self.assertEqual(app["version"], manifest["package"]["version"])
        # Transitive packages may remain in the lock after their direct dependency is removed.
        self.assertEqual({dep.split()[0] for dep in app["dependencies"]}, set(manifest["dependencies"]))
        subprocess.run(["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version=1"],
                       cwd=root, check=True, stdout=subprocess.DEVNULL)
        return root

    def test_full_preserves_v1_plugin_templates_and_static_resources(self):
        root = self.generate("full-admin", PACKAGES)
        with archive("v1.0", "resources/views", "public/static") as release:
            for path in {key for files in self.assets.values() for key in files}:
                if not path.startswith("resources/views/plugins/"):
                    self.assertTrue((root / path).read_bytes() == release.read(path), path)
        self.assertTrue(self.menus["giftManager"]["manual"])

    def test_minimal(self):
        root = self.generate("minimal-admin", frozenset())
        self.assertEqual(set(p.name for p in (root / "plugins").iterdir()), {"enabled.json", "mod.rs"})
        self.assertFalse((root / "public/static/index").exists())
        self.assertFalse((root / "public/static/upload").exists())
        self.assertNotIn("SMTP", (root / "tools/pear-local").read_text())

    def test_mixed_without_logging_excludes_plugin_secrets(self):
        chosen = frozenset({"dict", "mail", "replacePage"})
        library = self.parent / "local-library"
        for key in chosen:
            shutil.copytree(self.library / key, library / key)
        for private in (".env", ".env.production", ".planning/STATE.md", "src/.codex/token"):
            path = library / "mail" / private
            path.parent.mkdir(exist_ok=True)
            path.write_text("not for distribution")
        root = self.generate("mail_admin", chosen, library)
        self.assertTrue((root / "plugins/mail/.env.example").is_file())
        self.assertFalse((root / "resources/views/system/admin_log").exists())

    def test_invalid_inputs_and_existing_destinations(self):
        for name in ("", "../escape", str(self.parent / "outside"), "a/b", "bad name", "X", "a" * 65, "deps", "test"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                project.create(self.parent, name, PACKAGES, self.library)
        for chosen in ({"unknown"}, {"realip"}):
            with self.assertRaises(ValueError):
                project.create(self.parent, "invalid", frozenset(chosen), self.library)
        self.assertEqual(list(self.parent.iterdir()), [])
        (self.parent / "existing").mkdir()
        (self.parent / "file").write_text("keep")
        (self.parent / "link").symlink_to("missing")
        for name in ("existing", "file", "link"):
            with self.subTest(name=name), self.assertRaises(FileExistsError):
                project.create(self.parent, name, PACKAGES, self.library)
        self.assertEqual((self.parent / "file").read_text(), "keep")
        self.assertEqual(list((self.parent / "existing").iterdir()), [])
        self.assertTrue((self.parent / "link").is_symlink())

    def test_failure_cleans_staging_and_destination(self):
        with patch.object(project, "_lock", side_effect=RuntimeError("Cargo failed")):
            with self.assertRaisesRegex(RuntimeError, "Cargo failed"):
                project.create(self.parent, "sample", DEFAULTS, self.library)
        self.assertEqual(list(self.parent.iterdir()), [])
        replace = Path.replace

        def fail_publication(path, dest):
            if dest == self.parent / "sample":
                raise OSError("rename failed")
            return replace(path, dest)

        with patch.object(Path, "replace", fail_publication), patch.object(project, "_lock"):
            with self.assertRaisesRegex(OSError, "rename failed"):
                project.create(self.parent, "sample", DEFAULTS, self.library)
        self.assertEqual(list(self.parent.iterdir()), [])


if __name__ == "__main__":
    unittest.main()

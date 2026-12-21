"""Plugin manifest validation, command semantics and rollback on failed synchronization."""

import argparse
from contextlib import chdir, nullcontext, redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from .scaffold import catalog, cli, lifecycle, project
else:
    from scaffold import catalog, cli, lifecycle, project


def package(folder, name, *, required=(), optional=(), default=False):
    path = folder / name
    (path / "src").mkdir(parents=True)
    (path / "src/mod.rs").write_text("pub const HOOKS: crate::plugins::Hooks = crate::plugins::Hooks::EMPTY;\n")
    (path / "plugin.toml").write_text(f'''[plugin]
id = "{name}"
name = "{name}"
version = "1.0.0"
default_enabled = {json.dumps(default)}

[dependencies]
required = {json.dumps(required)}
optional = {json.dumps(optional)}
''')
    return path


class TemporaryCatalog(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.temp = Path(directory.name).resolve()
        self.library = self.temp / "library"


class CatalogTests(TemporaryCatalog):
    def test_discovery_order_and_defaults(self):
        package(self.library, "z-base", default=True)
        package(self.library, "a", required=["z-base"])
        plugin = package(self.library, "customPage", optional=["a", "absent"])
        with (plugin / "plugin.toml").open("a") as file:
            file.write('\n[cargo.dependencies]\npng = "0.18"\nurl = { version = "2", features = ["serde"] }\n')
        (self.library / "mod.rs").write_text("// registry")
        plugins = catalog.discover(self.library)
        self.assertEqual(catalog.order(plugins), ["z-base", "a", "customPage"])
        self.assertEqual(catalog.enabled(self.library, plugins), {"z-base"})
        self.assertEqual(plugins["customPage"].cargo["url"]["features"], ["serde"])
        catalog.validate(plugins, {"customPage"})
        with self.assertRaisesRegex(ValueError, "z-base"):
            catalog.validate(plugins, {"a"})
        with self.assertRaisesRegex(ValueError, "absent"):
            catalog.validate(plugins, {"absent"})

    def test_identifiers_never_escape_or_collide(self):
        for value in ("../a", "/tmp/plugin", "hello.world", "bad name", "2bad", "", "z" * 65, None, 1):
            with self.subTest(value=value), self.assertRaises(ValueError):
                catalog.check_id(value)
        package(self.library, "my-plugin")
        package(self.library, "My_Plugin")
        with self.assertRaisesRegex(ValueError, "冲突"):
            catalog.discover(self.library)

    def test_defaults_follow_transitive_required_dependencies(self):
        package(self.library, "log")
        package(self.library, "realip", required=["log"], default=True)
        package(self.library, "article", required=["realip"], default=True)
        package(self.library, "mail", optional=["article"], default=True)
        package(self.library, "notify", required=["mail"], default=True)
        plugins = catalog.discover(self.library)
        self.assertEqual(catalog.defaults(plugins), {"mail", "notify"})
        self.assertEqual(catalog.enabled(self.library, plugins), {"mail", "notify"})
        config = cli._wizard_config(self.temp, "demo", plugins)
        self.assertEqual(set(config["features"]), {"mail", "notify"})
        self.assertEqual(set(config["plugins"]), {"log", "realip", "article"})
        self.assertIn("需先启用依赖", config["plugins"]["article"][1])
        self.assertNotIn("需先启用依赖", config["plugins"]["log"][1])
        (self.library / "enabled.json").write_text('["log","realip","article"]')
        self.assertEqual(catalog.enabled(self.library, plugins), {"log", "realip", "article"})

    def test_cycles_and_missing_providers(self):
        package(self.library, "one", required=["two"])
        with self.assertRaisesRegex(ValueError, "two"):
            catalog.discover(self.library)
        package(self.library, "two", optional=["one"])
        with self.assertRaisesRegex(ValueError, "循环"):
            catalog.discover(self.library)

    def test_invalid_manifest(self):
        path = package(self.library, "note")
        manifest = path / "plugin.toml"
        source = manifest.read_text()
        for bad in (
            source.replace('id = "note"', 'id = "different"'),
            source.replace("false", '"false"'),
            source.replace("required = []", 'required = ["a","a"]'),
            source.replace("optional = []", "optional = false"),
            source.replace("version =", "missing ="),
            source + '[cargo.dependencies]\ncrate = {path = "../outside"}',
            source + '[cargo.dependencies]\ncrate = {version = "1", features = "oops"}',
            source + '[cargo.dependencies]\n"bad key" = "1"',
        ):
            with self.subTest(manifest=bad), self.assertRaises(ValueError):
                manifest.write_text(bad)
                catalog.discover(self.library)

    def test_symlinked_package_and_nested_files_are_rejected(self):
        source = package(self.library, "local")
        (self.library / "link").symlink_to(source, target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "符号链接"):
            catalog.discover(self.library)
        (self.library / "link").unlink()
        (source / "src/link").symlink_to(self.temp / "missing")
        with self.assertRaisesRegex(ValueError, "符号链接"):
            catalog.discover(self.library)

    def test_malformed_state_fails_closed(self):
        package(self.library, "note")
        plugins = catalog.discover(self.library)
        path = self.library / "enabled.json"
        for bad in ('{', '{}', '["note","note"]', '["missing"]', '[1]'):
            with self.subTest(data=bad), self.assertRaises(ValueError):
                path.write_text(bad)
                catalog.enabled(self.library, plugins)


class LifecycleTests(TemporaryCatalog):
    def setUp(self):
        super().setUp()
        self.root = self.temp / "app"
        self.folder = self.root / "plugins"
        self.folder.mkdir(parents=True)
        self.backups = self.temp / "backups"
        self.marker = self.root / "pear-project.json"
        self.marker.write_text('{"format":2,"files":{}}')
        self.state = self.folder / "enabled.json"
        package(self.library, "log", default=True)
        package(self.library, "realip", required=["log"])
        package(self.library, "mail", optional=["log"])
        self.parser = argparse.ArgumentParser()
        lifecycle.add_parser(self.parser.add_subparsers(dest="action"))
        self.sync_patch = patch.object(project, "sync")
        self.sync = self.sync_patch.start()
        self.addCleanup(self.sync_patch.stop)

    def execute(self, *args):
        command = self.parser.parse_args(["plugin", *map(str, args)])
        with redirect_stdout(io.StringIO()) as output:
            self.assertEqual(lifecycle.run(command, self.root, self.library), 0)
        return output.getvalue()

    def test_enable_disable_never_changes_sources_or_triggers_sync(self):
        self.execute("install", "log")
        self.assertEqual(json.loads(self.state.read_text()), [])
        self.sync.assert_called_once_with(self.root)
        mod = self.folder / "log/src/mod.rs"
        code = mod.read_bytes()
        self.execute("enable", "log")
        listed = {p["id"]: p for p in json.loads(self.execute("list", "--json"))}
        self.assertTrue(listed["log"]["installed"])
        self.assertTrue(listed["log"]["enabled"])
        self.assertFalse(listed["realip"]["installed"])
        self.execute("disable", "log")
        self.assertEqual(mod.read_bytes(), code)
        self.assertEqual(json.loads(self.state.read_text()), [])
        self.sync.assert_called_once()
        self.execute("sync")
        self.assertEqual(self.sync.call_count, 2)

    def test_required_dependencies_at_install_and_runtime(self):
        with self.assertRaisesRegex(ValueError, "log"):
            self.execute("install", "realip")
        self.assertFalse((self.folder / "realip").exists())
        self.execute("install", "log")
        self.execute("install", "realip")
        with self.assertRaisesRegex(ValueError, "log"):
            self.execute("enable", "realip")
        self.execute("enable", "log")
        self.execute("enable", "realip")
        with self.assertRaisesRegex(ValueError, "realip"):
            self.execute("disable", "log")
        self.assertEqual(json.loads(self.state.read_text()), ["log", "realip"])
        self.execute("disable", "realip")
        with self.assertRaisesRegex(ValueError, "realip"):
            self.execute("uninstall", "log", "--backup-dir", self.backups)
        self.assertFalse(self.backups.exists())

    def require_log(self):
        self.execute("make", "article")
        path = self.folder / "article/plugin.toml"
        path.write_text(path.read_text().replace("required = []", 'required = ["log"]'))
        self.sync.reset_mock()

    def test_repair_new_required_dependency_by_installing_and_enabling(self):
        self.require_log()
        before = self.state.read_bytes()
        with self.assertRaisesRegex(ValueError, "--enable"):
            self.execute("install", "log")
        self.assertEqual(self.state.read_bytes(), before)
        self.assertFalse((self.folder / "log").exists())
        self.sync.assert_not_called()
        self.assertIn("已安装并启用 log", self.execute("install", "log", "--enable"))
        self.sync.assert_called_once_with(self.root)
        self.assertEqual(catalog.enabled(self.folder, catalog.discover(self.folder)), {"article", "log"})

    def test_repair_new_required_dependency_by_enabling(self):
        self.execute("install", "log")
        self.require_log()
        before = self.state.read_bytes()
        with self.assertRaisesRegex(ValueError, "log"):
            self.execute("install", "mail", "--enable")
        self.assertEqual(self.state.read_bytes(), before)
        self.assertFalse((self.folder / "mail").exists())
        self.assertIn("plugin sync", self.execute("enable", "log"))
        self.sync.assert_not_called()
        self.assertEqual(catalog.enabled(self.folder, catalog.discover(self.folder)), {"article", "log"})

    def test_repair_rolls_back_if_publication_fails(self):
        self.require_log()
        before = self.state.read_bytes()
        self.sync.side_effect = RuntimeError("failed")
        with self.assertRaisesRegex(RuntimeError, "failed"):
            self.execute("install", "--path", self.library / "log", "--enable")
        self.assertEqual(self.state.read_bytes(), before)
        self.assertFalse((self.folder / "log").exists())

    def test_install_repair_without_explicit_enabled_file(self):
        self.require_log()
        self.state.unlink()
        with self.assertRaisesRegex(ValueError, "--enable"):
            self.execute("install", "log")
        self.assertFalse(self.state.exists())
        self.execute("install", "log", "--enable")
        self.assertEqual(json.loads(self.state.read_text()), ["article", "log"])

    def test_repair_does_not_enable_disabled_consumer(self):
        self.require_log()
        self.state.write_text("[]")
        self.execute("install", "log")
        self.assertEqual(json.loads(self.state.read_text()), [])
        self.sync.assert_called_once_with(self.root)

    def test_sync_reminds_about_incremental_menus(self):
        output = self.execute("sync")
        self.assertIn("tools/pear-local artisan admin init", output)
        self.assertNotIn("--force", output)

    def test_cli_shows_recovery_errors(self):
        error = RuntimeError("sync failed")
        error.add_note("恢复 Cargo.lock 失败")
        self.sync.side_effect = error
        with (
            chdir(self.root),
            patch.object(sys, "argv", ["pear-admin-laravel", "plugin", "sync"]),
            patch.object(cli.source, "available", return_value=nullcontext(self.library)),
            redirect_stderr(io.StringIO()) as stderr,
        ):
            self.assertEqual(cli.main(), 1)
        self.assertIn("sync failed\n恢复 Cargo.lock 失败", stderr.getvalue())

    def test_failed_state_recovery_preserves_original_exception(self):
        self.require_log()
        self.sync.side_effect = RuntimeError("sync failed")
        save = lifecycle._replace

        def fail_recovery(path, content):
            if "log" not in json.loads(content):
                raise OSError("read only")
            save(path, content)

        with patch.object(lifecycle, "_replace", side_effect=fail_recovery):
            with self.assertRaisesRegex(RuntimeError, "sync failed") as error:
                self.execute("install", "log", "--enable")
        self.assertIn("enabled.json 失败 read only", cli._message(error.exception))
        self.assertFalse((self.folder / "log").exists())

    def test_make_backup_and_reinstall_custom_plugin(self):
        self.execute("make", "article")
        plugin = self.folder / "article"
        self.assertIn("article", json.loads(self.state.read_text()))
        self.assertIn("system:article:main", (plugin / "src/mod.rs").read_text())
        menu = json.loads((plugin / "permissions/menu.json").read_text())
        self.assertEqual(menu["powers"][0]["url"], "/system/article/")
        view = plugin / "resources/views/plugins/article/index.html"
        view.write_text("private work")
        with self.assertRaises(FileExistsError):
            self.execute("make", "article")
        with self.assertRaisesRegex(ValueError, "备份"):
            self.execute("uninstall", "article", "--backup-dir", self.root / "backup")
        self.assertEqual(view.read_text(), "private work")
        self.execute("uninstall", "article", "--backup-dir", self.backups)
        self.assertFalse(plugin.exists())
        self.assertNotIn("article", self.state.read_text())
        backup, = self.backups.glob("*/article")
        self.execute("install", "--path", backup)
        self.assertEqual(view.read_text(), "private work")
        self.assertEqual(json.loads(self.state.read_text()), [])

    def test_real_publication_preserves_edited_files_and_rebuilds_manifest(self):
        self.sync_patch.stop()
        (self.root / "src").mkdir()
        (self.root / "src/lib.rs").touch()
        (self.root / "Cargo.toml").write_text(
            '[package]\nname = "plugin-host"\nversion = "0.1.0"\nedition = "2024"\n'
            '[dependencies]\n# BEGIN Pear dependencies\n# END Pear dependencies\n'
        )
        self.execute("make", "article")
        registry = self.folder / "mod.rs"
        view = self.root / "resources/views/plugins/article/index.html"
        source = self.folder / "article" / view.relative_to(self.root)
        self.assertEqual(view.read_bytes(), source.read_bytes())
        self.assertIn("article/src/mod.rs", registry.read_text())
        self.assertIn("plugin-host", (self.root / "Cargo.lock").read_text())
        state = self.state.read_bytes()
        view.write_text("local edit")
        with self.assertRaisesRegex(ValueError, "index.html"):
            self.execute("uninstall", "article", "--backup-dir", self.backups)
        self.assertEqual(view.read_text(), "local edit")
        self.assertEqual(state, self.state.read_bytes())
        view.write_bytes(source.read_bytes())
        source.write_text("edited plugin source")
        self.execute("sync")
        self.assertEqual(view.read_text(), "edited plugin source")
        self.execute("uninstall", "article", "--backup-dir", self.backups)
        self.assertFalse(view.exists())
        self.assertNotIn("article", registry.read_text())
        self.assertNotIn("article", self.marker.read_text())

    def test_failed_sync_restores_exact_bytes_and_installed_sources(self):
        self.sync.side_effect = RuntimeError("build failed")
        with self.assertRaisesRegex(RuntimeError, "build failed"):
            self.execute("install", "mail")
        self.assertEqual(list(self.folder.iterdir()), [])
        package(self.folder, "mail")
        self.state.write_text('[ "mail" ]\n')
        old = self.state.read_bytes()
        with self.assertRaisesRegex(RuntimeError, "build failed"):
            self.execute("uninstall", "mail", "--backup-dir", self.backups)
        self.assertEqual(self.state.read_bytes(), old)
        self.assertTrue((self.folder / "mail/src/mod.rs").is_file())
        self.assertEqual(list(self.root.glob(".pear-plugin-*")), [])

    def test_make_rejects_core_routes_and_existing_plugin_permissions(self):
        seed = self.root / "resources/pear/seed.json"
        seed.parent.mkdir(parents=True)
        seed.write_text('{"powers":[{"url":null},{"url":"/system/user/"}]}')
        manager = package(self.folder, "giftManager")
        (manager / "permissions").mkdir()
        (manager / "permissions/menu.json").write_text('{"powers":[{"code":"system:gift:main"}]}')
        for key in ("user", "gift"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "同名"):
                self.execute("make", key)
            self.assertFalse((self.folder / key).exists())
        self.sync.assert_not_called()

    def test_untrusted_paths_and_invalid_project(self):
        for args in (("make", "../escape"), ("enable", "missing"), ("install", "missing"),
                     ("install",), ("install", "mail", "--path", self.library / "log")):
            with self.subTest(args=args), self.assertRaises(ValueError):
                self.execute(*args)
        self.assertEqual(list(self.folder.iterdir()), [])
        self.marker.write_text('{"format":1}')
        with self.assertRaises(ValueError):
            self.execute("install", "mail")
        self.marker.unlink()
        self.assertIn("未安装", self.execute("list"))
        with self.assertRaises(ValueError):
            self.execute("make", "article")
        self.sync.assert_not_called()

    def test_concurrent_commands_do_not_overwrite_state(self):
        with lifecycle._locked(self.folder):
            with self.assertRaisesRegex(RuntimeError, "正在处理"):
                self.execute("install", "mail")
        self.sync.assert_not_called()
        self.assertEqual(list(self.folder.iterdir()), [])


if __name__ == "__main__":
    unittest.main()

"""Exercise the real publisher against a writable project, including I/O failures."""
import json
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch

if __package__:
    from .scaffold import project
    from .test_lifecycle import package
else:
    from scaffold import project
    from test_lifecycle import package


class Publishing(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.plugins = self.root / "plugins"
        self.example = package(self.plugins, "demo", default=True)
        self.public = self.example / "public/static/demo"
        self.public.mkdir(parents=True)
        (self.public / "index.js").write_text("v1")
        self.manifest = self.root / "Cargo.toml"
        self.manifest.write_text('[dependencies]\nurl = "2"\n# BEGIN Pear dependencies\n# END Pear dependencies\n')
        (self.root / "pear-project.json").write_text('{"format":2}')
        project.sync(self.root, resolve=False)

    def snapshot(self):
        return {p.relative_to(self.root): p.read_bytes() for p in self.root.rglob("*") if p.is_file()}

    def test_equivalent_cargo_specs_and_user_edits(self):
        with (self.example / "plugin.toml").open("a") as f:
            f.write('\n[cargo.dependencies]\nurl={version="2"}\npng="0.18"\n')
        project.sync(self.root, resolve=False)
        self.assertEqual(self.manifest.read_text().count("url"), 1)
        self.manifest.write_text(self.manifest.read_text().replace("0.18", "0.19"))
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "插件依赖区"):
            project.sync(self.root, resolve=False)
        self.assertEqual(self.snapshot(), before)

    def test_private_nested_files_never_published(self):
        for name in [".env", ".env.local", ".env.example", ".git/config", "target/key"]:
            file = self.public / "nested" / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("private")
        project.sync(self.root, resolve=False)
        self.assertFalse((self.root / "public/static/demo/nested").exists())

    def test_obstructed_parent_has_no_side_effects(self):
        (self.root / "resources").write_text("retained")
        views = self.example / "resources/views"
        views.mkdir(parents=True)
        (views / "demo.html").write_text("demo")
        (self.public / "index.js").write_text("v2")
        before = self.snapshot()
        with self.assertRaisesRegex(ValueError, "目录被占用"):
            project.sync(self.root, resolve=False)
        self.assertEqual(self.snapshot(), before)

    def test_write_failure_restores_changed_and_deleted_files(self):
        (self.public / "index.js").unlink()
        (self.public / "more.js").write_text("v2")
        package(self.plugins, "extra")
        before = self.snapshot()
        put = project._put

        def fail(path, value):
            if path.name == "pear-project.json":
                raise OSError("write failed")
            put(path, value)

        with patch.object(project, "_put", side_effect=fail), self.assertRaisesRegex(OSError, "write failed"):
            project.sync(self.root, resolve=False)
        self.assertEqual(self.snapshot(), before)

    def test_default_plugin_waits_for_nondefault_dependency(self):
        package(self.plugins, "base")
        package(self.plugins, "middle", required=["base"], default=True)
        package(self.plugins, "leaf", required=["middle"], default=True)
        dest = project.create(self.root, "example", frozenset(["base", "middle", "leaf", "demo"]), self.plugins)
        self.assertEqual(json.loads((dest / "plugins/enabled.json").read_bytes()), ["demo"])


if __name__ == "__main__":
    unittest.main()

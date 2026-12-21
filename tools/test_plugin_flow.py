"""End-to-end lifecycle in a generated application and an isolated PostgreSQL cluster."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

if __package__:
    from .test_v1_upgrade import ROOT, postgres
else:
    from test_v1_upgrade import ROOT, postgres


class PluginFlow(unittest.TestCase):
    def test_lifecycle(self):
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("PG", "PEAR_", "APP_", "DB_", "DATABASE_", "MAIL_", "SESSION_"))}
        with tempfile.TemporaryDirectory(prefix="pear-flow-") as tmp:
            work = Path(tmp).resolve()
            env.update(CARGO_BUILD_BUILD_DIR=str(ROOT / "target"), CARGO_TARGET_DIR=str(work / "target"),
                       CARGO_INCREMENTAL="0")
            cli = work / "bin/pear-admin-laravel"
            project = work / "extension-site"
            exe = work / "target/debug/extension-site"

            def run(*cmd, cwd=project):
                return subprocess.check_output(cmd, cwd=cwd, env=env, text=True)

            def plugin(*args):
                return run(cli, "plugin", *args)

            run(ROOT / cli.name, "install", "--bin-dir", cli.parent, cwd=work)
            run(cli, "init", project, "--minimal", cwd=work)
            shutil.copy(ROOT / "tools/scaffold/integration/lifecycle.rs", project / "tests/lifecycle.rs")
            with postgres(work, env) as sql:
                env["APP_BASE_PATH"] = str(project)

                def build():
                    run("cargo", "fmt", "--check")
                    run("cargo", "build", "--locked", "--quiet")
                    run(exe, "migrate", "--force")

                def verify(expected):
                    env["PEAR_EXPECT"] = ",".join(expected)
                    states = json.loads(plugin("list", "--json"))
                    self.assertEqual({p["id"] for p in states if p["enabled"]}, set(expected))
                    auth = run(exe, "check", "auth")
                    for name in ("dict", "article"):
                        self.assertEqual(f"/system/{name}/" in auth, name in expected)
                    run("cargo", "test", "--locked", "--test", "lifecycle", "--quiet", "--", "--nocapture")

                build()
                self.assertEqual(sql("SELECT to_regclass('admin_dict_type') IS NULL"), "t")
                plugin("install", "dict")
                plugin("make", "article")
                build()
                verify(["article"])
                menu = project / "plugins/article/permissions/menu.json"
                data = json.loads(menu.read_bytes())
                first = data["powers"][0]
                data["powers"].append(dict(first, id=9901, name="Edit", parent_id=first["id"],
                                           code="system:article:edit", type="2", url=""))
                menu.write_text(json.dumps(data))
                plugin("sync")
                build()
                for _ in range(2):
                    run(exe, "admin", "init")
                self.assertEqual(sql("""SELECT count(*) FROM admin_power p
                    JOIN pear_plugin_powers o ON p.id=o.power_id
                    WHERE o.plugin_id='article' AND p.code='system:article:edit'"""), "1")
                sql("INSERT INTO admin_dict_type(type_name,type_code,enable) VALUES ('Preserve','v2',1)")
                plugin("enable", "dict")
                verify(["article", "dict"])
                plugin("disable", "dict")
                verify(["article"])
                for name in ("dict", "article"):
                    plugin("uninstall", name, "--backup-dir", work / "backups")
                    self.assertFalse((project / "plugins" / name).exists())
                build()
                verify([])
                self.assertEqual(sql("SELECT count(*) FROM admin_dict_type WHERE type_code='v2'"), "1")
                plugin("install", "dict")
                plugin("install", "--path", next((work / "backups").glob("article-*/article")))
                plugin("enable", "article")
                plugin("enable", "dict")
                build()
                verify(["article", "dict"])
                self.assertEqual(sql("SELECT count(*) FROM admin_dict_type WHERE type_code='v2'"), "1")
                self.assertEqual(sql("SELECT count(*) FROM admin_power WHERE code='system:article:main'"), "1")
                run("cargo", "test", "--locked", "--test", "pear_access", "--quiet", "--", "--test-threads=1")


if __name__ == "__main__":
    unittest.main()

"""Install the pinned gift plugin using its own Alembic migration in an empty fixture."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace

import flask_fixture as fixture
import registration


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("batch")
    args = cli.parse_args()
    archive = Path(os.environ.get("REF_ARCHIVE_ROOT", fixture.TOOLS/".local/archive")).resolve()
    run = archive.parent/"runs"/args.batch
    evidence = archive/args.batch
    if evidence.resolve().parent != archive:
        cli.error("Invalid batch")
    ctx = SimpleNamespace(batch=args.batch, run_dir=run, archive_dir=evidence)
    registration._identity(ctx)
    target = evidence/"plugins/gift-migration.json"
    recorded = []
    python = fixture.generation(ctx)/"venv/bin/python"
    repo = fixture.prepare_source(ctx)
    with tempfile.TemporaryDirectory(prefix="plugin-migration-", dir=run) as work:
        scratch = Path(work)
        archive_path = scratch/"source.tar"
        with archive_path.open("xb") as stream:
            subprocess.run(["git","--no-replace-objects","-C",repo,"archive",fixture.COMMIT], stdout=stream, check=True)
        path = registration._fixture(scratch, "gift", archive_path, ["giftManager"], None)
        for action in (["db","init"], ["db","migrate"], ["db","upgrade"], ["admin","init"], ["gift","init"]):
            step, _ = registration._run(python, path, "-".join(action), action)
            if step["exit"] != 0:
                raise RuntimeError(f"Command failed: {action} ({step['exit']})")
            recorded.append({"argv":action, "exit":step["exit"]})
        with closing(fixture.db(path)) as db:
            gift = list(db.execute("SELECT id,key,content,enable,used FROM admin_gift ORDER BY id"))
            assert gift == [(0,"myTestCode","8折优惠",1,0),(1,"DisableCode","1折优惠",0,0)]
            menus = list(db.execute("SELECT name,code,parent_id FROM admin_power WHERE code LIKE 'system:gift:%' ORDER BY id"))
            assert len(menus) == 4
            parent = db.execute("SELECT id FROM admin_power WHERE code='system:gift:main'").fetchone()[0]
            assert all(r[2] == parent for r in menus[1:])
            assert db.execute("SELECT COUNT(*) FROM alembic_version").fetchone() == (1,)
    fixture.write_json(target, {"batch":args.batch,"commit":fixture.COMMIT,"plugin":"giftManager",
        "commands":recorded, "source":"empty SQLite", "gift_rows":gift,"menu_permissions":menus})
    print("Verified gift plugin migration, four permissions and two seed rows")


if __name__ == "__main__":
    main()

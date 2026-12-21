"""Verify a captured pair of browser mail workflows without starting any services."""
import argparse
import hashlib
import json
from pathlib import Path
import struct


def verify(folder):
    data=json.loads((folder/"mail.json").read_text())
    assert data["browser"] == "148.0.7778.96"
    assert {r["size"] for r in data["cases"]} == {"desktop","narrow"} and len(data["cases"]) == 2
    for case in data["cases"]:
        assert case["match"]
        for flavor in ["flask","rust"]:
            observation=case[flavor]
            assert observation["sent"] == {"status":200,"feedback":{"success":True,"msg":"增加成功"}}
            assert observation["failure"] == {"status":200,"feedback":{"success":True,"msg":"发送失败，请检查日志。"}}
            assert observation["received"] == {"envelope_to":["first@localhost.invalid","second@localhost.invalid"],
                "sender":"reference@localhost.invalid","subject":"收件箱验收 "+case["size"],"html":"本地 SMTP 验收邮件"}
            assert observation["listed"] == 1 and observation["afterRemoval"] == observation["afterFailure"] == 0
            assert observation["removed"] == {"success":True,"msg":"删除成功"} and observation["failureLog"]
            assert not observation["failureDialogOpen"]
            shots=observation["screenshots"]
            assert set(shots) == {"sent","refused","refusedMessage"}
            for shot in shots.values():
                name=shot["file"]
                assert Path(name).name == name and name.startswith(case["size"]+"-"+flavor+"-")
                raw=(folder/name).read_bytes()
                assert hashlib.sha256(raw).hexdigest()==shot["sha256"]
                assert struct.unpack(">II",raw[16:24])==(case["viewport"]["width"],case["viewport"]["height"])
    print("Verified both SMTP sinks, 4 browser workflows, and 12 screenshot checksums")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    verify(parser.parse_args().folder)

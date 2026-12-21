"""Seal, verify, resolve, and move the two independent Pear browser runs."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import struct
import tempfile

ROOT = Path(__file__).resolve().parents[2]
DOC = ROOT/"docs/reference"
SEAL = DOC/"replay-manifest.json"
COMMIT = "97eda740fee635740f145757a6ced9488f9e6174"
PROFILES = ("default","helloworld","replacePage","realip","giftManager","restored")
VIEWS = {"desktop":(1440,900),"narrow":(390,844)}
CORE = {"guest-login","admin-shell","welcome","user","power","role","dept","dict","monitor","log","mail","file","profile",
        "change-password","user-add-modal","shell-user-tab","role-create-refresh-delete","monitor-two-polls","no-role-denied"}
PUBLIC = ("inventory.json","authenticated-results.json","guest/comparison.json","plugin-cases.json",
          "journeys/journeys.json","journeys/payloads.json","journeys/organization.json","key/guest-desktop.png","key/workbench-narrow.png",
          "key/profile-after-refresh.png","key/plugin-result.png")


def require(ok, message):
    if not ok: raise ValueError(str(message))


def read(path): return json.loads(path.read_text())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def checked(root, name):
    path = Path(name)
    require(not path.is_absolute() and ".." not in path.parts and "." not in path.parts and path.parts,
            f"Unsafe evidence path: {name}")
    item = root/path
    require(item.resolve()==item and item.is_file(),f"Missing or linked evidence: {name}")
    return item


def image_shape(path):
    data = path.read_bytes()[:24]
    require(len(data)==24 and data[:8]==bytes.fromhex("89504e470d0a1a0a") and data[12:16]==b"IHDR",f"Invalid PNG: {path.name}")
    return struct.unpack(">II",data[16:24])


def load_run(root, name, profile):
    folder = Path(name).parent
    data = read(checked(root, name))
    require(data["profile"]==profile and bool(data["browser"]),name)
    require("session" in data["context"].lower(),f"Missing identity provenance: {name}")
    by_case, artifacts = {},{name}
    for case in data["cases"]:
        size, key = case["size"],case["name"]
        cid = f"{size}/{key}"
        require(size in VIEWS and cid not in by_case,f"Duplicate case: {cid}")
        by_case[cid] = case
        for target in ("flask","rust"):
            record = case[target]
            screen = record["screenshot"]
            require(screen == f"{size}-{key}-{target}.png",cid)
            path = checked(root,folder/screen)
            require(image_shape(path)==VIEWS[size] and digest(path)==record["sha256"],f"Screenshot mismatch: {path}")
            require(str(record["path"]).startswith("/") and isinstance(record["status"],int),cid)
            require(isinstance(record["responses"],list) and isinstance(record["action"],dict),cid)
            for response in record["responses"]:
                require(set(response) == {"method","path","status"} and 100<=response["status"]<=599,cid)
            artifacts.add(str(folder/screen))
            if key == "role-create-refresh-delete":
                act = record["action"]
                require(act.get("visibleAfterRefresh") and act["remaining"]==0 and
                        act["create"]=="添加角色成功" and act["remove"]=="角色删除成功",cid)
                require(act["refreshScreenshot"]==f"{size}-{key}-refresh-{target}.png",cid)
                refresh = checked(root,folder/act["refreshScreenshot"])
                require(image_shape(refresh)==VIEWS[size] and digest(refresh)!=record["sha256"],cid)
                artifacts.add(str(folder/act["refreshScreenshot"]))
    require(bool(by_case) and {c["size"] for c in by_case.values()}==set(VIEWS),name)
    if "desktop/admin-shell" in by_case:
        for size in VIEWS:
            require(CORE.issubset({r["name"] for r in by_case.values() if r["size"]==size}),f"Incomplete default coverage: {name}")
        require({c["role"] for c in by_case.values()}=={"guest","admin","test","wind"},name)
    return data,by_case,artifacts


def material(root, runs, paths):
    files = set(paths)
    parsed = {}
    for label,run in runs.items():
        data,cases,assets = load_run(root,run["observation"],run["profile"])
        parsed[label] = (data,cases)
        files |= assets
    for a,b in [("default-first","default-repeat"),("plugin-giftManager","gift-repeat")]:
        first,repeat = parsed[a],parsed[b]
        require(first[0]["capturedAt"]!=repeat[0]["capturedAt"],f"Reused capture {a} / {b}")
        require(set(first[1]) == set(repeat[1]),f"Missing repeated case {b}")
        for cid,original in first[1].items():
            rerun=repeat[1][cid]
            require(original["role"]==rerun["role"] and original["flask"]["path"]==rerun["flask"]["path"],cid)
            require(original["flask"]["status"]==rerun["flask"]["status"],cid)
        require(any(first[1][cid]["flask"]["sha256"]!=repeat[1][cid]["flask"]["sha256"] for cid in first[1]),f"Missing independent original images: {a}")
    published = read(DOC/"authenticated-results.json")
    current = parsed["default-repeat"]
    require(current[0]["capturedAt"]==published["captured_at"],"Public summary names another capture")
    require(len(current[1])==len(published["cases"]),"Public case count")
    for case in published["cases"]:
        row = current[1][case["viewport"]+"/"+case["case"]]
        for prefix,actor in [("original","flask"),("rust","rust")]:
            require(case[prefix+"_sha256"]==row[actor]["sha256"] and case[prefix+"_status"]==row[actor]["status"]
                    and case[prefix+"_actions"]==row[actor]["action"],f"Public summary mismatch: {row['name']}")
    result = read(checked(root,"parity/routes.json"))
    require(result["commit"]==COMMIT and set(result["profiles"])==set(PROFILES) and result["static_files"]==971,"Route coverage")
    require(all(c["flask"]==c["rust"] for p in result["profiles"].values() for c in p["cases"]),"HTTP difference")
    for size in VIEWS:
        for flavor in ("flask","rust"):
            for label in ("plugin-giftManager","gift-repeat"):
                gift=parsed[label][1][size+"/gift-lifecycle"][flavor]["action"]
                require(gift["afterRefresh"] and gift["afterDelete"]==0 and len(gift["steps"])==5,label)
            ip=parsed["plugin-realip"][1][size+"/proxy-operation-log"][flavor]["action"]
            require(ip["observedSource"]=="192.0.2.24","Forwarded request not observed")
    archive_images={"key/guest-desktop.png":Path(runs["default-repeat"]["observation"]).parent/"desktop-guest-login-flask.png",
                    "key/workbench-narrow.png":Path(runs["default-repeat"]["observation"]).parent/"narrow-admin-shell-flask.png",
                    "key/plugin-result.png":Path(runs["plugin-giftManager"]["observation"]).parent/"desktop-gift-list-flask.png",
                    "key/profile-after-refresh.png":Path("parity/journeys/personal-flask.png")}
    for shared,raw in archive_images.items():
        require(digest(checked(DOC,shared))==digest(checked(root,raw)),f"Image source mismatch: {shared}")
    for fname in ("journeys.json","payloads.json","organization.json","workbench-flask.png","workbench-rust.png","personal-flask.png","personal-rust.png"):
        name="parity/journeys/"+fname
        require(digest(checked(root,name))==digest(checked(DOC,"journeys/"+fname)),name)
        files.add(name)
    return parsed,{name:digest(checked(root,name)) for name in sorted(files)}


def seal(root,args):
    runs = {key:{"profile":profile,"observation":path+"/observations.json"} for key,profile,path in
            [("default-first","default",args.first),("default-repeat","default",args.repeat),("gift-repeat","giftManager",args.gift_repeat)]}
    for profile in PROFILES:
        runs["plugin-"+profile]={"profile":profile,"observation":f"{args.plugins}/{profile}/observations.json"}
    paths = ["tracer/manifest.json","tracer/requests.json","tracer/guest-desktop.png","reset-proof.json","environment.json",
             "inventory/registration.json","plugins/gift-migration.json","parity/routes.json"]
    parsed,files = material(root,runs,paths)
    cases=[{"run":key,"profile":data["profile"],"captured_at":data["capturedAt"],"browser":data["browser"],"paired_cases":len(by_case)}
           for key,(data,by_case) in parsed.items()]
    config = {"commit":COMMIT,"batch":root.name,"runs":runs,"summaries":cases,"evidence":paths,
              "files":files,"public":{p:digest(checked(DOC,p)) for p in PUBLIC}}
    SEAL.write_text(json.dumps(config,ensure_ascii=False,indent=2)+"\n")
    return config


def verify(root):
    config = read(SEAL)
    require(root.name==config["batch"] and config["commit"]==COMMIT,"Batch identity or source commit")
    parsed,files = material(root,config["runs"],config["evidence"])
    require(files==config["files"],"Evidence digest mismatch: "+", ".join(k for k,v in files.items() if config["files"].get(k)!=v))
    require({p:digest(checked(DOC,p)) for p in PUBLIC}==config["public"],"Public digest mismatch")
    require(len(parsed)==9,"Missing a profile or an independent repeat")
    return config


def copy_batch(root, target):
    cfg = verify(root)
    require(target.resolve()==target and not target.exists(),f"New destination required: {target}")
    for rel in cfg["files"]:
        destination=target/rel
        destination.parent.mkdir(parents=True,exist_ok=True)
        shutil.copyfile(checked(root,rel),destination)
    verify(target)


def relocate(root):
    cfg = verify(root)
    with tempfile.TemporaryDirectory(prefix="pear-replay-check-") as tmp:
        target=Path(tmp).resolve()/cfg["batch"]
        copy_batch(root,target)
        for rel in ["tracer/guest-desktop.png","parity/routes.json"]:
            path=checked(target,rel)
            saved=path.read_bytes()
            if rel.endswith(".png"): path.unlink()
            else: path.write_bytes(saved+b"\n")
            try: verify(target)
            except (ValueError,OSError,KeyError): pass
            else: raise AssertionError(f"Corrupted evidence accepted: {rel}")
            path.write_bytes(saved)
        verify(target)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command",choices=["seal","check","copy","migration-test","resolve"])
    parser.add_argument("--batch-dir",type=Path,required=True)
    parser.add_argument("--first",default="authenticated-01/default")
    parser.add_argument("--repeat",default="authenticated-final/default")
    parser.add_argument("--gift-repeat",default="plugins/replay-sHTy6F/giftManager")
    parser.add_argument("--plugins",default="plugins")
    parser.add_argument("--run",default="default-repeat")
    parser.add_argument("--case")
    parser.add_argument("--to",type=Path)
    args=parser.parse_args()
    batch=args.batch_dir.resolve(strict=True)
    if args.command=="seal": seal(batch,args)
    elif args.command=="migration-test": relocate(batch)
    elif args.command=="copy":
        require(args.to is not None,"Choose a destination with --to")
        copy_batch(batch,args.to.resolve()/batch.name)
    elif args.command=="resolve":
        item=verify(batch)["runs"][args.run]
        _,cases,_=load_run(batch,item["observation"],item["profile"])
        case=cases[args.case]
        for actor in ("flask","rust"): print(checked(batch,Path(item["observation"]).parent/case[actor]["screenshot"]))
        return
    cfg=verify(batch)
    print(f"{args.command}: {len(cfg['runs'])} capture groups, {len(cfg['files'])} archived files, {len(cfg['public'])} public files verified")


if __name__=="__main__": main()

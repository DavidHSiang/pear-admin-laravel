import hashlib
import json
import os
import shutil
import tempfile
import unittest
from pathlib import Path

import verify


class PartitionIntegrityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.batch = os.environ.get("REF_BATCH")
        if not cls.batch:
            raise RuntimeError("Export REF_BATCH with a real tracer batch before running evidence tests")
        cls.source = verify.archive_root() / cls.batch

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.copy = self.root / self.batch
        self.copy.mkdir()
        shutil.copyfile(self.source / ".pear-owner.json", self.copy / ".pear-owner.json")
        shutil.copytree(self.source / "tracer", self.copy / "tracer")
        self.file = self.copy / "tracer" / "manifest.json"
        self.manifest = json.loads(self.file.read_text())
        self.case = self.manifest["cases"][0]

    def check(self):
        self.file.write_text(json.dumps(self.manifest))
        return verify.verify_part(self.root, self.batch, "tracer")

    def reject(self):
        with self.assertRaises(verify.Invalid):
            self.check()

    def altered_requests(self, mutate):
        path = self.copy / self.case["http"]["path"]
        entries = json.loads(path.read_text())
        mutate(entries)
        path.write_text(json.dumps(entries))
        self.case["http"]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()

    def test_real_case(self):
        self.assertEqual(self.check(), len(self.manifest["cases"]))

    def test_missing_screenshot(self):
        (self.copy / self.case["screenshot"]["path"]).unlink()
        self.reject()

    def test_checksum(self):
        self.case["http"]["sha256"] = "0" * 64
        self.reject()

    def test_duplicate_id(self):
        self.manifest["cases"].append(self.case.copy())
        self.reject()

    def test_path_escape(self):
        self.case["http"]["path"] = "tracer/../tracer/requests.json"
        self.reject()

    def test_link_to_other_lane(self):
        original = self.copy / self.case["http"]["path"]
        other = self.copy / "other.json"
        original.rename(other)
        original.symlink_to(other)
        self.reject()

    def test_cross_batch(self):
        self.manifest["batch_id"] = "20990101T000000Z-97eda740-001"
        self.reject()

    def test_extra_sensitive_field(self):
        self.altered_requests(lambda rows: rows[0].update(cookie="sensitive-test-value"))
        self.reject()

    def test_leaking_redirect(self):
        self.altered_requests(lambda rows: rows[0].update(redirect_to="/system/passport/login?token=test"))
        self.reject()

    def test_no_observations(self):
        self.manifest["cases"].clear()
        self.reject()

    def test_empty_http(self):
        self.altered_requests(list.clear)
        self.reject()

    def test_write_without_independent_proof(self):
        self.case["write"] = True
        self.reject()

    def test_wrong_viewport(self):
        self.case["viewport"] = {"width": 390, "height": 844}
        self.reject()

    def test_archive_metadata_secrets(self):
        self.manifest["environment"]["database"]["rust"]["password"] = "test-only"
        self.reject()

    def test_portable_new_browser_lane(self):
        lane = self.copy / "default"
        (self.copy / "tracer").rename(lane)
        self.manifest["partition"] = "default"
        self.case.update(case_id="guest-root", route_id="applications/view/system/index.py:8",
                         expected_source="templates/system/login.html", write=False)
        for key in ("screenshot", "http"):
            self.case[key]["path"] = self.case[key]["path"].replace("tracer/", "default/")
        (lane / "manifest.json").write_text(json.dumps(self.manifest))
        self.assertEqual(verify.verify_part(self.root, self.batch, "default"), 1)
        self.case["write"] = True
        (lane / "manifest.json").write_text(json.dumps(self.manifest))
        with self.assertRaises(verify.Invalid):
            verify.verify_part(self.root, self.batch, "default")

    def test_cli_lane_needs_a_real_file(self):
        lane = self.copy / "inventory"
        lane.mkdir()
        self.manifest.update(partition="inventory", cases=[{
            "kind": "cli", "case_id": "test-cli", "source": "test fixture", "steps": ["inspect file"],
            "status": "observed", "observed_at": self.case["observed_at"],
            "evidence": [{"path": "inventory/missing.json", "sha256": "0" * 64}],
        }])
        (lane / "manifest.json").write_text(json.dumps(self.manifest))
        with self.assertRaises(verify.Invalid):
            verify.verify_part(self.root, self.batch, "inventory")


if __name__ == "__main__":
    unittest.main()

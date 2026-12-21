"""Check the published inventory and its member-by-member comparison."""
import copy
import json
import unittest
from pathlib import Path


PUBLIC = Path(__file__).resolve().parents[2] / "docs/reference/inventory.json"


class StaticInventory(unittest.TestCase):
    def setUp(self):
        self.inventory = json.loads(PUBLIC.read_text()) if PUBLIC.exists() else {}

    def test_double_method_declarations_count_once(self):
        rows = self.inventory.get("routes", [])
        self.assertEqual(len({r["id"] for r in rows}), 95)
        self.assertEqual([r["methods"] for r in rows if len(r["methods"]) == 2],
                         [["GET", "POST"], ["GET", "POST"]])

    def test_menu_template_and_file_members(self):
        rows = self.inventory.get("resources", [])
        self.assertEqual(len({r["path"] for r in rows}), 36 + 5 + 971)
        self.assertEqual(len(self.inventory["menus"]), 9)
        self.assertTrue(all(m["route_id"] for m in self.inventory["menus"]))

    def test_root_matches_registered_and_observed_guest_redirect(self):
        roots = [r for r in self.inventory.get("routes", []) if r["rule"] == "/"]
        self.assertEqual(len(roots), 1)
        self.assertEqual(roots[0]["endpoint"], "index.index")
        self.assertIn("GET", roots[0]["default_registration"])
        self.assertTrue(any(x["status"] == 302 and x["redirect_to"] == "/system/passport/login"
                            for x in roots[0]["observations"]))

    def test_corrupted_members_are_rejected(self):
        self.assertIn("routes", self.inventory)
        from inventory import compare
        for mutation in ("missing-method", "extra-method", "duplicate-method", "endpoint", "asset"):
            with self.subTest(mutation=mutation):
                changed = copy.deepcopy(self.inventory)
                route = next(r for r in changed["routes"] if len(r["methods"]) == 2)
                if mutation == "missing-method":
                    route["methods"].pop()
                elif mutation == "extra-method":
                    route["methods"].extend(["HEAD", "OPTIONS"])
                elif mutation == "duplicate-method":
                    route["methods"].append("GET")
                elif mutation == "endpoint":
                    route["endpoint"] = "other.view"
                else:
                    changed["resources"].pop()
                with self.assertRaises(ValueError):
                    compare(self.inventory, changed)

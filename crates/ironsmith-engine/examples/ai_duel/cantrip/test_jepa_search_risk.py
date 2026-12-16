import unittest
from jepa_search_risk import decide, evidence, admit, route, BASE, VERSIONS


class TestRisk(unittest.TestCase):
    def test_base_only(self):
        x = [(0.48, 0.8), (0.4, 0.5)]
        self.assertTrue(admit("behind", x))
        self.assertFalse(admit("deep", x))
        self.assertFalse(admit("ahead", x))
        self.assertFalse(admit("behind", x[:1]))
        self.assertFalse(admit("behind", x + [(0.3, 0.3)]))
        self.assertFalse(admit("behind", x + [(0.5, 0.9)]))
        self.assertTrue(admit("average", x + [(0.5, 0.9)]))

    def test_teacher_column(self):
        m = dict(index=4, turn=2, ask="May", base=2, observation="root", choice=0)
        p = dict(
            m,
            chosen=0,
            choices=[2, 0, 1],
            trials=[dict(salt=1, values=[0.2, 0.3, 0.8]), dict(salt=2, error="x")],
        )
        self.assertEqual(evidence(m, p), [(0.2, 0.3)])
        p["trials"].append(p["trials"][0])
        with self.assertRaises(ValueError):
            evidence(m, p)

    def test_lead(self):
        act = {BASE: 1, "initiative": 0}
        self.assertEqual(decide("behind", 0, act, {BASE: []}), 1)
        self.assertEqual(
            decide("behind", 1, act, {"initiative": [(0.8, 0.9), (0.1, 0.2)]}), 1
        )

    def test_switch(self):
        m = dict(index=4, turn=2, ask="May", base=2, observation="root", choice=0)
        paths = {k: {} for k in VERSIONS}
        paths["route"][4] = m, [(0.1, 0.8), (0.4, 0.45)]
        self.assertEqual(route("behind", paths)["player"], "route")
        self.assertEqual(route("ahead", paths)["player"], BASE)
        self.assertFalse(route("deep", paths)["changed"])

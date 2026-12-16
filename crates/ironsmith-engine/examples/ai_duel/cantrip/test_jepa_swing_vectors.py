import os, unittest
from pathlib import Path
import numpy as np
from jepa_swing_vectors import (
    parts,
    validate,
    forward,
    extract,
    setup,
    menus,
    MODELS,
    CardPlayer,
)


class TestVectors(unittest.TestCase):
    def test_disjoint(self):
        jobs = [dict(pair=[2, i + 3]) for i in range(304)]
        self.assertEqual(parts(jobs), [64, 128, 112])
        jobs[-1] = dict(pair=[3, 2])
        with self.assertRaises(ValueError):
            parts(jobs)

    def test_eligibility(self):
        raw = bytes([4, 32, 14, 12, 2, 0, 3])
        validate(raw, 1, 12, 13)
        for bad in [
            (raw, 0, 11, 12),
            (raw, 0, 12, 12),
            (raw, 1, 12, 14),
            (raw[:-1] + bytes([1]), 0, 12, 13),
            (raw, 2, 12, 13),
        ]:
            with self.assertRaises(ValueError):
                validate(*bad)

    @unittest.skipUnless(os.getenv("SWING"), "archived transformers")
    def test_reversal(self):
        a = Path(os.environ["SWING"])
        out, cfg, ref = setup(a)
        batch = menus(a, 8, cfg, ref)
        for name in MODELS.values():
            net = CardPlayer(None, a / name / "model.pt").net
            example = batch[:8]
            rev = [(x, s, b, a) for x, s, a, b in example]
            result = extract(net, example + rev)
            for part in result.values():
                np.testing.assert_allclose(part[:8], -part[8:], atol=2e-5)
            x, s, b, c = example[0]
            with self.assertRaises(ValueError):
                forward(net, [(x, s ^ 1, b, c)])

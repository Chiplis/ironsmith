from copy import deepcopy
import unittest
from jepa_crossed import clean


class TestSplit(unittest.TestCase):
    def setUp(self):
        q = dict(
            id=4,
            index=3,
            seat=0,
            turn=1,
            obs="a",
            ask="May",
            choices=[1, 0],
            primary=True,
            broad=True,
        )
        self.c = dict(
            file=191, seed=812, pair=[5, 16], queries=[q, dict(q, id=1, index=4)]
        )
        self.other = dict(seed=833, pair=[7, 16])

    def test_clean(self):
        self.assertEqual(clean([self.c], [self.other]), 2)

    def test_reversed(self):
        for k in ({"pair": [16, 5]}, {"seed": 812}):
            with self.assertRaises(ValueError):
                clean([self.c], [dict(self.other, **k)])

    def test_shard(self):
        with self.assertRaises(ValueError):
            clean([dict(self.c, file=192)], [self.other])

    def test_menus(self):
        for k in (
            dict(winner=1),
            dict(truth=[]),
            dict(seed=45),
            dict(index=2),
            dict(id=4),
            dict(id=4215),
        ):
            c = deepcopy(self.c)
            c["queries"][-1].update(k)
            with self.assertRaises(ValueError):
                clean([c], [self.other])

    def test_deal(self):
        with self.assertRaises(ValueError):
            clean([self.c, self.c], [self.other])

import itertools
import math
import unittest

import numpy as np
from scipy.optimize import check_grad

from train_retention import Dataset, FORMATS, unordered


class RetentionTests(unittest.TestCase):
    def test_all_orders_of_three_physical_copies(self):
        rates = np.array([[.5, .7, 1.4], [2., 2., 1.]])
        total = np.array([5., 9.])
        expected = []
        for row,t in zip(rates,total):
            p = 0
            for a,b,c in itertools.permutations(row):
                p += a/t*b/(t-a)*c/(t-a-b)
            expected.append(p)
        np.testing.assert_allclose(unordered(total,rates), expected)

    def fixture(self):
        rng = np.random.default_rng(1)
        for i,fmt in enumerate(FORMATS):
            for _ in range(1+i):
                yield i,[2*i,2*i+1],fmt,rng.random(8),[
                    (4,2,rng.random(16)),(2,1,rng.random(16)),(3,0,rng.random(16))]

    def test_equal_rates_are_hypergeometric(self):
        data = Dataset(self.fixture())
        score = data.evaluate(np.zeros(128))
        expected = math.log(math.comb(4,2)*2/math.comb(9,3))
        self.assertAlmostEqual(score['mean'],expected)
        self.assertAlmostEqual(score['balanced'],expected)

    def test_analytical_gradient_and_per_game_weight(self):
        data = Dataset(self.fixture())
        for fmt in FORMATS:
            self.assertAlmostEqual(data.w[data.fmt==fmt].sum(), 1.)
        rng = np.random.default_rng(2)
        rem, y = data.draw_stage(rng)
        self.assertTrue(np.all(rem>=0))
        np.testing.assert_allclose(data.total(y),1.)
        error = check_grad(lambda x: data.objective(x,rem,y,.25)[0],
                           lambda x: data.objective(x,rem,y,.25)[1], rng.normal(size=128)*.02)
        self.assertLess(error, 1e-4)

    def test_impossible_holdings_fail(self):
        records = list(self.fixture())
        records[0][4][0] = (1,2,np.zeros(16))
        with self.assertRaisesRegex(ValueError,'counts'):
            Dataset(records)

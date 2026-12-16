from jepa_class_transfer import recommend, votes
import unittest


class TestTransfer(unittest.TestCase):
    def test_net(self):
        self.assertTrue(recommend((118, 3, 0, 3)))
        self.assertFalse(recommend((119, 3, 0, 3)))
        self.assertFalse(recommend((5, 4, 1, 2)))
        self.assertFalse(recommend((11, 7, 4, 4)))
        self.assertFalse(recommend((2, 2, 0, 2)))

    def test_reverse(self):
        def sample(i, context="one"):
            return dict(pair=i, family="coarse", context=context)

        train = [sample(i) | dict(delta=1) for i in range(3)]
        p = votes(train)
        self.assertTrue(p(sample(3))["combined"])
        self.assertFalse(p(sample(1))["combined"])
        self.assertFalse(p(sample(3, "other"))["context"])
        self.assertTrue(p(sample(3, "other"))["family"])
        self.assertEqual(p(sample(3)), p(sample(3) | dict(delta=-1)))
        for i in range(50):
            train.append(sample(3) | dict(delta=-1))
        self.assertEqual(p(sample(3)), votes(train)(sample(3)))

"""Tests for the optional Cantrip teacher. Requires NumPy and ONNX Runtime."""
import unittest
import numpy as np

import teach


class TeacherTests(unittest.TestCase):
    def test_illegal_choices_cannot_receive_probability(self):
        logits = np.array([4., -np.inf, 4.])
        self.assertAlmostEqual(teach.log_probability(logits, 2), -np.log(2))
        for i in (-1, 1, 3):
            with self.assertRaises(ValueError):
                teach.log_probability(logits, i)

    def test_whole_plan_scores_sum_conditional_log_probabilities(self):
        class Network:
            def infer(self, codes):
                return {c: (0., np.log([0.6, 0.4])) for c in codes}
        sample = {"seat": 1, "prior": 0, "rows": [[0.], [1.]],
                  "paths": [[[0, "ab"], [1, "cd"]], [[1, "ab"], [1, "ef"]]]}
        game = teach.label({"samples": [sample]}, Network())
        self.assertEqual(game["inference_positions"], 3)
        self.assertEqual(game["labelled"], [0, 1])
        np.testing.assert_allclose(sample["scores"], np.log([0.24, 0.16]))
        self.assertEqual(sample["chosen"], 0)

    def test_truncated_or_unknown_inputs_are_rejected(self):
        for header in ([4,32,2,0,2,1], [3,32,2,0,2,0], [2,32,1,0,2,0]):
            with self.assertRaises(ValueError):
                teach.unpack(bytes(header))


if __name__ == "__main__":
    unittest.main()

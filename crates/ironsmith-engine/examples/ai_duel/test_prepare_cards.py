"""Checks for the v11 to v12 priority adapter."""
import unittest
import prepare_cards as pc


def record(**features):
    return dict(schema=pc.SCHEMA, features=features)


def policy():
    return dict(schema="ironsmith-duel-spells-v3",
                input=[list(range(28)) for _ in range(32)], bias=[0.] * 32,
                output=[0.] * 32, checks=[[[0.] * 28, 0.]])


class CardInputs(unittest.TestCase):
    def test_vocabulary_is_independent_of_order_names_and_shuffles(self):
        records = [record(**{"effect.DrawCardsEffect": 2}), record(**{"power": 3})]
        records[0].update(name="Test", seat=1, copies=4)
        keys = pc.vocabulary(records)
        self.assertEqual(keys, pc.vocabulary(records[::-1] * 2))
        self.assertEqual(len([k for k in keys if k.startswith("type.")]), 15)
        self.assertNotIn("Test", keys)
        self.assertNotIn("seat", keys)

    def test_preserve_hidden_activations_from_compiled_fields(self):
        base = policy()
        x = {"mana_value": 2, "power": 4, "toughness": 5,
             "direct_damage": 1, "direct_damage.amount": 3, "type.artifact": 1}
        model = pc.expand(base, [record(**x)])
        head = model["card_priority"]
        context = [0.5] * 28
        for i, (key, scale) in pc.MOVED.items():
            context[i] = x[key] / scale
        expected = sum(v*w for v, w in zip(context, base["input"][0], strict=True))
        for i in pc.MOVED:
            context[i] = 0.
        row = pc.inputs(head["columns"], context, x)
        self.assertAlmostEqual(sum(v*w for v, w in zip(row, head["input"][0], strict=True)),
                               expected)
        self.assertNotIn("card_priority", base)
        self.assertEqual(len(head["checks"][0][0]), len(row))

    def test_reject_bad_features_and_double_expansion(self):
        for r in (record(x=float("nan")), record(x="2"), dict(schema="old", features={})):
            with self.assertRaises(ValueError):
                pc.vocabulary([r])
        with self.assertRaises(ValueError):
            pc.expand(pc.expand(policy(), []), [])

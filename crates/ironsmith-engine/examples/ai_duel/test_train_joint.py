"""The four objectives share a masked trunk and score interchangeable actions."""

import copy
from types import SimpleNamespace
import unittest
import torch
from train_joint import Joint, artifact, roots, menus, objectives, export, restore


def fixture():
    x = [0.0] * 48
    x[0] = 1.0
    t = [[0.0] * 64 for _ in range(3)]
    for z in t[1:]:
        z[15] = 1.0
    y = x.copy()
    y[0] = 0.85
    y[43] = 0.25
    y[45] = 0.5
    z = [x, t]
    c = dict(
        view=z,
        rows=[[float(i)] * 92 + x + [0.0] * 20 for i in range(3)],
        seat=0,
        turn=3,
        visits=[3, 1, 6],
        values=[0.3, 0.2, 0.8],
    )
    return dict(
        probe=0, choices=[c], positions=[[3, 0, z], [4, 1, z], [5, 0, [y, t]]], winner=0
    )


class JointTest(unittest.TestCase):
    def test_prompt_allocations_preserve_all_shared_weights_and_checks(self):
        net = Joint()
        args = SimpleNamespace(simulations=4, blend=0.5, selective=False, compare=False)
        base = {"planner": {"allocation": "spells-v1"}}
        items = list(roots(fixture()))
        default = artifact(base, net, items, args)
        self.assertNotIn("allocation", default["planner"])
        for key, name in [("filter_cards", "filter-v1"), ("aim", "aim-v1"), ("variable", "variable-v2")]:
            setattr(args, key, True)
            candidate = artifact(base, net, items, args)
            self.assertEqual(candidate["planner"].pop("allocation"), name)
            self.assertEqual(candidate, default)
            setattr(args, key, False)
        self.assertEqual(base["planner"]["allocation"], "spells-v1")

    def test_all_losses_reach_both_attention_blocks(self):
        torch.manual_seed(98)
        net = Joint()
        g = fixture()
        g["choices"][0]["view"][1][0][7] = 1.0
        item = roots(g)[0]
        self.assertEqual(item[-1], [1.0, 0.0, 1.0, 1.0])
        self.assertEqual(item[-2], 1.0)
        self.assertEqual(len(export(net)), 16)
        losses = objectives(net, menus([item]))
        for loss in losses:
            net.zero_grad()
            loss.backward(retain_graph=True)
            for block in net.blocks:
                grad = block.qkv.weight.grad.view(3, 4, 8, 32)
                self.assertTrue((grad.abs().sum((2, 3)) > 0).all())

    def test_menu_permutation_and_padding(self):
        torch.manual_seed(98)
        g = fixture()
        small = copy.deepcopy(g)
        for key in ["visits", "values", "rows"]:
            small["choices"][0][key].pop()
        net = Joint()
        obs, a, *_ = menus(roots(small) + roots(g))
        result = net.heads(net.representation(*obs), a)
        other = restore(Joint(), export(net))
        swapped = other.heads(other.representation(*obs), a.flip(1))
        for i in (1, 2):
            torch.testing.assert_close(result[i], swapped[i].flip(1))
            torch.testing.assert_close(result[i][0, :2], result[i][1, :2])
        for i in (0, 3):
            torch.testing.assert_close(result[i], swapped[i])
        b = menus(roots(small) + roots(g))
        original = objectives(net, b)
        b[1][0, -1, :] = 30.0
        for x, y in zip(original, objectives(net, b)):
            torch.testing.assert_close(x, y)

    def test_future_does_not_change_inputs_and_missing_label_is_masked(self):
        g = fixture()
        obs = roots(g)[0]
        g["positions"].pop()
        later = roots(g)[0]
        self.assertEqual(obs[:-1], later[:-1])
        self.assertIsNone(later[-1])
        self.assertEqual(objectives(Joint(), menus([later]))[-1].item(), 0.0)

    def test_invalid_observation_or_unvisited_action_rejected(self):
        for key in range(4):
            g = fixture()
            c = g["choices"][0]
            if key == 0:
                c["view"][1][0][1] = 1.0
            if key == 1:
                c["rows"][1][95] = 2.0
            if key == 2:
                c["visits"][1] = 0
            if key == 3:
                g["probe"] = 1
            with self.assertRaises(ValueError):
                roots(g)

    def test_human_label_is_never_an_input(self):
        import joint_human

        r = dict(
            life=[20, 18],
            creatures=[1, 2],
            mana=3,
            turn=4,
            other=6,
            hand=["a", "b"],
            options=["a", "b"],
            picked=0,
        )
        cards = {
            k: joint_human.encode({"type.creature": 1.0, "power": float(i)})
            for i, k in enumerate(r["hand"])
        }
        a = joint_human.project(r, cards)
        b = joint_human.project(dict(r, picked=1), cards)
        self.assertEqual(a[:-1], b[:-1])
        self.assertNotEqual(a[-1], b[-1])
        with self.assertRaises(ValueError):
            joint_human.project(dict(r, options=["a", "hidden"]), cards)
        net = Joint()
        joint_human.loss(net, [a, b]).backward()
        self.assertIsNone(net.q.weight.grad)
        self.assertIsNone(net.out.weight.grad)
        self.assertIsNotNone(net.policy.weight.grad)

    def test_same_outcome_has_no_ranking_weight(self):
        from train_joint import paired_loss

        obs, a, *_ = roots(fixture())[0]
        e = dict(obs=obs, rows=a[:2], outcomes=[[0, 0], [1, 1]])
        net = Joint()
        p, q = paired_loss(net, [e])
        self.assertEqual(p.item(), 0.0)
        self.assertGreater(q.item(), 0.0)
        p, q = paired_loss(net, [dict(e, outcomes=[[1, 0]])])
        self.assertGreater(p.item(), 0.0)

    def test_relative_loss_respects_padding(self):
        h = fixture()
        for key in ["visits", "values", "rows"]:
            h["choices"][0][key].pop()
        b = menus(roots(h) + roots(fixture()))
        net = Joint(relative=True)
        first = objectives(net, b)
        b[1][0, -1, :] = 50.0
        for x, y in zip(first, objectives(net, b)):
            torch.testing.assert_close(x, y)

import unittest
from tempfile import TemporaryDirectory
from scratch import *


def example():
    actions = [[[0, 0], [float(i == k) for i in range(48)]] for k in (0, 2)]
    return dict(state=[0.0] * 22, cards=[], actions=actions, phase="main", turn=2)


class Tests(unittest.TestCase):
    def setUp(self):
        torch.manual_seed(42)
        torch.set_num_threads(1)

    def test_combat_starts_identically_and_only_modifies_combat(self):
        actor = Actor()
        residual = Actor(combat=True)
        residual.load_state_dict(actor.state_dict(), strict=False)
        obs = example()
        f = [0.0] * 22
        f[1] = f[9] = 1.0
        obs.update(
            cards=[[2, "test", f, [0.0] * 14, 0]],
            actions=[[[1, 0], [float(i == k) for i in range(48)]] for k in (15, 16)],
        )
        batch = pack([encode(obs, [], {}), encode(example(), [], {})], "cpu")
        before, _ = actor(*batch)
        logits, _ = residual(*batch)
        torch.testing.assert_close(before, logits)
        (-logits[0, 2]).backward()
        opt = torch.optim.AdamW(residual.combat.parameters(), lr=0.01)
        opt.step()
        changed, _ = residual(*batch)
        self.assertGreater(changed[0, 2], before[0, 2])
        torch.testing.assert_close(before[1], changed[1])

    def test_interval_endpoints(self):
        self.assertGreater(interval([0.0] * 32)[1], 0.0)
        self.assertLess(interval([1.0] * 32)[0], 1.0)

    def test_credit(self):
        a = (None, 0, -0.7, 0.2)
        b = (None, 0, -0.7, -0.3)
        samples = [(0, 0, a), (1, 0, b), (0, 0, b), (0, 0, a)]
        g = dict(error=None, winner=1)
        rows = trajectories(g, samples)
        np.testing.assert_allclose(
            [r[-2] for r in rows],
            [-1, -0.98 + 0.02 * 0.2, 0.98 * (-0.98 + 0.02 * 0.2) - 0.006, 1],
        )
        self.assertEqual(trajectories(dict(g, error="cap"), samples), [])
        self.assertEqual(trajectories(dict(g, winner=None), samples)[0][-2], 0)
        self.assertEqual(len(trajectories(g, [(1, 0, None), (0, 0, a)])), 1)

    def test_menu(self):
        obs = example()
        obs["actions"] *= 60
        row = encode(obs, [], {})
        obs.update(teacher=1, library=["X"], opponent_hand=["Y"])
        for x, y in zip(row, encode(obs, [], {})):
            np.testing.assert_equal(x, y)
        logits, _ = Actor()(*pack([row], "cpu"))
        self.assertEqual((logits.softmax(-1) > 0).sum().item(), 120)

    def test_fit(self):
        net = Actor()
        opt = torch.optim.AdamW(net.parameters(), lr=0.0005)
        rng = np.random.default_rng(34)
        row = encode(example(), [], {})

        def predict():
            logits, v = net(*pack([row], "cpu"))
            return logits[0].detach().log_softmax(-1), v.item()

        initial, _ = predict()
        for i in range(18):
            logs, v = predict()
            data = [
                (row, k, logs[k].item(), v, r - v, r, r)
                for k, r in [(1, -1.0), (2, 1.0)]
            ] * 16
            stats = update(net, opt, data, rng, "cpu")
            self.assertGreater(stats["delta"], 0)
            self.assertGreater(net.policy.weight.grad.norm().item(), 0)
        final, _ = predict()
        self.assertGreater(final[2].exp().item(), 0.95)
        self.assertLess(final[1], initial[1])
        with TemporaryDirectory() as tmp:
            p = Path(tmp)
            save(p, net, opt, dict(done=0), rng)
            payload = read(p / "latest.pt")
            clone = actor(p / "0.pt")
            copy = torch.optim.AdamW(clone.parameters())
            copy.load_state_dict(payload["optimizer"])
            other = np.random.default_rng()
            other.bit_generator.state = payload["rng"]
            self.assertEqual(rng.random(), other.random())
            for a, b in zip(net.parameters(), clone.parameters()):
                torch.testing.assert_close(a, b)
                torch.testing.assert_close(
                    opt.state[a]["exp_avg"], copy.state[b]["exp_avg"]
                )

    def test_pairs(self):
        games = [
            dict(seed=i // 2, pair=[1, 2], seat=i % 2, winner=w, ms=10, error=None)
            for i, w in enumerate([0, 1, 0, 0, 1, 0, 1, None])
        ]
        games[-1]["error"] = "timeout"
        s = summary(games)
        self.assertEqual(
            (s["sweep"], s["split"], s["swept_against"], s["timeouts"]), (1, 1, 1, 1)
        )
        self.assertEqual(s["paired_rate"], 0.5)

    def test_schedules(self):
        jobs, roles = jobs_for(0, 128, np.random.default_rng(1), 5000)
        self.assertEqual(len(set(tuple(p) for _, p in jobs)), 64)
        self.assertEqual(
            [sum(v[i] != "live" for v in roles.values()) for i in (0, 1)], [32, 32]
        )
        self.assertFalse(
            set(k for k, _ in jobs) & set(k for k, _ in schedule(8, DEV, 8))
        )


if __name__ == "__main__":
    unittest.main()

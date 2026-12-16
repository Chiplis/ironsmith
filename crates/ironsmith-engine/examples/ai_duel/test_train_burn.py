import unittest
from copy import deepcopy
import numpy as np
from burn_rollouts import schedule
from train_burn import check_game, fit, predict, WIDTH
from burn_reference import compare, MATCHES, REQUIRED
from pilot_pairs import schedule as evaluation


class BurnTests(unittest.TestCase):
    def test_paired_training_schedule_rejects_leakage(self):
        pool = dict(
            decks=[
                dict(
                    split="train",
                    format="pauper",
                    style="aggro" if i < 8 else "tempo",
                    main={str(i): 60},
                )
                for i in range(14)
            ]
        )
        jobs = schedule(pool, 2)
        self.assertEqual(len(jobs), 48)
        seeds = [s for _, _, values in jobs for s in values]
        self.assertEqual(len(set(seeds)), 192)
        self.assertTrue(
            all([v % 2 for v in values] == [0, 1, 0, 1] for _, _, values in jobs)
        )
        pool["decks"][4]["split"] = "test"
        with self.assertRaises(ValueError):
            schedule(pool, 2)
        pool["decks"][4] = deepcopy(pool["decks"][0])
        with self.assertRaises(ValueError):
            schedule(pool, 2)

    def test_probe_requires_a_single_change_and_correct_actor(self):
        x = [0] * WIDTH
        x[19] = 1
        menu = dict(row=x, kind="burn_target", alt=False, p=1)
        game = dict(seed=7, winner=1, probe=2, menus=[menu, dict(menu, alt=True)])
        check_game(game, 7, 2)
        for change in [
            dict(p=0),
            dict(alt=True),
            dict(row=x[:-1]),
            dict(row=[float("nan")] * WIDTH),
            dict(kind="burn_discard"),
        ]:
            with self.assertRaises(ValueError):
                check_game(
                    dict(game, menus=[dict(menu, **change), game["menus"][1]]), 7, 2
                )

    def test_score_orientation_and_retraining(self):
        x = np.zeros((32, WIDTH))
        x[:16, 19] = -1
        x[16:, 19] = 1
        y = x[:, 19]
        params = fit(x, y)
        np.testing.assert_allclose(predict(x, params), predict(x, fit(x, y)))
        self.assertTrue(np.all(y * predict(x, params) > 0.5))

    def test_reference_both_seats_and_wrong_pilot(self):
        def deck(name, style, markers):
            return dict(
                name=name,
                style=style,
                format="pauper",
                split="test",
                main={**dict.fromkeys(markers, 1), "Mountain": 60 - len(markers)},
            )

        data = dict(
            pilot_styles=["aggro"],
            decks=[deck("Madness Burn", "aggro", REQUIRED)]
            + [deck(n, "control", v[0]) for n, v in MATCHES.items()],
        )
        rows = []
        for pair, seed in evaluation(data, 10, 6):
            games = []
            for p in [0, 1]:
                for seat in [2, p]:
                    events = [dict(burn_fire=1), dict(burn_fire=1)]
                    events[p] = dict(burn_snipe=1) if seat == p else {}
                    games.append(
                        dict(
                            probe=0,
                            pair=pair,
                            seed=seed + p,
                            seat=seat,
                            winner=1,
                            error=None,
                            events=events,
                        )
                    )
            rows.append(dict(pair=pair, seed=seed, error=None, games=games))
        d = compare(data, rows, 10)
        self.assertFalse(d["cards"]["Fireblast"]["ai"])
        self.assertEqual(
            d["cards"]["Guttersnipe"]["ai"], dict(new_games=12, new_wins=6)
        )
        data["decks"][0]["main"].update(Mountain=15, Swamp=45 - len(REQUIRED))
        with self.assertRaises(ValueError):
            compare(data, rows, 10)

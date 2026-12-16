import unittest
from pilot_pairs import schedule
from report_pilots import outcome
from storm_reference import compare, MATCHES, REQUIRED


class StormTests(unittest.TestCase):
    def setUp(self):
        def deck(name, cards, style):
            return dict(
                name=name,
                main={**dict.fromkeys(cards, 1), "Mountain": 60 - len(cards)},
                style=style,
                split="test",
                format="pauper",
            )

        self.pool = dict(
            pilot_styles=["combo"],
            decks=[deck("RG Ruby Storm", REQUIRED, "combo")]
            + [deck(n, m[0], "tempo") for n, m in MATCHES.items()],
        )
        self.rows = []
        for pair, seed in schedule(self.pool, 2, 6):
            games = []
            for p in (0, 1):
                for s in (2, p):
                    events = [{"ruby_song": 1}, {"ruby_song": 1}]
                    events[p] = {"ruby_seize": 1} if s == p else {}
                    games.append(
                        dict(
                            seed=seed + p,
                            pair=pair,
                            seat=s,
                            probe=0,
                            error=None,
                            winner=0,
                            events=events,
                        )
                    )
            self.rows.append(dict(pair=pair, seed=seed, error=None, games=games))

    def test_condition_on_pilot_cast_in_both_seats(self):
        result = compare(self.pool, self.rows, 2)
        self.assertEqual(
            result["cards"]["Seize the Storm"]["ai"], dict(new_games=12, new_wins=6)
        )
        self.assertFalse(result["cards"]["Seething Song"]["ai"])
        self.assertEqual(
            result["matchups"]["Dimir Control"]["ai"],
            dict(new_games=2, new_wins=1, base_games=2, base_wins=1),
        )

    def test_reject_incomplete_payoff_list(self):
        deck = self.pool["decks"][0]["main"]
        deck["Forest"] = deck.pop("Seize the Storm")
        with self.assertRaises(ValueError):
            compare(self.pool, self.rows, 2)

    def test_counters_use_actual_cast_not_attempt(self):
        game = dict(
            winner=1,
            events=[
                dict(ruby_payoff=4, ruby_peak=4),
                dict(ruby_first_token_spell=6, ruby_seize=1, ruby_peak=10),
            ],
        )
        for key in [
            "ruby_seize_games",
            "ruby_seize_by_six",
            "ruby_five_spells",
            "ruby_ten_spells",
        ]:
            self.assertEqual([outcome(game, p)[key] for p in [0, 1]], [0, 1])

import unittest
from control_reference import compare, MATCHES
from pilot_pairs import schedule


class ReferenceTests(unittest.TestCase):
    def setUp(self):
        def deck(name, cards, style="aggro"):
            return dict(
                name=name,
                main={**dict.fromkeys(cards, 1), "Island": 60 - len(cards)},
                style=style,
                split="test",
                format="pauper",
            )

        self.markers = [
            "Baleful Strix",
            "Lórien Revealed",
            "Counterspell",
            "Murmuring Mystic",
        ]
        self.data = dict(
            pilot_styles=["control"],
            decks=[deck("Dimir Control", self.markers, "control")]
            + [deck(n, m[0]) for n, m in MATCHES.items()],
        )
        self.rows = []
        for pair, seed in schedule(self.data, 1, 6):
            games = []
            for p in (0, 1):
                for s in (2, p):
                    events = [{"cast_strix": 1}, {"cast_strix": 1}]
                    events[p] = {"cast_mystic": 1} if s == p else {}
                    games.append(
                        dict(
                            seed=seed + p,
                            pair=pair,
                            seat=s,
                            probe=0,
                            error=None,
                            winner=p if s == p else 1 - p,
                            events=events,
                        )
                    )
            self.rows.append(dict(pair=pair, seed=seed, error=None, games=games))

    def test_both_seats_exclude_opponent(self):
        d = compare(self.data, self.rows, 1)
        for entry in d["matchups"].values():
            self.assertEqual(
                entry["ai"], dict(base_games=2, new_games=2, base_wins=0, new_wins=2)
            )
        self.assertEqual(
            d["cards"]["Murmuring Mystic"]["ai"], dict(new_games=12, new_wins=12)
        )
        self.assertFalse(d["cards"]["Baleful Strix"]["ai"])

    def test_missing_or_duplicate(self):
        for rows in [self.rows[1:], self.rows + self.rows[:1]]:
            with self.assertRaises(ValueError):
                compare(self.data, rows, 1)

    def test_reject_bad_cast_logs(self):
        for evt in [dict(missing_cast_history=1), dict(cast_strix=2)]:
            self.rows[0]["games"][3]["events"][1] = evt
            with self.assertRaises(ValueError):
                compare(self.data, self.rows, 1)

    def test_signatures(self):
        for i, d in enumerate(self.data["decks"]):
            for marker in self.markers if not i else MATCHES[d["name"]][0]:
                d["main"]["Swamp"] = d["main"].pop(marker)
                with self.assertRaises(ValueError):
                    compare(self.data, self.rows, 1)
                d["main"][marker] = d["main"].pop("Swamp")

import unittest

import frozen_pilots


class FrozenPilotTests(unittest.TestCase):
    def test_deck_pilots_are_frozen(self):
        self.assertEqual(frozen_pilots.problems(), [])


if __name__ == "__main__":
    unittest.main()

"""Hand-edited logit adjustments to the UI evaluator for paired tests."""
import json
from pathlib import Path
import sys

# Residual values within an otherwise similar board. A stored draw engine
# is worth several cards over a long game. Mana rocks are worth less once
# the mana has already been converted to a threat.
GROUPS = [
    (.75, .30, ['The One Ring', 'Teferi, Hero of Dominaria', 'Karn, the Great Creator',
                'Elspeth, Storm Slayer', 'Tezzeret, Cruel Captain', 'Kaito, Bane of Nightmares',
                'Ugin, the Spirit Dragon', 'Necropotence', 'Mystic Forge', 'Oath of Druids']),
    (.43, .21, ['Psychic Frog', 'Glaring Fleshraker', 'Orcish Bowmasters',
                'Phlage, Titan of Fire\'s Fury', 'Cori-Steel Cutter', 'Guttersnipe',
                'Dark Confidant', 'Ocelot Pride', 'Ledger Shredder', 'Enduring Innocence',
                'Ajani, Nacatl Pariah', 'Guide of Souls', 'Tamiyo, Inquisitive Student',
                'Slickshot Show-Off', 'Up the Beanstalk', 'Broadside Bombardiers']),
    (.22, .13, ['Monastery Swiftspear', "Dragon's Rage Channeler", 'Soul-Scar Mage',
                'Nighthowl Pursuer', 'Llanowar Elves', 'Elvish Mystic', 'Elvish Reclaimer',
                'Quirion Ranger', 'Emberheart Challenger', 'Faerie Mastermind',
                'Myr Enforcer', 'Urza\'s Saga', 'Grim Monolith', 'Sol Ring', 'Mana Vault']),
    (0., .32, ['Ancestral Recall', 'Time Walk', 'Black Lotus', 'Demonic Tutor',
                'Treasure Cruise', 'Dig Through Time', 'Collected Company',
                'Force of Will', 'Force of Negation', 'Show and Tell', 'Reanimate']),
]


def adjust(checkpoint):
    old, cards = checkpoint
    # Active, life, low life, cards, early lands, total lands, noncreatures,
    # bodies, attack, toughness, largest, untapped power, pressure, lethal.
    values = [.14, .57, .82, .86, 1.64, .52, .34, 1.12, .86, .42, .24, .25, 1.16, .43]
    for board, hand, names in GROUPS:
        for name in names:
            cards[name] = [board, hand]
    return [0., *values, *[-x for x in values]], cards


if __name__ == '__main__':
    src = Path(__file__).resolve().parents[4]/'ironsmith-duel-ai/card-value.json'
    Path(sys.argv[1]).write_text(json.dumps(adjust(json.loads(src.read_bytes())), separators=(',', ':')))

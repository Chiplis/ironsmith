"""Choices, targets, bidding and disclosures across player seats."""
CASES = {
    32320: ('Illicit Auction', 'auction'),
    47738: ("Pain's Reward", 'auction'),
    47739: ("Pain's Reward", 'auction'),
    9459: ('Call to the Void', 'void'),
    9460: ('Call to the Void', 'void'),
    14588: ('Cuombajj Witches', 'delegated'),
    21665: ('Evangelize', 'delegated'),
    21666: ('Evangelize', 'delegated'),
    45825: ('Nova Pentacle', 'delegated'),
    45827: ('Nova Pentacle', 'delegated'),
    49858: ('Preacher', 'delegated'),
    49859: ('Preacher', 'delegated'),
    49860: ('Preacher', 'delegated'),
    22886: ('Fatal Lore', 'delegated'),
    6642: ('Bladegriff Prototype', 'attack'),
    6643: ('Bladegriff Prototype', 'attack'),
    14727: ('Curse of Inertia', 'attack'),
    21219: ('Erithizon', 'attack'),
    68052: ('Thran Tome', 'reveal'),
    68053: ('Thran Tome', 'reveal'),
    56906: ('Scrying Glass', 'reveal'),
    56907: ('Scrying Glass', 'reveal'),
    32890: ('Indulgent Tormentor', 'offers'),
    32891: ('Indulgent Tormentor', 'offers'),
    62432: ('Starseer Mentor', 'offers'),
    67905: ('Thornplate Intimidator', 'offers'),
    20906: ('Ensnared by the Mara', 'offers'),
    75913: ('Word of Command', 'command'),
    75915: ('Word of Command', 'command'),
    75918: ('Word of Command', 'command'),
}


def select(row, card):
    item = CASES.get(row["id"])
    if item and row["card"] == item[0]:
        return item[1]


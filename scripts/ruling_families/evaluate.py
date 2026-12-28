"""Characteristic-defining stats and resolution-time X values."""
ZONES = {
    'snow': [169],
    'elves': [181],
    'red': [2130],
    'blue': [9469],
    'white': [15629],
    'green': [53087],
    'black': [70492],
    'party': [3268],
    'lands': [5721,55976,76702],
    'soldiers': [5991],
    'artifacts': [8848,15449],
    'names': [9741,39812,67547],
    'robots': [12276],
    'all_dead': [14214],
    'max_creature': [17704],
    'draws': [18857],
    'islands': [20119],
    'forests': [35833],
    'max_artifact': [36051],
    'swamps': [45268,62172],
    'sky': [56760],
    'life': [57784,60978],
    'both': [58155],
    'creatures': [59298,60469,63661,63704,72826,74653],
    'spells': [60328,61384],
    'dead': [61937,71725],
    'colors': [62151],
    'hand': [63538,64929],
    'fungi': [67283],
    'counters': [69101],
    'dead_lands': [71890],
    'colorless': [73028],
    'knights': [75548],
    'domain': [4567,41293],
    'nonwall': [36440],
    'rats': [47686],
    'chroma': [70985],
}

RESOLUTION = {
    'spell': [3925, 10565, 13050, 15736, 21411, 23454, 24553, 36777, 37124, 42198, 46882, 45288, 55269, 70062],
    'trigger': [6850, 43549, 45972, 47375, 55079, 67768, 68186, 69683, 70232],
    'activate': [12822, 30785, 35419, 39019, 39025, 44479, 47629, 70582],
}


def select(row, card):
    text = row["comment"].lower()
    if "all zones" in text or "works everywhere" in text:
        for mode, ids in ZONES.items():
            if row["id"] in ids:
                face = (card.get("card_faces") or [card])[0]
                return f"zones:{mode}:{face['power']}:{face['toughness']}"
    if "value of x is" in text and "resolv" in text:
        for mode, ids in RESOLUTION.items():
            if row["id"] in ids:
                return f"resolution:{mode}"

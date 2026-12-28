"""Representative modal spells exercise generic cast and resolution rules."""


def select(row, card):
    t = row["comment"].lower().translate(str.maketrans("’“”", "'\"\"")).strip()
    for ids, mode in _NAMED.get(row["card"], []):
        if row["id"] in ids:
            return mode
    k = None
    if t.startswith(("because a spell with overload doesn't target", "if you don't pay the overload cost", "casting a spell with overload doesn't change")):
        k = "overload"
    elif t.startswith('if you are instructed to cast a spell with overload "without paying'):
        k = "free-overload"
    elif t.startswith(('if an effect allows you to cast a spell with spree "without paying',)):
        k = "free-spree"
    elif t.startswith(("you must choose at least one of the listed modes and pay", "each additional cost and associated mode in the text box", "spells with spree have a +")):
        k = "price"
    elif t.startswith(("you can't choose the same mode more than once.", "you can't choose any one mode multiple times.", "you choose the modes as you cast the spell", "you choose all of your modes at once.", "if a mode requires a target, you can select that mode only", "a spell or ability is modal if it has two or more options")) and "each time you select" not in t:
        k = "choices"
    elif t.startswith("if all targets for the chosen modes become illegal before a spell with spree"):
        k = "invalid"
    elif t.startswith(("no matter which modes you choose, you always follow", "no player can cast spells or activate abilities in between the modes of a resolving spell")):
        return "shared:order"
    elif t.startswith(("if such a spell is copied, and the effect that copies", "if this spell is copied and the effect that copies", "if the copied spell divides damage or distributes")) and "number of targets can't be changed" in t:
        return "shared:division"
    elif t.startswith(("you may choose new targets for any of the copies.", "if a spell with storm has targets, you may choose new targets")):
        return "shared:copies"
    if k:
        witness = "Cyclonic Rift" if "overload" in k else "Explosive Derailment"
        return k if row["card"] == witness else "shared:" + k

_NAMED = {
    'Ainok Guide': [([1242], 'shared:etb-mode'), ([1243], 'etb-mode')],
    'Aven Surveyor': [([4563, 4564], 'etb-mode')],
    'Bant Charm': [([5154, 5155], 'modal-choice')],
    'Blessed Alliance': [([6778], 'escalate')],
    'Borrowed Grace': [([8007], 'escalate')],
    'Borrowed Hostility': [([8014], 'escalate')],
    'Borrowed Malevolence': [([8022], 'escalate')],
    'Breeches, Eager Pillager': [([8455, 8456], 'history')],
    'Brokers Charm': [([8728, 8729], 'partial')],
    'Captive Audience': [([9779, 9783], 'history')],
    'Collective Brutality': [([12264], 'escalate')],
    'Collective Defiance': [([12271], 'escalate')],
    'Collective Effort': [([12279, 12283], 'escalate')],
    'Collective Resistance': [([12303], 'escalate'), ([12304], 'partial')],
    'Cryptic Command': [([14346], 'partial'), ([14347], 'modal-choice')],
    'Defiant Ogre': [([16227, 16228], 'etb-mode')],
    'Demonic Pact': [([16497, 16498, 16499, 16500, 16501, 16502], 'history')],
    'Esper Charm': [([21350, 21351], 'modal-choice')],
    'Galadriel, Light of Valinor': [([25660, 25661, 25662, 25663], 'history')],
    'Gandalf the Grey': [([25810, 25811, 25812, 25813], 'history')],
    'Genku, Future Shaper': [([26270, 26271], 'history')],
    'Goblin War Party': [([27756], 'entwined')],
    'Grab the Reins': [([28199, 28201], 'entwined')],
    'Grixis Charm': [([28940, 28941], 'modal-choice')],
    'Hooded Assassin': [([31397, 31398], 'etb-mode')],
    'Inscription of Abundance': [([33234, 33235, 33236], 'partial')],
    'Inscription of Insight': [([33244, 33245], 'partial')],
    'Jund Charm': [([35578, 35579], 'modal-choice')],
    "Kaya's Guile": [([36236, 36238], 'entwined'), ([36239], 'modal-choice')],
    'Kobayashi Maru Scenario': [([37278, 37279, 37280], 'history')],
    'Lita, Little Orphan Amphibian': [([39140, 39141], 'history')],
    'Mystic Confluence': [([44187], 'partial')],
    'Naya Charm': [([44638, 44639], 'modal-choice')],
    'Promise of Power': [([50427], 'entwined')],
    'Rankle, Master of Pranks': [([52005, 52006, 52008, 52009], 'rankle')],
    'Rootcast Apprenticeship': [([54838], 'modal-choice')],
    'Sandsteppe Outcast': [([55990], 'etb-mode')],
    'Savage Alliance': [([56328], 'escalate')],
    'Silent Hallcreeper': [([59141], 'history')],
    'Sublime Epiphany': [([63552, 63553, 63562, 63563], 'epiphany-counter'), ([63555, 63558, 63560, 63564], 'epiphany'), ([63566], 'modal-choice')],
    'Twisted Reflection': [([70412, 70413], 'entwined')],
}

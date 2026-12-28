"""Value comparisons at announcement, trigger, and resolution."""
import re

_POWER = {
    'Feral Animist': [23334, 23335], 'Brambleguard Captain': [8239, 8240],
    'Wild Beastmaster': [75121,75122], 'Electrostatic Pummeler': [19812,19813],
    'Yew Spirit': [76416,76417], 'Pathbreaker Ibex': [48193,48194],
    'Syr Faren, the Hengehammer': [64931,64932,64933],
    'Gruul Beastmaster': [29099,29100,29104], 'Resilient Khenra': [53341,53342,53348],
    'Ashroot Animist': [3900,3901], 'Picard, Leading by Example': [49000],
    'Cultivator of Blades': [14522,14523,14525], 'Xenagos, God of Revels': [76238],
    'Craterhoof Behemoth': [13943],
}
_SWITCH = {'Calcite Snapper','Fluxcharger','Valakut Fireboar','Wandering Fumarole',
           'Crookclaw Transmuter','Invert // Invent','Twisted Reflection','Reverse the Polarity','Inversion Behemoth'}


def select(row, card):
    name = card['name']
    r = row['comment'].lower().replace("’", "'")
    text = card.get('oracle_text','')
    if name in _POWER and row['id'] in _POWER[name]:
        return "freeze"
    if 'Increment' in text and 'increment' in r:
        if r.startswith('an increment ability'):
            return "increment:type"
        if r.startswith("if increment triggers"):
            return "increment:recheck"
        if r.startswith('when comparing the mana spent'):
            return "increment:swap"
        if r.startswith('whenever you cast a spell, check'):
            return "increment:check"
    if r.startswith(('a creature has different power from another','for three creatures to have different powers')) or row['id']==42127:
        if name in ('Augur of Autumn','Loot, the Nexus'):
            return None
        if name in ('Might of the Old Ways','Ritual of Hope','Leinore, Autumn Sovereign'):
            return "coven:resolve"
        if name.startswith('Ambitious Farmhand') or 'Activate only' in text:
            return "coven:activate"
        if 'if you control three or more creatures with different powers' in text:
            return "coven:trigger"
    if 'Formidable' in text:
        active = 'Activate only' in text
        if r.startswith('if you control a creature with power less than 0'):
            return 'total:active' if active else 'total:trigger'
        if r.startswith('other formidable abilities') and not active:
            return 'total:trigger'
        if r.startswith('some formidable abilities') and active and name not in (
                'Circle of Elders','Lurking Arynx'):
            return 'total:active'
    if name.endswith(' Mimic') and 'base power and toughness' in text:
        if r.startswith(('the effect from the ability overwrites','the ability triggers whenever you cast a spell',
                         'if you cast a spell that','any other abilities the mimic')):
            stats = re.search(r'base power and toughness (\d+)/(\d+)', text)
            if stats:
                return f'mimic:{stats[1]}:{stats[2]}'
    if name in _SWITCH and r.startswith(('effects that switch a creature','switching a creature',
                    'because damage remains marked on a creature')):
        return 'switch'
    return None

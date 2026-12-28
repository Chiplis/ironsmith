"""Endure decisions, counter replacement, last known counters and Ordeals."""
import re

_ENTRY = {
    'add': [9803, 29873, 31054, 35877, 42011, 47674, 49180, 60616, 46987],
    'twice': [13360, 39336, 66773],
    'stack': [9805, 31056, 35879, 42013, 46989, 47676, 60619],
    'four': [39338, 66775],
    'self': [35876, 47673, 49185, 75411],
    'battle': [18002], 'who': [73876], 'prevent': [60607, 60608],
    'tribute': [60603], 'exile': [60600], 'late': [53859],
}
_PASS = {
    'Ambitious Augmenter','Broodguard Elite','Buzzard-Wasp Colony','Dockworker Drone',
    'Essence Channeler','Graft Surgeon','Hei Bai, Spirit of Balance','Host of the Hereafter',
    'Iron Apprentice','Parish-Blade Trainee','Scolding Administrator','Sin, Unending Cataclysm',
    'Star Pupil','Zack Fair',
}


def select(row, card):
    r = row['comment'].lower().replace('’', "'")
    name = card['name']
    text = card.get('oracle_text', '')
    i = row['id']
    if (m := re.search(r'\bendures (\d+|X)', text)):
        if r.startswith('if a noncreature permanent is instructed to endure'):
            return 'endure:artifact:' + m[1]
        if r.startswith("if you can't put +1/+1 counters on the creature for any reason as an endure"):
            return 'endure:gone:' + m[1]
        if r.startswith('you choose whether to put +1/+1 counters on the creature or create a spirit'):
            return 'endure:choose:' + m[1]
        if i == 74254:
            return 'endure:warden:X'
    for mode, ids in _ENTRY.items():
        if i in ids:
            return 'entry:' + mode
    if name in _PASS:
        if 'if enough -1/-1 counters' in r:
            return 'pass:lethal'
        if '-1/-1 counters' in r and ('when' in r or 'had' in r):
            return 'pass:minus'
        if 'more than one permanent' in r and ('the ozolith' in r or i == 9174):
            return 'pass:both'
        if "doesn't cause you to move counters" in r or "puts all" in r and 'counters' in r:
            return 'pass:all'
    if name == 'Domri, Chaos Bringer' and i in (17828, 17829, 17830, 17831):
        return 'domri'
    if name == 'The Ozolith':
        return 'stone'
    if name.startswith('Ordeal of'):
        if 'sacrifice the ordeal in some other way' in r or i == 47120:
            return 'ordeal:sac'
        if 'before blockers' in r or 'if the third +1/+1 counter' in r:
            return 'ordeal:attack'
    if r.startswith('this ability triggers on this creature entering') and 'Ally' in text:
        return 'ally'
    if r.startswith('several creatures with outlast') and 'Each creature you control with a +1/+1 counter' in text:
        return 'lord'
    return None

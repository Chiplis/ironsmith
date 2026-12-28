"""Animation, ability loss, counter persistence and tapping recently acquired permanents."""
import re

_SICK = {
    'Ambush Commander': 'static', 'Animate Artifact': 'aura', 'Animate Land': 'spell',
    'Balduvian Conjurer': 'target', 'Balduvian Frostwaker': 'target',
    'Elvish Branchbender': 'target', 'Fendeep Summoner': 'target', 'Hydroform': 'spell',
    'Jolrael, Empress of Beasts': 'player', "Karn's Touch": 'spell',
    'Karn, Silver Golem': 'target', 'Karn, the Great Creator': 'target',
    'Living Terrain': 'aura', 'Natural Affinity': 'global', 'Quirion Druid': 'target',
    'Siege of Towers': 'spell', 'Soilshaper': 'trigger', 'Spike Tiller': 'last',
    'Sydri, Galvanic Genius': 'target', 'Thelonite Druid': 'all', 'Toymaker': 'target',
    'Verdant Touch': 'spell', 'Vivify': 'spell', 'Woodwraith Corrupter': 'target',
    'Xenic Poltergeist': 'target',
}


def select(row, card):
    name = card['name']
    text = card.get('oracle_text', '')
    r = row['comment'].lower().replace("’", "'")
    if 'Devoid' in text and card['type_line'].startswith(('Instant', 'Sorcery')):
        if r.startswith('if a card loses devoid'):
            return 'stack:strip'
        if r.startswith('other cards and abilities can give a card with devoid'):
            return 'stack:paint'
    if r.startswith(("awaken doesn't give the land", "the land will retain any other types")):
        m = re.search(r'Awaken (\d+)', text)
        if m:
            return 'awaken:' + m[1]
    if name in _SICK and (r.startswith('a noncreature permanent that turns') or
                          row['id'] in (31943, 39269, 39270, 72709) or
                          (name == 'Fendeep Summoner' and 'summoning sickness' in r)):
        return 'sick:' + _SICK[name]
    if name.endswith('Zendikon') or name == 'Awaken the Ancient':
        if r.startswith(('when a land becomes a creature', "this doesn't count as a creature entering")):
            return 'aura:entry'
        if r.startswith(('the enchanted permanent will be both', 'the enchanted mountain retains',
                         'awaken the ancient can enchant')):
            return 'aura:types'
        if r.startswith('an ability that turns a land'):
            return 'aura:pump'
        if r.startswith("if a zendikon's last ability triggers"):
            return 'aura:gone'
        if r.startswith('if a zendikon and the land'):
            return 'aura:both'
    if row['id'] in (12255, 74931):
        return 'tap:' + ('3' if row['id'] == 12255 else '2')
    mode = None
    if name.startswith("Genju of") and r.startswith("a noncreature permanent that turns"):
        mode = "sick"
    elif row["id"] == 29171:
        mode = "pump"
    elif row["id"] == 29172:
        mode = "counters"
    elif r.startswith(('until the ability that turns the keyrune', 'each monument is colorless',
                     'this land is colorless until')):
        mode = 'color'
    elif r.startswith(('activating the ability that turns', 'activating the last ability of a monument',
                       'an ability that turns a land into a creature',
                       "if either of glint hawk idol's two abilities", "for example, say one of glint hawk idol",
                       "if mishra's foundry is already a creature")):
        mode = 'pump'
    elif r.startswith('if a monument has any'):
        mode = 'counters'
    elif r.startswith(("a monument can't attack on the turn", 'if glint hawk idol becomes a creature',
                       'if inkmoth nexus entered', "if you've controlled inkmoth nexus",
                       'if you turn frostwalk bastion', "if mishra's foundry becomes a creature")):
        mode = 'sick'
    elif name == 'Glint Hawk Idol' and 'bird' in r:
        mode = 'bird'
    if mode and (name.startswith('Genju of') or 'This land becomes' in text or 'this land becomes' in text
                 or 'this artifact becomes' in text.lower()):
        m = re.search(r'becomes a (?:legendary )?(\d+)/(\d+) ([^.,"]*)', text)
        if m:
            colors = ''.join(ch for col, ch in zip(('white', 'blue', 'black', 'red', 'green'), 'WUBRG')
                             if col in m[3].split()) or '-'
            return f'animate:{mode}:{m[1]}:{m[2]}:{colors}'
    return None

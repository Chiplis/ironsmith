"""Payments while casting, activating and resolving optional costs."""
_UNLESS = {'Barrow Ghoul', 'Circling Vultures', 'Fallow Wurm', 'Harvest Wurm',
           'Hidden Horror', 'Peacekeeper', 'Pendrell Mists', 'Rogue Elephant'}
_DRAGONS = {'Draconic Roar': 'CR', "Dragonlord's Prerogative": 'CCCCUU',
            'Foul-Tongue Invocation': 'CCB', 'Orator of Ojutai': 'CW',
            'Scaleguard Sentinels': 'GG', "Silumgar's Scorn": 'UU'}
_MARTYRS = {'Martyr of Ashes': 'R', 'Martyr of Bones': 'B', 'Martyr of Frost': 'U',
            'Martyr of Sands': 'W', 'Martyr of Spores': 'G'}
_DEFILERS = {'Defiler of Faith': 'W', 'Defiler of Flesh': 'B', 'Defiler of Dreams': 'U',
             'Defiler of Instinct': 'R', 'Defiler of Vigor': 'G'}
_SPENT = {'Azorius Herald': 'UCW', 'Court Hussar': 'WCU', 'Crypt Champion': 'RCCB',
          'Patagia Viper': 'UCCG', 'Plaxmanta': 'GU', 'Squealing Devil': 'BR'}


def select(row, card):
    t = row['comment'].lower().replace('’', "'")
    name = row['card']
    if t.startswith('to activate a cohort ability, the ally with that ability'):
        return 'cohort'
    if name in _UNLESS:
        if t.startswith('when the ability resolves, you choose whether to sacrifice the creature'):
            return 'unless'
        if t.startswith('if the creature is no longer on the battlefield when the ability resolves'):
            return 'gone'
    if name in _SPENT and t.startswith('if this enters in a way other than announcing'):
        return 'spent:' + _SPENT[name]
    if name in _MARTYRS:
        for prefix, mode in (("a card that's already revealed", 'again'),
                             ("each card that's revealed to pay", 'expose'),
                             ("if one of the cards that's revealed to pay", 'leave')):
            if t.startswith(prefix):
                return mode + ':' + _MARTYRS[name]
    if name in _DEFILERS and t.startswith(('you may only pay the additional cost once per permanent',
                                           'some players may make the mental shortcut')):
        return 'defiler:' + _DEFILERS[name]
    if name in _DRAGONS:
        for prefix, mode in (('if one of these spells is copied', 'copy'),
                             ("if you don't reveal a dragon", 'control'),
                             ("you can't reveal more than one dragon", 'once')):
            if t.startswith(prefix):
                return mode + ':' + _DRAGONS[name]
    if name in _ACTIVATE and row['id'] == _ACTIVATE[name][0]:
        return 'self:' + _ACTIVATE[name][1]
    if name in _CAST and row['id'] in _CAST[name][1]:
        return 'sacrifice:' + _CAST[name][0]


# The listed source is itself the sole eligible sacrifice (Kudro requires a pair).
_ACTIVATE = {
    'Bloodflow Connoisseur': (7233, ''), 'Bosh, Iron Golem': (8049, 'CCCR'),
    'Cabal Archon': (9199, 'B'), 'Chittering Witch': (11266, 'CB'),
    'Corpse Traders': (13355, 'CCB'), 'Dark-Dweller Oracle': (15400, 'C'),
    'Deranged Outcast': (16615, 'CG'), 'Extruder': (22212, ''), 'Fallen Angel': (22634, ''),
    'General Kudro of Drannith': (26179, 'CC'), 'Ghost Council of Orzhova': (26482, 'C'),
    'Goblin Chirurgeon': (27602, ''), 'Goblin Trashmaster': (27744, ''),
    'Indulgent Aristocrat': (32889, 'CC'), 'Krav, the Unredeemed': (37581, 'B'),
    "Lampad of Death's Vigil": (37944, 'C'), 'Magmaw': (40326, 'C'),
    'Pashalik Mons': (48094, 'CCCR'), 'Plaguemaw Beast': (49312, ''),
    'Portcullis Vine': (49721, 'CC'), 'Ruthless Knave': (55368, 'CCB'),
    'Scrapyard Recombiner': (56848, ''), 'Seal of Primordium': (57073, ''),
    'Skirsdag Flayer': (59595, 'CCCB'), 'Soulreaper of Mogis': (61072, 'CCB'),
    'Thallid Soothsayer': (66405, 'CC'), 'Titan Hunter': (68758, 'CB'),
}
_CAST = {
    'Bankrupt in Blood': ('CB', {5133, 5134}), 'Bayou Groff': ('CG', {5677}),
    'Blood for Bones': ('CCCB', {7123}), 'Bone Shards': ('B', {7760}),
    'Bone Splinters': ('B', {7764}), 'Collateral Damage': ('R', {12253}),
    'Eldritch Evolution': ('CGG', {19753, 19754}), 'Heartfire': ('CR', {30230}),
    'Lash of the Balrog': ('B', {38003}), 'Merciless Resolve': ('CCB', {41721}),
    'Natural Order': ('CCGG', {44592, 44593}), 'Neoform': ('GU', {44872}),
    'Ruthless Disposal': ('CCCCB', {55355, 55357}),
}

"""Cost grants, mono-hybrid announcements and discounts with overlapping conditions."""

_GRANTS = {
    'Chief Engineer', 'Party Thrasher', 'Peri Brown', 'We Ride at Dawn',
    'Invasion of Segovia', 'Eirdu, Carrier of Dawn', 'Dazzling Theater',
    'Inspiring Statuary', 'Wand of the Worldsoul', 'Archway of Innovation',
    'Fallaji Wayfarer', 'Hogaak, Arisen Necropolis',
}
_FAMILIAR = {
    'Nightscape Familiar': 'U', 'Stormscape Familiar': 'B', 'Sunscape Familiar': 'G',
    'Thornscape Familiar': 'R', 'Thunderscape Familiar': 'B', 'Helm of Awakening': 'R',
}


def select(row, card):
    name = row['card'].split(' // ')[0]
    t = row['comment'].lower().replace('’', "'")
    if name in _GRANTS and ('improvise' in t or 'convoke' in t):
        for phrase, key in (
            ('because ', 'alt'),
            ('if a creature you control has a mana ability', 'mana'),
            ('if an artifact you control has a mana ability', 'mana'),
            ('when calculating a spell', 'tax'),
            ('you can tap any untapped', 'sick'),
            ('tapping a multicolored creature', 'colors'),
            ('tapping an untapped creature', 'combat'),
            ('multiple instances of', 'double'),
            ('if the next spell you cast after wand', 'double'),
            ("improvise can't pay for", 'generic_only'),
            ("improvise can't be used", 'casting_only'),
            ('when using ', 'x'),
            ('if you sacrifice ', 'remove'),
        ):
            if t.startswith(phrase):
                return 'grant:' + key
    if name in _FAMILIAR and t.startswith('if this card is sacrificed to pay part'):
        return 'sacrifice:' + _FAMILIAR[name]
    if name in _FAMILIAR and t in {
        'can never affect the colored part of the cost.',
        'the effect is cumulative.',
        'the lower cost is not optional like with some other cost reducers.',
        'this can lower the cost to zero, but not below zero.',
    }:
        return 'mandatory:' + _FAMILIAR[name]
    if name.endswith(' Banneret') and t.startswith(('a spell you cast that', 'spells you cast that have both', 'the effect reduces the total cost', "ballyrush banneret's ability doesn't change")):
        return 'banneret'
    if t.startswith('each monument has one ability that reduces'):
        return 'monument'
    if 'will trigger whether you tapped any creatures to pay' in t and 'convoke' in t:
        return 'trigger'
    if t.startswith("you can't tap more creatures to") and 'convoke' in t:
        return 'limit'
    if name in ('Bottle-Cap Blast', 'Synth Infiltrator') and t.startswith("improvise doesn't change"):
        return 'floor'
    if t.startswith('the cost reduction ability reduces only the generic') and name in {
        'Daybreak Chimera', 'Drag to the Underworld', 'The Cauldron of Eternity',
        'The Circle of Loyalty', 'The Magic Mirror', 'The Lord of the Eagles',
    }:
        return 'self'
    if name in {'Herald of the Pantheon', "Jace's Sanctum", 'Conduit of Ruin', 'Arcane Melee'} and (
        t.startswith(('if there are additional costs', "conduit of ruin's last ability can't reduce",
                      "conduit of ruin's last ability doesn't change"))
        or 'can reduce alternative costs' in t or 'can apply to alternative costs' in t
    ):
        return 'discount'

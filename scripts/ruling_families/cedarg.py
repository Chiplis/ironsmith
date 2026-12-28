"""Collective Inferno through Compassionate Healer."""

CASES = {
    'Collective Inferno': {12287: 'inferno', 12288: 'inferno', 12290: 'inferno'},
    'Collective Override': {12299: 'collective'},
    'Collective Resistance': {12302: 'collective'},
    'Collective Voyage': {12313: 'collective'},
    'Colossal Clone Master': {12355: 'collective'},
    'Colossal Rattlewurm': {12385: 'collective'},
    'Colossus of Akros': {12400: 'collective'},
    'Coma Veil': {12405: 'collective'},
    'Combadge': {12408: 'collective'},
    'Combat Celebrant': {12410: 'celebrant', 12415: 'celebrant'},
    'Combine Guildmage': {12432: 'guild', 12434: 'guild'},
    'Combustible Gearhulk': {12444: 'guild'},
    'Comet Storm': {12448: 'comet_storm', 12450: 'comet_storm'},
    'Comet, Stellar Pup': {12463: 'comet'},
    'Command Performance': {12477: 'guild'},
    'Command the Dreadhorde': {12481: 'guild'},
    'Commander Liara Portyr': {12492: 'commanders', 12493: 'commanders'},
    'Commander Mustard': {12495: 'commanders'},
    'Commander Raffi Musiker': {12496: 'commanders'},
    'Communal Brewing': {12541: 'commanders', 12542: 'commanders'},
    'Compassionate Healer': {12555: 'commanders'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])

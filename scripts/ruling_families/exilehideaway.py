"""Face-down exile, linked casting permissions and hideaway."""

CASES = {
    'Apple of Eden, Isu Relic': {2713: 'apple', 2714: 'apple', 2715: 'apple'},
    "Collector's Cage": {12319: 'hide', 12324: 'hide'},
    'Edward Kenway': {19523: 'stolen'},
    'Etrata, Deadly Fugitive': {21614: 'etrata'},
    'Etrata, the Silencer': {21621: 'etrata', 21622: 'etrata', 21623: 'etrata', 21624: 'etrata', 21625: 'etrata'},
    'Evercoat Ursine': {21678: 'hide', 21680: 'hide'},
    "Forger's Foundry": {24787: 'foundry', 24788: 'foundry', 24789: 'foundry', 24790: 'foundry', 24791: 'foundry'},
    'Headliner Scarlett': {30176: 'private', 30177: 'private'},
    'Ixhel, Scion of Atraxa': {34662: 'stolen', 34666: 'stolen', 34667: 'stolen'},
    "Kayla's Music Box": {36263: 'private'},
    'Kheru Mind-Eater': {36663: 'stolen', 36664: 'stolen', 36665: 'stolen', 36666: 'stolen', 36667: 'stolen'},
    'Lobelia, Defender of Bag End': {39369: 'private', 39372: 'private', 39373: 'private'},
    'Mindleecher': {42293: 'stolen', 42294: 'stolen', 42296: 'stolen', 42297: 'stolen', 42298: 'stolen'},
    'Outrageous Robbery': {47463: 'lost'},
    'Petty Larceny': {48647: 'lost'},
    'Shelldock Isle': {58360: 'hide'},
    'Spinerock Knoll': {61670: 'hide', 61671: 'hide', 61672: 'hide'},
    "Summoner's Egg": {63961: 'egg', 63962: 'egg', 63963: 'egg'},
    'The Creation of Avacyn': {66679: 'saga', 66680: 'saga', 66681: 'saga'},
    'Time Reaper': {68633: 'reaper'},
    'Ugin, the Ineffable': {70826: 'private'},
    'Windbrisk Heights': {75400: 'hide'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])

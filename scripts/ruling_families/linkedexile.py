"""Return and exile links in the frozen corpus."""

CASES = {
    'Aligned Hedron Network': {1601: 'network', 1602: 'network', 1606: 'network'},
    'Another Round': {2572: 'round', 2573: 'round', 2574: 'round', 2576: 'round', 2577: 'round'},
    'Baffling End': {4865: 'baffling', 4866: 'baffling'},
    'Bishop of Binding': {6444: 'bishop', 6446: 'bishop', 6447: 'bishop'},
    'Body Snatcher': {7515: 'snatcher', 7516: 'snatcher'},
    'Borrowed Time': {8028: 'ring'},
    'Brutal Cathar // Moonrage Brute': {8896: 'ring'},
    'Colossal Whale': {12390: 'attack_blink', 12394: 'attack_blink'},
    'Emiel the Blessed': {20507: 'emiel', 20509: 'emiel', 20511: 'emiel', 20512: 'emiel'},
    'Flicker': {24410: 'blink', 24411: 'blink'},
    'Flickerform': {24416: 'form', 24417: 'form'},
    'Flickering Spirit': {24422: 'blink'},
    'Galepowder Mage': {25689: 'attack_blink', 25690: 'attack_blink'},
    'Hixus, Prison Warden': {31197: 'hixus', 31198: 'hixus', 31201: 'hixus'},
    'Hostage Taker': {31570: 'ring', 31572: 'ring'},
    'Idol of Endurance': {32225: 'idol', 32227: 'idol', 32228: 'idol'},
    'In the Trenches': {32689: 'trenches', 32692: 'trenches', 32693: 'trenches'},
    'Induced Amnesia': {32875: 'amnesia', 32876: 'amnesia'},
    "Ixalan's Binding": {34642: 'binding', 34643: 'binding', 34645: 'ring'},
    'Planar Guide': {49347: 'guide', 49348: 'guide', 49350: 'guide'},
    'Portcullis': {49717: 'port', 49718: 'port', 49719: 'port'},
    'Ruin Ghost': {55101: 'blink', 55102: 'blink'},
    'Silkwrap': {59174: 'ring', 59178: 'ring'},
    "Teferi's Time Twist": {65652: 'blink', 65653: 'blink'},
    'Temporary Lockdown': {65885: 'lockdown', 65886: 'lockdown', 65890: 'lockdown'},
    'Vanish into Memory': {72156: 'vanish', 72157: 'vanish', 72158: 'vanish'},
    'Venser, the Sojourner': {72656: 'blink'},
    'Yorion, Sky Nomad': {76455: 'yorion', 76464: 'yorion', 76465: 'yorion'},
}


def select(row, card):
    return CASES.get(row["card"], {}).get(row["id"])

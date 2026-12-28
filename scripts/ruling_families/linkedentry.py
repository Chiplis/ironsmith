"""As-enters choices, linked triggers, and resolution after departure."""

_CASES = {
    5312: ("Barrensteppe Siege", "unselected"),
    5589: ("Battle of Hoover Dam", "unselected"),
    11514: ("Citadel Siege", "siege"),
    11515: ("Citadel Siege", "siege"),
    11516: ("Citadel Siege", "siege"),
    13268: ("Coral Atoll", "land"),
    15484: ("Dauntless Bodyguard", "instant"),
    15485: ("Dauntless Bodyguard", "instant"),
    15486: ("Dauntless Bodyguard", "instant"),
    16639: ("Dermotaxi", "instant"),
    17956: ("Dormant Volcano", "land"),
    20391: ("Emeria Captain", "instant"),
    21033: ("Ephara's Enlightenment", "gone"),
    21702: ("Everglades", "land"),
    25252: ("Frontier Siege", "siege"),
    25253: ("Frontier Siege", "siege"),
    25256: ("Frontier Siege", "siege"),
    25305: ("Frostcliff Siege", "unselected"),
    27033: ("Glacierwood Siege", "unselected"),
    31308: ("Hollowmurk Siege", "unselected"),
    31927: ("Hydra's Growth", "gone"),
    32586: ("Implement of Combustion", "implement"),
    32588: ("Implement of Examination", "implement"),
    32590: ("Implement of Ferocity", "implement"),
    32592: ("Implement of Improvement", "implement"),
    32594: ("Implement of Malice", "implement"),
    35588: ("Jungle Basin", "land"),
    36077: ("Karoo", "land"),
    40735: ("Mantle of the Ancients", "gone"),
    43379: ("Monastery Siege", "siege"),
    43380: ("Monastery Siege", "siege"),
    43381: ("Monastery Siege", "siege"),
    46967: ("Opportunistic Dragon", "gone"),
    47801: ("Palace Siege", "siege"),
    47802: ("Palace Siege", "siege"),
    47803: ("Palace Siege", "siege"),
    48783: ("Phenomenon Investigators", "unselected"),
    62318: ("Stangg", "gone"),
    63449: ("Struggle for Project Purity", "unselected"),
    71076: ("Unctus's Retrofitter", "gone"),
    76005: ("Wormfang Drake", "gone"),
}


def select(row, card):
    case = _CASES.get(row["id"])
    if case and row["card"] == case[0]:
        return case[1]

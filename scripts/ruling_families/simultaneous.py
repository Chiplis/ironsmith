"""Three-seat choices, disclosures and simultaneous outcomes."""
CASES = {
    1179: ('Agitator Ant', 'table'),
    47286: ('Orzhov Advokist', 'table'),
    47288: ('Orzhov Advokist', 'table'),
    17580: ('Divine Reckoning', 'table'),
    13054: ('Consuming Tide', 'table'),
    18745: ('Druid of Purification', 'table'),
    22235: ('Eye of Doom', 'table'),
    22236: ('Eye of Doom', 'table'),
    24745: ('Foreboding Steamboat', 'table'),
    24749: ('Foreboding Steamboat', 'table'),
    24907: ('Fortunate Few', 'table'),
    24908: ('Fortunate Few', 'table'),
    46667: ("Olórin's Searing Light", 'table'),
    46668: ("Olórin's Searing Light", 'table'),
    51620: ('Rags // Riches', 'table'),
    51624: ('Rags // Riches', 'table'),
    51625: ('Rags // Riches', 'table'),
    63947: ('Summon: Valefor', 'table'),
    4260: ('Augusta, Order Returned', 'zones'),
    18556: ('Dredge the Mire', 'zones'),
    34638: ('Iwamori of the Open Fist', 'zones'),
    37776: ('Kynaios and Tiro of Meletis', 'zones'),
    37777: ('Kynaios and Tiro of Meletis', 'zones'),
    58738: ('Show and Tell', 'zones'),
    58739: ('Show and Tell', 'zones'),
    74449: ('Watchers of the Dead', 'zones'),
    74450: ('Watchers of the Dead', 'zones'),
    55103: ('Ruin Grinder', 'wheel'),
    62686: ('Step Between Worlds', 'wheel'),
    62690: ('Step Between Worlds', 'wheel'),
    70211: ('Turtles in Time', 'wheel'),
    65922: ('Tempting Contract', 'wheel'),
    57471: ('Selective Obliteration', 'color'),
    57472: ('Selective Obliteration', 'color'),
    57473: ('Selective Obliteration', 'color'),
    57474: ('Selective Obliteration', 'color'),
    57475: ('Selective Obliteration', 'color'),
    52000: ("Rankle's Prank", 'discard'),
    52003: ('Rankle, Master of Pranks', 'discard'),
    68711: ('Tinybones Joins Up', 'discard'),
    31273: ('Hollow Marauder', 'discard'),
    51770: ('Ral Zarek, Guest Lecturer', 'discard'),
    13185: ('Conundrum Sphinx', 'name'),
}


def select(row, card):
    item = CASES.get(row["id"])
    if item and row["card"] == item[0]:
        return item[1]


"""Remaining Boros through Breeches interactions."""

CASES = {
    7977: ('Boros Battleshaper', 'boros'),
    7978: ('Boros Battleshaper', 'boros'),
    7983: ('Boros Charm', 'boros'),
    7988: ('Boros Fury-Shield', 'boros'),
    7997: ('Boros Reckoner', 'boros'),
    8000: ('Boros Strike-Captain', 'boros'),
    8002: ('Boros Strike-Captain', 'boros'),
    8008: ('Borrowed Grace', 'boros'),
    8066: ('Bottle of Suleiman', 'bottle'),
    8071: ('Bottomless Pit', 'bottle'),
    8072: ('Bottomless Pool // Locker Room', 'bottle'),
    8095: ('Bounce Chamber', 'bottle'),
    8099: ('Bound // Determined', 'bottle'),
    8121: ('Bounding Felidar', 'bottle'),
    8133: ('Bow of Nylea', 'bottle'),
    8147: ('Brad Boimler, Eager Ensign', 'bottle'),
    8151: ('Brago, King Eternal', 'brago'),
    8152: ('Brago, King Eternal', 'brago'),
    8160: ('Braided Net // Braided Quipu', 'brago'),
    8161: ('Braided Net // Braided Quipu', 'brago'),
    8165: ('Braids, Arisen Nightmare', 'brago'),
    8194: ('Brain in a Jar', 'brago'),
    8197: ('Brain in a Jar', 'brago'),
    8199: ('Brainbite', 'brago'),
    8208: ('Brallin, Skyshark Rider', 'brago'),
    8209: ('Brallin, Skyshark Rider', 'brago'),
    8248: ('Bramblewood Paragon', 'brass'),
    8289: ('Brash Taunter', 'brass'),
    8304: ("Brass's Tunnel-Grinder // Tecutlan, the Searing Rift", 'brass'),
    8306: ("Brass's Tunnel-Grinder // Tecutlan, the Searing Rift", 'brass'),
    8316: ("Brass's Tunnel-Grinder // Tecutlan, the Searing Rift", 'brass'),
    8334: ('Brazen Blademaster', 'brass'),
    8371: ('Breaching Leviathan', 'breaks'),
    8395: ('Break Under Pressure', 'breaks'),
    8396: ('Break Under Pressure', 'breaks'),
    8398: ('Break of Day', 'breaks'),
    8405: ('Break the Spell', 'breaks'),
    8406: ('Break the Spell', 'breaks'),
    8446: ('Breeches, Brazen Plunderer', 'breaks'),
    8447: ('Breeches, Brazen Plunderer', 'breaks'),
}


def select(row, card):
    scenario = CASES.get(row["id"])
    if scenario and scenario[0] == row["card"]:
        return scenario[1]

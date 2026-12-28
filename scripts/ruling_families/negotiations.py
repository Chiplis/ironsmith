"""Team combat, player seats, turn choices and departures."""
CASES = {
    4775: ('Azure Fleet Admiral', 'attack'),
    11737: ('Cleaving Skyrider', 'attack'),
    21078: ('Epistolary Librarian', 'attack'),
    71598: ('Unstable Glyphbridge // Sandswirl Wanderglyph', 'attack'),
    549: ('Admiral Beckett Brass', 'damage'),
    13162: ('Contested Game Ball', 'damage'),
    56989: ('Scythe Specter', 'damage'),
    61073: ('Souls of the Faultless', 'damage'),
    47727: ('Pain Magnification', 'damage'),
    18020: ('Dovin, Architect of Law', 'team'),
    26716: ('Gideon of the Trials', 'team'),
    31179: ('Hithlain Rope', 'team'),
    33128: ('Inniaz, the Gale Force', 'team'),
    33231: ('Insatiable Hemophage', 'team'),
    42527: ('Mirrodin Besieged', 'team'),
    45157: ('Nicol Bolas, Dragon-God', 'team'),
    50974: ('Pyroclastic Hellion', 'team'),
    53017: ('Relic Vial', 'team'),
    56759: ('Scourge of the Skyclaves', 'team'),
    69815: ('Triskaidekaphobia', 'team'),
    19908: ('Elesh Norn, Mother of Machines', 'etb'),
    69578: ('Traveling Chocobo', 'etb'),
    73205: ('Virtue of Knowledge // Vantress Visions', 'etb'),
    3845: ('Ashiok, Sculptor of Fears', 'depart'),
    27781: ('God-Eternal Kefnet', 'depart'),
    27795: ('God-Eternal Oketra', 'depart'),
    27804: ('God-Eternal Rhonas', 'depart'),
    32310: ('Ilharg, the Raze-Boar', 'depart'),
    42412: ("Minion's Return", 'depart'),
    13385: ('Corrosion', 'upkeep'),
    21106: ('Equipoise', 'upkeep'),
    21188: ('Erhnam Djinn', 'upkeep'),
    40565: ('Malignant Growth', 'upkeep'),
    11518: ('Citanul Druid', 'opponents'),
    28793: ('Grim Feast', 'opponents'),
    53067: ('Remorseless Punishment', 'opponents'),
    57035: ("Sea God's Revenge", 'opponents'),
    18818: ('Dubious Challenge', 'opponents'),
    382: ('Acererak the Archlich', 'opponents'),
    3362: ('Arena', 'opponents'),
}


def select(row, card):
    item = CASES.get(row["id"])
    if item and row["card"] == item[0]:
        return item[1]


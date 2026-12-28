"""Thunderous Orator through Tombstone Stairwell in the frozen December snapshot."""

_CASES = {
    68426: ('Thunderous Orator', "attack"),
    68427: ('Thunderous Orator', "attack"),
    68591: ('Tifa, Martial Artist', "attack"),
    68600: ("Tilonalli's Knight", "attack"),
    68601: ("Tilonalli's Knight", "attack"),
    68611: ("Tilonalli's Summoner", "attack"),
    68772: ('Titanbones, Towering Heart', "attack"),
    68527: ('Tidal Flats', "combat"),
    68528: ('Tidal Flats', "combat"),
    68529: ('Tidal Flats', "combat"),
    68547: ('Tide of War', "combat"),
    68549: ('Tide of War', "combat"),
    68662: ('Time to Reflect', "combat"),
    68663: ('Time to Reflect', "combat"),
    68486: ('Tibalt, the Fiend-Blooded', "stats"),
    68530: ('Tidal Influence', "stats"),
    68619: ('Timber Paladin', "stats"),
    68631: ('Time Elemental', "stats"),
    68646: ('Time Wipe', "stats"),
    68657: ('Time of Ice', "stats"),
    68658: ('Time of Ice', "stats"),
    68641: ('Time Vault', "vault"),
    68642: ('Time Vault', "vault"),
    68664: ('Timebender', "bind"),
    68743: ("Tishana's Tidebinder", "bind"),
    68744: ("Tishana's Tidebinder", "bind"),
    68745: ("Tishana's Tidebinder", "bind"),
    68759: ('Titan of Industry', "bind"),
    68712: ('Tinybones, Bauble Burglar', "cast"),
    68812: ("Titans' Vanguard", "cast"),
    68852: ('Tlincalli Hunter // Retrieve Prey', "cast"),
    68878: ('Together Forever', "cast"),
    68914: ('Tokka & Rahzar, Terrible Twos', "cast"),
    68916: ('Tolaria West', "cast"),
    68862: ('Toby, Beastie Befriender', "beast"),
    68863: ('Toby, Beastie Befriender', "beast"),
    68864: ('Toby, Beastie Befriender', "beast"),
    68866: ('Toby, Beastie Befriender', "beast"),
    68918: ('Tolarian Contempt', "late"),
    68935: ('Tolarian Kraken', "late"),
    68985: ('Tomb Tyrant', "late"),
    69009: ('Tombstone Stairwell', "late"),
    69011: ('Tombstone Stairwell', "late"),
    69012: ('Tombstone Stairwell', "late"),
    69013: ('Tombstone Stairwell', "late"),
    68960: ('Tom Bombadil', "saga"),
    68961: ('Tom Bombadil', "saga"),
    68962: ('Tom Bombadil', "saga"),
}


def select(row, card):
    case = _CASES.get(row["id"])
    if case and row["card"] == case[0]:
        return case[1]
    return None

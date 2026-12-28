"""Interactions between permission, price choice and the final cost."""
AIR = {
    "Aang, Airbending Master", "Aang, Swift Savior", "Aang, the Last Airbender",
    "Airbender Ascension", "Airbender's Reversal", "Airbending Lesson",
    "Appa, Loyal Sky Bison", "Appa, Steadfast Guardian", "Glider Staff", "Whirlwind Technique",
}
GRANTS = {
    "Elven Chorus", "Garruk's Horde", "Vizier of the Menagerie",
    "Vivien, Monsters' Advocate", "Experimental Frenzy", "Korlessa, Scale Singer",
    "Nalia de'Arnise", "Elsha of the Infinite", "Precognition Field", "Galea, Kindler of Hope",
}
MODIFIERS = {
    "Ancient Cellarspawn": "demon", "Gagh Slinger": "warrior",
    "Doran, Besieged by Time": "defender", "Herald of War": "angel2",
    "Starnheim Aspirant": "angel2", "Starnheim Courser": "artifact",
    "Sokka, Swordmaster": "equipment", "Golden-Tail Trainer": "equipment",
    "Hero of Iroas": "aura", "Inquisitive Glimmer": "enchantment",
    "Thryx, the Sudden Storm": "instant", "Tam, the Possibility": "walker",
    "Longshot, Rebel Bowman": "instant", "Lyse Hext": "instant",
    "Naiad of Hidden Coves": "instant", "It That Heralds the End": "colorless",
    "God-Pharaoh's Statue": "tax2", "Reidane, God of the Worthy": "tax2",
    "Thalia, the Survivor": "tax", "Tithe Taker": "tax",
    "Gran-Gran": "instant", "Ezzaroot Channeler": "creature2",
    "Serah Farron": "legend2", "Sami, Wildcat Captain": "affinity2",
}
FLASH = {
    "Backdraft Hellkite", "Dralnu, Lich Lord", "Flashback", "Iroh, Grand Lotus",
    "Katilda and Lier", "Lier, Disciple of the Drowned", "Return the Past",
    "Slickshot Lockpicker", "Snapcaster Mage", "Sphinx of Forgotten Lore",
    "Stingcaster Mage", "Archmage's Newt",
}
ADVENTURES = {
    "Amethyst Dragon", "Elusive Otter", "Emerald Dragon", "Ettercap",
    "Horned Loch-Whale", "Hypnotic Sprite", "My Precious", "Ondu Knotmaster", "Picnic Ruiner",
    "Promise of Aclazotz", "Sapphire Dragon", "Spellscorn Coven", "Twice Upon a Time",
    "Virtue of Knowledge",
}


def select(row, card):
    n = row["card"].split(" // ")[0]
    t = row["comment"].lower().replace("’", "'")
    if n in AIR and t.startswith("since you are using an alternative cost to cast a spell from exile this way"):
        return "air"
    if n in GRANTS and t.startswith("you'll still pay all costs") and "alternative costs" in t:
        return "top"
    if n in ADVENTURES:
        if t.startswith("casting a card as an adventure isn't casting it for an alternative cost"):
            return "adventure"
        if t.startswith("if an effect copies an adventure spell, that copy is exiled as it resolves"):
            return "copy"
        if t.startswith("if you cast an adventurer card as an adventure, use only its alternative"):
            return "permission"
    if t.startswith("to determine the total cost of a spell") and "mana value" in t:
        if n in FLASH:
            return "flash"
        return MODIFIERS.get(n)

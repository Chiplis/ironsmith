"""Source links and activated abilities acquired from other cards."""
GAIN = {
    "Necrotic Ooze", "Conspicuous Snoop", "Thranduil, the Elvenking", "Myr Welder",
    "Trazyn the Infinite", "Mirran Safehouse", "Steward of the Harvest", "Territory Forge",
    "Sharkey, Tyrant of the Shire", "Mairsil, the Pretender", "Rex, Cyber-Hound",
    "Quicksilver Elemental", "Marvin, Murderous Mimic", "Patchwork Crawler",
    "Dark Impostor", "Drana and Linvala", "Grell Philosopher",
}
# Special cases use the frozen ruling ordinal together with the card name.
SPECIAL = {
    "Mairsil, the Pretender": {40421: "gain", 40427: "control", 40431: "reenter"},
    "Myr Welder": {44148: "gain"},
    "Dark Impostor": {15357: "distinct", 15358: "reenter"},
    "Patchwork Crawler": {48134: "distinct", 48135: "reenter"},
    "Quicksilver Elemental": {51298: "several", 51299: "gain", 51302: "gain"},
    "Marvin, Murderous Mimic": {41101: "removed"},
    "Mimic Vat": {
        42183: "etb", 42184: "decline", 42185: "end", 42187: "x", 42188: "noncreature",
        42189: "stifle", 42190: "dies", 42191: "replace", 42192: "independent",
        42193: "empty", 42194: "animate", 42196: "instant",
    },
    "Prototype Portal": {50577: "etb", 50578: "remove", 50579: "x", 50580: "amount", 50581: "unlinked"},
    "Soul Foundry": {60900: "cost", 60901: "enter", 60902: "copy"},
    "Chrome Mox": {11368: "mox", 11370: "mox"},
    "Duplicant": {18970: "base"},
}


def select(row, card):
    name = row["card"]
    r = row["comment"].lower()
    if name in GAIN and (r.startswith("if an activated ability of") and "name" in r or
                         "gains only activated abilities" in r or "gain only activated abilities" in r):
        return "gain"
    return SPECIAL.get(name, {}).get(int(row["id"]))

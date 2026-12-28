"""Mana production, actual spending and X in zone-specific mana values."""
import re

_TARGET = {
    "Abrupt Decay": "low", "Claim the Firstborn": "low", "Despark": "high",
    "Epic Downfall": "high", "Fragmentize": "low", "Isolate": "low",
    "Legion's End": "low", "Eliminate": "low", "Bloodchief's Thirst": "low",
    "Archmage's Charm": "low:2", "Tyrant's Scorn": "low:0",
}
_TYPES = {"Cactus Preserve", "Horizon of Progress", "Incubation Druid", "Naga Vitalist",
          "Reflecting Pool", "Plaza of Harmony", "Benthic Explorers"}
_EXTRA = {"Heartbeat of Spring", "Mana Flare", "Mirari's Wake", "Nikya of the Old Ways",
          "Vorinclex, Voice of Hunger", "Kinnan, Bonder Prodigy", "Roxanne, Starfall Savant"}


def select(row, card):
    name = row["card"]
    t = row["comment"].replace("’", "'")
    if t == "The types of mana are white, blue, black, red, green, and colorless.":
        if name in _TYPES:
            return "types"
        if name in _EXTRA:
            return "extra"
    if name in _TYPES | {"Exotic Orchard", "Fellwar Stone"}:
        if "checks the effects of all mana-producing abilities" in t:
            return "tapped"
        if "doesn't care about any restrictions or riders" in t:
            return "unrestricted"
        if t.startswith("Multiple Reflecting Pools"):
            return "pair"
        if t.startswith("Lands that produce mana based only"):
            return "cycle"
        if t.startswith("It only produces one mana even if"):
            return "double"
        if t.startswith("The ability can be activated if the opponent has no lands"):
            return "empty"
        if t.startswith("This works even if the opponent's lands are tapped"):
            return "tapped"
    if name in {"Chamber Sentry", "Engineered Explosives", "Springmantle Cleric",
                "Pentad Prism", "Arcbound Wanderer"}:
        if t.startswith(("This card has modular—sunburst", "Colorless mana won't give",
                         "You can choose any value for X as you cast")):
            return "sunburst"
        if "enters the battlefield without being cast" in t:
            return "uncast"
        if t.startswith(("Sunburst checks what mana was actually spent", "If an effect allows you to spend mana as though")):
            return "as-though"
        if t.startswith("Once Pentad Prism has run out"):
            return "empty-prism"
    if t.startswith("The generic X cost is still considered generic"):
        return "generic"
    if name=="Gaze of Granite" and t.startswith("If a permanent has {X} in its mana cost"):
        return "destroy"
    if name=="Reanimate" and t.startswith("If a card in a graveyard has {X} in its mana cost"):
        return "reanimate"
    m = re.fullmatch(r"If (.+) has \{X\} in its mana cost, X is considered to be 0\.", t)
    if not m:
        return None
    noun = m[1]
    if noun in ("a permanent", "a creature on the battlefield", "the chosen creature",
                "the chosen permanent", "a permanent on the battlefield",
                "a creature or planeswalker on the battlefield"):
        if name in _TARGET:
            return "target:" + _TARGET[name]
        if name in {"Ritual of Soot", "Gaze of Granite", "Fatal Push"}:
            return "destroy"
        if name in {"Vraska, Golgari Queen", "Kaya, Orzhov Usurper", "Skyclave Apparition",
                    "Noxious Dragon", "Law-Rune Enforcer", "Elspeth Conquers Death"}:
            return "ability:high" if name in {"Elspeth Conquers Death", "Law-Rune Enforcer"} else "ability:low"
        if name in {"One with the Machine", "Rush of Knowledge"}:
            return "draw"
        return "shared:x:field"
    if noun.startswith("a card in "):
        for word in ("library", "graveyard", "hand", "exile"):
            if noun.endswith(word):
                if name == "Interpret the Signs":
                    return "interpret"
                if name == "Command the Dreadhorde":
                    return "reanimate"
                if word=="graveyard" and name in {"Ajani, Adversary of Tyrants", "Auriok Salvagers",
                        "Cavalier of Night", "Dawn Evangel", "Goblin Engineer", "Tethmos High Priest"}:
                    return "grave-ability:low"
                if word=="graveyard" and name in {"Unearth", "Sevinne's Reclamation"}:
                    return "grave-spell:low"
                return "shared:x:" + word
    return None

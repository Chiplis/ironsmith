"""Alternative prices requiring prior casts, discard, taps or returning a land."""
import re


def _price(text):
    # Announce X=1 for Fall of the Titans. Choose black for hybrid mayhem.
    return "".join("C" * int(p) if p.isdigit() else "C" if p == "X" else p[0]
                   for p in re.findall(r"\{([^}]+)\}", text))


def select(row, card):
    t = row["comment"].lower().replace("’", "'")
    name = row["card"]
    oracle = card.get("oracle_text", "")
    instant = "Instant" in card["type_line"]
    for keyword, rules in (
        ("Surge", (
            ("casting a spell for its surge cost doesn't change", "value"),
            ("for some cards, surge represents only", "discount"),
            ("if an instant or sorcery spell cast for its surge cost is copied", "copy"),
            ("the other spell that you or a teammate cast can be", "prior"))),
        ("Web-slinging", (
            ("the creature you return must be tapped at the time you pay costs", "tap"),
            ("web-slinging represents an alternative cost", "price"),
            ("you must follow all normal timing rules when casting a spell with web-slinging", "timing"))),
        ("Mayhem", (
            ("mayhem represents an alternative cost", "price"),
            ("you must follow all normal timing rules when casting a spell with mayhem", "timing"))),
    ):
        match = re.search(rf"^{keyword} ((?:\{{[^}}]+\}})+)", oracle, re.M)
        if not match:
            continue
        for prefix, kind in rules:
            if t.startswith(prefix):
                if kind == "copy" and not (instant or "Sorcery" in card["type_line"]):
                    return "shared:Surge:copy:CCCUU:s"
                timing = "i" if instant or "Flash" in oracle.splitlines() else "s"
                return f"{keyword}:{kind}:{_price(match[1])}:{timing}"
    if name == "Oscorp Industries" and t.startswith(("you can play oscorp", "you must follow all normal timing rules")):
        return "land"
    if name.endswith(" Borderpost") and t.startswith(("casting this card by paying its alternative cost",
            "to satisfy the alternative cost", "as you cast a spell, you get a chance to activate mana abilities")):
        return "border"
    if t.startswith("if an effect allows you to pay an alternative cost rather than a spell's mana cost, you may pay that alternative cost when you jump-start"):
        if re.search(r"^Jump-start", oracle, re.M) or name == "Niv-Mizzet, Supreme":
            return "jump"
    if name == "Lasyd Prowler" and t.startswith("the value of x is calculated only once"):
        return "renew"
    if name == "Naga Fleshcrafter":
        if t.startswith(("if the copied creature is copying something else", "both of naga fleshcrafter's abilities copy")):
            return "naga"
        if t.startswith("you can choose not to have naga fleshcrafter enter"):
            return "decline"

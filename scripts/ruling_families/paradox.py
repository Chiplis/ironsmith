"""Casting origin, addendum, spell ordinals and discounts."""


def select(row, card):
    t = row["comment"].replace("’", "'")
    n = row["card"]
    totals = n in {"Impending Flux", "Surge of Brilliance"}
    if t.startswith("Paradox abilities count any spells cast"):
        return "total" if totals else "origins"
    if t.startswith("If a spell or ability allows you to copy a spell") and "paradox abilities" in t:
        return "copy_total" if totals else "copy"
    if t.startswith("A triggered ability that triggers when a spell is cast from anywhere other"):
        return "shared:inactive" if totals else "inactive"
    if t.startswith("An instant or sorcery that counts how many spells you've cast from anywhere other"):
        return "total" if totals else "shared:total"
    if totals and "from exile, it counts itself" in t:
        return "total"
    if t.startswith("Addendum abilities of instant spells apply"):
        return "addendum"
    if t.startswith("The cost reduction applies only to generic mana in the costs of spells you cast from anywhere"):
        return "origin_price"
    if n in {"Raging Battle Mouse", "Highspire Bell-Ringer", "Alisaie Leveilleur",
             "Monk Class", "Uthros Psionicist"}:
        if t.startswith("If you have more than one Monk Class"):
            return "cumulative"
        if "second spell" in t or "cost-reduction ability" in t or "will count any spells" in t:
            return "price"
    if n in {"Station Monitor", "Sunstar Lightsmith", "Illvoi Operative", "Cosmogrand Zenith"}:
        if "resolves before the spell" in t:
            return "trigger"
        if "will count any spells" in t:
            return "first"
    if n in {"Loan Shark", "Illvoi Infiltrator", "Brightspear Zealot", "Effortless Master"} and "will count any spells" in t:
        return "threshold"
    if n == "Trouble in Pairs" and t.startswith(("Trouble in Pairs doesn't have to be", "Trouble in Pairs counts spells")):
        return "pairs"
    if n == "Vengevine" and t.startswith(("Vengevine's ability triggers only", "Vengevine's triggered ability")):
        return "vine"
    if n == "Second Guess" and t.startswith(("It doesn't matter if the first spell", "Second Guess can't be cast unless")):
        return "guess"
    if n == "See the Truth":
        if t.startswith("If an effect copies See the Truth"):
            return "truth_copy"
        if t.startswith("See the Truth doesn't give"):
            return "truth"
    if n == "Rammas Echor, Ancient Shield" and t.startswith("If Rammas Echor was the second"):
        return "later"
    if n == "Drannith Magistrate" and t.startswith("If an effect says that an opponent may cast a spell"):
        return "magistrate"
    if n == "Hearthborn Battler" and t.startswith("The target of Hearthborn"):
        return "third_player"
    if n == "Epochrasite" and t.startswith("Epochrasite will enter with three"):
        return "enter"
    if n == "Chainer, Nightmare Adept" and t.startswith("Chainer's last ability triggers if the entering"):
        return "chainer"
    if n == "Razzle-Dazzler" and t.startswith("Once Razzle-Dazzler has been blocked"):
        return "blocked"
    if n == "Shadow in the Warp" and t.startswith("Both the first and last abilities"):
        return "shadow"
    if n == "Second Guess" and t.startswith("Most spells and abilities that copy"):
        return "guess_copy"
    if n == "Nullstone Gargoyle" and t.startswith("If another spell is cast in response"):
        return "gargoyle"
    if n == "Drannith Magistrate" and t.startswith("Effects may put cards from other zones"):
        return "put"
    if n in {"Emeritus of Conflict // Lightning Bolt", "Vance's Blasting Cannons // Spitfire Bastion"} and "third spell" in t and "count" in t and not t.startswith("Since"):
        return "third"
    return None

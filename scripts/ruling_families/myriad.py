"""Actions on unblocked attackers and combat token abilities."""
import re


def select(row, card):
    face = (card.get("card_faces") or [card])[0]
    text = face.get("oracle_text", "").lower()
    creature = "Creature" in face.get("type_line", "")
    name = face["name"]
    r = row["comment"].lower().replace("’", "'").strip()
    if "myriad" in text:
        mode = None
        if r.startswith("if the defending player is your only opponent, no tokens"):
            mode = "duel"
        elif "in the myriad rules" in r:
            mode = "defender"
        elif "including the myriad ability of the tokens" in r:
            mode = "declared"
        elif r.startswith("you choose whether each token is attacking the player or a planeswalker"):
            mode = "walker"
        elif "myriad creates more than one token for any given player" in r:
            mode = "double"
        if mode:
            # Some subjects grant the keyword to another attacker.
            printed = creature and re.search(r"(?:^|, )myriad\b", text, re.M)
            return ("" if printed else "shared:") + "myriad:" + mode

    def cost(keyword):
        m = re.search(r"^(?:commander )?" + keyword + r" ((?:\{(?:[0-9]|[wubrg](?:/[wubrg])?)\})+)(?!\{)", text, re.M)
        # Pay a hybrid pip with its first color, e.g. Foot Ninjas {3}{W/B}.
        return "".join(re.findall(r"\{([0-9wubrg])", m.group(1))) if m else None

    if (mana := cost("ninjutsu")) and creature:
        for prefix, key in (
            ("the ninjutsu ability can be activated only after blockers", "before"),
            ("the ninjutsu ability can be activated during the declare blockers", "steps"),
            ("as you activate a ninjutsu ability", "reveal"),
            ("although the ninja is attacking", "declared"),
            ("the creature with ninjutsu enters", "target"),
            ("if a creature in combat has first strike or double strike, you can activate the ninjutsu", "strike"),
        ):
            if r.startswith(prefix):
                return f"ninja:{key}:{mana}"
        if "enters attacking the same player" in r and "specific to ninjutsu" in r:
            return f"ninja:target:{mana}"
    if mana := cost("sneak"):
        if r.startswith("spells can only be cast for their sneak costs"):
            return f"sneak:steps:{mana}"
        if creature and r.startswith("if a creature spell's sneak cost was paid"):
            return f"sneak:target:{mana}"
    if (mana := cost("encore")) and creature:
        for prefix, key in (
            ("exiling the card with encore", "cost"),
            ("opponents who have left the game aren't counted", "left"),
            ("if one of the tokens somehow is under another player's control", "theft"),
            ("if one of the tokens can't attack for any reason", "tapped"),
            ("each token must attack the appropriate player", "attack"),
            ("encore is an activated ability", "end"),
        ):
            if r.startswith(prefix):
                return f"encore:{key}:{mana}"
    if (mana := cost("boast —")) and creature and name not in {
        "Sigurd, Jarl of Ravensthorpe", "Draugr Recruiter", "Eradicator Valkyrie"
    } and r.startswith("if an effect adds additional combat phases to a turn and a creature with a boast"):
        return f"boast:twice:{mana}"
    m = re.search(r"^mobilize ([1-9])\b", text, re.M)
    if m and creature and r.startswith("although the warrior tokens enter as attacking"):
        return "mobilize:" + m.group(1)
    if r.startswith("once a battalion ability has triggered") and name in {
        "Boros Elite", "Boros Mastiff", "Daring Skyjek", "Frontline Medic", "Legion Loyalist",
        "Nav Squad Commandos", "Ordruun Veteran", "Tajic, Blade of the Legion", "Warmind Infantry",
        "Wojek Halberdiers"
    }:
        return "battalion"

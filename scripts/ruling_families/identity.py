"""Face-down characteristics, visible exile, naming and alternate mana values."""
import re


def select(row, card):
    n = row["card"]
    t = row["comment"].replace("’", "'")
    oracle = card.get("oracle_text", "")
    if t.startswith("When the spell resolves, it enters the battlefield as a 2/2 creature with no name") and "morph" in oracle.lower():
        return "morph"
    if t.startswith("A player prompted to name a card may name the combined back face") and card["layout"] == "meld":
        return "meld-name"
    if t.startswith("If a player is instructed to choose a card name, the player may choose the name of either half of a split card"):
        return "split-name"
    if "unless" in t and "token" in t and n in {"Anointed Peacekeeper", "Disruptor Flute", "Gideon's Intervention", "Pithing Needle", "Petrified Hamlet", "Sorcerous Spyglass"} and "name" in t:
        return "name"
    if n == "Gideon's Intervention" and t.startswith("You must choose the name of a card"):
        return "name"
    if t.startswith("The mana value of the back face of a double-faced card is the mana value of its front face. The mana value of a melded"):
        m = re.search(r"^Emerge(?: from artifact)? \{(\d+)\}((?:\{[BCGURW]\})+)", oracle, re.M)
        if m:
            return "emerge:" + m[1] + ":" + re.sub("[{}]", "", m[2]).lower()
    if t.startswith("The colors are white, blue, black, red, and green. Colorless is not a color.") or t.startswith("Lands are normally colorless permanents") and "Vivid" in oracle:
        return "vivid"
    if t == "Colorless is not a color.":
        return "paint"
    if t.startswith("If it targets a colorless creature, it doesn't affect any other creatures."):
        return "radiance"
    if t.startswith("If a split card gains flashback, you pay only the cost of the half") and n != "The Fugitive Doctor":
        return "flashback"
    if t.startswith("The mana value of a split card is determined by the combined mana cost of its two halves. If an expertise spell"):
        return "expertise"
    if t == "You exile the cards face up. All players will be able to see them.":
        if n in {"Codie, Vociferous Codex", "Jodah, the Unifier"}:
            return "pseudo"
        if n in {"Hurl into History", "Contest of Claws", "Zoyowa's Justice"}:
            return "discover"
        return "shared:discover" if "discover" in (oracle + " ".join(f.get("oracle_text", "") for f in card.get("card_faces", []))).lower() else "shared:cascade"
    if t.startswith("The cards are exiled face up.") and n in {"Commune with Lava", "Hedonist's Trove", "Mindreaver", "Earwig Squad", "Elder Brain", "Chaos Channeler", "Skyship Weatherlight", "Nightmare Incursion"}:
        return "exile"
    for name, prefix, key in (
        ("Eidolon of the Great Revel", "The amount of mana spent to cast a spell", "low"),
        ("Chalice of the Void", "If there are zero charge counters on Chalice", "low"),
        ("Mystic Forge", "If the top card of your library has a morph ability", "forge"),
        ("Colfenor's Plans", "If an exiled card has morph", "plans"),
        ("Dance of the Skywise", "The target creature will lose any abilities", "dance"),
        ("Obscuring Aether", "Note that Obscuring Aether doesn't have a morph cost", "aether"),
        ("Rattleclaw Mystic", "Although turning a face-down creature with morph", "rattle"),
        ("Counterbalance", "If an opponent casts half of a split card", "counter"),
    ):
        if n == name and t.startswith(prefix):
            return key

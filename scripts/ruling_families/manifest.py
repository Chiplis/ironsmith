"""Face-down choices and identity, alternate faces and triggered animation."""


def select(row, card):
    t = row["comment"].replace("’", "'")
    name = row["card"]
    if t.startswith("When it turns into a creature, it is no longer an enchantment"):
        return "awaken"
    if t.startswith("It triggers when the spell is cast, which means it becomes a creature before"):
        return "timing"
    if t.startswith("If this becomes a creature because of an effect other than its own ability, its last ability will still trigger"):
        return "restless"
    if t.startswith("Face-down cards in exile are grouped using two criteria"):
        return "shared:process"
    if t.startswith("You can control two of this permanent, one front-face up") and len(card.get("card_faces", [])) == 2:
        return "legend"
    if t.startswith("The back face of a double-faced card (in the case of Magic Origins"):
        return "front"
    if t.startswith("If an effect allows you to play a specific modal double-faced card") and card.get("layout") == "modal_dfc" and all("Land" not in f["type_line"] for f in card["card_faces"]):
        return "permission"
    if t.startswith("In the Commander variant, a meld card's color identity"):
        return "identity"
    if t.startswith("If any exiled cards you own are face down, they have no characteristics"):
        return "hidden-count"
    if t.startswith("If a card that isn't a transforming double-faced card is a copy of") and "won't return" in t:
        return "copy-dies"
    if t.startswith("If an effect tries to return a face-down creature to the battlefield"):
        return "form-blink" if name in ("Cloudform", "Lightform", "Rageform") else "shared:blink"
    if t.startswith("Double-faced permanents that are already on the battlefield can't be turned face down this way."):
        return "cyber" if name == "Cyber Conversion" else "shared:cyber"
    if name in ("Cloudform", "Lightform", "Rageform"):
        if t.startswith("If the enchanted creature is turned face up"):
            return "form"
        if t.startswith("If you have no cards in your library"):
            return "form-empty"
        if t.startswith("You'll still manifest the top card of your library"):
            return "form-gone"
    return {
        3795: "phoenix", 3799: "phoenix",
        3984: "library", 14418: "library", 33476: "library",
        8392: "break", 31412: "hydra", 34668: "ixidor",
        16025: "nameless", 21130: "nameless", 42528: "mirror",
        16786: "detain", 21548: "ambush", 34670: "ixidron", 34671: "ixidron",
        36008: "watchdog", 73618: "void", 73621: "split", 75357: "split",
        76395: "yedora", 76396: "yedora", 76397: "yedora",
        76898: "moon", 76899: "cavern",
    }.get(row["id"])

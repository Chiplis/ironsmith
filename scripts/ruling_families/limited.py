"""Card-pool restrictions and choices during a real three-round draft."""
_NAMES = {
    "Agent of Acquisitions": {1111: "whole"},
    "Cogwork Librarian": {12196: "exchange", 12197: "order", 12198: "extra"},
    "Leovold's Operative": {38484: "operative"},
    "Canal Dredger": {9563: "last"},
    "Aether Searcher": {842: "next"},
    "Archdemon of Paliano": {3106: "random", 3107: "multiple", 3108: "down"},
    "Regicide": {52877: "colors"},
    "Paliano, the High City": {47857: "colors"},
    "Cryptic Spires": {14375: "copies", 14376: "identity", 14378: "colorless", 14380: "note"},
    "Nazgûl": {44657: "limit:9"},
    "Seven Dwarves": {57883: "limit:7"},
}


def select(row, card):
    text = row["comment"].lower().replace("’", "'")
    if text.startswith(("in a limited event", "in limited events")) and "card pool" in text and card["name"].startswith(("Snow-Covered", "Wastes")):
        return "basic"
    if "four-of" in text and "personal collection" in text:
        return "pool"
    return _NAMES.get(row["card"], {}).get(row["id"])

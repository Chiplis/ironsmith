"""Observe spell copies, delayed casting and modal resolution."""
import re


def select(row, card):
    name = card["name"]
    text = card.get("oracle_text", "")
    t = row["comment"].replace("’", "'").lower()
    if name in {"Creative Technique", "Excavation Technique", "Healing Technique",
                "Incarnation Technique", "Replication Technique", "Transforming Flourish",
                "Silverquill Lecturer", "The Twelfth Doctor"}:
        if t.startswith(("if you copy a spell with demonstrate", "if you cast the spell and choose not to copy it",
                         "you choose whether to make a copy as the demonstrate", "if you cast a spell with demonstrate and both",
                         "this means that if you cast a spell with demonstrate", "if any additional or alternative costs were paid to cast the spell with demonstrate",
                         "if the spell had an x value chosen for it as it was cast")):
            return "copies"
        if t.startswith(("you choose which creature to bring back after you mill", "you may choose any creature card in your graveyard, not just one that you milled")):
            return "mill"
    if t.startswith("at the beginning of your upkeep, all delayed triggered abilities created by rebound") and ("Rebound" in text or name == "Cast Through Time"):
        return "upkeep"
    if "Overload {" in text:
        cost = re.search(r"Overload ((?:\{[WUBRGC0-9X]+\})+)", text)[1]
        cost = cost.lower().replace("{","").replace("}","").replace("c","1").replace("x","1")
        if t.startswith("overload doesn't change when"):
            return "timing:" + cost
        if t.startswith("effects that cause you to pay more or less for a spell"):
            return "price:" + cost
        if t.startswith("note that if the spell with overload is dealing damage"):
            return "shield:" + cost
        if name in {"Chemister's Trick","Dragonshift","Dynacharge","Teleportal"} and "overload" in t and "creatures" in t:
            return "snapshot:" + cost
    if t.startswith(("if one target of an escalate spell becomes illegal", "if all targets for the chosen modes become illegal")) and name in {
        "Blessed Alliance","Borrowed Hostility","Borrowed Malevolence","Collective Brutality","Collective Defiance",
        "Collective Effort","Savage Alliance","Cosmium Confluence","Eldrazi Confluence","Fiery Confluence",
        "Moment of Reckoning","Righteous Confluence","Rootcast Apprenticeship","Verdant Confluence","Wretched Confluence"}:
        return "illegal"
    if t.startswith("no matter which combination of modes you choose") and name in {
        "Season of Gathering","Season of Loss","Season of Weaving","Cosmium Confluence",
        "Collective Resistance","Eldrazi Confluence","Fiery Confluence","Unite the Coalition"}:
        return "order"
    if t.startswith("effects that reduce the cost of spells reduce the total cost, including any escalate costs added") and name in {
        "Blessed Alliance","Borrowed Grace","Borrowed Hostility","Borrowed Malevolence","Collective Defiance","Savage Alliance"}:
        return "discount"

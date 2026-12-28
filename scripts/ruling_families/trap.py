"""Alternative payments and graveyard casting, including real payment actions."""
import re


def select(row, card):
    text=row["comment"].lower().replace("’","'").replace('“','"').replace('”','"')
    oracle=card.get("oracle_text","").lower()
    name=row["card"]
    if text.startswith(("casting a trap by paying","you may ignore a trap's alternative cost")):
        m=re.search(r"may pay ((?:\{[0-9wubrg]\})+) rather than pay",oracle)
        if m:
            return ("trap:" if text.startswith("casting") else "ordinary:")+m[1].upper()
    if text.startswith(("if you don't have two cards of the right color","you may pay the alternative cost rather than the card's mana cost","paying the alternative cost doesn't change when you can cast")) and "you may exile two" in oracle:
        return "pitch"
    if text.startswith("once an assassin creature or commander you control deals combat damage") and "freerunning" in oracle:
        return "runner"
    if "cleave" in text and (m:=re.search(r"^cleave ((?:\{[0-9xwubrg]\})+)",oracle,re.M)):
        if text.startswith("a cleave cost is an alternative cost"):
            return "cleave:"+m[1].upper()
        if text.startswith("you can't cast a spell for both its cleave cost"):
            return "shared:flash"
        if text.startswith("if you cast a spell for its cleave cost, that spell doesn't have"):
            return "remove:"+m[1].upper()
    if "beam me up" in text:
        m=re.search(r"^beam me up ((?:\{[0-9wubrg]\})+)",oracle,re.M)
        if m or name=="Scotty, Miracle Worker":
            for phrase,action in [
                ('"beam me up [cost]" means','pay'),
                ('a spell cast using beam me up','leave'),
                ('if a card with beam me up','priority'),
                ('you can cast a spell using beam me up','mill'),
                ('you must still follow any timing','timing'),
                ("scotty can't be returned","scotty"),
            ]:
                if text.startswith(phrase):
                    return 'beam:'+action+':'+(''.join(re.findall(r"\{([0-9wubrg])\}",m[1])) if m else '2u')

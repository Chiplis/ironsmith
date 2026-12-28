"""A secret choice belongs to the object and the player making the choice."""


def select(row, card):
    if row["card"] == "A Killer Among Us":
        return {1: "outsider", 2: "multiple", 3: "stolen"}.get(row["id"])

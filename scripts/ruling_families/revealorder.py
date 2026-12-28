"""The host submits already chosen companions as a complete vector."""


def select(row, card):
    if row["comment"].replace("’", "'") == (
        "If more than one player wishes to reveal a companion, the starting player does "
        "so first, and players proceed in turn order. Once a player has chosen not to "
        "reveal a companion, that player can't change their mind."
    ):
        return "unsupported:companion-order"

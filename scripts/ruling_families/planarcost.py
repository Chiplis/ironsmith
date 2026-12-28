def select(row, card):
    if row["card"] == "Fractured Powerstone" and row["id"] == 25019:
        return "voluntary"
    if row["card"] == "TARDIS" and row["id"] in (64989, 64990):
        return "walk"

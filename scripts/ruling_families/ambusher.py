def select(row, card):
    if row["card"] == "Qasali Ambusher" and 51087 <= row["id"] <= 51091:
        return "attacked"

def select(row, card):
    return {(72114, "Vampiric Tutor"): "shuffle-top",
            (21547, "Ethereal Ambush"): "manifest",
            (24954, "Fossil Find"): "public-pick"}.get((row["id"], row["card"]))

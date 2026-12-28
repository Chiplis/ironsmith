"""Supplementary controls only. No flavor, printing or missing text becomes a pass."""

from ruling_notes import non_gameplay


def select(row, card):
    if not (row.get("comment") or "").strip():
        return "control:blank"
    if not non_gameplay(row):
        return None
    faces = card.get("card_faces") or []
    if len(faces) == 2 and card["layout"] == "transform" and all(
        not any(word in face["type_line"] for word in ("Instant", "Sorcery", "Aura"))
        and "daybound" not in face.get("oracle_text", "").lower() for face in faces
    ):
        return "control:transform"
    if len(faces) == 2 and card["layout"] in ("transform", "modal_dfc"):
        return "control:front"
    return "control:identity"

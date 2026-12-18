// Hand snapshots carry only a card's front face. Casting the back face of a
// modal double-faced card puts that face onto the battlefield, so placement
// previews look its characteristics up once the card is picked up.
const backFaces = new Map();

export function cachedBackFace(cardName) {
  return backFaces.get(String(cardName || "")) || null;
}

export function primeBackFace(cardName) {
  const name = String(cardName || "");
  if (!name || backFaces.has(name)) return;
  backFaces.set(name, null);
  import("./scryfall.js")
    .then(({ fetchCardFaceSource }) => fetchCardFaceSource(name))
    .then((source) => {
      const face = source?.layout !== "split" ? source?.card_faces?.[1] : null;
      if (face?.type_line) backFaces.set(name, face);
    })
    .catch(() => {});
}

/** Test seam: seed a face without a network lookup. */
export function setBackFaceForTesting(cardName, face) {
  backFaces.set(String(cardName), face);
}

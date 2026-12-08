// Private decklists: each owner seals its own genesis library ceremony
// (crates/ironsmith-verifier-ziffle/src/seal.rs). A reveal of a sealed card
// then returns that slot's opening (card and commitment salt) along with its
// original slot, and nothing else about the deck.
//
// The two engine proxies (useWasmGame and createVerifiedSession) report every
// reveal result here before handing it to the caller, so whichever lobby owns
// the match checks each opening against the slot's published commitment and
// learns it before any caller reads the slot.

const observers = new Set();

export function addZiffleRevealObserver(observer) {
  observers.add(observer);
  return () => observers.delete(observer);
}

function revealResults(result) {
  if (Array.isArray(result)) return result;
  return result && typeof result === "object" ? [result] : [];
}

export function ziffleRevealCarriesOpenings(result) {
  return revealResults(result).some((reveal) => reveal?.card != null);
}

// Resolves once every observer accepted the result; rejects (failing the
// reveal) when an opening does not match its commitment.
export async function notifyZiffleReveal(input, result) {
  if (!observers.size || !ziffleRevealCarriesOpenings(result)) return result;
  const reveals = revealResults(result).filter((reveal) => reveal?.card != null);
  await Promise.all([...observers].map((observer) => observer(input, reveals)));
  return result;
}

export function isZiffleRevealMethod(method) {
  return method === "ziffleRevealCard" || method === "ziffleRevealCards";
}

// The match a reveal belongs to: genesis and private ceremonies all share the
// match's key context.
export function ziffleRevealMatchContext(input) {
  return String(input?.keyContext || input?.context || "").trim();
}

// Learned openings of other seats, per match and owner. A seat never learns
// an opening it was not shown.
export function createSealedOpeningStore() {
  const byOwner = new Map();
  const key = (matchId, owner) => `${String(matchId || "")}:${Number(owner)}`;
  return {
    learn(matchId, owner, opening) {
      const ownerKey = key(matchId, owner);
      if (!byOwner.has(ownerKey)) byOwner.set(ownerKey, new Map());
      const slots = byOwner.get(ownerKey);
      const slot = Number(opening.slot);
      const existing = slots.get(slot);
      if (existing && (existing.card !== opening.card || existing.salt !== opening.salt)) {
        throw new Error(`Conflicting openings for player ${Number(owner) + 1} slot ${slot}`);
      }
      slots.set(slot, { ...opening, slot });
    },
    openings(matchId, owner) {
      return [...(byOwner.get(key(matchId, owner))?.values() || [])]
        .sort((left, right) => left.slot - right.slot);
    },
    clear() {
      byOwner.clear();
    },
  };
}

// This seat's own full manifests, by commitment root: the seal is built for
// exactly the manifest a ceremony commits to, even while an older match's
// payload (a rematch's) still shadows the per-seat lookup.
const localManifestsByRoot = new Map();
const MAX_LOCAL_MANIFESTS = 32;

export function rememberLocalDeckManifest(manifest) {
  const root = String(manifest?.commitmentRoot || "");
  if (!root || !Array.isArray(manifest?.slotSecrets)) return;
  localManifestsByRoot.delete(root);
  localManifestsByRoot.set(root, manifest);
  while (localManifestsByRoot.size > MAX_LOCAL_MANIFESTS) {
    localManifestsByRoot.delete(localManifestsByRoot.keys().next().value);
  }
}

export function localDeckManifestForRoot(root) {
  return localManifestsByRoot.get(String(root || "")) || null;
}

//! Owner seals: hide which open card a decrypted ciphertext names.
//!
//! The open deck is public, so a decrypted point `O_i` names its original
//! index to everyone. A deck owner who seals scales every ciphertext of a
//! masked deck by a secret `x` (publishing `X = x·G` and a batched
//! Chaum-Pedersen proof). Decryption then yields `x·O_i`, which only the owner
//! can map back to `i` until a card is opened: the owner publishes, per slot, a
//! proof that `x·O_i` belongs to slot `i`, and only someone holding the point
//! can find (and check) it.

use super::*;
use ark_ec::VariableBaseMSM;

/// The owner's sealing scalar `x`.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
#[cfg_attr(test, derive(Debug))]
pub struct SealKey(Scalar);

/// The public sealing point `X = x·G`. Never the identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SealPublicKey(CurveAffine);

/// A decrypted point of a sealed deck: `x·O_i` for the card's open index `i`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SealedPoint(CurveAffine);

/// Proof that every ciphertext of a deck was scaled by the seal scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealProof {
    e: Scalar,
    z: Scalar,
}

/// Proof that a sealed point is the seal of one open card: `log_G X == log_{O_i} P`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealedSlotProof {
    e: Scalar,
    z: Scalar,
}

const SEAL_DST: &[u8] = b"ziffle/SEAL/v1";
const SEAL_SLOT_DST: &[u8] = b"ziffle/SEAL-SLOT/v1";

/// Chaum-Pedersen over two bases, compact (challenge, response) form:
/// proves knowledge of `x` with `X = x·G` and `q = x·p`.
fn dleq_challenge(
    dst: &[u8],
    ctx: &[u8],
    pk: CurveAffine,
    p: CurveAffine,
    q: CurveAffine,
    t_g: CurveAffine,
    t_p: CurveAffine,
) -> Scalar {
    let [e] = Transcript::init(ctx)
        .append("seal_pk", &pk)
        .append("p", &p)
        .append("q", &q)
        .append("t_g", &t_g)
        .append("t_p", &t_p)
        .derive_challenge_scalars(dst);
    e
}

fn dleq_prove<R: Rng>(
    rng: &mut R,
    dst: &[u8],
    ctx: &[u8],
    x: Scalar,
    pk: CurveAffine,
    p: CurveAffine,
    q: CurveAffine,
) -> (Scalar, Scalar) {
    let w = Scalar::rand(rng);
    let t_g = (GENERATOR * w).into_affine();
    let t_p = (p * w).into_affine();
    let e = dleq_challenge(dst, ctx, pk, p, q, t_g, t_p);
    (e, w - e * x)
}

fn dleq_verify(
    dst: &[u8],
    ctx: &[u8],
    pk: CurveAffine,
    p: CurveAffine,
    q: CurveAffine,
    e: Scalar,
    z: Scalar,
) -> bool {
    if pk.is_zero() || p.is_zero() || q.is_zero() {
        return false;
    }
    let t_g = (GENERATOR * z + pk * e).into_affine();
    let t_p = (p * z + q * e).into_affine();
    dleq_challenge(dst, ctx, pk, p, q, t_g, t_p) == e
}

/// Fold both decks into one point each with weights bound to the whole
/// statement, so one proof covers every ciphertext component.
fn folded_decks(
    pk: CurveAffine,
    prev: &[Ciphertext],
    next: &[Ciphertext],
    ctx: &[u8],
) -> Option<(CurveAffine, CurveAffine)> {
    if prev.len() != next.len() {
        return None;
    }
    let flatten = |deck: &[Ciphertext]| {
        deck.iter()
            .flat_map(|(c1, c2)| [*c1, *c2])
            .collect::<Vec<_>>()
    };
    let prev = flatten(prev);
    let next = flatten(next);
    let seed = Transcript::init(ctx)
        .append("seal_pk", &pk)
        .append_vec("prev", &prev)
        .append_vec("next", &next)
        .0;
    let mut weights_rng = StdRng::from_seed(seed);
    let weights = (0..prev.len())
        .map(|_| Scalar::rand(&mut weights_rng))
        .collect::<Vec<_>>();
    let p = CurveProj::msm(&prev, &weights).ok()?.into_affine();
    let q = CurveProj::msm(&next, &weights).ok()?.into_affine();
    (!p.is_zero()).then_some((p, q))
}

impl SealKey {
    /// The public point of this key.
    #[must_use]
    pub fn public_key(&self) -> SealPublicKey {
        SealPublicKey((GENERATOR * self.0).into_affine())
    }
}

impl SealedPoint {
    /// Compressed encoding, the input of a seal lookup tag.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 33] {
        let mut out = [0u8; 33];
        self.0
            .serialize_compressed(&mut out[..])
            .expect("a compressed secp256k1 point is 33 bytes");
        out
    }
}

impl Shuffle {
    /// Draw a fresh, non-zero sealing scalar.
    #[must_use]
    pub fn seal_keygen<R: Rng>(&self, rng: &mut R) -> SealKey {
        loop {
            let x = Scalar::rand(rng);
            if !x.is_zero() && x != Scalar::from(1u64) {
                return SealKey(x);
            }
        }
    }

    /// Scale every ciphertext of a deck by the seal scalar and prove it. The
    /// caller seals the deck its own shuffle just produced; verifiers check
    /// the seal against the verified deck.
    #[must_use]
    pub fn seal_deck<R: Rng>(
        &self,
        rng: &mut R,
        key: &SealKey,
        prev: &MaskedDeck,
        ctx: &[u8],
    ) -> (MaskedDeck, SealProof) {
        let SealPublicKey(pk) = key.public_key();
        let next = prev
            .0
            .iter()
            .map(|(c1, c2)| ((*c1 * key.0).into_affine(), (*c2 * key.0).into_affine()))
            .collect::<Vec<_>>();
        let (p, q) = folded_decks(pk, &prev.0, &next, ctx)
            .expect("a masked deck folds to a non-identity point");
        let (e, z) = dleq_prove(rng, SEAL_DST, ctx, key.0, pk, p, q);
        (MaskedDeck(next), SealProof { e, z })
    }

    /// Verify a seal step and return the sealed deck.
    #[must_use]
    pub fn verify_seal(
        &self,
        pk: SealPublicKey,
        prev: &Verified<MaskedDeck>,
        next: MaskedDeck,
        proof: SealProof,
        ctx: &[u8],
    ) -> Option<Verified<MaskedDeck>> {
        let SealPublicKey(pk) = pk;
        if pk.is_zero() || next.0.len() != self.len() || prev.0.0.len() != self.len() {
            return None;
        }
        let (p, q) = folded_decks(pk, &prev.0.0, &next.0, ctx)?;
        dleq_verify(SEAL_DST, ctx, pk, p, q, proof.e, proof.z).then_some(Verified(next))
    }

    /// The point a sealed card with open index `slot` decrypts to.
    #[must_use]
    pub fn sealed_open_card(&self, key: &SealKey, slot: usize) -> Option<SealedPoint> {
        self.open_deck
            .get(slot)
            .map(|card| SealedPoint((*card * key.0).into_affine()))
    }

    /// Prove that `sealed_open_card(key, slot)` belongs to `slot`.
    #[must_use]
    pub fn prove_sealed_slot<R: Rng>(
        &self,
        rng: &mut R,
        key: &SealKey,
        slot: usize,
        ctx: &[u8],
    ) -> Option<SealedSlotProof> {
        let open = *self.open_deck.get(slot)?;
        let SealPublicKey(pk) = key.public_key();
        let SealedPoint(q) = self.sealed_open_card(key, slot)?;
        let (e, z) = dleq_prove(rng, SEAL_SLOT_DST, ctx, key.0, pk, open, q);
        Some(SealedSlotProof { e, z })
    }

    /// Whether `point` is the seal of the open card at `slot`.
    #[must_use]
    pub fn verify_sealed_slot(
        &self,
        pk: SealPublicKey,
        slot: usize,
        point: SealedPoint,
        proof: SealedSlotProof,
        ctx: &[u8],
    ) -> bool {
        let Some(open) = self.open_deck.get(slot) else {
            return false;
        };
        dleq_verify(SEAL_SLOT_DST, ctx, pk.0, *open, point.0, proof.e, proof.z)
    }

    /// Decrypt a card of a sealed deck to its sealed point.
    #[must_use]
    pub fn reveal_sealed_point(&self, art: AggregateRevealToken, card: MaskedCard) -> SealedPoint {
        let AggregateRevealToken(art) = art;
        let MaskedCard((_, c2)) = card;
        SealedPoint((c2.into_group() - art.into_group()).into_affine())
    }
}

impl ark_serialize::Valid for SealPublicKey {
    fn check(&self) -> Result<(), ark_serialize::SerializationError> {
        self.0.check()?;
        if self.0.is_zero() {
            return Err(ark_serialize::SerializationError::InvalidData);
        }
        Ok(())
    }
}

impl CanonicalSerialize for SealPublicKey {
    fn serialize_with_mode<W: ark_serialize::Write>(
        &self,
        writer: W,
        compress: ark_serialize::Compress,
    ) -> Result<(), ark_serialize::SerializationError> {
        self.0.serialize_with_mode(writer, compress)
    }

    fn serialized_size(&self, compress: ark_serialize::Compress) -> usize {
        self.0.serialized_size(compress)
    }
}

impl ark_serialize::CanonicalDeserialize for SealPublicKey {
    fn deserialize_with_mode<R: ark_serialize::Read>(
        reader: R,
        compress: ark_serialize::Compress,
        validate: ark_serialize::Validate,
    ) -> Result<Self, ark_serialize::SerializationError> {
        let key = Self(CurveAffine::deserialize_with_mode(
            reader,
            compress,
            ark_serialize::Validate::No,
        )?);
        if let ark_serialize::Validate::Yes = validate {
            ark_serialize::Valid::check(&key)?;
        }
        Ok(key)
    }
}

impl_valid_and_serde_unit!(SealKey);
impl_valid_and_deser!(SealProof { e, z });
impl_valid_and_deser!(SealedSlotProof { e, z });

#[cfg(test)]
mod tests {
    use super::*;
    use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};

    fn sealed_setup(
        n: usize,
    ) -> (
        Shuffle,
        [SecretKey; 2],
        [Verified<PublicKey>; 2],
        AggregatePublicKey,
        Verified<MaskedDeck>,
        SealKey,
        Verified<MaskedDeck>,
    ) {
        let mut rng = ark_std::test_rng();
        let ctx = b"seal";
        let shuffle = Shuffle::new(n);
        let (sk1, pk1, proof1) = shuffle.keygen(&mut rng, ctx);
        let (sk2, pk2, proof2) = shuffle.keygen(&mut rng, ctx);
        let vpk1 = proof1.verify(pk1, ctx).unwrap();
        let vpk2 = proof2.verify(pk2, ctx).unwrap();
        let apk = AggregatePublicKey::new(&[vpk1, vpk2]);
        let (deck, proof) = shuffle.shuffle_initial_deck(&mut rng, apk, ctx);
        let shuffled = shuffle.verify_initial_shuffle(apk, deck, proof, ctx).unwrap();
        let key = shuffle.seal_keygen(&mut rng);
        let (sealed, seal_proof) = shuffle.seal_deck(&mut rng, &key, &shuffled.0, ctx);
        let sealed = shuffle
            .verify_seal(key.public_key(), &shuffled, sealed, seal_proof, ctx)
            .expect("an honest seal verifies");
        (shuffle, [sk1, sk2], [vpk1, vpk2], apk, shuffled, key, sealed)
    }

    fn decrypt(
        shuffle: &Shuffle,
        sks: &[SecretKey; 2],
        pks: &[Verified<PublicKey>; 2],
        card: MaskedCard,
    ) -> AggregateRevealToken {
        let mut rng = ark_std::test_rng();
        let ctx = b"seal";
        let _ = shuffle;
        let tokens = sks
            .iter()
            .zip(pks)
            .map(|(sk, pk)| {
                let (token, proof) = card.reveal_token(&mut rng, sk, pk.0, ctx);
                proof.verify(*pk, token, card, ctx).unwrap()
            })
            .collect::<Vec<_>>();
        AggregateRevealToken::new(&tokens)
    }

    #[test]
    fn sealed_cards_decrypt_to_points_only_the_slot_proof_names() {
        let (shuffle, sks, pks, _, _, key, sealed) = sealed_setup(8);
        let mut rng = ark_std::test_rng();
        let mut seen = Vec::new();
        for position in 0..8 {
            let card = sealed.get(position).unwrap();
            let art = decrypt(&shuffle, &sks, &pks, card);
            // The open deck no longer names the card.
            assert_eq!(shuffle.reveal_card(art, card), None);
            let point = shuffle.reveal_sealed_point(art, card);
            let slot = (0..8)
                .find(|slot| shuffle.sealed_open_card(&key, *slot) == Some(point))
                .expect("every sealed card is one sealed open card");
            assert!(!seen.contains(&slot));
            seen.push(slot);
            let proof = shuffle.prove_sealed_slot(&mut rng, &key, slot, b"slot").unwrap();
            assert!(shuffle.verify_sealed_slot(key.public_key(), slot, point, proof, b"slot"));
            let wrong = (slot + 1) % 8;
            assert!(!shuffle.verify_sealed_slot(key.public_key(), wrong, point, proof, b"slot"));
            assert!(!shuffle.verify_sealed_slot(key.public_key(), slot, point, proof, b"other"));
        }
    }

    #[test]
    fn a_seal_that_skips_or_changes_one_component_is_rejected() {
        let (shuffle, _, _, _, shuffled, key, sealed) = sealed_setup(6);
        let mut rng = ark_std::test_rng();
        let (_, proof) = shuffle.seal_deck(&mut rng, &key, &shuffled.0, b"seal");
        let mut tampered = sealed.0.0.clone();
        tampered[3].1 = shuffled.0.0[3].1;
        assert!(shuffle
            .verify_seal(key.public_key(), &shuffled, MaskedDeck(tampered), proof, b"seal")
            .is_none());
        let mut swapped = sealed.0.0.clone();
        swapped.swap(0, 1);
        assert!(shuffle
            .verify_seal(key.public_key(), &shuffled, MaskedDeck(swapped), proof, b"seal")
            .is_none());
        let other = shuffle.seal_keygen(&mut rng);
        assert!(shuffle
            .verify_seal(other.public_key(), &shuffled, sealed.0.clone(), proof, b"seal")
            .is_none());
        assert!(shuffle
            .verify_seal(key.public_key(), &shuffled, sealed.0.clone(), proof, b"other")
            .is_none());
    }

    #[test]
    fn sealed_decks_keep_shuffling_and_serializing() {
        let (shuffle, sks, pks, apk, _, key, sealed) = sealed_setup(5);
        let mut rng = ark_std::test_rng();
        let (next, proof) = shuffle.shuffle_deck(&mut rng, apk, &sealed, b"seal");
        let next = shuffle.verify_shuffle(apk, &sealed, next, proof, b"seal").unwrap();
        let mut slots = (0..5)
            .map(|position| {
                let card = next.get(position).unwrap();
                let point = shuffle.reveal_sealed_point(decrypt(&shuffle, &sks, &pks, card), card);
                (0..5)
                    .find(|slot| shuffle.sealed_open_card(&key, *slot) == Some(point))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        slots.sort_unstable();
        assert_eq!(slots, (0..5).collect::<Vec<_>>());

        let pk = key.public_key();
        let mut bytes = Vec::new();
        pk.serialize_compressed(&mut bytes).unwrap();
        assert_eq!(SealPublicKey::deserialize_compressed(bytes.as_slice()).unwrap(), pk);
        let identity = SealPublicKey(CurveAffine::identity());
        let mut zero = Vec::new();
        identity.serialize_compressed(&mut zero).unwrap();
        assert!(SealPublicKey::deserialize_compressed(zero.as_slice()).is_err());
        let slot_proof = shuffle.prove_sealed_slot(&mut rng, &key, 2, b"x").unwrap();
        let mut proof_bytes = Vec::new();
        slot_proof.serialize_compressed(&mut proof_bytes).unwrap();
        assert_eq!(proof_bytes.len(), 64);
        assert_eq!(
            SealedSlotProof::deserialize_compressed(proof_bytes.as_slice()).unwrap(),
            slot_proof
        );
    }
}

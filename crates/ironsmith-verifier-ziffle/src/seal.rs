//! Sealed manifests: private decklists over Ziffle.
//!
//! The deck owner's shuffle step may carry a seal: the shuffled deck is scaled
//! by the owner's secret `x` (see `ziffle::Shuffle::seal_deck`), so decrypting
//! a card yields `x·O_slot` instead of the public open card `O_slot`. Next to
//! the seal the owner publishes one fixed-size blob per slot, sorted by tag:
//!
//! * `tag = SHA256(tag domain ‖ ctx ‖ X ‖ x·O_slot)[..16]`
//! * the body, XORed with a keystream derived from the same point, holds the
//!   slot, a proof that the point is the seal of that slot's open card, and
//!   the slot's opening (card name and commitment salt).
//!
//! Whoever decrypts a card therefore learns exactly that card's opening, with
//! no round trip to the owner, and nobody can read any other blob: finding the
//! point of an unopened slot means solving CDH on `X` and `O_slot`. The proof
//! binds the point to its slot; the caller checks the opening against the
//! slot's published commitment.

use super::*;
use std::collections::HashMap;
use ziffle::{SealProof, SealPublicKey, SealedPoint, SealedSlotProof};

const TAG_BYTES: usize = 16;
const BODY_BYTES: usize = 256;
const BLOB_BYTES: usize = TAG_BYTES + BODY_BYTES;
const HEADER_BYTES: usize = 4;
const PROOF_BYTES: usize = 64;
const CONTENT_OFFSET: usize = HEADER_BYTES + PROOF_BYTES;
const HEX_SALT_FLAG: u8 = 0x80;
const TAG_DOMAIN: &[u8] = b"ironsmith-ziffle-seal-tag-v1";
const KEY_DOMAIN: &[u8] = b"ironsmith-ziffle-seal-key-v1";
const SLOT_DOMAIN: &str = "ironsmith-ziffle-seal-slot-v1";

/// A sealed step's public material, carried on the owner's shuffle step.
/// `shuffled_deck_hex` is the deck the step's shuffle proof produced; the
/// step's `deck_hex` is that deck after sealing.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ZiffleSealInput {
    pub shuffled_deck_hex: String,
    pub seal_key_hex: String,
    pub seal_proof_hex: String,
    pub blobs_hex: Vec<String>,
}

/// One committed slot's opening.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlotOpening {
    pub slot: usize,
    pub card: String,
    pub salt: String,
}

/// The owner's request to seal its step: one opening per open-deck slot.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ZiffleSealRequest {
    pub openings: Vec<SlotOpening>,
}

/// A verified seal: resolves decrypted points to their slot and opening.
pub(super) struct SealTable {
    shuffle: Shuffle,
    key: SealPublicKey,
    key_bytes: [u8; 33],
    context: Vec<u8>,
    blobs: HashMap<[u8; TAG_BYTES], [u8; BODY_BYTES]>,
}

fn point_tag(context: &[u8], key: &[u8; 33], point: &SealedPoint) -> [u8; TAG_BYTES] {
    let mut hasher = Sha256::new();
    hasher.update(TAG_DOMAIN);
    hasher.update((context.len() as u32).to_be_bytes());
    hasher.update(context);
    hasher.update(key);
    hasher.update(point.to_bytes());
    let digest = hasher.finalize();
    let mut tag = [0u8; TAG_BYTES];
    tag.copy_from_slice(&digest[..TAG_BYTES]);
    tag
}

fn apply_keystream(context: &[u8], key: &[u8; 33], point: &SealedPoint, body: &mut [u8; BODY_BYTES]) {
    let point = point.to_bytes();
    for (block, chunk) in body.chunks_mut(32).enumerate() {
        let mut hasher = Sha256::new();
        hasher.update(KEY_DOMAIN);
        hasher.update((context.len() as u32).to_be_bytes());
        hasher.update(context);
        hasher.update(key);
        hasher.update(point);
        hasher.update((block as u32).to_be_bytes());
        for (byte, mask) in chunk.iter_mut().zip(hasher.finalize()) {
            *byte ^= mask;
        }
    }
}

fn slot_context(context: &[u8], slot: usize) -> Result<Vec<u8>, VerifierError> {
    encode(&(SLOT_DOMAIN, context, slot))
}

fn is_lower_hex(value: &str) -> bool {
    !value.is_empty()
        && value.len().is_multiple_of(2)
        && value.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Salts are lowercase hex in practice: store those as raw bytes.
fn encode_salt(salt: &str) -> Result<(u8, Vec<u8>), VerifierError> {
    if is_lower_hex(salt) && salt.len() / 2 < usize::from(HEX_SALT_FLAG) {
        let bytes = hex_to_vec(salt).map_err(VerifierError::new)?;
        return Ok((HEX_SALT_FLAG | bytes.len() as u8, bytes));
    }
    if salt.is_empty() || salt.len() >= usize::from(HEX_SALT_FLAG) {
        return Err(VerifierError::new("seal salt must be 1 to 127 bytes"));
    }
    Ok((salt.len() as u8, salt.as_bytes().to_vec()))
}

fn encode_body(
    opening: &SlotOpening,
    proof: &SealedSlotProof,
) -> Result<[u8; BODY_BYTES], VerifierError> {
    let card = opening.card.as_bytes();
    if opening.card.trim() != opening.card || card.is_empty() || card.len() > usize::from(u8::MAX) {
        return Err(VerifierError::new(
            "seal card name must be trimmed and 1 to 255 bytes",
        ));
    }
    let slot = u16::try_from(opening.slot)
        .map_err(|_| VerifierError::new("seal slot out of range"))?;
    let (salt_len, salt) = encode_salt(&opening.salt)?;
    if CONTENT_OFFSET + card.len() + salt.len() > BODY_BYTES {
        return Err(VerifierError::new(format!(
            "seal opening for slot {} does not fit a blob",
            opening.slot
        )));
    }
    let mut body = [0u8; BODY_BYTES];
    body[..2].copy_from_slice(&slot.to_be_bytes());
    body[2] = card.len() as u8;
    body[3] = salt_len;
    proof
        .serialize_compressed(&mut body[HEADER_BYTES..CONTENT_OFFSET])
        .map_err(|error| VerifierError::new(format!("failed to encode seal proof: {error}")))?;
    body[CONTENT_OFFSET..CONTENT_OFFSET + card.len()].copy_from_slice(card);
    body[CONTENT_OFFSET + card.len()..CONTENT_OFFSET + card.len() + salt.len()]
        .copy_from_slice(&salt);
    Ok(body)
}

fn decode_body(body: &[u8; BODY_BYTES]) -> Option<(SlotOpening, SealedSlotProof)> {
    let slot = usize::from(u16::from_be_bytes([body[0], body[1]]));
    let card_len = usize::from(body[2]);
    let hex_salt = body[3] & HEX_SALT_FLAG != 0;
    let salt_len = usize::from(body[3] & !HEX_SALT_FLAG);
    let card_end = CONTENT_OFFSET + card_len;
    let salt_end = card_end + salt_len;
    if card_len == 0 || salt_len == 0 || salt_end > BODY_BYTES {
        return None;
    }
    if body[salt_end..].iter().any(|byte| *byte != 0) {
        return None;
    }
    let proof = SealedSlotProof::deserialize_compressed(&body[HEADER_BYTES..CONTENT_OFFSET]).ok()?;
    let card = std::str::from_utf8(&body[CONTENT_OFFSET..card_end]).ok()?;
    if card.trim() != card {
        return None;
    }
    let salt_bytes = &body[card_end..salt_end];
    let salt = if hex_salt {
        salt_bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    } else {
        let salt = std::str::from_utf8(salt_bytes).ok()?;
        // A lowercase-hex salt is always stored raw: keep one encoding per salt.
        if is_lower_hex(salt) {
            return None;
        }
        salt.to_string()
    };
    Some((
        SlotOpening {
            slot,
            card: card.to_string(),
            salt,
        },
        proof,
    ))
}

fn key_bytes(key: &SealPublicKey) -> Result<[u8; 33], VerifierError> {
    let mut bytes = [0u8; 33];
    key.serialize_compressed(&mut bytes[..])
        .map_err(|error| VerifierError::new(format!("failed to encode seal key: {error}")))?;
    Ok(bytes)
}

/// Seal the deck `shuffled` (the output of the owner's own shuffle) and build
/// its blob table. `shuffled_deck_hex` is `shuffled`'s encoding.
pub(super) fn build_seal<R: ark_std::rand::RngCore>(
    shuffle: &Shuffle,
    rng: &mut R,
    shuffled: &MaskedDeck,
    shuffled_deck_hex: String,
    context: &[u8],
    request: &ZiffleSealRequest,
) -> Result<(MaskedDeck, ZiffleSealInput), VerifierError> {
    let n = shuffle.len();
    let mut openings: Vec<Option<&SlotOpening>> = vec![None; n];
    for opening in &request.openings {
        let entry = openings.get_mut(opening.slot).ok_or_else(|| {
            VerifierError::new(format!("seal opening slot {} is outside the deck", opening.slot))
        })?;
        if entry.replace(opening).is_some() {
            return Err(VerifierError::new(format!(
                "seal opening slot {} appears twice",
                opening.slot
            )));
        }
    }
    let key = shuffle.seal_keygen(rng);
    let public_key = key.public_key();
    let public_bytes = key_bytes(&public_key)?;
    let (sealed, proof) = shuffle.seal_deck(rng, &key, shuffled, context);
    let mut blobs = Vec::with_capacity(n);
    for (slot, opening) in openings.into_iter().enumerate() {
        let opening = opening
            .ok_or_else(|| VerifierError::new(format!("seal is missing slot {slot}")))?;
        let point = shuffle
            .sealed_open_card(&key, slot)
            .ok_or_else(|| VerifierError::new("seal slot is outside the open deck"))?;
        let slot_proof = shuffle
            .prove_sealed_slot(rng, &key, slot, &slot_context(context, slot)?)
            .ok_or_else(|| VerifierError::new("seal slot is outside the open deck"))?;
        let mut body = encode_body(opening, &slot_proof)?;
        apply_keystream(context, &public_bytes, &point, &mut body);
        let mut blob = Vec::with_capacity(BLOB_BYTES);
        blob.extend_from_slice(&point_tag(context, &public_bytes, &point));
        blob.extend_from_slice(&body);
        blobs.push(blob);
    }
    // Tag order is independent of slot order.
    blobs.sort_unstable();
    Ok((
        sealed,
        ZiffleSealInput {
            shuffled_deck_hex,
            seal_key_hex: ziffle_to_hex(&public_key)?,
            seal_proof_hex: ziffle_to_hex(&proof)?,
            blobs_hex: blobs
                .iter()
                .map(|blob| blob.iter().map(|byte| format!("{byte:02x}")).collect())
                .collect(),
        },
    ))
}

/// Verify a sealed step: `shuffled` is the verified output of the step's
/// shuffle proof, `sealed_deck_hex` the step's published deck.
pub(super) fn verify_seal(
    shuffle: &Shuffle,
    shuffled: &Verified<MaskedDeck>,
    sealed_deck_hex: &str,
    seal: &ZiffleSealInput,
    context: &[u8],
) -> Result<(Verified<MaskedDeck>, SealTable), VerifierError> {
    let n = shuffle.len();
    let key: SealPublicKey = ziffle_from_hex(&seal.seal_key_hex, "ziffle seal key")?;
    let proof: SealProof = ziffle_from_hex(&seal.seal_proof_hex, "ziffle seal proof")?;
    let sealed = ziffle_from_hex_with(sealed_deck_hex, "ziffle sealed deck", |reader| {
        MaskedDeck::deserialize_with_len(reader, n, Compress::Yes, Validate::Yes)
    })?;
    let sealed = shuffle
        .verify_seal(key, shuffled, sealed, proof, context)
        .ok_or_else(|| VerifierError::new("ziffle seal proof failed"))?;
    if seal.blobs_hex.len() != n {
        return Err(VerifierError::new("ziffle seal must carry one blob per slot"));
    }
    let mut blobs = HashMap::with_capacity(n);
    let mut previous: Option<[u8; TAG_BYTES]> = None;
    for blob_hex in &seal.blobs_hex {
        let bytes = hex_to_vec(blob_hex)
            .map_err(|error| VerifierError::new(format!("invalid ziffle seal blob: {error}")))?;
        if bytes.len() != BLOB_BYTES {
            return Err(VerifierError::new("ziffle seal blob has the wrong size"));
        }
        let mut tag = [0u8; TAG_BYTES];
        tag.copy_from_slice(&bytes[..TAG_BYTES]);
        if previous.is_some_and(|previous| previous >= tag) {
            return Err(VerifierError::new(
                "ziffle seal blobs must be sorted by unique tag",
            ));
        }
        previous = Some(tag);
        let mut body = [0u8; BODY_BYTES];
        body.copy_from_slice(&bytes[TAG_BYTES..]);
        blobs.insert(tag, body);
    }
    Ok((
        sealed,
        SealTable {
            shuffle: shuffle.clone(),
            key_bytes: key_bytes(&key)?,
            key,
            context: context.to_vec(),
            blobs,
        },
    ))
}

impl SealTable {
    /// Resolve a decrypted point to its slot and opening. None when no blob
    /// matches, or the matching blob is malformed or names another slot: the
    /// owner then published a defective seal.
    pub(super) fn open(&self, point: SealedPoint) -> Option<SlotOpening> {
        let tag = point_tag(&self.context, &self.key_bytes, &point);
        let mut body = *self.blobs.get(&tag)?;
        apply_keystream(&self.context, &self.key_bytes, &point, &mut body);
        let (opening, proof) = decode_body(&body)?;
        if opening.slot >= self.shuffle.len() {
            return None;
        }
        let slot_context = slot_context(&self.context, opening.slot).ok()?;
        self.shuffle
            .verify_sealed_slot(self.key, opening.slot, point, proof, &slot_context)
            .then_some(opening)
    }

    pub(super) fn reveal(&self, aggregate: AggregateRevealToken, card: MaskedCard) -> Option<SlotOpening> {
        self.open(self.shuffle.reveal_sealed_point(aggregate, card))
    }
}

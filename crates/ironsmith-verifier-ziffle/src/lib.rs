//! Byte-oriented Ziffle proof and verification service.

use ark_serialize::{
    CanonicalDeserialize, CanonicalSerialize, Compress, SerializationError, Validate,
};
use ark_std::rand::{SeedableRng as ArkSeedableRng, rngs::StdRng as ArkStdRng};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{any::Any, cell::RefCell, collections::VecDeque, rc::Rc};
use ziffle::{
    AggregatePublicKey, AggregateRevealToken, MaskedCard, MaskedDeck, OwnershipProof, PublicKey,
    RevealToken, RevealTokenProof, SecretKey, Shuffle, ShuffleProof, Verified,
};

mod chain;
mod key_shares;
mod seal;
pub use chain::execute_with_input_chain;
pub use key_shares::{KeyShareOperation, execute_key_share};
use chain::{PreparedInput, ZiffleInputDeck};
pub use seal::SlotOpening;
use seal::{SealTable, ZiffleSealInput, ZiffleSealRequest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifierError(String);

impl VerifierError {
    fn new(message: impl ToString) -> Self {
        Self(message.to_string())
    }
}

impl std::fmt::Display for VerifierError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for VerifierError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Keygen,
    BuildShuffleStep,
    VerifyShuffle,
    BuildRevealToken,
    BuildRevealTokens,
    RevealCard,
    RevealCards,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleEntropyInput {
    deck_count: usize,
    context: String,
    entropy_hex: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleKeygenOutput {
    deck_count: usize,
    public_key_hex: String,
    secret_key_hex: String,
    ownership_proof_hex: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZifflePublicKeyInput {
    player: u8,
    public_key_hex: String,
    ownership_proof_hex: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleShuffleStepInput {
    shuffler: u8,
    deck_hex: String,
    proof_hex: String,
    /// Present on a deck owner's sealed step (see `seal`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seal: Option<ZiffleSealInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleShuffleStepOutput {
    shuffler: u8,
    deck_hex: String,
    proof_hex: String,
    deck_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    seal: Option<ZiffleSealInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleBuildShuffleStepInput {
    deck_count: usize,
    context: String,
    #[serde(default)]
    key_context: String,
    #[serde(default)]
    input_deck: Option<ZiffleInputDeck>,
    keys: Vec<ZifflePublicKeyInput>,
    steps: Vec<ZiffleShuffleStepInput>,
    shuffler: u8,
    entropy_hex: String,
    /// Seal this step with these openings (only on a root manifest ceremony).
    #[serde(default)]
    seal: Option<ZiffleSealRequest>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleVerifyShuffleInput {
    deck_count: usize,
    context: String,
    #[serde(default)]
    key_context: String,
    #[serde(default)]
    input_deck: Option<ZiffleInputDeck>,
    keys: Vec<ZifflePublicKeyInput>,
    steps: Vec<ZiffleShuffleStepInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleVerifyShuffleOutput {
    deck_count: usize,
    universe_count: usize,
    /// The player whose step sealed the root manifest ceremony, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed_by: Option<u8>,
    root_deck_hash: String,
    root_context: String,
    state_hash: String,
    deck_hex: String,
    deck_hash: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleBuildRevealTokenInput {
    deck_count: usize,
    context: String,
    /// Deck hash the caller believes it is operating on. When present it
    /// must equal the hash of the final verified step, so a caller cannot
    /// be steered into answering for a deck other than the one it accepted.
    #[serde(default)]
    deck_hash: String,
    #[serde(default)]
    key_context: String,
    #[serde(default)]
    input_deck: Option<ZiffleInputDeck>,
    keys: Vec<ZifflePublicKeyInput>,
    steps: Vec<ZiffleShuffleStepInput>,
    card_position: usize,
    public_key_hex: String,
    secret_key_hex: String,
    entropy_hex: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleBuildRevealTokensInput {
    deck_count: usize,
    context: String,
    /// Deck hash the caller believes it is operating on. When present it
    /// must equal the hash of the final verified step, so a caller cannot
    /// be steered into answering for a deck other than the one it accepted.
    #[serde(default)]
    deck_hash: String,
    #[serde(default)]
    key_context: String,
    #[serde(default)]
    input_deck: Option<ZiffleInputDeck>,
    keys: Vec<ZifflePublicKeyInput>,
    steps: Vec<ZiffleShuffleStepInput>,
    card_positions: Vec<usize>,
    public_key_hex: String,
    secret_key_hex: String,
    entropy_hex: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealTokenInput {
    player: u8,
    public_key_hex: String,
    token_hex: String,
    proof_hex: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealTokenBatchInput {
    card_position: usize,
    player: u8,
    public_key_hex: String,
    token_hex: String,
    proof_hex: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealTokenOutput {
    player: u8,
    public_key_hex: String,
    token_hex: String,
    proof_hex: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealTokenBatchOutput {
    card_position: usize,
    player: u8,
    public_key_hex: String,
    token_hex: String,
    proof_hex: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealCardInput {
    deck_count: usize,
    context: String,
    /// Deck hash the caller believes it is operating on. When present it
    /// must equal the hash of the final verified step, so a caller cannot
    /// be steered into answering for a deck other than the one it accepted.
    #[serde(default)]
    deck_hash: String,
    #[serde(default)]
    key_context: String,
    #[serde(default)]
    input_deck: Option<ZiffleInputDeck>,
    keys: Vec<ZifflePublicKeyInput>,
    steps: Vec<ZiffleShuffleStepInput>,
    card_position: usize,
    tokens: Vec<ZiffleRevealTokenInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealCardsInput {
    deck_count: usize,
    context: String,
    /// Deck hash the caller believes it is operating on. When present it
    /// must equal the hash of the final verified step, so a caller cannot
    /// be steered into answering for a deck other than the one it accepted.
    #[serde(default)]
    deck_hash: String,
    #[serde(default)]
    key_context: String,
    #[serde(default)]
    input_deck: Option<ZiffleInputDeck>,
    keys: Vec<ZifflePublicKeyInput>,
    steps: Vec<ZiffleShuffleStepInput>,
    card_positions: Vec<usize>,
    tokens: Vec<ZiffleRevealTokenBatchInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZiffleRevealCardOutput {
    card_position: usize,
    original_slot: usize,
    /// A sealed manifest's opening of the revealed slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    card: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    salt: Option<String>,
}

impl ZiffleRevealCardOutput {
    fn new(card_position: usize, reveal: chain::ManifestReveal) -> Self {
        let (card, salt) = reveal
            .opening
            .map(|opening| (Some(opening.card), Some(opening.salt)))
            .unwrap_or_default();
        Self {
            card_position,
            original_slot: reveal.slot,
            card,
            salt,
        }
    }
}

fn decode<T: DeserializeOwned>(bytes: &[u8], label: &str) -> Result<T, VerifierError> {
    serde_json::from_slice(bytes)
        .map_err(|error| VerifierError::new(format!("invalid {label} input: {error}")))
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, VerifierError> {
    serde_json::to_vec(value)
        .map_err(|error| VerifierError::new(format!("failed to encode verifier output: {error}")))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeckCountInput {
    deck_count: usize,
}

/// Read only the routing field so the facade can size the shuffle.
pub fn input_deck_count(input: &[u8]) -> Result<usize, VerifierError> {
    decode::<DeckCountInput>(input, "ziffle operation").map(|input| input.deck_count)
}

/// Keep key generation in the common crate because its key types are independent
/// of the requested deck size.
pub fn execute_keygen(input: &[u8]) -> Result<Vec<u8>, VerifierError> {
    let input: ZiffleEntropyInput = decode(input, "ziffle keygen")?;
    let mut rng = rng_from_entropy_hex(&input.entropy_hex)?;
    let shuffle = Shuffle::new(60);
    let (secret_key, public_key, ownership_proof) =
        shuffle.keygen(&mut rng, input.context.as_bytes());
    encode(&ZiffleKeygenOutput {
        deck_count: input.deck_count,
        public_key_hex: ziffle_to_hex(&public_key)?,
        secret_key_hex: ziffle_to_hex(&secret_key)?,
        ownership_proof_hex: ziffle_to_hex(&ownership_proof)?,
    })
}

pub const MIN_DECK_COUNT: usize = 2;
pub const MAX_DECK_COUNT: usize = 100;

/// Execute one operation for the deck size the caller routed from the input.
pub fn execute(
    operation: Operation,
    deck_count: usize,
    input: &[u8],
) -> Result<Vec<u8>, VerifierError> {
    if !(MIN_DECK_COUNT..=MAX_DECK_COUNT).contains(&deck_count) {
        return Err(unsupported_deck_count(deck_count));
    }
    let n = deck_count;
    match operation {
        Operation::Keygen => execute_keygen(input),
        Operation::BuildShuffleStep => {
            let input: ZiffleBuildShuffleStepInput = decode(input, "ziffle shuffle")?;
            ensure_deck_count(n, input.deck_count)?;
            let output = build_ziffle_shuffle_step(n, input)?;
            encode(&output)
        }
        Operation::VerifyShuffle => {
            let input: ZiffleVerifyShuffleInput = decode(input, "ziffle verify")?;
            ensure_deck_count(n, input.deck_count)?;
            let output = verify_ziffle_shuffle(n, input)?;
            encode(&output)
        }
        Operation::BuildRevealToken => {
            let input: ZiffleBuildRevealTokenInput = decode(input, "ziffle reveal token")?;
            ensure_deck_count(n, input.deck_count)?;
            let output = build_ziffle_reveal_token(n, input)?;
            encode(&output)
        }
        Operation::BuildRevealTokens => {
            let input: ZiffleBuildRevealTokensInput = decode(input, "ziffle reveal tokens")?;
            ensure_deck_count(n, input.deck_count)?;
            let output = build_ziffle_reveal_tokens(n, input)?;
            encode(&output)
        }
        Operation::RevealCard => {
            let input: ZiffleRevealCardInput = decode(input, "ziffle reveal")?;
            ensure_deck_count(n, input.deck_count)?;
            let output = reveal_ziffle_card(n, input)?;
            encode(&output)
        }
        Operation::RevealCards => {
            let input: ZiffleRevealCardsInput = decode(input, "ziffle reveals")?;
            ensure_deck_count(n, input.deck_count)?;
            let output = reveal_ziffle_cards(n, input)?;
            encode(&output)
        }
    }
}

fn ensure_deck_count(n: usize, deck_count: usize) -> Result<(), VerifierError> {
    if deck_count == n {
        Ok(())
    } else {
        Err(VerifierError::new(format!(
            "verifier shard mismatch: routed deck size {deck_count} to {n}"
        )))
    }
}

fn ziffle_to_hex<T: CanonicalSerialize>(value: &T) -> Result<String, VerifierError> {
    let mut bytes = Vec::new();
    value
        .serialize_compressed(&mut bytes)
        .map_err(|e| VerifierError::new(format!("failed to serialize ziffle artifact: {e}")))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn ziffle_from_hex<T: CanonicalDeserialize>(hex: &str, label: &str) -> Result<T, VerifierError> {
    ziffle_from_hex_with(hex, label, |reader| {
        T::deserialize_with_mode(reader, Compress::Yes, Validate::Yes)
    })
}

/// Decode a deck-sized artifact, whose encoding has no length prefix.
fn ziffle_from_hex_with<T>(
    hex: &str,
    label: &str,
    decode: impl FnOnce(&mut &[u8]) -> Result<T, SerializationError>,
) -> Result<T, VerifierError> {
    let bytes = hex_to_vec(hex).map_err(|e| VerifierError::new(format!("invalid {label}: {e}")))?;
    let mut reader = bytes.as_slice();
    let value = decode(&mut reader)
        .map_err(|e| VerifierError::new(format!("failed to decode {label}: {e}")))?;
    if !reader.is_empty() {
        return Err(VerifierError::new(format!("trailing bytes in {label}")));
    }
    Ok(value)
}

fn hex_to_vec(hex: &str) -> Result<Vec<u8>, String> {
    let normalized = hex.trim();
    if !normalized.len().is_multiple_of(2) {
        return Err("hex string has odd length".to_string());
    }
    let mut out = Vec::with_capacity(normalized.len() / 2);
    let bytes = normalized.as_bytes();
    for index in (0..bytes.len()).step_by(2) {
        let pair = std::str::from_utf8(&bytes[index..index + 2])
            .map_err(|_| "hex string is not utf-8".to_string())?;
        let byte = u8::from_str_radix(pair, 16)
            .map_err(|_| format!("invalid hex byte at offset {index}"))?;
        out.push(byte);
    }
    Ok(out)
}

fn rng_from_entropy_hex(hex: &str) -> Result<ArkStdRng, VerifierError> {
    let bytes = hex_to_vec(hex).map_err(|e| VerifierError::new(format!("invalid entropy: {e}")))?;
    if bytes.is_empty() {
        return Err(VerifierError::new("ziffle entropy cannot be empty"));
    }
    let digest = Sha256::digest(&bytes);
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&digest);
    Ok(ArkStdRng::from_seed(seed))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn ziffle_deck_hash(deck_hex: &str) -> Result<String, VerifierError> {
    let bytes = hex_to_vec(deck_hex)
        .map_err(|e| VerifierError::new(format!("invalid ziffle deck hex: {e}")))?;
    Ok(sha256_hex(&bytes))
}

fn verified_public_keys(
    keys: &[ZifflePublicKeyInput],
    context: &[u8],
) -> Result<Vec<(u8, PublicKey, Verified<PublicKey>)>, VerifierError> {
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        let public_key: PublicKey = ziffle_from_hex(&key.public_key_hex, "ziffle public key")?;
        if out
            .iter()
            .any(|(player, previous, _)| *player == key.player || *previous == public_key)
        {
            return Err(VerifierError::new(
                "ziffle player and public-key roster entries must be unique",
            ));
        }
        let proof: OwnershipProof =
            ziffle_from_hex(&key.ownership_proof_hex, "ziffle ownership proof")?;
        let verified = proof.verify(public_key, context).ok_or_else(|| {
            VerifierError::new(format!(
                "ziffle ownership proof failed for player {}",
                key.player
            ))
        })?;
        out.push((key.player, public_key, verified));
    }
    out.sort_by_key(|(player, _, _)| *player);
    Ok(out)
}

type VerifiedPublicKeys = Vec<(u8, PublicKey, Verified<PublicKey>)>;

fn aggregate_public_key(
    keys: &[ZifflePublicKeyInput],
    context: &[u8],
) -> Result<(VerifiedPublicKeys, AggregatePublicKey), VerifierError> {
    let verified = verified_public_keys(keys, context)?;
    if verified.is_empty() {
        return Err(VerifierError::new(
            "ziffle requires at least one public key",
        ));
    }
    let public_keys = verified
        .iter()
        .map(|(_, _, verified)| *verified)
        .collect::<Vec<_>>();
    Ok((verified, AggregatePublicKey::new(&public_keys)))
}

fn ziffle_key_context<'a>(key_context: &'a str, context: &'a str) -> &'a str {
    let key_context = key_context.trim();
    if key_context.is_empty() {
        context
    } else {
        key_context
    }
}

// Every cache entry is derived exclusively from validated public material. A
// shared bound covers all deck sizes in this worker; evicting an entry only
// causes its next use to perform ordinary proof verification again.
const VERIFIED_CEREMONY_CACHE_CAPACITY: usize = 16;
type CeremonyCache = VecDeque<([u8; 32], Rc<dyn Any>)>;
thread_local! {
    static VERIFIED_CEREMONIES: RefCell<CeremonyCache> = RefCell::new(VecDeque::new());
}

struct VerifiedCeremony {
    keys: VerifiedPublicKeys,
    aggregate: AggregatePublicKey,
    deck: Option<Verified<MaskedDeck>>,
    shuffle: Shuffle,
    proof_context: Vec<u8>,
    prepared_input: Option<PreparedInput>,
    seal: Option<(u8, Rc<SealTable>)>,
    state_hash: String,
}

fn ceremony_cache_key(
    n: usize,
    context: &[u8],
    key_context: &[u8],
    keys: &[ZifflePublicKeyInput],
    steps: &[ZiffleShuffleStepInput],
) -> Result<[u8; 32], VerifierError> {
    // The tuple's JSON encoding frames strings, lists, and their lengths. Bind
    // every field, including proofs and shuffler order, rather than accepting
    // a caller-supplied deck hash as evidence of verification.
    let encoded = encode(&(
        "ironsmith-verified-ziffle-ceremony-v1",
        n,
        context,
        key_context,
        keys,
        steps,
    ))?;
    Ok(Sha256::digest(encoded).into())
}

#[cfg(test)]
fn verify_ziffle_steps(
    n: usize,
    context: &[u8],
    key_context: &[u8],
    keys: &[ZifflePublicKeyInput],
    steps: &[ZiffleShuffleStepInput],
) -> Result<Rc<VerifiedCeremony>, VerifierError> {
    verify_ziffle_steps_with_input(n, context, key_context, keys, steps, None)
}

fn verify_ziffle_steps_with_input(
    n: usize,
    context: &[u8],
    key_context: &[u8],
    keys: &[ZifflePublicKeyInput],
    steps: &[ZiffleShuffleStepInput],
    input_deck: Option<&ZiffleInputDeck>,
) -> Result<Rc<VerifiedCeremony>, VerifierError> {
    let prepared_input = input_deck.map(chain::prepared_input).transpose()?;
    let proof_context = if let Some(prepared) = &prepared_input {
        encode(&(
            "ironsmith-ziffle-linked-epoch-v1",
            context,
            prepared.fingerprint,
        ))?
    } else {
        context.to_vec()
    };
    let context = proof_context.as_slice();
    let cache_key = ceremony_cache_key(n, context, key_context, keys, steps)?;
    if let Some(cached) = VERIFIED_CEREMONIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        let index = cache.iter().position(|(key, _)| *key == cache_key)?;
        let entry = cache.remove(index)?;
        let verified = Rc::clone(&entry.1).downcast::<VerifiedCeremony>().ok();
        cache.push_back(entry);
        verified
    }) {
        return Ok(cached);
    }
    let shuffle = Shuffle::new(n);
    let (verified_keys, aggregate) = aggregate_public_key(keys, key_context)?;
    let mut verified_deck = prepared_input
        .as_ref()
        .map(|prepared| {
            Verified::<MaskedDeck>::from_verified_cards(&prepared.cards, n).ok_or_else(|| {
                VerifierError::new(
                    "invalid authenticated input deck length or duplicate ciphertext",
                )
            })
        })
        .transpose()?;
    let mut seal = None;
    for (index, step) in steps.iter().enumerate() {
        let expected_shuffler = verified_keys
            .get(index)
            .map(|(player, _, _)| *player)
            .ok_or_else(|| VerifierError::new("ziffle shuffle has more steps than player keys"))?;
        if step.shuffler != expected_shuffler {
            return Err(VerifierError::new(format!(
                "ziffle shuffle step {index} was attributed to player {}, expected player {expected_shuffler}",
                step.shuffler
            )));
        }
        if step.seal.is_some() && (prepared_input.is_some() || seal.is_some()) {
            return Err(VerifierError::new(
                "only one step of a root manifest ceremony may seal it",
            ));
        }
        let shuffled_hex = step
            .seal
            .as_ref()
            .map_or(step.deck_hex.as_str(), |seal| seal.shuffled_deck_hex.as_str());
        let deck = ziffle_from_hex_with(shuffled_hex, "ziffle masked deck", |reader| {
            MaskedDeck::deserialize_with_len(reader, n, Compress::Yes, Validate::Yes)
        })?;
        let proof = ziffle_from_hex_with(&step.proof_hex, "ziffle shuffle proof", |reader| {
            ShuffleProof::deserialize_with_len(reader, n, Compress::Yes, Validate::Yes)
        })?;
        let shuffled = if index == 0 && prepared_input.is_none() {
            shuffle
                .verify_initial_shuffle(aggregate, deck, proof, context)
                .ok_or_else(|| VerifierError::new("ziffle initial shuffle proof failed"))?
        } else {
            let previous = verified_deck
                .as_ref()
                .ok_or_else(|| VerifierError::new("ziffle previous deck is missing"))?;
            shuffle
                .verify_shuffle(aggregate, previous, deck, proof, context)
                .ok_or_else(|| VerifierError::new(format!("ziffle shuffle proof {index} failed")))?
        };
        verified_deck = Some(if let Some(step_seal) = &step.seal {
            let (sealed, table) =
                seal::verify_seal(&shuffle, &shuffled, &step.deck_hex, step_seal, context)?;
            seal = Some((step.shuffler, Rc::new(table)));
            sealed
        } else {
            shuffled
        });
    }
    let verified = Rc::new(VerifiedCeremony {
        keys: verified_keys,
        aggregate,
        deck: verified_deck,
        shuffle,
        proof_context,
        prepared_input,
        seal,
        state_hash: cache_key.iter().map(|byte| format!("{byte:02x}")).collect(),
    });
    VERIFIED_CEREMONIES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() == VERIFIED_CEREMONY_CACHE_CAPACITY {
            cache.pop_front();
        }
        cache.push_back((cache_key, Rc::clone(&verified) as Rc<dyn Any>));
    });
    Ok(verified)
}

/// Reveal and token paths operate only on a complete ceremony: one verified
/// step per roster key, so no partial (or empty) chain can expose parent
/// ciphertexts selected through `inputDeck.sources` directly. A non-empty
/// `expected_deck_hash` must be the hash of the final verified step.
fn complete_ceremony_deck<'a>(
    ceremony: &'a VerifiedCeremony,
    steps: &[ZiffleShuffleStepInput],
    expected_deck_hash: &str,
) -> Result<&'a Verified<MaskedDeck>, VerifierError> {
    if steps.is_empty() || steps.len() != ceremony.keys.len() {
        return Err(VerifierError::new(
            "ziffle reveal requires a complete shuffle with one step per player",
        ));
    }
    let deck = ceremony
        .deck
        .as_ref()
        .ok_or_else(|| VerifierError::new("ziffle ceremony has no shuffle steps"))?;
    let expected = expected_deck_hash.trim();
    if !expected.is_empty() {
        let last = steps
            .last()
            .ok_or_else(|| VerifierError::new("ziffle ceremony has no shuffle steps"))?;
        if ziffle_deck_hash(&last.deck_hex)? != expected {
            return Err(VerifierError::new(
                "ziffle ceremony steps do not produce the claimed deck hash",
            ));
        }
    }
    Ok(deck)
}

fn build_ziffle_shuffle_step(
    n: usize,
    input: ZiffleBuildShuffleStepInput,
) -> Result<ZiffleShuffleStepOutput, VerifierError> {
    let context = input.context.as_bytes();
    let key_context = ziffle_key_context(&input.key_context, &input.context).as_bytes();
    let ceremony = verify_ziffle_steps_with_input(
        n,
        context,
        key_context,
        &input.keys,
        &input.steps,
        input.input_deck.as_ref(),
    )?;
    let context = ceremony.proof_context.as_slice();
    let expected_shuffler = ceremony
        .keys
        .get(input.steps.len())
        .map(|(player, _, _)| *player)
        .ok_or_else(|| {
            VerifierError::new("ziffle shuffle already has one step for every player")
        })?;
    if input.shuffler != expected_shuffler {
        return Err(VerifierError::new(format!(
            "ziffle shuffle step must be built by player {expected_shuffler}"
        )));
    }
    let mut rng = rng_from_entropy_hex(&input.entropy_hex)?;
    let (deck, proof) = if let Some(previous) = ceremony.deck.as_ref() {
        ceremony
            .shuffle
            .shuffle_deck(&mut rng, ceremony.aggregate, previous, context)
    } else {
        ceremony
            .shuffle
            .shuffle_initial_deck(&mut rng, ceremony.aggregate, context)
    };
    let shuffled_hex = ziffle_to_hex(&deck)?;
    let (deck_hex, seal) = if let Some(request) = &input.seal {
        if ceremony.prepared_input.is_some() || ceremony.seal.is_some() {
            return Err(VerifierError::new(
                "only one step of a root manifest ceremony may seal it",
            ));
        }
        let (sealed, seal) = seal::build_seal(
            &ceremony.shuffle,
            &mut rng,
            &deck,
            shuffled_hex,
            context,
            request,
        )?;
        (ziffle_to_hex(&sealed)?, Some(seal))
    } else {
        (shuffled_hex, None)
    };
    Ok(ZiffleShuffleStepOutput {
        shuffler: input.shuffler,
        proof_hex: ziffle_to_hex(&proof)?,
        deck_hash: ziffle_deck_hash(&deck_hex)?,
        deck_hex,
        seal,
    })
}

fn verify_ziffle_shuffle(
    n: usize,
    input: ZiffleVerifyShuffleInput,
) -> Result<ZiffleVerifyShuffleOutput, VerifierError> {
    let context = input.context.as_bytes();
    let key_context = ziffle_key_context(&input.key_context, &input.context).as_bytes();
    if input.steps.len() != input.keys.len() {
        return Err(VerifierError::new(
            "ziffle final shuffle must include one step per player",
        ));
    }
    let ceremony = verify_ziffle_steps_with_input(
        n,
        context,
        key_context,
        &input.keys,
        &input.steps,
        input.input_deck.as_ref(),
    )?;
    let deck = ceremony
        .deck
        .as_ref()
        .ok_or_else(|| VerifierError::new("ziffle ceremony has no shuffle steps"))?;
    let deck_hex = input
        .steps
        .last()
        .map(|step| step.deck_hex.clone())
        .ok_or_else(|| VerifierError::new("ziffle ceremony has no shuffle steps"))?;
    let deck_hash = ziffle_deck_hash(&deck_hex)?;
    let universe_count = ceremony
        .prepared_input
        .as_ref()
        .map_or(n, |prepared| prepared.universe_count);
    let root_deck_hash = ceremony.prepared_input.as_ref().map_or_else(
        || deck_hash.clone(),
        |prepared| prepared.root_deck_hash.clone(),
    );
    let root_context = ceremony.prepared_input.as_ref().map_or_else(
        || input.context.clone(),
        |prepared| prepared.root_context.clone(),
    );
    chain::export_verified_deck(chain::VerifiedDeckExport {
        cards: (0..n)
            .map(|position| {
                deck.verified_card(position)
                    .expect("verified deck position")
            })
            .collect(),
        root_deck_hash: root_deck_hash.clone(),
        root_context: root_context.clone(),
        universe_count,
        reveal_manifest_card: ceremony.prepared_input.as_ref().map_or_else(
            || root_manifest_revealer(&ceremony),
            |prepared| Rc::clone(&prepared.reveal_manifest_card),
        ),
    });
    Ok(ZiffleVerifyShuffleOutput {
        deck_count: n,
        universe_count,
        sealed_by: ceremony.seal.as_ref().map(|(sealer, _)| *sealer),
        root_deck_hash,
        root_context,
        state_hash: ceremony.state_hash.clone(),
        deck_hash,
        deck_hex,
    })
}

fn build_ziffle_reveal_token(
    n: usize,
    input: ZiffleBuildRevealTokenInput,
) -> Result<ZiffleRevealTokenOutput, VerifierError> {
    let context = input.context.as_bytes();
    let key_context = ziffle_key_context(&input.key_context, &input.context).as_bytes();
    let ceremony = verify_ziffle_steps_with_input(
        n,
        context,
        key_context,
        &input.keys,
        &input.steps,
        input.input_deck.as_ref(),
    )?;
    let context = ceremony.proof_context.as_slice();
    let verified_deck = complete_ceremony_deck(&ceremony, &input.steps, &input.deck_hash)?;
    let card = verified_deck
        .get(input.card_position)
        .ok_or_else(|| VerifierError::new("ziffle card position is out of range"))?;
    let secret_key: SecretKey = ziffle_from_hex(&input.secret_key_hex, "ziffle secret key")?;
    let public_key: PublicKey = ziffle_from_hex(&input.public_key_hex, "ziffle public key")?;
    let mut rng = rng_from_entropy_hex(&input.entropy_hex)?;
    let (token, proof) = card.reveal_token(&mut rng, &secret_key, public_key, context);
    Ok(ZiffleRevealTokenOutput {
        player: input
            .keys
            .iter()
            .find(|key| key.public_key_hex == input.public_key_hex)
            .map(|key| key.player)
            .unwrap_or(0),
        public_key_hex: input.public_key_hex,
        token_hex: ziffle_to_hex(&token)?,
        proof_hex: ziffle_to_hex(&proof)?,
    })
}

fn build_ziffle_reveal_tokens(
    n: usize,
    input: ZiffleBuildRevealTokensInput,
) -> Result<Vec<ZiffleRevealTokenBatchOutput>, VerifierError> {
    let context = input.context.as_bytes();
    let key_context = ziffle_key_context(&input.key_context, &input.context).as_bytes();
    let ceremony = verify_ziffle_steps_with_input(
        n,
        context,
        key_context,
        &input.keys,
        &input.steps,
        input.input_deck.as_ref(),
    )?;
    let context = ceremony.proof_context.as_slice();
    let verified_deck = complete_ceremony_deck(&ceremony, &input.steps, &input.deck_hash)?;
    let secret_key: SecretKey = ziffle_from_hex(&input.secret_key_hex, "ziffle secret key")?;
    let public_key: PublicKey = ziffle_from_hex(&input.public_key_hex, "ziffle public key")?;
    let player = input
        .keys
        .iter()
        .find(|key| key.public_key_hex == input.public_key_hex)
        .map(|key| key.player)
        .unwrap_or(0);
    let mut rng = rng_from_entropy_hex(&input.entropy_hex)?;
    let mut out = Vec::with_capacity(input.card_positions.len());
    for card_position in input.card_positions {
        let card = verified_deck
            .get(card_position)
            .ok_or_else(|| VerifierError::new("ziffle card position is out of range"))?;
        let (token, proof) = card.reveal_token(&mut rng, &secret_key, public_key, context);
        out.push(ZiffleRevealTokenBatchOutput {
            card_position,
            player,
            public_key_hex: input.public_key_hex.clone(),
            token_hex: ziffle_to_hex(&token)?,
            proof_hex: ziffle_to_hex(&proof)?,
        });
    }
    Ok(out)
}

/// Resolve a root manifest ceremony's decrypted cards: by the open deck, or
/// through the owner's seal.
fn root_manifest_revealer(ceremony: &VerifiedCeremony) -> chain::ManifestRevealer {
    if let Some((_, table)) = &ceremony.seal {
        let table = Rc::clone(table);
        return Rc::new(move |aggregate, card| {
            table.reveal(aggregate, card).map(|opening| chain::ManifestReveal {
                slot: opening.slot,
                opening: Some(opening),
            })
        });
    }
    let shuffle = ceremony.shuffle.clone();
    Rc::new(move |aggregate, card| {
        shuffle
            .reveal_card(aggregate, card)
            .map(|slot| chain::ManifestReveal { slot, opening: None })
    })
}

fn reveal_manifest_card(
    ceremony: &VerifiedCeremony,
    aggregate: AggregateRevealToken,
    card: MaskedCard,
) -> Option<chain::ManifestReveal> {
    if let Some(prepared) = &ceremony.prepared_input {
        (prepared.reveal_manifest_card)(aggregate, card)
    } else {
        root_manifest_revealer(ceremony)(aggregate, card)
    }
}

fn reveal_ziffle_card(
    n: usize,
    input: ZiffleRevealCardInput,
) -> Result<ZiffleRevealCardOutput, VerifierError> {
    let context = input.context.as_bytes();
    let key_context = ziffle_key_context(&input.key_context, &input.context).as_bytes();
    let ceremony = verify_ziffle_steps_with_input(
        n,
        context,
        key_context,
        &input.keys,
        &input.steps,
        input.input_deck.as_ref(),
    )?;
    let context = ceremony.proof_context.as_slice();
    let verified_deck = complete_ceremony_deck(&ceremony, &input.steps, &input.deck_hash)?;
    let card = verified_deck
        .get(input.card_position)
        .ok_or_else(|| VerifierError::new("ziffle card position is out of range"))?;
    let mut verified_tokens = Vec::with_capacity(ceremony.keys.len());
    for (player, _, verified_public_key) in &ceremony.keys {
        let token_input = input
            .tokens
            .iter()
            .find(|token| token.player == *player)
            .ok_or_else(|| {
                VerifierError::new(format!("missing ziffle reveal token for player {player}"))
            })?;
        let token: RevealToken = ziffle_from_hex(&token_input.token_hex, "ziffle reveal token")?;
        let proof: RevealTokenProof =
            ziffle_from_hex(&token_input.proof_hex, "ziffle reveal-token proof")?;
        verified_tokens.push(
            proof
                .verify(*verified_public_key, token, card, context)
                .ok_or_else(|| {
                    VerifierError::new(format!(
                        "ziffle reveal-token proof failed for player {player}"
                    ))
                })?,
        );
    }
    let aggregate = AggregateRevealToken::new(&verified_tokens);
    let reveal = reveal_manifest_card(&ceremony, aggregate, card)
        .ok_or_else(|| VerifierError::new("ziffle aggregate reveal failed"))?;
    Ok(ZiffleRevealCardOutput::new(input.card_position, reveal))
}

fn reveal_ziffle_cards(
    n: usize,
    input: ZiffleRevealCardsInput,
) -> Result<Vec<ZiffleRevealCardOutput>, VerifierError> {
    let context = input.context.as_bytes();
    let key_context = ziffle_key_context(&input.key_context, &input.context).as_bytes();
    let ceremony = verify_ziffle_steps_with_input(
        n,
        context,
        key_context,
        &input.keys,
        &input.steps,
        input.input_deck.as_ref(),
    )?;
    let context = ceremony.proof_context.as_slice();
    let verified_deck = complete_ceremony_deck(&ceremony, &input.steps, &input.deck_hash)?;
    let mut out = Vec::with_capacity(input.card_positions.len());
    for card_position in input.card_positions {
        let card = verified_deck
            .get(card_position)
            .ok_or_else(|| VerifierError::new("ziffle card position is out of range"))?;
        let mut verified_tokens = Vec::with_capacity(ceremony.keys.len());
        for (player, _, verified_public_key) in &ceremony.keys {
            let token_input = input
                .tokens
                .iter()
                .find(|token| token.player == *player && token.card_position == card_position)
                .ok_or_else(|| {
                    VerifierError::new(format!(
                        "missing ziffle reveal token for player {player} at position {card_position}"
                    ))
                })?;
            let token: RevealToken =
                ziffle_from_hex(&token_input.token_hex, "ziffle reveal token")?;
            let proof: RevealTokenProof =
                ziffle_from_hex(&token_input.proof_hex, "ziffle reveal-token proof")?;
            verified_tokens.push(
                proof
                    .verify(*verified_public_key, token, card, context)
                    .ok_or_else(|| {
                        VerifierError::new(format!(
                            "ziffle reveal-token proof failed for player {player}"
                        ))
                    })?,
            );
        }
        let aggregate = AggregateRevealToken::new(&verified_tokens);
        let reveal = reveal_manifest_card(&ceremony, aggregate, card)
            .ok_or_else(|| VerifierError::new("ziffle aggregate reveal failed"))?;
        out.push(ZiffleRevealCardOutput::new(card_position, reveal));
    }
    Ok(out)
}

pub fn unsupported_deck_count(deck_count: usize) -> VerifierError {
    VerifierError::new(format!(
        "unsupported ziffle deck size {deck_count}; supported sizes are {MIN_DECK_COUNT} through {MAX_DECK_COUNT}"
    ))
}

#[cfg(test)]
mod ziffle_backend_tests {
    use super::*;

    #[test]
    fn ziffle_helpers_shuffle_and_reveal_with_four_players() {
        let context = "ironsmith-wasm-ziffle-test".to_string();
        let shuffle = Shuffle::new(10);
        let mut key_rng =
            rng_from_entropy_hex("00112233445566778899aabbccddeeff").expect("key rng should build");
        let mut keys = Vec::new();
        let mut secrets = Vec::new();
        for player in 0..4u8 {
            let (secret_key, public_key, ownership_proof) =
                shuffle.keygen(&mut key_rng, context.as_bytes());
            keys.push(ZifflePublicKeyInput {
                player,
                public_key_hex: ziffle_to_hex(&public_key).expect("public key hex"),
                ownership_proof_hex: ziffle_to_hex(&ownership_proof).expect("proof hex"),
            });
            secrets.push((
                player,
                ziffle_to_hex(&secret_key).expect("secret key hex"),
                ziffle_to_hex(&public_key).expect("public key hex"),
            ));
        }

        let mut steps = Vec::new();
        for player in 0..4u8 {
            let step = build_ziffle_shuffle_step(10, ZiffleBuildShuffleStepInput {
                deck_count: 10,
                context: context.clone(),
                key_context: String::new(),
                input_deck: None,
                keys: keys.clone(),
                steps: steps.clone(),
                shuffler: player,
                entropy_hex: format!("feedfacecafebeef{player:02x}"),
                seal: None,
            })
            .expect("shuffle step should build");
            steps.push(ZiffleShuffleStepInput {
                shuffler: player,
                deck_hex: step.deck_hex,
                proof_hex: step.proof_hex,
                seal: step.seal,
            });
        }
        let verified = verify_ziffle_shuffle(10, ZiffleVerifyShuffleInput {
            deck_count: 10,
            context: context.clone(),
            key_context: String::new(),
            input_deck: None,
            keys: keys.clone(),
            steps: steps.clone(),
        })
        .expect("shuffle should verify");
        assert!(!verified.deck_hash.is_empty());

        let mut tokens = Vec::new();
        for (player, secret_key_hex, public_key_hex) in secrets {
            let token = build_ziffle_reveal_token(10, ZiffleBuildRevealTokenInput {
                deck_count: 10,
                deck_hash: String::new(),
                context: context.clone(),
                key_context: String::new(),
                input_deck: None,
                keys: keys.clone(),
                steps: steps.clone(),
                card_position: 0,
                public_key_hex,
                secret_key_hex,
                entropy_hex: format!("decafbadbeadfeed{player:02x}"),
            })
            .expect("reveal token should build");
            tokens.push(ZiffleRevealTokenInput {
                player,
                public_key_hex: token.public_key_hex,
                token_hex: token.token_hex,
                proof_hex: token.proof_hex,
            });
        }
        let reveal = reveal_ziffle_card(10, ZiffleRevealCardInput {
            deck_count: 10,
            deck_hash: String::new(),
            context,
            key_context: String::new(),
            input_deck: None,
            keys,
            steps,
            card_position: 0,
            tokens,
        })
        .expect("card should reveal");
        assert!(reveal.original_slot < 10);
    }

    #[test]
    fn ziffle_helpers_allow_action_shuffle_context_with_match_keys() {
        let key_context = "ironsmith-wasm-ziffle-match".to_string();
        let shuffle_context = "ironsmith-wasm-ziffle-match:action:7:shuffle:p0".to_string();
        let shuffle = Shuffle::new(10);
        let mut key_rng =
            rng_from_entropy_hex("abcdef00112233445566778899").expect("key rng should build");
        let mut keys = Vec::new();
        for player in 0..2u8 {
            let (_, public_key, ownership_proof) =
                shuffle.keygen(&mut key_rng, key_context.as_bytes());
            keys.push(ZifflePublicKeyInput {
                player,
                public_key_hex: ziffle_to_hex(&public_key).expect("public key hex"),
                ownership_proof_hex: ziffle_to_hex(&ownership_proof).expect("proof hex"),
            });
        }

        let mut steps = Vec::new();
        for shuffler in 0..2u8 {
            let step = build_ziffle_shuffle_step(10, ZiffleBuildShuffleStepInput {
                deck_count: 10,
                context: shuffle_context.clone(),
                key_context: key_context.clone(),
                input_deck: None,
                keys: keys.clone(),
                steps: steps.clone(),
                shuffler,
                entropy_hex: format!("feedface0002{shuffler:02x}"),
                seal: None,
            })
            .expect("shuffle step should verify ownership under key context");
            steps.push(ZiffleShuffleStepInput {
                shuffler: step.shuffler,
                deck_hex: step.deck_hex,
                proof_hex: step.proof_hex,
                seal: step.seal,
            });
        }
        let verified = verify_ziffle_shuffle(10, ZiffleVerifyShuffleInput {
            deck_count: 10,
            context: shuffle_context,
            key_context,
            input_deck: None,
            keys,
            steps,
        })
        .expect("shuffle should verify with distinct key and shuffle contexts");
        assert!(!verified.deck_hash.is_empty());
    }
}

#[cfg(test)]
mod cache_tests;

#[cfg(test)]
mod chain_tests;

#[cfg(test)]
mod golden_tests;

#[cfg(test)]
mod seal_tests;

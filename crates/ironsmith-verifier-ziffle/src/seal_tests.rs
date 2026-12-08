use super::*;
use serde_json::{Value, json};

fn dispatch(operation: Operation, input: &[u8]) -> Result<Vec<u8>, VerifierError> {
    execute(operation, input_deck_count(input)?, input)
}

fn call(operation: Operation, input: &Value) -> Result<Value, VerifierError> {
    let bytes = execute_with_input_chain(operation, &encode(input)?, dispatch)?;
    serde_json::from_slice(&bytes).map_err(VerifierError::new)
}

const N: usize = 6;
const OWNER: usize = 1;

fn openings() -> Vec<Value> {
    let names = [
        "Lightning Bolt",
        "Lim-Dûl's Vault",
        "Island",
        "Our Market Research Shows That Players Like Really Long Card Names So We Made this Card to Have the Absolute Longest Card Name Ever Elemental",
        "Island",
        "Æther Vial",
    ];
    names
        .iter()
        .enumerate()
        .map(|(slot, card)| {
            // One hex salt (stored raw) and one free-form salt.
            let salt = if slot == 2 {
                "fixed-salt-for-slot-two".to_string()
            } else {
                sha256_hex(format!("salt{slot}").as_bytes())
            };
            json!({"slot": slot, "card": card, "salt": salt})
        })
        .collect()
}

struct Fixture {
    ceremony: Value,
    secrets: Vec<Value>,
}

fn sealed_fixture() -> Fixture {
    let context = "sealed-match";
    let mut keys = Vec::new();
    let mut secrets = Vec::new();
    for player in 0..2 {
        let generated: Value = serde_json::from_slice(
            &execute_keygen(
                &encode(&json!({"deckCount": N, "context": context, "entropyHex": format!("5ea1{player:02x}")}))
                    .unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        keys.push(json!({"player": player, "publicKeyHex": generated["publicKeyHex"], "ownershipProofHex": generated["ownershipProofHex"]}));
        secrets.push(generated);
    }
    let mut input = json!({
        "deckCount": N, "context": "sealed-match:owner1:initial", "keyContext": context, "keys": keys, "steps": []
    });
    for shuffler in 0..2 {
        input["shuffler"] = json!(shuffler);
        input["entropyHex"] = json!(format!("c0ffee{shuffler:02x}"));
        if shuffler == OWNER {
            input["seal"] = json!({"openings": openings()});
        }
        let step = call(Operation::BuildShuffleStep, &input).unwrap();
        input.as_object_mut().unwrap().remove("seal");
        input["steps"].as_array_mut().unwrap().push(step);
    }
    input.as_object_mut().unwrap().remove("shuffler");
    input.as_object_mut().unwrap().remove("entropyHex");
    Fixture {
        ceremony: input,
        secrets,
    }
}

fn reveal(input: &Value, fixture: &Fixture, positions: &[usize]) -> Result<Vec<Value>, VerifierError> {
    let mut tokens = Vec::new();
    for player in 0..2 {
        let mut request = input.clone();
        request["cardPositions"] = json!(positions);
        request["publicKeyHex"] = fixture.secrets[player]["publicKeyHex"].clone();
        request["secretKeyHex"] = fixture.secrets[player]["secretKeyHex"].clone();
        request["entropyHex"] = json!(format!("70ce{player:02x}"));
        tokens.extend(call(Operation::BuildRevealTokens, &request)?.as_array().unwrap().iter().cloned());
    }
    let mut request = input.clone();
    request["cardPositions"] = json!(positions);
    request["tokens"] = json!(tokens);
    Ok(call(Operation::RevealCards, &request)?.as_array().unwrap().clone())
}

fn opened(reveals: &[Value]) -> Vec<Value> {
    let mut out = reveals
        .iter()
        .map(|reveal| {
            json!({"slot": reveal["originalSlot"], "card": reveal["card"], "salt": reveal["salt"]})
        })
        .collect::<Vec<_>>();
    out.sort_by_key(|value| value["slot"].as_u64());
    out
}

#[test]
fn a_sealed_manifest_reveals_each_card_with_its_opening() {
    let fixture = sealed_fixture();
    let verified = call(Operation::VerifyShuffle, &fixture.ceremony).unwrap();
    assert_eq!(verified["sealedBy"], json!(OWNER));
    let step = &fixture.ceremony["steps"][OWNER];
    assert_eq!(step["seal"]["blobsHex"].as_array().unwrap().len(), N);
    // The blob table never spells a card name.
    let table = serde_json::to_string(&step["seal"]).unwrap();
    assert!(!table.contains("Island") && !table.contains(&hex_of("Island")));
    let reveals = reveal(&fixture.ceremony, &fixture, &(0..N).collect::<Vec<_>>()).unwrap();
    assert_eq!(opened(&reveals), openings());
    // One card at a time reveals the same opening.
    let single = reveal(&fixture.ceremony, &fixture, &[3]).unwrap();
    assert!(reveals.contains(&single[0]));
}

fn hex_of(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn defective_seals_are_rejected() {
    let fixture = sealed_fixture();
    // A flipped byte in one blob: that card no longer opens.
    let mut corrupted = fixture.ceremony.clone();
    let blob = corrupted["steps"][OWNER]["seal"]["blobsHex"][0].as_str().unwrap().to_string();
    let mut bytes = blob.into_bytes();
    let last = bytes.len() - 1;
    bytes[last] = if bytes[last] == b'0' { b'1' } else { b'0' };
    corrupted["steps"][OWNER]["seal"]["blobsHex"][0] = json!(String::from_utf8(bytes).unwrap());
    call(Operation::VerifyShuffle, &corrupted).unwrap();
    let results = (0..N)
        .map(|position| reveal(&corrupted, &fixture, &[position]).is_ok())
        .collect::<Vec<_>>();
    assert_eq!(results.iter().filter(|ok| !**ok).count(), 1, "{results:?}");

    // Reordered, missing or duplicated blobs.
    let mut unsorted = fixture.ceremony.clone();
    unsorted["steps"][OWNER]["seal"]["blobsHex"].as_array_mut().unwrap().swap(0, 1);
    assert!(call(Operation::VerifyShuffle, &unsorted).is_err());
    let mut short = fixture.ceremony.clone();
    short["steps"][OWNER]["seal"]["blobsHex"].as_array_mut().unwrap().pop();
    assert!(call(Operation::VerifyShuffle, &short).is_err());

    // The published deck must be the seal of the shuffled deck.
    let mut unsealed = fixture.ceremony.clone();
    unsealed["steps"][OWNER]["deckHex"] = unsealed["steps"][OWNER]["seal"]["shuffledDeckHex"].clone();
    assert!(call(Operation::VerifyShuffle, &unsealed).is_err());

    // A second seal on the same ceremony.
    let mut twice = fixture.ceremony.clone();
    twice["steps"][0]["seal"] = twice["steps"][OWNER]["seal"].clone();
    assert!(call(Operation::VerifyShuffle, &twice).is_err());
}

#[test]
fn a_seal_needs_every_slot_once() {
    let fixture = sealed_fixture();
    let mut input = fixture.ceremony.clone();
    input["steps"].as_array_mut().unwrap().truncate(OWNER);
    input["shuffler"] = json!(OWNER);
    input["entropyHex"] = json!("abcd");
    let mut missing = openings();
    missing.pop();
    input["seal"] = json!({"openings": missing});
    assert!(call(Operation::BuildShuffleStep, &input).is_err());
    let mut duplicated = openings();
    duplicated[5]["slot"] = json!(4);
    input["seal"] = json!({"openings": duplicated});
    assert!(call(Operation::BuildShuffleStep, &input).is_err());
}

#[test]
fn reshuffles_of_a_sealed_root_keep_opening_cards_and_cannot_seal() {
    let fixture = sealed_fixture();
    let parent = json!({"deckCount": N, "context": fixture.ceremony["context"], "steps": fixture.ceremony["steps"]});
    let sources = [0, 2, 3, 5]
        .iter()
        .map(|position| json!({"epoch": 0, "position": position}))
        .collect::<Vec<_>>();
    let mut input = json!({
        "deckCount": 4, "context": "sealed-match:private", "keyContext": fixture.ceremony["keyContext"],
        "keys": fixture.ceremony["keys"], "steps": [],
        "inputDeck": {"universeCount": N, "epochs": [parent],
            "sources": sources}
    });
    for shuffler in 0..2 {
        input["shuffler"] = json!(shuffler);
        input["entropyHex"] = json!(format!("beef{shuffler:02x}"));
        if shuffler == OWNER {
            let mut sealed = input.clone();
            sealed["seal"] = json!({"openings": openings()});
            assert!(call(Operation::BuildShuffleStep, &sealed).is_err());
        }
        let step = call(Operation::BuildShuffleStep, &input).unwrap();
        input["steps"].as_array_mut().unwrap().push(step);
    }
    input.as_object_mut().unwrap().remove("shuffler");
    input.as_object_mut().unwrap().remove("entropyHex");
    let root = opened(&reveal(&fixture.ceremony, &fixture, &[0, 2, 3, 5]).unwrap());
    let reshuffled = opened(&reveal(&input, &fixture, &[0, 1, 2, 3]).unwrap());
    assert_eq!(root, reshuffled);
}

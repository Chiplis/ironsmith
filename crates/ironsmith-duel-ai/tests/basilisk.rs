//! Same tensors and scores as the upstream V4 scorer, including graph edges.
//! Burn vs Faeries, seed 88778, decision 6, argmax Basilisk 4 on both seats.
#[path = "../../ironsmith-engine/examples/ai_duel/cantrip/basilisk/net.rs"]
mod net;
use net::{Input, Net};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn read(v: &Value) -> Vec<f32> {
    serde_json::from_value(v.clone()).unwrap()
}
fn rows<const N: usize>(v: &Value) -> Vec<[f32; N]> {
    let data = read(v);
    assert_eq!(data.len() % N, 0);
    data.chunks_exact(N)
        .map(|r| r.try_into().unwrap())
        .collect()
}

#[test]
fn scores_match_both_original_checkpoints() {
    let d: Value = serde_json::from_str(include_str!("basilisk-reference.json")).unwrap();
    let x = &d["inputs"];
    let index = |i: usize, j: usize| x[i][j].as_u64().unwrap() as usize;
    let input = Input {
        state: read(&x[0]),
        nodes: rows(&x[1])
            .into_iter()
            .enumerate()
            .map(|(i, row)| (row, index(2, i), index(3, i)))
            .collect(),
        edges: rows(&x[4])
            .into_iter()
            .enumerate()
            .map(|(i, row)| (row, index(5, i), index(6, i)))
            .collect(),
        actions: rows(&x[7]),
        refs: rows(&x[8])
            .into_iter()
            .enumerate()
            .map(|(i, row)| (row, index(9, i), index(10, i)))
            .collect(),
    };
    assert!(!input.edges.is_empty() && !input.refs.is_empty());
    for (i, model) in [Net::three(), Net::four()].iter().enumerate() {
        let scores = model.score(&input);
        let expected = &d["reference"][i];
        let logits = read(&expected[0]);
        assert!((scores.value - expected[1].as_f64().unwrap() as f32).abs() < 0.0001);
        assert_eq!(scores.logits.len(), logits.len());
        for (a, b) in scores.logits.iter().zip(&logits) {
            assert!((a - b).abs() < 0.0001);
        }
    }
}

#[test]
fn web_weights_are_pinned() {
    for (bytes, expected) in [
        (
            include_bytes!("../../ironsmith-engine/examples/ai_duel/cantrip/basilisk/b3.f32le"),
            "605b2e78701db20eb122b6eb8e0feaa3a8287ed4e42b072f474775a8e45f16dd",
        ),
        (
            include_bytes!("../../ironsmith-engine/examples/ai_duel/cantrip/basilisk/b4.f32le"),
            "9afbb26ba74bf1c4ec61e9fd215b75ee236c33faaad27bd39cb6f34f13ab3387",
        ),
    ] {
        assert_eq!(
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            expected
        );
    }
}

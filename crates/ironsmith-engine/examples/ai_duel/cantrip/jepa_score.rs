//! rustc --edition 2024 -O jepa_score.rs -o jepa-score
//! jepa-score WEIGHTS SHA256_OF_NAMES_JSON reads one compact hex observation per line.
mod jepa_native;
use jepa_native::CompactPolicy;
use std::{
    env, fs,
    io::{self, BufRead},
    time::Instant,
};
fn unhex(s: &str) -> Result<Vec<u8>, &'static str> {
    if !s.is_ascii() || s.len() % 2 != 0 {
        return Err("expected hex");
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "expected hex"))
        .collect()
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 3 {
        return Err("usage: jepa-score WEIGHTS SHA256_OF_NAMES_JSON".into());
    }
    let weights = fs::read(&args[1])?;
    let digest: [u8; 32] = unhex(&args[2])?
        .try_into()
        .map_err(|_| "expected 32-byte digest")?;
    let net = CompactPolicy::load(&weights, &digest)?;
    let audit = env::var_os("JEPA_AUDIT").is_some();
    for line in io::stdin().lock().lines() {
        let bytes = unhex(line?.trim())?;
        if audit {
            let t = Instant::now();
            let logits = net.logits(&bytes)?;
            let ns = t.elapsed().as_nanos();
            println!("[{}, {}, {:?}]", net.choose(&bytes)?, ns, logits);
        } else {
            println!("{}", net.choose(&bytes)?);
        }
    }
    Ok(())
}

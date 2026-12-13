"""Build a standalone bridge from verified upstream source without changing the engine build."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import urllib.request

PIN = "cada5535cea5ad8119142f3f0e5945e041a204f3"
HASHES = {
    "encode.rs": "62551ffd1e71fa1726131f938fcfefd5131c3a43a129c189b5a12e12b8b4c7c2",
    "factor.rs": "2db07617067fd27430e862eda89f49fcccd67eb55246c215f224cb4e39c3fbe8",
    "observation.rs": "6393c4137ae73be54a79b499af50622a31b153b50b58a5f8a5b9b68085651ba3",
    "cards.json": "530d62e308c41cabed48716a743589bd84306d0528c18ecf33c3f84562f70c23",
    "manifest.json": "518696aae0c7a1b0904e95278c806c96bcd521c38b858688a6cb27bbdf6373ed",
    "model-t128.onnx": "10d9ed76d131e604553054c9e949ac92cbdeaf408e748b9dbc9b905881dac19e",
    "model-t32.onnx": "8a112e27e465d6b5fc46282cd0b983092f88573f0b47a2ad115c48b50ccbc7d8",
    "model-t64.onnx": "7d2e297b831396f5439bcce60e547772047ddc79f1cdd7efca6593e7be1868cf",
    "reference/positions.bin": "af4cbb19bd4d418b605948535b26f491ec8b7158be31f860c65bec5e29a4f3b7",
    "reference/policy.f32": "c3c0895e09fa30a7bb1ef86bdf2125bce4ac3bb6cef5910a3992b1886ceabc7f",
    "reference/value.f32": "e6daa9851609c450eca59608ef52b50088a78075e2d880ac4ddc884a3a44c564",
}


def verify(path, digest):
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"unexpected Cantrip file {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dest", type=Path, help="new build directory")
    args = parser.parse_args()
    dest = args.dest.resolve()
    dest.mkdir(parents=True, exist_ok=False)
    for name, digest in HASHES.items():
        rust = name.endswith(".rs")
        prefix = "cantrip-obs/src" if rust else "cantrip-ai/tests/data/tiny"
        path = dest / ("src" if rust else "tiny") / name
        path.parent.mkdir(parents=True, exist_ok=True)
        url = f"https://raw.githubusercontent.com/cantrip-rs/cantrip-rs/{PIN}/crates/{prefix}/{name}"
        with urllib.request.urlopen(url, timeout=45) as stream:
            path.write_bytes(stream.read())
        verify(path, digest)
    shutil.copyfile(Path(__file__).with_name("bridge.rs"), dest/"src/main.rs")
    (dest/"Cargo.toml").write_text('''[workspace]
[package]
name = "cantrip-bridge"
version = "0.1.0"
edition = "2024"
publish = false
[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
[profile.dev]
debug = 0
''')
    subprocess.run(["cargo", "build", "--jobs", "1", "--target-dir", str(dest/"target")],
                   cwd=dest, check=True)


if __name__ == "__main__":
    main()

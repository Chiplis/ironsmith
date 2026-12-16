"""Prepare the isolated Cantrip challenger in a directory with the frozen deck files."""

import argparse, hashlib, json, os, subprocess, urllib.request
from pathlib import Path

PIN = "d7a0701c6f962ed7d0886d080f4aa5cb9e3159e9"
HASHES = {
    "ai/shards.py": "1af8c62feab6064580d0acc6146723850bd825491769e3fce00fe97d26929a90",
    "ai/cantrip_ai/dataset.py": "b4b89afcf3372ee293327eb6fd0570e4429cca34a430c71b0a86de956dbf005b",
    "ai/encoding.json": "7760aa5baceaaa232c5d2bde8cbe2ed94e7d453e2c6007f290aea186e35d3ee5",
    "ai/cantrip_ai/model.py": "94c0d9da50220ec3b4daa3676dc673945b6912e8520395f4b2b02a615cdbd031",
    "ai/cantrip_ai/embed.py": "a5d1e1046da131f7c889f86f2406dae75bc71bbe2f1463e76c8ec5dbe2f1f083",
    "crates/cantrip-obs/src/observation.rs": "6393c4137ae73be54a79b499af50622a31b153b50b58a5f8a5b9b68085651ba3",
    "crates/cantrip-obs/src/encode.rs": "62551ffd1e71fa1726131f938fcfefd5131c3a43a129c189b5a12e12b8b4c7c2",
    "crates/cantrip-obs/src/factor.rs": "2db07617067fd27430e862eda89f49fcccd67eb55246c215f224cb4e39c3fbe8",
    "LICENSE": "6b0382b16279f26ff69014300541967a356a666eb0b91b422f6862f6b7dad17e",
}
UP = Path("upstream")
SRC = Path(__file__).resolve().parents[1]


def verify():
    for path, digest in HASHES.items():
        dest = UP / path
        if hashlib.sha256(dest.read_bytes()).hexdigest() != digest:
            raise ValueError(f"unexpected upstream file {path}")


def prepare():
    for path, digest in HASHES.items():
        dest = UP / path
        if dest.exists():
            continue
        with urllib.request.urlopen(
            f"https://raw.githubusercontent.com/cantrip-rs/cantrip-rs/{PIN}/{path}",
            timeout=45,
        ) as r:
            content = r.read()
        if hashlib.sha256(content).hexdigest() != digest:
            raise ValueError(f"upstream digest mismatch {path}")
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(content)
    verify()
    (UP / "crates/cantrip-obs/src/lib.rs").write_text(
        "pub mod encode;\npub mod factor;\nmod observation;\npub use observation::*;\n"
    )
    texts = {}
    for name in ["train", "focus", "red", "fresh", "shifted"]:
        texts.update(json.loads(Path(name + ".json").read_text())["cards"])
    for path, v in [("texts.json", texts), ("names.json", sorted(texts))]:
        dest = Path(path)
        if dest.exists() and json.loads(dest.read_text()) != v:
            raise ValueError(f"stale {path}, use a clean run directory")
        if not dest.exists():
            dest.write_text(json.dumps(v))


def compile_actor(release, actor_output="actor"):
    dirs = [release / "deps", *sorted((release / "build").glob("*/*/out"))]
    dirs = [d for d in dirs if d.is_dir()]
    search = [x for d in dirs for x in ("-L", f"dependency={d}")]

    def deps(*names):
        flags = []
        for name in names:
            files = [p for d in dirs for p in d.glob(f"lib{name}-*.rlib")]
            if not files:
                raise SystemExit(
                    f"Build release ai_duel first, missing {name} under {release}"
                )
            flags.extend(
                ["--extern", f"{name}={max(files,key=lambda p:p.stat().st_mtime_ns)}"]
            )
        return flags

    common = ["rustc", "--edition=2024", "-Copt-level=1", *search]
    lib = "libcantrip_obs.rlib"
    subprocess.run(
        [
            *common,
            "--crate-type=rlib",
            "--crate-name",
            "cantrip_obs",
            UP / "crates/cantrip-obs/src/lib.rs",
            *deps("serde"),
            "-o",
            lib,
        ],
        check=True,
    )
    subprocess.run(
        [
            *common,
            "--crate-name",
            "ai_duel",
            SRC / "cantrip_lab.rs",
            "--extern",
            f"cantrip_obs={lib}",
            *deps(
                "ironsmith",
                "ironsmith_core",
                "ironsmith_compiler_runtime",
                "serde_json",
            ),
            "-Ccodegen-units=16",
            "-Clto=off",
            "-o",
            actor_output,
        ],
        check=True,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-only", action="store_true")
    parser.add_argument(
        "--actor-output",
        type=Path,
        default=Path("actor"),
        help="choose a separate executable to preserve a reference actor",
    )
    parser.add_argument(
        "--release",
        type=Path,
        default=Path(
            os.getenv("CARGO_TARGET_DIR", SRC.parent.parent.parent.parent / "target")
        )
        / "release",
    )
    args = parser.parse_args()
    if args.verify_only:
        verify()
    else:
        prepare()
        compile_actor(args.release.resolve(), args.actor_output)

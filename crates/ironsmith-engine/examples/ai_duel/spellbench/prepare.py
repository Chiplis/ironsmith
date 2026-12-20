"""Stage an isolated native sparring lab. Requires Python 3.10+, git and tar."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import zipfile

from teachers import BOTS

ROOT = Path(__file__).resolve().parent
KERNEL = "3ba38e97c10cdd84b842cdabc8ac2609b7922f79"
ARCHIVE = "b674ea125a00698335fcd7ffbee89e206febd73ab9d01ab538f18ab4870948fa"
WEB = {
    "basilisk-3": "605b2e78701db20eb122b6eb8e0feaa3a8287ed4e42b072f474775a8e45f16dd",
    "basilisk-4": "9afbb26ba74bf1c4ec61e9fd215b75ee236c33faaad27bd39cb6f34f13ab3387",
}
BRIDGE = """
impl FastActorSessionV1 {
    pub fn ace_sample(&self, seed: u64) -> Option<Self> {
        self.kernel_search_redeterminized_clone_mode_v4(seed, V4SearchSampleMode::FutureChanceV3).ok()
    }
}
"""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def convert(archive, lab, bot):
    """Like web/engine/engine.js leanFiles, wrap trained tensors for inference only."""
    def read(name):
        return archive.read("Basilisk-Windows-x64/runtime/" + name)

    def write(name, data):
        if not isinstance(data, bytes):
            data = (json.dumps(data, sort_keys=True, separators=(",", ":")) + "\n").encode()
        path = lab / "weights" / bot / name
        path.parent.mkdir(exist_ok=True, parents=True)
        path.write_bytes(data)
        return {"path": str(path.resolve()), "sha256": digest(data)}

    filename = f"weights/{bot}.scorer.json"
    config = json.loads(read(filename))
    pin = config["source"].pop("checkpoint")
    raw = read(pin["path"])
    if digest(raw) != pin["sha256"]:
        raise ValueError(bot)
    # Only the template's layout and feature contract are used for inference.
    manifest = json.loads(read("weights/init-generated-b/initialization.json"))
    manifest["lineage_id"] = f"ace-inference-adapter-{bot}"
    manifest["target"]["card_db_hash"] = "0777a48028de38d7"
    manifest["producer"].update(source_git_clean=False, source_git_commit=KERNEL)
    data = bytearray()
    named = hashlib.sha256()
    for spec, param in zip(manifest["parameters"], json.loads(raw)["parameters"], strict=True):
        shape, values = param["shape"], param["values"]
        name = param["name"].encode()
        buf = struct.pack(f"<{len(values)}I", *values)
        if (spec["name"] != param["name"] or spec["shape"] != shape
                or spec["byte_offset"] != len(data) or spec["byte_count"] != len(buf)):
            raise ValueError(param["name"])
        if name == b"scorer.2.bias":
            manifest["optimizer_bootstrap"]["scorer_bias_anchor_bits"] = values[0]
        spec["sha256"] = digest(buf)
        data.extend(buf)
        named.update(struct.pack(">I", len(name)) + name + struct.pack(">I", len(shape)))
        named.update(struct.pack(f">{len(shape)+1}Q", *shape, len(values)))
        named.update(buf)
    if bot in WEB and digest(data[:193*64] + data[65537*64:]) != WEB[bot]:
        raise ValueError(f"{bot} disagrees with the web parameters")
    manifest["payload"].update(sha256=digest(data), model_parameter_sha256=named.hexdigest())
    config["source"]["play_import"] = write("import.json", {
        "schema": "mtg-kernel-fresh-initialization-source/v1",
        "parameters": write("parameters.f32le", bytes(data)),
        "initialization": write("initialization.json", manifest),
    })
    (lab / filename).write_text(json.dumps(config))


def weights(source, lab):
    if digest(source.read_bytes()) != ARCHIVE:
        raise ValueError("Expected the play-v1.2.1 Windows zip")
    with zipfile.ZipFile(source) as archive:
        for bot in BOTS:
            convert(archive, lab, bot)


def sources(lab):
    src = lab / "src"
    src.mkdir(exist_ok=True)
    for name in ["kernel.rs", "search.rs", "../cantrip/ace_value.rs",
                 "../cantrip/race.rs", "../cantrip/ace-value.json"]:
        out = "main.rs" if name == "kernel.rs" else Path(name).name
        (src / out).write_bytes((ROOT / name).read_bytes())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("lab", type=Path)
    args = parser.parse_args()
    args.lab.mkdir()
    weights(args.archive, args.lab)
    kernel = args.lab / "kernel"
    kernel.mkdir()
    with subprocess.Popen(["git", "-C", args.kernel, "archive", KERNEL],
                          stdout=subprocess.PIPE) as tree:
        subprocess.run(["tar", "-xf", "-", "-C", kernel], stdin=tree.stdout, check=True)
        if tree.wait():
            raise ValueError(KERNEL)
    with (kernel / "mtg-kernel/src/rl_session.rs").open("a") as session:
        session.write(BRIDGE)
    (args.lab / "Cargo.toml").write_text("""[package]
name = "ace-lab"
version = "0.1.0"
edition = "2021"
[dependencies]
mtg-kernel = { path = "kernel/mtg-kernel" }
serde_json = "1"
[profile.release]
opt-level = 2
codegen-units = 64
[workspace]
""")
    sources(args.lab)


if __name__ == "__main__":
    main()

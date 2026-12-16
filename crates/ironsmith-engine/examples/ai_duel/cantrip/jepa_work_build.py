"""Build an isolated, metered research actor from the archived engine and duel sources."""

from pathlib import Path
import subprocess, json, hashlib, os, shutil, sys

REV = "aaf9be25de71e64df6f583b0f07694ae97ed0961"
PRIORITY = {
    "priority_mana.rs": "11cb743c3f3f3f5117a2b323fc5fad9d16be7a34c6677e2582c5e360d6593540",
    "mod.rs": "2ee0db6553553975bd21fe4d20bff08b0fa0e7aa96f940c6499f9090fe7ddaf2",
}
HERE = Path(__file__).resolve().parent


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def compile_cmd(
    root, fp="ironsmith-engine/a49fb23dc455e83a/fingerprint/lib-ironsmith.json"
):
    base = root / "target/release/build"
    cfg = json.loads((base / fp).read_text())
    dirs = [p for p in sorted(base.glob("*/*/out")) if p.is_dir()]
    search = [e for p in dirs for e in ("-L", f"dependency={p}")]
    deps = {}
    for _, name, _, key in cfg["deps"]:
        libname = "ironsmith" if name == "engine" else name
        for d in dirs:
            flag = d.parent / "fingerprint" / ("lib-" + libname)
            if (
                flag.is_file()
                and flag.read_text().strip() == key.to_bytes(8, "little").hex()
            ):
                ext = "dylib" if name == "ironsmith_engine_macros" else "rlib"
                path = d / f"lib{libname}-{d.parent.name}.{ext}"
                if path.is_file():
                    deps[name] = path
                    break
        else:
            raise FileNotFoundError(name)
    features = [
        e
        for feature in json.loads(cfg["features"])
        for e in ("--cfg", f'feature="{feature}"')
    ]
    return (
        [
            "rustc",
            "--edition=2024",
            "-Copt-level=1",
            "-Cdebuginfo=0",
            "-Clto=off",
            *search,
        ],
        features,
        deps,
    )


def external(deps):
    return [e for name, p in deps.items() for e in ("--extern", f"{name}={p}")]


def inject(s, signature, guard):
    if s.count(signature) != 1:
        raise ValueError(signature)
    i = s.index("{", s.index(signature)) + 1
    return s[:i] + "\n    " + guard + s[i:]


def engine(root, a, work, crate, lib):
    common, features, deps = compile_cmd(root)
    work.mkdir(parents=True, exist_ok=True)
    data = subprocess.check_output(
        [
            "git",
            "-C",
            root,
            "archive",
            "--format=tar",
            REV,
            "crates/ironsmith-engine/src",
        ]
    )
    subprocess.run(["tar", "-xf", "-", "-C", work], input=data, check=True)
    for name, sha in PRIORITY.items():
        p = a / "v39" / name
        if digest(p) != sha:
            raise ValueError(name)
        shutil.copyfile(p, crate / "src/game_loop" / name)
    mana = crate / "src/mana_payment"
    shutil.copyfile(HERE / "forecast_work.rs", mana / "forecast_work.rs")
    with (mana / "mod.rs").open("a") as f:
        f.write("\npub mod forecast_work;\n")
    p = mana / "planner.rs"
    body = inject(
        p.read_text(),
        "fn plan_internal(",
        "if super::forecast_work::exceeded() { return Err(ManaPaymentFailure::SearchLimitReached); }",
    )
    p.write_text(
        inject(
            body,
            "pub(super) fn prepare_owned_activation(",
            "if !super::forecast_work::charge() { return None; }",
        )
    )
    print("engine", REV, {k: v.name for k, v in deps.items()}, flush=True)
    subprocess.run(
        [
            *common,
            "--crate-name",
            "ironsmith",
            "--crate-type",
            "rlib",
            "-Ccodegen-units=64",
            "-Cmetadata=ironwork96",
            *features,
            *external(deps),
            crate / "src/lib.rs",
            "-o",
            lib,
        ],
        env=dict(os.environ, CARGO_MANIFEST_DIR=str(crate)),
        check=True,
    )
    print("engine complete", digest(lib), flush=True)


def measured_actor(body):
    def replace_once(s, old, new):
        if s.count(old) != 1:
            raise ValueError(old)
        return s.replace(old, new)

    body = replace_once(
        body,
        '        let index = |n: usize| req[n].as_u64().ok_or("missing argument");',
        """        let (req, budget) = if req[0] == "measure" {
            // Only independent, disposable comparisons are permitted. Never
            // put a work limit on a real prompt, a branch or a paused path.
            let Some(limit) = req[1].as_u64().and_then(|n| usize::try_from(n).ok()) else {
                print_json(&json!({"error":"invalid activation limit"}))?;
                continue;
            };
            if pending.is_some() || !matches!(req[2][0].as_str(),
                Some("forecast" | "conditioned" | "lines" | "opposed" |
                     "reserve" | "relay" | "endings" | "paths" | "formation" | "beam")) {
                print_json(&json!({"error":"independent simulation required"}))?;
                continue;
            }
            (req[2].clone(), Some(limit))
        } else { (req, None) };
        let index = |n: usize| req[n].as_u64().ok_or("missing argument");""",
    )
    body = replace_once(
        body,
        "        let answer = (|| -> Result<Value, String> {",
        """        let mut execute = || {
        let answer = (|| -> Result<Value, String> {""",
    )
    return replace_once(
        body,
        "        print_json(&answer)?",
        """        answer
        };
        let answer = if let Some(limit) = budget {
            let (activations, result) = ironsmith::mana_payment::forecast_work::measured(limit, execute);
            let exhausted = result.is_none();
            let reply = result.unwrap_or_else(|| json!({"error":"mana forecast work limit"}));
            json!({"activations":activations, "exhausted":exhausted, "reply":reply})
        } else { execute() };
        print_json(&answer)?""",
    )


def actor(root, a, work, crate, lib):
    if not lib.is_file():
        raise FileNotFoundError(lib)
    linked = {"ironsmith": lib}
    for name, stamp in [
        ("ironsmith-runtime-catalog", "5b33a4089d8ef850"),
        ("ironsmith-text", "3b38da9b8f90dbda"),
        ("ironsmith-compiler-runtime", "5758f68d7b9403fe"),
    ]:
        dep = name.replace("-", "_")
        out = work / f"lib{dep}_work.rlib"
        common, features, deps = compile_cmd(
            root, f"{name}/{stamp}/fingerprint/lib-{dep}.json"
        )
        if name == "ironsmith-text":
            if "engine" not in deps:
                raise ValueError("missing engine alias")
            deps["engine"] = lib
        else:
            for k in linked:
                if k not in deps:
                    raise ValueError(k)
            deps.update(linked)
        if "--reuse-libraries" in sys.argv and name != "ironsmith-runtime-catalog":
            expected = {
                "ironsmith-text": "55fa44778c127daeb82afc980b87f26d51617ff7c8c79e989eee7c1d404d6326",
                "ironsmith-compiler-runtime": "9357c525f0521bdba6a5bdd89cbd33ef3a44172a582245b5db22ef5f8c817984",
            }
            if digest(out) != expected[name]:
                raise ValueError(name)
            linked[dep] = out
            continue
        if name == "ironsmith-runtime-catalog" and "--reuse-libraries" in sys.argv:
            if (
                digest(lib)
                != "beda5cbcae8b4a426a451b329641a3cb037a38f15b7d2b17b9b80c11301a6d8c"
                or digest(out)
                != "163e8c7d2590f67018e4d5b326130553054ab9d315c22662358433349c76c561"
            ):
                raise ValueError("unexpected engine or catalog build")
            linked[dep] = out
            continue
        data = subprocess.check_output(
            [
                "git",
                "-C",
                root,
                "archive",
                "--format=tar",
                REV,
                "crates/" + name + "/src",
            ]
        )
        subprocess.run(["tar", "-xf", "-", "-C", work], input=data, check=True)
        print("linking", dep, flush=True)
        subprocess.run(
            [
                *common,
                "--crate-name",
                dep,
                "--crate-type",
                "rlib",
                "-Ccodegen-units=16",
                "-Cmetadata=ironwork96",
                *features,
                *external(deps),
                work / "crates" / name / "src/lib.rs",
                "-o",
                out,
            ],
            env=dict(
                os.environ,
                CARGO_MANIFEST_DIR=str(work / "crates" / name),
                CARGO_PKG_VERSION="1.0.0",
            ),
            check=True,
        )
        linked[dep] = out
    print("building disposable actor", flush=True)
    archived = a / "extend-build/ironsmith-engine/examples/ai_duel"
    live = crate / "examples/ai_duel"
    for p in archived.rglob("*.rs"):
        dest = live / p.relative_to(archived)
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(p, dest)
    for path in [
        root / "crates/ironsmith-card-source/data/dungeons.json",
        *sorted((root / "crates/ironsmith-duel-ai").glob("duel-*.json")),
        root / "crates/ironsmith-duel-ai/guide-long.bin",
    ]:
        dest = work / path.relative_to(root)
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, dest)
    lab = live / "cantrip_lab.rs"
    lab.write_text(measured_actor(lab.read_text()))
    common, _, deps = compile_cmd(root)
    opts = {k: deps[k] for k in ("ironsmith_core", "serde_json")}
    opts.update(cantrip_obs=Path.cwd() / "libcantrip_obs.rlib", **linked)
    # --extern alone does not resolve transitive dependencies. rustc expects
    # lib<crate>-<suffix>.rlib when walking the dependency search path.
    alias = work / "deps"
    alias.mkdir(exist_ok=True)
    for name, p in linked.items():
        dst = alias / f"lib{name}-ironwork96.rlib"
        if not dst.exists():
            dst.symlink_to(p)
        if not dst.samefile(p):
            raise ValueError(dst)
    common += ["-L", f"dependency={alias}"]
    binary = a / "actor-work"
    subprocess.run(
        [
            *common,
            "--crate-name",
            "ai_duel",
            "-Ccodegen-units=16",
            *external(opts),
            lab,
            "-o",
            binary,
        ],
        env=dict(os.environ, CARGO_MANIFEST_DIR=str(crate), CARGO_PKG_VERSION="1.0.0"),
        check=True,
    )
    print("actor complete", digest(binary), flush=True)


if __name__ == "__main__":
    root, a = map(lambda s: Path(s).resolve(), sys.argv[1:3])
    work = a / "work-build-96"
    crate = work / "crates/ironsmith-engine"
    lib = work / "libironsmith_work.rlib"
    if sys.argv[3] == "engine":
        engine(root, a, work, crate, lib)
    elif sys.argv[3] == "actor":
        actor(root, a, work, crate, lib)
    else:
        raise ValueError(sys.argv[3])

"""Opt-in four-turn opponent prior and replay checks for full games."""

import torch
from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_player import Memory, Prior
from jepa_hand_sampler import Rates, STEPS
from jepa_race import assets

CODE = (
    "jepa_hand_game.py",
    "jepa_hand_player.py",
    "jepa_hand_sampler.py",
    "jepa_hand_context.py",
    "jepa_distance.py",
    "jepa_frontier.py",
)
FILES = {
    "history": "history.pt",
    "history_fit": "settings.json",
    "history_report": "result.json",
}


def matched(cfg):
    check(
        cfg["profile"] == "resources"
        and cfg["value"] == "both"
        and cfg.get("watch")
        and cfg.get("segments")
        and cfg.get("condition")
        and not any(
            cfg.get(k)
            for k in (
                "legacy",
                "archive_guide",
                "formation",
                "width",
                "posterior",
                "windows",
                "intent",
                "develop",
                "endings",
                "gate",
                "horizon",
                "transformer",
                "impact",
                "contrast",
            )
        ),
        "expected the segmented resources control",
    )


def files(root):
    return {
        k + "_sha256": digest(root / "hand-refit" / v) for k, v in FILES.items()
    } | {"texts_sha256": digest("texts.json")}


def prior(root, cfg):
    matched(cfg)
    info = files(root)
    if "history_sha256" in cfg:
        check(all(cfg.get(k) == v for k, v in info.items()), "changed hand model")
    folder = root / "hand-refit"
    r = load(folder / "result.json")
    check(
        r["settings"] == info["history_fit_sha256"]
        and r["weights"] == info["history_sha256"],
        "hand checkpoint mismatch",
    )
    saved = torch.load(folder / "history.pt", map_location="cpu", weights_only=True)
    check(
        saved["model"] == "history"
        and saved["schema"] == 1
        and saved["steps"] == STEPS
        and saved["plan"] == r["settings"]
        and saved["assets"] == assets(),
        "different seat sampler",
    )
    net = Rates(saved["width"])
    net.load_state_dict(saved["parameters"])
    return Prior(net.eval().requires_grad_(False))


def compare(settings):
    a, b = (s["cfg"] for s in settings)
    matched(a)
    matched(b)
    check(
        a.pop("hand_history", None) is True
        and "hand_history" not in b
        and set(CODE) <= a["code_sha256"].keys(),
        "missing history control",
    )
    for key in (*FILES, "texts"):
        check(bool(a.pop(key + "_sha256", None)), "unfrozen history asset")
    for cfg in (a, b):
        for k in (
            "transformer",
            "impact",
            "contrast",
            "develop",
            "windows",
            "intent",
            "endings",
        ):
            check(not cfg.pop(k, None), "unexpected additional treatment")
        check(cfg.pop("card_mode", "paired") == "paired", "extra model")
        cfg.pop("code_sha256")
    check(settings[0] == settings[1], "different game or search")
    return ["four-turn hand prior", "uniform"]


class Replay:
    def __init__(self, data, model):
        self.memory = Memory(data["seat"])
        self.model = model
        self.expected = {p["index"]: p for p in data["probes"]}
        check(len(self.expected) == len(data["probes"]), "duplicate hand probe")
        check(all("hand_history" in p for p in data["probes"]), "missing prior")

    def check(self, i, row):
        if row["actor"] == self.memory.seat:
            self.memory.observe(row)
        if i in self.expected:
            p = self.expected.pop(i)
            actual = self.model.predict(self.memory, row)
            stored = p["hand_history"]
            check(
                stored["frames"] == actual["frames"]
                and p["observation"] == actual["frames"][-1]
                and stored["mode"] == actual["mode"]
                and stored["weights"].keys() == actual["weights"].keys()
                and all(
                    abs(stored["weights"][k] - v) < 0.0001
                    for k, v in actual["weights"].items()
                ),
                "changed live hand forecast",
            )

    def finish(self):
        check(not self.expected, "unreached hand forecast")

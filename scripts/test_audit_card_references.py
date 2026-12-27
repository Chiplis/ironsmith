"""Exercise checks on small lowered programs, including a pre-fix Saga shape."""

from collections import Counter
import unittest
from audit_card_references import analyze


def fx(kind, **fields):
    return {"kind": kind + "Effect", "payload": fields}


def tag(key):
    return fx("Tagged", tag=key, effect=fx("DealDamage", target={"Target": "Creature"}))


def ref(key):
    return {"Tagged": key}


def program(*body):
    return {
        "def": {"spell_effect": {"segments": [{"default_effects": list(body)}]}},
        "bound": ["damaged_0", "other_1"],
        "keys": [],
    }


def issues(base, variant=None):
    variants = (
        []
        if variant is None
        else [{"from": "that creature", "to": "it", "result": variant}]
    )
    row = {
        "base": base,
        "variants": variants,
        "text": "At the beginning of the next combat this turn, gain control of that creature until end of turn. Untap it. It gains haste until end of turn.",
    }
    return {x[1] for x in analyze(row, Counter())}


class Checks(unittest.TestCase):
    def test_reference(self):
        use = fx("Tap", target=ref("damaged_0"))
        self.assertIn("no local producer", issues(program(use)))
        self.assertIn("read before write", issues(program(use, tag("damaged_0"))))
        self.assertIn(
            "overwritten", issues(program(tag("damaged_0"), tag("damaged_0"), use))
        )
        self.assertIn(
            "same fighter",
            issues(program(fx("Fight", creature1="Source", creature2="Source"))),
        )
        self.assertIn("unbound", issues(program(fx("Untap", target=ref("absent")))))

    def test_differential(self):
        def version(key, target):
            return program(tag(key), fx("Untap", target=target))

        original = version("damaged_0", ref("damaged_0"))
        self.assertFalse(issues(original, version("other_1", ref("other_1"))))
        self.assertIn(
            "binding changed", issues(original, version("damaged_0", "Source"))
        )

    def test_swapped_operands(self):
        def fight(a, b):
            return program(tag("damaged_0"), fx("Fight", creature1=a, creature2=b))

        self.assertIn(
            "binding changed",
            issues(
                fight("Source", ref("damaged_0")), fight(ref("damaged_0"), "Source")
            ),
        )

    def test_target_survives_conditional_refresh(self):
        write = tag("damaged_0")
        self.assertFalse(
            issues(
                program(
                    write,
                    fx("Conditional", if_true=[write]),
                    fx("Tap", target=ref("damaged_0")),
                )
            )
        )

    def test_no_leak_from_branches_or_player_loops(self):
        use = fx("Tap", target=ref("damaged_0"))
        for kind, field, label in [
            ("Conditional", "if_true", "condition"),
            ("ForPlayers", "effects", "players"),
            ("ScheduleDelayedTrigger", "effects", "delay"),
        ]:
            wrapped = fx(kind, **{field: [tag("damaged_0")]})
            self.assertIn("escaped " + label, issues(program(wrapped, use)))
            self.assertFalse(
                issues(program(fx(kind, **{field: [tag("damaged_0"), use]})))
            )

    def test_returned_object(self):
        move = fx("MoveToZone", target=ref("exiled"), zone="Battlefield")
        grant = fx("ApplyContinuous", target_spec=ref("exiled"))

        def check(*effects):
            base = program(*effects)
            base["bound"].append("exiled")
            row = {
                "base": base,
                "variants": [],
                "text": "Return it to the battlefield at the beginning of your next upkeep. It gains haste.",
            }
            return {x[1] for x in analyze(row, Counter())}

        self.assertIn(
            "return continuation outside delay",
            check(fx("ScheduleDelayedTrigger", effects=[move]), grant),
        )
        self.assertIn(
            "return continuation outside delay",
            check(fx("If", then=[fx("ScheduleDelayedTrigger", effects=[move])]), grant),
        )
        self.assertFalse(check(fx("ScheduleDelayedTrigger", effects=[move, grant])))

    def test_wrath_of_khan(self):
        target = ref("damaged_0")
        untap = fx("Untap", target=target)
        control = fx("ApplyContinuous", target_spec=target)
        source = {
            "SurfaceHinted": {
                "spec": "Source",
                "hints": [{"SourceReference": {"ThisPermanentType": "that creature"}}],
            }
        }

        def saga(*effects):
            return program(tag("damaged_0"), *effects)

        def delay(*effects):
            return fx("ScheduleDelayedTrigger", effects=list(effects))

        old = issues(saga(delay(fx("ApplyContinuous", target_spec=source)), untap))
        self.assertIn("source fallback", old)
        self.assertIn("control continuation outside delay", old)
        self.assertIn("shared object after delay", issues(saga(delay(control), untap)))
        self.assertFalse(issues(saga(delay(control, untap))))


if __name__ == "__main__":
    unittest.main()

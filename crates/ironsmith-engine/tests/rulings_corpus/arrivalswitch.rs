//! Face changes and zone changes use different events and object identities.
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect,
    EffectContext, EffectExecutor, StackEntry, StaticAbility, Step, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::BooleanContext,
    effects::{CreateTokenCopyEffect, MeldEffect, MoveToZoneEffect, TurnFaceUpEffect},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn named(route: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn linked(
    g: &mut GameState,
    route: &str,
    names: [&str; 2],
    p: PlayerId,
    z: Zone,
    back: bool,
) -> ObjectId {
    let d = subject(&json!({"route":route,"faces":names}));
    for f in &d {
        g.register_linked_face_definition(f);
    }
    g.create_object_from_definition(&d[usize::from(back)], p, z)
}
fn delver(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    linked(
        g,
        "delver-of-secrets-insectile-aberration",
        ["Delver of Secrets", "Insectile Aberration"],
        p,
        z,
        false,
    )
}
fn new(c: &Case, z: Zone) -> (GameState, ObjectId) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let x = g.create_object_from_definition(&c.def, A, z);
    (g, x)
}
fn face(g: &GameState, s: ObjectId, n: &str) {
    assert_eq!(g.current_name(s).as_deref(), Some(n));
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, count: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), count);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn triggers(g: &mut GameState, s: ObjectId, count: usize) {
    let q = pending(g);
    stack(g, q, s, count);
}
fn step(g: &mut GameState, s: Step, n: usize) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    for _ in 0..n {
        resolve(g);
    }
}
fn program(g: &GameState, s: ObjectId, triggered: bool) -> StackEntry {
    let (i, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(t) if triggered => Some((i, t.effects)),
            AbilityKind::Activated(a) if !triggered => Some((i, a.effects)),
            _ => None,
        })
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
}
fn up(g: &mut GameState, x: ObjectId) {
    assert!(g.is_face_down(x));
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::new(TurnFaceUpEffect {
            target: ChooseSpec::SpecificObject(x),
        })],
    ));
    resolve(g);
    assert!(!g.is_face_down(x));
}
fn leave(g: &mut GameState, s: ObjectId) {
    g.move_object_by_effect(s, GY).unwrap();
    ironsmith::game_loop::drain_pending_trigger_events_with_dm(
        g,
        &mut TriggerQueue::new(),
        &mut Optional(true),
    )
    .unwrap();
}
fn blink(c: &Case) {
    for back in [false, true] {
        let permanent = matches!(c.id, 19042 | 69264);
        let (mut g, s) = new(
            c,
            if permanent || c.id == 244 {
                BF
            } else {
                Zone::Stack
            },
        );
        let x = delver(&mut g, if c.id == 19042 { B } else { A }, BF);
        if back {
            assert!(g.transform_permanent(x).unwrap());
        }
        let key = g.object(x).unwrap().stable_id;
        let e = if permanent || c.id == 244 {
            program(&g, s, permanent)
        } else {
            StackEntry::new(s, A)
        };
        g.push_to_stack(e.with_targets(vec![Target::Object(x)]).with_x(1));
        resolve(&mut g);
        assert!(!g.battlefield.contains(&x));
        if c.id != 21408 {
            let ex = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
            if permanent {
                leave(&mut g, s);
            } else {
                step(&mut g, Step::End, 1);
            }
        }
        let y = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&y));
        face(&g, y, "Delver of Secrets");
        if c.id == 39486 {
            assert_eq!(g.counter_count(y, PLUS), 1);
        }
    }
}
fn changes(c: &Case) {
    for back in [false, true] {
        let (mut g, s) = new(c, BF);
        let x = match c.id {
            14503 if back => linked(
                &mut g,
                "westvale-abbey-ormendahl-profane-prince",
                ["Westvale Abbey", "Ormendahl, Profane Prince"],
                A,
                BF,
                false,
            ),
            14503 => linked(
                &mut g,
                "thraben-gargoyle-stonewing-antagonizer",
                ["Thraben Gargoyle", "Stonewing Antagonizer"],
                A,
                BF,
                false,
            ),
            45780 | 45781 if back => linked(
                &mut g,
                "elesh-norn-the-argent-etchings",
                ["Elesh Norn", "The Argent Etchings"],
                A,
                BF,
                true,
            ),
            45780 | 45781 => linked(
                &mut g,
                "aetherblade-agent-gitaxian-mindstinger",
                ["Aetherblade Agent", "Gitaxian Mindstinger"],
                A,
                BF,
                false,
            ),
            // Insectile Aberration is a Human Insect. Use the same
            // non-Human back face for both the transform and entry paths.
            14502 => linked(
                &mut g,
                "thraben-gargoyle-stonewing-antagonizer",
                ["Thraben Gargoyle", "Stonewing Antagonizer"],
                A,
                if back { Zone::Exile } else { BF },
                false,
            ),
            _ => delver(&mut g, A, BF),
        };
        if c.id == 14502 && back {
            let key = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![Effect::new(
                    MoveToZoneEffect::new(ChooseSpec::SpecificObject(x), BF, false).transformed(),
                )],
            ));
            resolve(&mut g);
            let y = g.find_object_by_stable_id(key).unwrap();
            face(&g, y, "Stonewing Antagonizer");
            assert!(g.battlefield.contains(&y));
            triggers(&mut g, s, 0);
            continue;
        }
        if matches!(c.id, 13430 | 45780) {
            let d = if c.id == 45780 {
                named("phyrexian-revoker", "Phyrexian Revoker")
            } else {
                named("runeclaw-bear", "Runeclaw Bear")
            };
            let y = g.create_object_from_definition(&d, A, BF);
            assert!(g.set_face_down(y));
            triggers(&mut g, s, 0);
            up(&mut g, y);
            triggers(&mut g, s, 0);
        }
        if back && matches!(c.id, 13430 | 13431) {
            assert!(g.transform_permanent(x).unwrap());
            let _ = pending(&mut g);
        }
        transform(&mut g, x);
        triggers(&mut g, s, 1);
        if matches!(c.id, 45780 | 45781) {
            resolve(&mut g);
            assert_eq!(g.counter_count(x, PLUS), 1);
        }
    }
}
fn combat(c: &Case) {
    let (mut g, x) = new(c, BF);
    assert!(g.set_face_down(x));
    let b = g.create_object_from_definition(&named("runeclaw-bear", "Runeclaw Bear"), B, BF);
    let mut state = CombatState::default();
    state.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    let blocked = matches!(c.id, 21906 | 44242);
    if blocked {
        state.blockers.insert(x, vec![b]);
    }
    g.combat = Some(state);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(if blocked {
        Step::DeclareBlockers
    } else {
        Step::DeclareAttackers
    });
    let legal = |g: &GameState| ironsmith::can_block(g.object(x).unwrap(), g.object(b).unwrap(), g);
    if c.id == 43363 {
        assert!(legal(&g));
    }
    up(&mut g, x);
    apply_state_based_actions_with(&mut g, &mut First).unwrap();
    let state = g.combat.as_ref().unwrap();
    assert!(state.attackers.iter().any(|a| a.creature == x));
    if blocked {
        assert_eq!(state.blockers.get(&x), Some(&vec![b]));
    }
    if c.id == 43363 {
        assert!(!legal(&g));
    }
}
fn cathar(c: &Case) {
    for early in [true, false] {
        let (mut g, s) = new(c, Zone::Hand);
        g.set_daytime(true);
        let x = g.create_object_from_definition(&named("runeclaw-bear", "Runeclaw Bear"), B, BF);
        let key = g.object(x).unwrap().stable_id;
        let s = g.move_object_by_effect(s, BF).unwrap();
        triggers(&mut g, s, 1);
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
        if c.id == 8887 && early {
            g.move_object_by_effect(s, GY).unwrap();
            resolve(&mut g);
            assert!(g.battlefield.contains(&x));
            continue;
        }
        if early {
            g.set_daytime(false);
        }
        resolve(&mut g);
        if !early {
            g.set_daytime(false);
        }
        face(&g, s, "Moonrage Brute");
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        leave(&mut g, s);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
}
fn reveals(c: &Case) {
    for first in [true, false] {
        let (mut g, s) = new(c, if c.id == 15945 && first { GY } else { BF });
        let x = match c.id {
            32126 | 40190 | 31411 => s,
            47897 => g.create_object_from_definition(&named("hooded-hydra", "Hooded Hydra"), A, BF),
            47895 => g.create_object_from_definition(
                &named("pyrotechnic-performer", "Pyrotechnic Performer"),
                A,
                BF,
            ),
            49117 | 55775 if first => {
                g.create_object_from_definition(&named("sol-ring", "Sol Ring"), A, BF)
            }
            _ => creature(&mut g, "Witness", 4, 4),
        };
        let other = if c.id == 47895 {
            g.create_object_from_definition(&named("pine-walker", "Pine Walker"), A, BF)
        } else {
            creature(&mut g, "Other", 2, 3)
        };
        assert!(g.set_face_down(x));
        g.tap(x);
        up(&mut g, x);
        match c.id {
            31411 | 47897 => {
                assert_eq!(g.counter_count(x, PLUS), 5);
                assert!(pending(&mut g).entries.is_empty());
            }
            47895 => {
                let q = pending(&mut g);
                for id in [x, other] {
                    assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 2);
                }
            }
            49117 | 55775 => {
                assert_eq!(g.current_is_creature(x), !first);
                triggers(&mut g, s, usize::from(!first));
                if !first {
                    resolve(&mut g);
                }
                if c.id == 49117 {
                    assert_eq!(g.is_tapped(x), first);
                } else {
                    assert_eq!(g.counter_count(x, PLUS), if first { 0 } else { 2 });
                }
            }
            63708 => {
                triggers(&mut g, s, 1);
                let (dead, live) = if first { (x, s) } else { (s, x) };
                g.move_object_by_effect(dead, GY).unwrap();
                resolve(&mut g);
                assert_eq!(g.counter_count(live, PLUS), 1);
            }
            51026 => {
                triggers(&mut g, s, 1);
                if first {
                    g.add_counters(x, PLUS, 2).unwrap();
                }
                g.move_object_by_effect(x, GY).unwrap();
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().life, if first { 14 } else { 16 });
                assert_eq!(g.player(A).unwrap().life, 20);
            }
            15945 => triggers(&mut g, s, usize::from(first)),
            32126 => {
                triggers(&mut g, s, 1);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(other)]);
                resolve_stack_entry_with(&mut g, &mut Optional(first))
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.battlefield.contains(&other), !first);
            }
            40190 => {
                triggers(&mut g, s, 1);
                resolve(&mut g);
                assert_eq!(g.counter_count(s, CounterType::Time), 2);
                assert!(g.set_face_down(s));
                if first {
                    up(&mut g, s);
                    triggers(&mut g, s, 1);
                    resolve(&mut g);
                    assert_eq!(g.counter_count(s, CounterType::Time), 4);
                }
                step(&mut g, Step::Upkeep, if first { 2 } else { 1 });
                assert_eq!(
                    g.counter_count(s, CounterType::Time),
                    if first { 2 } else { 1 }
                );
            }
            _ => unreachable!(),
        }
    }
}
struct Optional(bool);
impl DecisionMaker for Optional {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0
    }
}
fn invalid(c: &Case) {
    for change in [true, false] {
        let (mut g, s) = new(c, BF);
        let x = g.create_object_from_definition(&named("pine-walker", "Pine Walker"), A, BF);
        assert!(g.set_face_down(x));
        if c.id == 45793 {
            let e = program(&g, s, false).with_targets(vec![Target::Object(x)]);
            g.move_object_by_effect(s, GY).unwrap();
            g.push_to_stack(e);
        } else {
            g.move_object_by_effect(s, GY).unwrap();
            triggers(&mut g, s, 1);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
        }
        if change {
            up(&mut g, x);
        }
        resolve(&mut g);
        assert_eq!(g.battlefield.contains(&x), change);
    }
}
fn distinction(c: &Case) {
    let (mut g, s) = new(c, BF);
    let m = linked(
        &mut g,
        "bala-ged-recovery-bala-ged-sanctuary",
        ["Bala Ged Recovery", "Bala Ged Sanctuary"],
        A,
        BF,
        true,
    );
    face(&g, m, "Bala Ged Sanctuary");
    let a = named("mishra-claimed-by-gix", "Mishra, Claimed by Gix");
    let b = named("phyrexian-dragon-engine", "Phyrexian Dragon Engine");
    let r = named("mishra-lost-to-phyrexia", "Mishra, Lost to Phyrexia");
    for d in [&a, &b, &r] {
        g.register_linked_face_definition(d);
    }
    let y = g.create_object_from_definition(&a, A, BF);
    g.create_object_from_definition(&b, A, BF);
    let merged = MeldEffect::new(r.card.name.as_str())
        .execute(&mut g, &mut EffectContext::new_default(y, A))
        .unwrap()
        .first_output_object()
        .unwrap();
    face(&g, merged, "Mishra, Lost to Phyrexia");
    let _ = g.take_pending_trigger_events();
    let x = delver(&mut g, A, BF);
    for back in [false, true] {
        let mut h = g.clone();
        if back {
            assert!(h.transform_permanent(x).unwrap());
        }
        let classifications = [m, merged, x].map(|id| h.is_transformed_permanent(id));
        if c.id == 44033 {
            assert_eq!(
                h.current_power(s),
                Some(i32::from(back)),
                "modal, meld, transform {classifications:?}"
            );
        } else {
            h.move_object_by_effect(s, GY).unwrap();
            triggers(&mut h, s, usize::from(back));
        }
        assert_eq!(classifications, [false, false, back]);
    }
}
fn squire(c: &Case) {
    let (mut g, s) = new(c, BF);
    let x = if c.id == 7335 {
        s
    } else {
        let x = linked(
            &mut g,
            "bloodsworn-squire-bloodsworn-knight",
            ["Bloodsworn Squire", "Bloodsworn Knight"],
            A,
            BF,
            false,
        );
        assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
        x
    };
    for _ in 0..4 {
        g.create_object_from_definition(&named("runeclaw-bear", "Runeclaw Bear"), A, GY);
    }
    let e = program(&g, x, false);
    g.push_to_stack(e);
    resolve(&mut g);
    assert!(g.is_tapped(x));
    assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
    face(
        &g,
        x,
        if c.id == 7335 {
            "Bloodsworn Knight"
        } else {
            "Bloodsworn Squire"
        },
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "blink" => blink(c),
        "cathar" => cathar(c),
        "squire" => squire(c),
        "distinguish" => distinction(c),
        "attacking" => combat(c),
        "transformation" => changes(c),
        "trigger" | "threshold" => reveals(c),
        "illegal" => invalid(c),
        "upkeep" => {
            for p in [A, B] {
                let (mut g, s) = new(c, BF);
                let x = creature(&mut g, "Departing", 2, 2);
                g.turn.active_player = if p == A { B } else { A };
                g.move_object_by_effect(x, Zone::Hand).unwrap();
                triggers(&mut g, s, 1);
                resolve(&mut g);
                face(&g, s, "Aang, at the Crossroads");
                g.turn.active_player = p;
                g.turn.turn_number += 1;
                step(&mut g, Step::Upkeep, 1);
                face(&g, s, "Aang, Destined Savior");
            }
        }
        "aura" => {
            let (mut g, s) = new(c, BF);
            let key = g.object(s).unwrap().stable_id;
            assert!(g.transform_permanent(s).unwrap());
            face(&g, s, c.faces[1].card.name.as_str());
            assert!(g.object(s).unwrap().attached_to.is_none());
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            let y = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(y).unwrap().zone, GY);
            face(&g, y, c.def.card.name.as_str());
        }
        "moonmist" => {
            let (mut g, s) = new(c, Zone::Stack);
            let x = delver(&mut g, A, BF);
            let y = linked(
                &mut g,
                "thraben-gargoyle-stonewing-antagonizer",
                ["Thraben Gargoyle", "Stonewing Antagonizer"],
                B,
                BF,
                false,
            );
            g.push_to_stack(StackEntry::new(s, A));
            resolve(&mut g);
            face(&g, x, "Insectile Aberration");
            face(&g, y, "Thraben Gargoyle");
        }
        "copy" => {
            let (mut g, s) = new(c, BF);
            g.create_object_from_definition(&named("sol-ring", "Sol Ring"), B, BF);
            transform(&mut g, s);
            face(&g, s, "Werewolf Ransacker");
            triggers(&mut g, s, 1);
            let y = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(s))
                .execute(&mut g, &mut EffectContext::new_default(s, A))
                .unwrap()
                .first_output_object()
                .unwrap();
            face(&g, y, "Werewolf Ransacker");
            triggers(&mut g, y, 0);
        }
        "loyal" => {
            let (mut g, s) = new(c, BF);
            let key = g.object(s).unwrap().stable_id;
            let witness = g.create_object_from_definition(
                &named("cult-of-the-waxing-moon", "Cult of the Waxing Moon"),
                A,
                BF,
            );
            g.move_object_by_effect(s, GY).unwrap();
            triggers(&mut g, s, 1);
            resolve(&mut g);
            step(&mut g, Step::End, 1);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&y));
            face(&g, y, "Unhallowed Cathar");
            assert_eq!(g.transform_count(y), 0);
            triggers(&mut g, witness, 0);
        }
        "whelp" => {
            let (mut g, s) = new(c, BF);
            let x = delver(&mut g, A, BF);
            assert!(g.transform_permanent(x).unwrap());
            g.create_object_from_definition(
                &named("runeclaw-bear", "Runeclaw Bear"),
                A,
                Zone::Library,
            );
            g.mark_damage(x, 5);
            g.mark_damage(s, 5);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&s));
            triggers(&mut g, s, 1);
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        "damage" if c.id == 57266 => {
            let (mut g, _) = new(c, BF);
            let x = creature(&mut g, "Scout", 2, 2);
            assert!(g.set_face_down(x));
            g.mark_damage(x, 2);
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert_eq!(g.current_toughness(x), Some(3));
            up(&mut g, x);
            assert_eq!(g.current_toughness(x), Some(2));
            apply_state_based_actions_with(&mut g, &mut First).unwrap();
            assert!(!g.battlefield.contains(&x));
        }
        "damage" => {
            let (mut g, s) = new(c, Zone::Stack);
            let x = g.create_object_from_definition(&named("shock", "Shock"), A, BF);
            assert!(g.set_face_down(x));
            let y = creature(&mut g, "Witness", 3, 4);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
            resolve(&mut g);
            assert!(g.is_face_down(x) && g.battlefield.contains(&x));
            assert_eq!(g.damage_on(y), 2);
            assert_eq!(g.damage_on(x), 0);
        }
        "same" => {
            let (mut g, s) = new(c, BF);
            let x = creature(&mut g, "Scout", 4, 4);
            assert!(g.set_face_down(x));
            g.tap(x);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
            let e = g.create_object_from_definition(
                &named("giant-growth", "Giant Growth"),
                A,
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(e, A).with_targets(vec![Target::Object(x)]));
            up(&mut g, x);
            assert!(g.is_tapped(x));
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
            resolve(&mut g);
            assert_eq!(g.current_power(x), Some(8));
        }
        _ => unreachable!(),
    }
}
fn transform(g: &mut GameState, x: ObjectId) {
    let count = g.transform_count(x);
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::new(ironsmith::effects::TransformEffect::source())],
    ));
    resolve(g);
    assert_eq!(g.transform_count(x), count + 1);
}

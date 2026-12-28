//! Endure decisions, counters as permanents enter, and last known counters.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, Until, apply_attacker_declarations,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const P: CounterType = CounterType::PlusOnePlusOne;
const M: CounterType = CounterType::MinusOneMinusOne;
const C: CounterType = CounterType::Charge;
#[derive(Default)]
struct Choice {
    spirit: bool,
    no: bool,
    target: Option<ObjectId>,
}
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        // A payment prompt also has two options. Always confirm its plan
        // before answering the independent endure choice.
        if c.description.starts_with("Confirm mana payment") {
            return vec![
                c.options
                    .iter()
                    .find(|o| o.index == 1 && o.legal)
                    .expect("payable cost")
                    .index,
            ];
        }
        if self.spirit && c.options.len() == 2 && c.min == 1 && c.options[1].legal {
            return vec![c.options[1].index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        c.requirements
            .iter()
            .flat_map(|r| {
                if let Some(id) = self.target {
                    assert!(r.legal_targets.contains(&Target::Object(id)));
                    vec![Target::Object(id)]
                } else {
                    r.legal_targets
                        .iter()
                        .copied()
                        .take(r.min_targets)
                        .collect()
                }
            })
            .collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Choice) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Choice::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, owner: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, owner, Zone::Stack);
    let stable = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, owner));
    pop(g);
    let id = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn put(g: &mut GameState, mut q: TriggerQueue, src: ObjectId, target: Option<ObjectId>) {
    q.entries.retain(|e| e.source == src);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Choice {
            target,
            ..Default::default()
        },
    )
    .unwrap();
}
fn subject(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, Zone::Battlefield)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn sample() -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Counterbearer")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 5))
}
fn attack(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    g.remove_summoning_sickness(id);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    apply_attacker_declarations(
        g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn endure(c: &Case, mode: &str, num: &str) {
    let mut g = game();
    let src = subject(&mut g, c);
    let warden = c.name == "Warden of the Grove";
    let mut obj = src;
    if c.name == "Krumar Initiate" {
        let e = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        let mut entry = StackEntry::ability(src, A, e);
        entry.x_value = Some(3);
        g.push_to_stack(entry);
    } else {
        let q = match c.name.as_str() {
            "Warden of the Grove" => {
                g.add_counters(src, P, 1).unwrap();
                let x = g.create_object_from_definition(&sample().build(), A, Zone::Hand);
                obj = g.move_object_by_effect(x, Zone::Battlefield).unwrap();
                drain(&mut g)
            }
            "Anafenza, Unyielding Lineage" => {
                let x = creature(&mut g, "Dying", 1, 1);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                drain(&mut g)
            }
            "Descendant of Storms" | "Sinkhole Surveyor" => {
                g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::White, 2);
                attack(&mut g, src)
            }
            _ => {
                // Resolve the actual ETB program on a newly entered copy.
                g.move_object_by_effect(src, Zone::Exile).unwrap();
                obj = enter(&mut g, &c.def, A);
                drain(&mut g)
            }
        };
        put(&mut g, q, if warden { src } else { obj }, None);
    }
    if mode == "choose" {
        let entry = g.stack.last().unwrap();
        assert!(
            entry.chosen_modes.is_none(),
            "endure prematurely announced {:?}",
            entry.chosen_modes
        );
    }
    if warden {
        g.add_counters(src, C, 2).unwrap();
    }
    let n = num.parse::<u32>().unwrap_or(3);
    if mode == "artifact" {
        change(
            &mut g,
            obj,
            Modification::SetCardTypes(vec![CardType::Artifact]),
        );
        assert!(!g.current_is_creature(obj));
    } else if mode == "gone" {
        g.move_object_by_effect(obj, Zone::Exile).unwrap();
    } else if mode == "warden" {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    for spirit in [false, true] {
        let mut trial = g.clone();
        let before = trial.battlefield.len();
        resolve(
            &mut trial,
            &mut Choice {
                spirit,
                ..Default::default()
            },
        );
        if spirit || mode == "gone" {
            assert_eq!(
                trial.battlefield.len(),
                before + 1,
                "expected a Spirit after {mode}, requested Spirit={spirit}, preselected modes={:?}, source counters={}, enduring permanent counters={}",
                g.stack.last().unwrap().chosen_modes,
                trial.counter_count(src, P),
                trial.counter_count(obj, P)
            );
            let token = *trial
                .battlefield
                .iter()
                .find(|id| !g.battlefield.contains(id))
                .unwrap();
            assert!(trial.current_has_subtype(token, Subtype::Spirit));
            assert_eq!(trial.current_colors(token), Some(ColorSet::WHITE));
            assert_eq!(trial.calculated_power(token), Some(n as i32));
            assert_eq!(trial.calculated_toughness(token), Some(n as i32));
            if mode != "gone" {
                assert_eq!(trial.counter_count(obj, P), 0);
            }
        } else {
            assert_eq!(
                trial.counter_count(obj, P),
                n,
                "enduring permanent should receive the counters ({mode}), source now has {} +1/+1 counters",
                trial.counter_count(src, P)
            );
            assert_eq!(trial.battlefield.len(), before);
        }
    }
}
fn apply(g: &mut GameState, who: PlayerId, id: ObjectId, kind: CounterType) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        who,
        vec![Effect::put_counters(
            kind,
            3,
            ChooseSpec::SpecificObject(id),
        )],
    ));
    pop(g);
}
fn entry(c: &Case, mode: &str) {
    let count = if matches!(mode, "stack" | "four") {
        2
    } else {
        1
    };
    let k = if c.name == "Optimization Annex" { C } else { P };
    let etb = Ability::static_ability(StaticAbility::enters_with_counters(k, 3));
    let d = sample().with_ability(etb.clone()).build();
    let mut g = game();
    let base = enter(&mut g, &d, A);
    assert_eq!(g.counter_count(base, k), 3);
    if mode == "self" {
        let mut modified = c.def.clone();
        modified.abilities.push(etb);
        let id = enter(&mut g, &modified, A);
        assert_eq!(g.counter_count(id, k), 3);
        apply(&mut g, A, id, k);
        assert_eq!(g.counter_count(id, k), 7);
        return;
    }
    for _ in 0..count {
        subject(&mut g, c);
    }
    match mode {
        "prevent" => {
            assert_eq!(g.counter_count(base, P), 3);
            for ty in [
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Land,
            ] {
                let mut b = CardDefinitionBuilder::new(CardId::new(), "Seed")
                    .card_types(vec![ty])
                    .with_ability(etb.clone());
                if ty == CardType::Creature {
                    b = b.power_toughness(PowerToughness::fixed(2, 3));
                }
                let d = b.build();
                let id = if ty == CardType::Land {
                    let x = g.create_object_from_definition(&d, A, Zone::Hand);
                    let stable = g.object(x).unwrap().stable_id;
                    let e = ironsmith::effects::MoveToZoneEffect::new(
                        ChooseSpec::SpecificObject(x),
                        Zone::Battlefield,
                        false,
                    );
                    g.push_to_stack(StackEntry::ability(base, A, vec![Effect::new(e)]));
                    pop(&mut g);
                    g.find_object_by_stable_id(stable).unwrap()
                } else {
                    enter(&mut g, &d, A)
                };
                assert_eq!(g.counter_count(id, P), 0);
                apply(&mut g, A, id, P);
                assert_eq!(g.counter_count(id, P), 0);
            }
        }
        "battle" => {
            let b = CardDefinitionBuilder::new(CardId::new(), "Front")
                .card_types(vec![CardType::Battle])
                .defense(4)
                .build();
            let id = enter(&mut g, &b, A);
            assert_eq!(g.counter_count(id, CounterType::Defense), 8);
        }
        "tribute" => {
            let b = sample()
                .with_ability(Ability::static_ability(StaticAbility::tribute(2)))
                .build();
            let mut control = game();
            let id = enter(&mut control, &b, A);
            assert_eq!(control.counter_count(id, P), 2);
            let id = enter(&mut g, &b, A);
            assert_eq!(g.counter_count(id, P), 0);
        }
        "who" => {
            let id = enter(&mut g, &d, B);
            assert_eq!(g.counter_count(id, P), 1);
            apply(&mut g, A, id, P);
            assert_eq!(g.counter_count(id, P), 7);
            apply(&mut g, B, base, P);
            assert_eq!(g.counter_count(base, P), 4);
        }
        "exile" => {
            let id = g.create_object_from_definition(&d, A, Zone::Exile);
            apply(&mut g, A, id, CounterType::Time);
            assert_eq!(g.counter_count(id, CounterType::Time), 3);
        }
        "late" => {
            let b = CardDefinitionBuilder::new(CardId::new(), "Monument")
                .card_types(vec![CardType::Artifact])
                .build();
            let id = enter(&mut g, &b, A);
            change(
                &mut g,
                id,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            assert!(g.current_is_creature(id));
            assert_eq!(g.counter_count(id, P), 0);
            assert!(!g.object_has_ability(id, &StaticAbility::haste()));
            let new = enter(&mut g, &sample().build(), A);
            assert!(
                g.counter_count(new, P) == 1 || g.object_has_ability(new, &StaticAbility::haste())
            );
        }
        _ => {
            let expected = match mode {
                "twice" => 6,
                "stack" => 5,
                "four" => 12,
                _ => 4,
            };
            let id = enter(&mut g, &d, A);
            assert_eq!(g.counter_count(id, k), expected);
            let opp = enter(&mut g, &d, B);
            assert_eq!(g.counter_count(opp, k), 3);
            apply(&mut g, A, base, k);
            assert_eq!(g.counter_count(base, k), 3 + expected);
        }
    }
}
fn lord(c: &Case) {
    let mut g = game();
    let src = subject(&mut g, c);
    let ally = creature(&mut g, "Ally", 2, 3);
    let enemy = g.create_object_from_definition(&sample().build(), B, Zone::Battlefield);
    let ability = match c.name.as_str() {
        "Abzan Battle Priest" => StaticAbility::lifelink(),
        "Abzan Falconer" => StaticAbility::flying(),
        "Ainok Bond-Kin" => StaticAbility::first_strike(),
        "Longshot Squad" => StaticAbility::reach(),
        "Mer-Ek Nightblade" => StaticAbility::deathtouch(),
        "Tuskguard Captain" => StaticAbility::trample(),
        _ => unreachable!(),
    };
    for id in [src, ally, enemy] {
        g.add_counters(id, C, 1).unwrap();
        assert!(!g.object_has_ability(id, &ability));
        g.add_counters(id, P, 1).unwrap();
        assert_eq!(g.object_has_ability(id, &ability), id != enemy);
        g.remove_counters(id, P, 1, None, None).unwrap();
        assert!(!g.object_has_ability(id, &ability));
    }
}
fn ordeal(c: &Case, m: &str) {
    let mut base = game();
    let id = creature(&mut base, "Hero", 2, 2);
    let aura = subject(&mut base, c);
    assert!(base.attach_object_to_target(aura, AttachmentTarget::Object(id)));
    if m == "sac" {
        base.push_to_stack(StackEntry::ability(
            aura,
            A,
            vec![Effect::sacrifice_source()],
        ));
        pop(&mut base);
        assert!(!base.battlefield.contains(&aura));
        assert_eq!(
            drain(&mut base)
                .entries
                .iter()
                .filter(|a| a.source == aura)
                .count(),
            1
        );
    } else {
        for n in [1, 2, 3] {
            let mut g = base.clone();
            g.add_counters(id, P, n).unwrap();
            assert!(!drain(&mut g).entries.iter().any(|e| e.source == aura));
            let q = attack(&mut g, id);
            put(&mut g, q, aura, None);
            assert!(g.battlefield.contains(&aura));
            assert_eq!(g.counter_count(id, P), n);
            pop(&mut g);
            assert_eq!(g.counter_count(id, P), n + 1);
            assert_eq!(g.battlefield.contains(&aura), n == 1);
            assert_eq!(
                drain(&mut g)
                    .entries
                    .iter()
                    .filter(|e| e.source == aura)
                    .count(),
                usize::from(n >= 2)
            );
        }
    }
}
fn ally(c: &Case) {
    let mut g = game();
    let id = enter(&mut g, &c.def, A);
    let original = g.calculated_power(id).unwrap();
    assert_eq!(g.counter_count(id, P), 0);
    let q = drain(&mut g);
    put(&mut g, q, id, None);
    assert_eq!(g.counter_count(id, P), 0);
    pop(&mut g);
    assert_eq!(g.counter_count(id, P), 1);
    assert_eq!(g.calculated_power(id), Some(original + 1));
}
fn stone(c: &Case) {
    let mut g = game();
    let id = subject(&mut g, c);
    let host = creature(&mut g, "Departing", 1, 1);
    let ally = creature(&mut g, "Remaining", 1, 1);
    for (kind, n) in [(P, 2), (C, 4), (CounterType::Flying, 1)] {
        g.add_counters(host, kind, n).unwrap();
    }
    g.move_object_by_effect(host, Zone::Exile).unwrap();
    let q = drain(&mut g);
    put(&mut g, q, id, None);
    pop(&mut g);
    assert!(!g.current_is_creature(id));
    assert!(g.object_has_ability(id, &StaticAbility::flying()));
    assert_eq!(g.counter_count(id, P), 2);
    assert_eq!(g.counter_count(id, C), 4);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    put(&mut g, q, id, Some(ally));
    for mode in 0..4 {
        let mut trial = g.clone();
        if mode == 2 {
            trial.move_object_by_effect(id, Zone::Exile).unwrap();
        }
        if mode == 3 {
            trial.move_object_by_effect(ally, Zone::Exile).unwrap();
        }
        resolve(
            &mut trial,
            &mut Choice {
                no: mode == 1,
                ..Default::default()
            },
        );
        for (kind, n) in [(P, 2), (C, 4), (CounterType::Flying, 1)] {
            if mode != 2 {
                assert_eq!(trial.counter_count(id, kind), if mode == 0 { 0 } else { n });
            }
            if mode != 3 {
                assert_eq!(
                    trial.counter_count(ally, kind),
                    if mode == 0 { n } else { 0 }
                );
            }
        }
    }
}
fn pass(c: &Case, m: &str) {
    let mut g = game();
    let src = subject(&mut g, c);
    let colony = c.name == "Buzzard-Wasp Colony";
    let fractal = c.name == "Ambitious Augmenter";
    let zack = c.name == "Zack Fair";
    let watcher = colony || c.name == "Host of the Hereafter";
    let dead = if watcher {
        creature(&mut g, "Departing", 2, 3)
    } else {
        src
    };
    let recipient = if colony {
        src
    } else {
        creature(&mut g, "Successor", 1, 20)
    };
    let also = if m == "both" {
        let d = if colony {
            c.def.clone()
        } else {
            super::subject(&serde_json::json!({"route":"the-ozolith","faces":["The Ozolith"]}))
                .remove(0)
        };
        Some(g.create_object_from_definition(&d, A, Zone::Battlefield))
    } else {
        None
    };
    let plus = if m == "minus" { 0 } else { 2 };
    if plus > 0 {
        g.add_counters(dead, P, plus).unwrap();
    }
    g.add_counters(dead, C, 3).unwrap();
    let minus = match m {
        "lethal" => g.calculated_toughness(dead).unwrap() as u32,
        "minus" => 1,
        _ => 0,
    };
    if minus > 0 {
        g.add_counters(dead, M, minus).unwrap();
    }
    let mut q = TriggerQueue::new();
    if m == "lethal" {
        check_and_apply_sbas(&mut g, &mut q).unwrap();
    } else {
        if zack {
            let p = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(a.effects.clone()),
                    _ => None,
                })
                .unwrap();
            let snap = ironsmith::UnifiedObjectSnapshot::from_object_id(&g, src).unwrap();
            g.push_to_stack(
                StackEntry::ability(src, A, p)
                    .with_targets(vec![Target::Object(recipient)])
                    .with_source_snapshot(snap),
            );
        }
        g.move_object_by_effect(dead, Zone::Graveyard).unwrap();
    }
    assert!(!g.battlefield.contains(&dead));
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    q.entries
        .retain(|e| e.source == src || Some(e.source) == also);
    assert_eq!(
        q.entries.len(),
        usize::from(!zack) + usize::from(also.is_some())
    );
    put_triggers_on_stack_with_dm(
        &mut g,
        &mut q,
        &mut Choice {
            target: Some(recipient),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), 1 + usize::from(also.is_some()));
    while !g.stack.is_empty() {
        pop(&mut g);
    }
    let dest = if fractal {
        *g.battlefield
            .iter()
            .find(|&&id| g.current_has_subtype(id, Subtype::Fractal))
            .unwrap()
    } else {
        recipient
    };
    for obj in std::iter::once(dest).chain(also) {
        assert_eq!(g.counter_count(obj, C), 3);
        assert_eq!(g.counter_count(obj, P), plus);
        assert_eq!(g.counter_count(obj, M), minus);
    }
}
pub(super) fn run(c: &Case) {
    let args: Vec<_> = c.scenario.split(':').collect();
    match args.as_slice() {
        ["endure", m, n] => endure(c, m, n),
        ["entry", m] => entry(c, m),
        ["lord"] => lord(c),
        ["ally"] => ally(c),
        ["ordeal", m] => ordeal(c, m),
        ["stone"] => stone(c),
        ["domri"] => domri(c),
        ["pass", m] => pass(c, m),
        _ => unreachable!(),
    }
}

// Generate mana with Domri's printed +1, then cast a one-mana creature with
// that single available unit. The grant must follow it onto the battlefield.
fn domri(c: &Case) {
    use ironsmith::{LegalAction, ManaCost};
    let twice = c.id == 17829;
    let blocked = c.id == 17828;
    for haste_count in 0..=if twice {
        2
    } else if blocked {
        0
    } else {
        1
    } {
        let mut g = game();
        let src = subject(&mut g, c);
        if g.counter_count(src, CounterType::Loyalty) == 0 {
            g.add_counters(src, CounterType::Loyalty, 5).unwrap();
        }
        let before = g.counter_count(src, CounterType::Loyalty);
        // Activate through priority so the mana carries Domri's spend rider.
        let index = g
            .current_abilities(src)
            .unwrap()
            .iter()
            .position(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            .unwrap();
        let action=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==src && *ability_index==index)).expect("Domri +1");
        super::myriad::act(&mut g, A, action, &mut Choice::default()).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.counter_count(src, CounterType::Loyalty), before + 1);
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        let mut builder = sample().mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(1)]));
        if twice {
            builder = builder.riot();
        }
        if blocked {
            builder = builder.with_ability(Ability::static_ability(
                StaticAbility::cant_have_counters_placed(),
            ));
        }
        let card = g.create_object_from_definition(&builder.build(), A, Zone::Hand);
        let stable = g.object(card).unwrap().stable_id;
        let action = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==card))
            .unwrap();
        super::myriad::act(&mut g, A, action, &mut Choice::default()).unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        struct Riot(usize);
        impl DecisionMaker for Riot {
            fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                if self.0 > 0
                    && c.options
                        .iter()
                        .any(|x| x.description.to_lowercase().contains("haste"))
                {
                    self.0 -= 1;
                    return vec![1];
                }
                c.options
                    .iter()
                    .filter(|x| x.legal)
                    .take(c.min)
                    .map(|o| o.index)
                    .collect()
            }
        }
        resolve_stack_entry_with(&mut g, &mut Riot(haste_count))
            .unwrap()
            .expect_complete();
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&id));
        assert!(!drain(&mut g).entries.iter().any(|e| e.source == id));
        let expected = if blocked {
            0
        } else {
            1 + u32::from(twice) - haste_count as u32
        };
        assert_eq!(g.counter_count(id, P), expected);
        let haste = blocked || haste_count > 0;
        assert_eq!(
            g.object_has_ability(id, &StaticAbility::haste()),
            haste,
            "riot haste on entry, counters blocked={blocked}"
        );
        g.next_turn();
        g.set_current_controller(id, B).unwrap();
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.object_has_ability(id, &StaticAbility::haste()), haste);
    }
}

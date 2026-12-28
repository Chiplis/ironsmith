//! Distinguish allocations made during announcement from choices deferred to resolution.
use super::myriad::{act, fund};
use super::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus, Stun};
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, DecisionMaker, LegalAction, ManaSymbol, StackEntry, Step, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, DistributeContext, NumberContext, SelectObjectsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
#[derive(Default)]
struct Plan {
    ts: Vec<Target>,
    parts: Vec<(Target, u32)>,
    asked: bool,
    x: u32,
    zero_limit: bool,
    unavailable: Option<ObjectId>,
    reserved: Option<ObjectId>,
}
impl Plan {
    fn pair(a: Target, b: Target, n: u32) -> Self {
        Self {
            ts: vec![a, b],
            parts: vec![(a, 1), (b, n - 1)],
            ..Self::default()
        }
    }
    fn stacked(&self, g: &GameState) {
        let e = g.stack.last().unwrap();
        assert_eq!(e.targets, self.ts);
        if !self.parts.is_empty() {
            assert!(self.asked, "must divide before resolution");
            assert_eq!(e.target_distributions[0].allocations, self.parts);
        }
    }
}
impl DecisionMaker for Plan {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.zero_limit {
            assert!(
                c.requirements.iter().all(|r| r.max_targets == Some(0)
                    || r.legal_targets.is_empty()
                    || (!r.legal_target_sets.is_empty()
                        && r.legal_target_sets.iter().all(Vec::is_empty))),
                "zero damage cannot be divided over a nonempty target set"
            );
        }
        self.ts.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(x) = self.unavailable {
            assert!(!c.candidates.iter().any(|obj| obj.legal && obj.id == x));
        }
        let ids: Vec<_> = self
            .parts
            .iter()
            .filter_map(|(t, _)| match t {
                O(x) if c.candidates.iter().any(|a| a.legal && a.id == *x) => Some(*x),
                _ => None,
            })
            .collect();
        if ids.is_empty() {
            First.decide_objects(g, c)
        } else {
            ids
        }
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        if let Some(x) = self.unavailable {
            assert!(!c.targets.iter().any(|obj| obj.target == O(x)));
        }
        if let Some(x) = self.reserved {
            assert!(c.targets.iter().any(|obj| obj.target == O(x)));
        }
        assert_eq!(c.total, self.parts.iter().map(|p| p.1).sum::<u32>());
        if !self.ts.is_empty() {
            assert_eq!(c.min_per_target, 1);
        }
        for (t, _) in &self.parts {
            assert!(c.targets.iter().any(|o| o.target == *t));
        }
        self.asked = true;
        self.parts.clone()
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn collect(g: &mut GameState, dm: &mut Plan, end: bool) {
    let mut q = TriggerQueue::new();
    if end {
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        ironsmith::generate_and_queue_step_triggers(g, &mut q);
    } else {
        try_drain_pending_trigger_events(g, &mut q).unwrap();
    }
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn cast(g: &mut GameState, d: &CardDefinition, mana: &str, dm: &mut Plan) {
    let id = g.create_object_from_definition(d, A, Hand);
    fund(g, mana);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        .expect("legal cast");
    act(g, A, action, dm).unwrap();
    // Disciples of the Inferno puts prowess above the divided spell.
    if d.card.name == "Arc Lightning" && g.stack.len() == 2 {
        assert_eq!(
            g.current_name(g.stack[1].object_id).as_deref(),
            Some("Disciples of the Inferno")
        );
        resolve(g, &mut Plan::default());
    }
    dm.stacked(g);
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 12))
        .build();
    g.create_object_from_definition(&d, p, BF)
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn grant_shroud(g: &mut GameState, id: ObjectId) {
    use ironsmith::{
        EffectContext, EffectExecutor, Modification, StaticAbility, Until,
        continuous::EffectTarget, effects::ApplyContinuousEffect,
    };
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn opus(c: &Case) {
    let mut g = game();
    let [a, b, x, y] = std::array::from_fn(|_| unit(&mut g, B));
    for _ in 0..2 {
        g.create_object_from_definition(&c.def, A, Library);
    }
    let mut dm = Plan::pair(O(a), O(b), 4);
    if c.id == 40291 {
        dm.ts.extend([O(x), O(y)]);
        dm.parts = dm.ts.iter().map(|t| (*t, 1)).collect();
    }
    if c.id == 40292 {
        g.tap(y);
    }
    dm.ts.extend([O(a), O(y)]);
    cast(&mut g, &c.def, "6ur", &mut dm);
    if c.id == 40292 {
        let e = &g.stack[0];
        let r = requirements(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(e.object_id),
            None,
        );
        assert!(build_target_assignments(&r, &[O(a), O(b), O(a), O(a)], 0).is_err());
    }
    for mask in [0, 1, 15] {
        let mut trial = g.clone();
        for (i, id) in [a, b, x, y].into_iter().enumerate() {
            if mask & (1 << i) != 0 {
                grant_shroud(&mut trial, id)
            }
        }
        resolve(&mut trial, &mut Plan::default());
        for (i, id) in [a, b, x, y].into_iter().enumerate() {
            let legal = mask & (1 << i) == 0;
            let n = dm.parts.iter().find(|p| p.0 == O(id)).map_or(0, |p| p.1);
            assert_eq!(trial.damage_on(id), if legal { n } else { 0 });
            assert_eq!(
                trial.is_tapped(id),
                (legal && (id == a || id == y)) || (id == y && c.id == 40292)
            );
        }
        assert_eq!(
            trial.player(A).unwrap().hand.len(),
            if mask == 15 { 0 } else { 2 }
        );
        let tokens: Vec<_> = trial
            .battlefield
            .iter()
            .copied()
            .filter(|id| ![a, b, x, y].contains(id))
            .collect();
        assert_eq!(tokens.len(), usize::from(mask != 15));
        for id in tokens {
            assert_eq!(trial.current_power(id), Some(4));
            assert!(
                trial
                    .object(id)
                    .unwrap()
                    .subtypes
                    .contains(&ironsmith::Subtype::Elemental)
            );
        }
    }
}
fn vadrok(c: &Case) {
    for paid in [false, true] {
        let mut g = game();
        let n = match c.id {
            44299 => "Cho-Manno, Revolutionary",
            44292 => "Spitemare",
            _ => "Prodigal Sorcerer",
        };
        let a = g.create_object_from_definition(&real(n), B, BF);
        let b = unit(&mut g, B);
        let mut dm = Plan::pair(O(a), O(b), 5);
        cast(&mut g, &c.def, if paid { "wurr" } else { "2rr" }, &mut dm);
        if c.id == 44299 {
            grant_shroud(&mut g, b);
        }
        resolve(&mut g, &mut Plan::default());
        assert_eq!(g.damage_on(a), u32::from(c.id != 44299));
        assert_eq!(g.damage_on(b), if c.id == 44299 { 0 } else { 4 });
        for id in [a, b] {
            let ok = !paid || (id == b && c.id == 44299);
            assert_eq!(g.can_attack(id), ok);
            assert_eq!(g.can_block(id), ok);
            assert_eq!(g.can_activate_abilities_of(id), ok);
        }
        if c.id == 44292 {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(
                q.entries.iter().any(|e| e.source == a),
                "damage trigger remains functional"
            );
        }
    }
}
fn chapter(g: &mut GameState, d: &CardDefinition, n: u32, dm: &mut Plan) {
    let s = g.create_object_from_definition(d, A, BF);
    g.add_counters(s, CounterType::Lore, n - 1).unwrap();
    g.take_pending_trigger_events();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 1, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), 1);
}
fn modifier(c: &Case) {
    for active in [false, true] {
        let mut g = game();
        let target = unit(&mut g, B);
        if active {
            let mut dm = Plan::default();
            match c.id {
                33391 | 34490 => {
                    let id = g.create_object_from_definition(&c.faces[0], A, Stack);
                    g.push_to_stack(StackEntry::new(id, A));
                    resolve(&mut g, &mut dm);
                }
                66950 => {
                    chapter(&mut g, &c.def, 3, &mut dm);
                    resolve(&mut g, &mut dm);
                }
                51234 => {
                    let id = g.create_object_from_definition(&c.def, A, BF);
                    let e = c
                        .def
                        .abilities
                        .iter()
                        .find_map(|a| match &a.kind {
                            AbilityKind::Activated(a) => Some(a.effects.clone()),
                            _ => None,
                        })
                        .unwrap();
                    g.push_to_stack(StackEntry::ability(id, A, e));
                    g.move_object_by_effect(id, GY).unwrap();
                    resolve(&mut g, &mut dm);
                }
                _ => {
                    let d = if c.id == 34048 { &c.faces[1] } else { &c.def };
                    let id =
                        g.create_object_from_definition(d, if c.id == 71797 { B } else { A }, BF);
                    if c.id == 22785 {
                        g.player_mut(A).unwrap().speed = Some(4);
                    }
                    if c.id == 56432 {
                        g.set_chosen_player(id, B);
                    }
                    g.refresh_continuous_state().unwrap();
                }
            }
        }
        let mut dm = Plan::pair(O(target), P(B), 3);
        cast(&mut g, &real("Arc Lightning"), "2r", &mut dm);
        resolve(&mut g, &mut Plan::default());
        let expected = if !active {
            (1, 2)
        } else {
            match c.id {
                71797 => (1, 1),
                22785 | 35066 => (2, 3),
                34048 | 66950 | 69153 => (3, 4),
                34490 => (3, 6),
                _ => (2, 4),
            }
        };
        assert_eq!(
            (g.damage_on(target), 20 - g.player(B).unwrap().life),
            expected,
            "modifier active {active}"
        );
    }
}
fn enter_x(g: &mut GameState, d: &CardDefinition, x: u32) -> ObjectId {
    let s = g.create_object_from_definition(d, A, Stack);
    let key = g.object(s).unwrap().stable_id;
    g.object_mut(s).unwrap().x_value = Some(x);
    g.push_to_stack(StackEntry::new(s, A).with_x(x));
    resolve(g, &mut Plan::default());
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn announced(c: &Case) {
    let mut g = game();
    let a = unit(&mut g, A);
    let b = unit(&mut g, A);
    let counters = matches!(c.id, 8812 | 8814 | 73870 | 73873);
    let n = match c.id {
        73870 | 73873 => 7,
        40314 | 40316 | 23793 | 35030 => 0,
        41955 => 8,
        32524..=32526 => 2,
        _ => 3,
    };
    let mut dm = if n == 0 {
        Plan {
            zero_limit: c.id != 40316,
            ..Plan::default()
        }
    } else {
        Plan::pair(O(a), O(b), n)
    };
    match c.id {
        8812 | 8814 => {
            enter_x(&mut g, &c.def, n);
            collect(&mut g, &mut dm, false);
        }
        73870 | 73873 => chapter(&mut g, &c.faces[1], 2, &mut dm),
        40313 | 40314 | 40316 => {
            let id = g.create_object_from_definition(&c.def, A, BF);
            if c.id != 40314 {
                g.add_counters(id, CounterType::Age, 3).unwrap();
            }
            collect(&mut g, &mut dm, true);
        }
        35030 => cast(&mut g, &c.def, "5r", &mut dm),
        23793..=23795 => {
            dm.x = n;
            cast(&mut g, &c.def, "1br", &mut dm);
            assert_eq!(g.player(A).unwrap().life, 20 - n as i32);
        }
        41955 => {
            for _ in 0..6 {
                let id = unit(&mut g, A);
                dm.ts.push(O(id));
            }
            dm.x = 8;
            dm.parts = dm.ts.iter().map(|t| (*t, 1)).collect();
            cast(&mut g, &c.def, "8rrr", &mut dm);
        }
        32524..=32526 => {
            let witness = unit(&mut g, B);
            cast(
                &mut g,
                &real("Arc Lightning"),
                "2r",
                &mut Plan::pair(P(B), O(witness), 3),
            );
            resolve(&mut g, &mut Plan::default());
            assert_eq!(g.damage_on(witness), 2);
            cast(&mut g, &c.def, "1r", &mut dm);
            if c.id == 32526 {
                let bolt = g.create_object_from_definition(&real("Lightning Bolt"), A, Stack);
                let mut e = StackEntry::new(bolt, A);
                e.targets = vec![O(witness)];
                g.push_to_stack(e);
                resolve(&mut g, &mut Plan::default());
                assert_eq!(g.damage_on(witness), 5);
            }
        }
        _ => unreachable!(),
    }
    dm.stacked(&g);
    for illegal in [false, true] {
        let mut trial = g.clone();
        if illegal {
            grant_shroud(&mut trial, a);
        }
        resolve(&mut trial, &mut Plan::default());
        let measured = |x| {
            if counters {
                trial.counter_count(x, Plus)
            } else {
                trial.damage_on(x)
            }
        };
        assert_eq!(measured(a), u32::from(!illegal && n > 0));
        assert_eq!(
            measured(b),
            if c.id == 41955 {
                1
            } else {
                n.saturating_sub(1)
            }
        );
        for &(t, value) in dm.parts.iter().skip(2) {
            if let O(id) = t {
                assert_eq!(measured(id), value);
            }
        }
    }
}
fn placed(c: &Case) {
    let mut g = game();
    let mut n = 2;
    let mut dm = Plan::default();
    let wave = matches!(c.id, 13930 | 13933);
    let kind = if wave { Stun } else { Plus };
    let mut a = if wave {
        unit(&mut g, B)
    } else {
        let d = CardDefinitionBuilder::new(CardId::new(), "Protected")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 4))
            .protection_from(ironsmith::ColorSet::GREEN)
            .build();
        g.create_object_from_definition(&d, A, BF)
    };
    let control = unit(&mut g, if wave { B } else { A });
    let mut compulsory = None;
    let mut excluded = None;
    match c.id {
        6816..=6819 => {
            creature(&mut g, "Already large", 4, 4);
            for _ in 0..3 {
                g.create_object_from_definition(&c.def, A, Library);
            }
            let s = g.create_object_from_definition(&c.def, A, Stack);
            let obj = g.object_mut(s).unwrap();
            obj.mana_spent_to_cast.add(ManaSymbol::Green, 1);
            obj.mana_spent_to_cast.add(ManaSymbol::Colorless, 3);
            if c.id != 6819 {
                obj.snow_mana_spent_to_cast.add(ManaSymbol::Colorless, 2);
            }
            g.push_to_stack(StackEntry::new(s, A));
            if c.id == 6818 {
                let copy = g.new_object_id();
                let obj = ironsmith::Object::spell_copy_of(g.object(s).unwrap(), copy, A);
                g.add_object(obj);
                g.push_to_stack(StackEntry::new(copy, A));
                resolve(&mut g, &mut dm);
                assert_eq!(g.counter_count(a, Plus), 0);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
            }
            if c.id == 6819 {
                n = 0;
            }
        }
        13930 | 13933 => {
            let s = g.create_object_from_definition(&c.def, A, Stack);
            g.object_mut(s).unwrap().x_value = Some(1);
            let mut e = StackEntry::new(s, A).with_x(1);
            let req = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(s), None);
            e.targets = vec![O(control)];
            e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            g.tap(a);
            let mut trial = g.clone();
            grant_shroud(&mut trial, control);
            resolve(&mut trial, &mut Plan::default());
            assert_eq!(trial.counter_count(a, Stun), 0);
            assert!(!trial.is_tapped(control));
            n = 3;
        }
        23123 => {
            g.create_object_from_definition(&c.def, A, BF);
            for p in [A, B] {
                let id = unit(&mut g, p);
                g.move_object_by_effect(id, GY).unwrap();
            }
            collect(&mut g, &mut dm, true);
        }
        63512..=63515 => {
            if c.id == 63515 {
                a = g.create_object_from_definition(&real("Tevesh Szat, Doom of Fools"), A, BF);
            }
            g.set_as_commander(a, A);
            if c.id == 63514 {
                let id = g.create_object_from_definition(
                    &real("Isamaru, Hound of Konda"),
                    B,
                    Zone::Command,
                );
                g.set_as_commander(id, B);
                excluded = Some(id);
                dm.unavailable = Some(id);
            }
            let h = enter_x(&mut g, &c.def, n);
            collect(&mut g, &mut dm, false);
            if c.id == 63513 {
                g.move_object_by_effect(h, GY).unwrap();
            } else {
                compulsory = Some(h);
            }
        }
        72282..=72284 => {
            let h = g.create_object_from_definition(&c.def, A, BF);
            g.add_counters(h, Plus, n).unwrap();
            if c.id == 72282 {
                g.add_counters(h, Minus, 3).unwrap();
                ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                    .unwrap();
                assert!(!g.battlefield.contains(&h));
            } else {
                g.move_object_by_effect(h, GY).unwrap();
            }
            collect(&mut g, &mut dm, false);
        }
        _ => unreachable!(),
    }
    let entry = g.stack.last().unwrap();
    assert_eq!(entry.targets.len(), usize::from(wave));
    assert!(entry.target_distributions.is_empty());
    assert!(!dm.asked);
    if n > 0 {
        dm.parts = if let Some(h) = compulsory {
            // The engine reserves one for the mandatory recipient.
            // Only the remaining counters are offered for distribution.
            dm.reserved = Some(h);
            vec![(O(a), n - 1)]
        } else {
            vec![(O(a), n)]
        };
    }
    grant_shroud(&mut g, a);
    resolve(&mut g, &mut dm);
    if let Some(h) = compulsory {
        assert_eq!(g.counter_count(h, kind), 1);
    }
    assert_eq!(
        g.counter_count(a, kind),
        n - u32::from(compulsory.is_some())
    );
    assert_eq!(g.counter_count(control, kind), 0);
    if let Some(x) = excluded {
        assert_eq!(g.counter_count(x, kind), 0);
    }
    if wave {
        assert!(g.is_tapped(control));
    }
    if c.id == 23123 {
        assert_eq!(g.player(A).unwrap().life, 22);
    }
    if matches!(c.id, 6816..=6819) {
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if c.id == 6819 {
                1
            } else if c.id == 6818 {
                3
            } else {
                2
            }
        );
    }
}
fn single(c: &Case) {
    let mut g = game();
    let a = unit(&mut g, B);
    let b = unit(&mut g, B);
    let s = g.create_object_from_definition(&c.def, A, BF);
    if c.id == 61078 {
        g.add_counters(s, Minus, 2).unwrap();
        g.move_object_by_effect(s, GY).unwrap();
        let mut dm = Plan {
            ts: vec![O(a)],
            ..Plan::default()
        };
        collect(&mut g, &mut dm, false);
        dm.stacked(&g);
        resolve(&mut g, &mut dm);
        assert_eq!(g.counter_count(a, Minus), 2);
        assert_eq!(g.counter_count(b, Minus), 0);
    } else {
        let p = c
            .def
            .abilities
            .iter()
            .filter_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                _ => None,
            })
            .last()
            .unwrap();
        let r = requirements(&g, &p, A, Some(s), None);
        assert!(build_target_assignments(&r, &[O(a), O(a)], 0).is_err());
        let mut e = StackEntry::ability(s, A, p);
        e.targets = vec![O(a), O(b), P(B)];
        e.target_assignments = build_target_assignments(&r, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        grant_shroud(&mut g, b);
        resolve(&mut g, &mut Plan::default());
        assert_eq!(
            (g.damage_on(a), g.damage_on(b), g.player(B).unwrap().life),
            (6, 0, 14)
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "opus" => opus(c),
        "vadrok" => vadrok(c),
        "modifier" => modifier(c),
        "placed" => placed(c),
        "announced" => announced(c),
        "single" => single(c),
        _ => unreachable!(),
    }
}

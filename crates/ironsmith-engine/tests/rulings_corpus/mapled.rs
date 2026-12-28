//! Otherworldly Journey through Parasitic Implant.
use super::myriad::{act, fund};
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use Zone::{Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ManaCost, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        build_target_assignments, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
use ironsmith::{
    Color,
    decisions::context::{ColorsContext, SelectOptionsContext, TextInputContext},
};
const BF: Zone = Zone::Battlefield;

const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    no: bool,
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    all: bool,
    red: bool,
    typed: usize,
}
impl DecisionMaker for Pick {
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.typed += 1;
        "Elf".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case("elf"))
        {
            self.typed += 1;
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_colors(&mut self, _: &GameState, _: &ColorsContext) -> Vec<Color> {
        vec![if self.red { Color::Red } else { Color::Blue }]
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)))
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.no && c.min == 0 {
            return vec![];
        }
        if self.all || !self.ids.is_empty() {
            return c
                .candidates
                .iter()
                .filter(|x| x.legal && (self.all || self.ids.contains(&x.id)))
                .take(c.max.unwrap_or(usize::MAX))
                .map(|x| x.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
}
fn named(r: &str, n: &str) -> CardDefinition {
    subject(&json!({"route":r,"faces":[n]})).remove(0)
}
fn piece(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Specimen")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(1))
        .power_toughness(PowerToughness::fixed(2, 6))
}
fn add(g: &mut GameState, p: PlayerId, t: CardType) -> ObjectId {
    g.create_object_from_definition(&piece(t).build(), p, BF)
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn pop(g: &mut GameState, d: &mut Pick) {
    resolve_stack_entry_with(g, d).unwrap().expect_complete();
    fresh(g)
}
fn drain(g: &mut GameState, d: &mut Pick) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn step(g: &mut GameState, t: Step, d: &mut Pick) {
    g.turn.phase = if t == Step::Upkeep {
        Phase::Beginning
    } else if t == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(t);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    fresh(g)
}
fn remove(g: &mut GameState, x: ObjectId) -> ObjectId {
    let z = g.move_object_by_effect(x, Zone::Exile).unwrap();
    fresh(g);
    z
}
fn stock(g: &mut GameState, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&piece(Artifact).build(), A, z);
    }
}
fn program(
    g: &mut GameState,
    s: ObjectId,
    activated: bool,
    n: usize,
    ts: Vec<Target>,
    m: Option<Vec<usize>>,
) {
    fresh(g);
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let r = requirements(g, &p, A, Some(s), m.as_deref());
    let o = g.object(s).unwrap();
    let mut e = StackEntry::ability(s, A, p)
        .with_ability_index(idx)
        .with_chosen_modes(m)
        .with_source_info(o.stable_id, o.name.to_string());
    e.target_assignments = build_target_assignments(&r, &ts, 0).unwrap();
    e.targets = ts;
    g.push_to_stack(e)
}
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn ability(g: &mut GameState, s: ObjectId, a: bool, n: usize, ts: Vec<Target>) {
    program(g, s, a, n, ts, None)
}
fn apply(g: &mut GameState, s: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    pop(g, &mut Pick::default())
}

fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            fresh(g);
            return;
        }
    }
    panic!("sba loop")
}
fn cast(g: &mut GameState, s: ObjectId, d: &mut Pick) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
        .unwrap();
    act(g, A, a, d).unwrap()
}
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|k| format!("P{k}")).collect(), 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn activate(g: &mut GameState, s: ObjectId, d: &mut Pick) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
        .expect("available activation");
    act(g, A, a, d).unwrap()
}
fn attacks(g: &mut GameState, ids: &[ObjectId], d: &mut Pick, other: Option<AttackTarget>) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds: Vec<_> = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            ironsmith::AttackerDeclaration {
                creature: x,
                target: if Some(&x) == ids.last() {
                    other.clone().unwrap_or(AttackTarget::Player(B))
                } else {
                    AttackTarget::Player(B)
                },
            }
        })
        .collect();
    fresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).unwrap();
    g.combat = Some(cs);
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn real(n: &str) -> CardDefinition {
    named(&n.to_lowercase().replace(' ', "-"), n)
}
fn start(g: &mut GameState, c: &Case, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
    x
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    fresh(g);
    s
}
fn attach(g: &mut GameState, a: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
    fresh(g)
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn walker(g: &mut GameState) -> ObjectId {
    let w = add(g, B, Planeswalker);
    g.add_counters(w, CounterType::Loyalty, 8);
    w
}
fn blocks(g: &mut GameState, pairs: Vec<(ObjectId, ObjectId)>) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut cs = g.combat.clone().unwrap();
    ironsmith::combat_state::declare_blockers(g, &mut cs, pairs).unwrap();
    g.combat = Some(cs)
}
fn damage(g: &mut GameState, d: &mut Pick) {
    g.turn.step = Some(Step::CombatDamage);
    let cs = g.combat.clone().unwrap();
    let events = execute_combat_damage_step(g, &cs, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &events, &mut q);
    sba(g);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap()
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    g.create_object_from_definition(&piece(Creature).subtypes(vec![t]).build(), p, BF)
}
fn out(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        47356 => {
            let x = add(g, A, Creature);
            let a = g.create_object_from_definition(&real("Holy Strength"), A, BF);
            let e = g.create_object_from_definition(&real("Bonesplitter"), A, BF);
            let k = g.object(a).unwrap().stable_id;
            attach(g, a, x);
            attach(g, e, x);
            start(g, c, vec![O(x)]);
            pop(g, d);
            sba(g);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                GY
            );
            assert!(g.battlefield.contains(&e) && g.object(e).unwrap().attached_to.is_none())
        }
        47359 => {
            for dies in [false, true] {
                let g = &mut game();
                let x = add(g, A, Creature);
                let y = add(g, A, Creature);
                start(g, c, vec![O(x)]);
                pop(g, d);
                assert_eq!(g.current_power(x), Some(3));
                g.move_object_by_effect(if dies { x } else { y }, GY)
                    .unwrap();
                drain(g, d);
                assert_eq!(g.stack.len(), usize::from(dies));
                if dies {
                    pop(g, d);
                    assert_eq!(tokens(g).len(), 1)
                }
            }
        }
        47360 => {
            let s = put(g, c);
            let k = g.object(s).unwrap().stable_id;
            let b = g.create_object_from_definition(
                &piece(Creature)
                    .power_toughness(PowerToughness::fixed(6, 1))
                    .build(),
                B,
                BF,
            );
            attacks(g, &[s], d, None);
            blocks(g, vec![(b, s)]);
            damage(g, d);
            assert!(g.player(B).unwrap().life < 20);
            let x = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.object(x).unwrap().zone, GY);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        47372 => {
            let s = put(g, c);
            let a = g.create_object_from_definition(&real("Jayemdae Tome"), A, BF);
            change(g, a, Modification::AddAbility(StaticAbility::shroud()));
            fund(g, "4g");
            activate(g, a, d);
            let t = g.stack[0].target_id();
            d.targets = vec![O(t)];
            activate(g, s, d);
            pop(g, d);
            assert!(g.stack.is_empty(), "artifact ability should be countered");
            assert!(
                !g.battlefield.contains(&a),
                "the source should be destroyed despite shroud"
            )
        }
        47402 => {
            let s = put(g, c);
            stock(g, Library, 1);
            for _ in 0..2 {
                g.create_object_from_definition(&piece(Creature).build(), A, GY);
            }
            apply(g, s, Effect::draw(3));
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.battlefield.len(), 3)
        }
        47411 | 47447 => {
            let x = add(g, A, Creature);
            let y = add(g, A, Creature);
            attacks(g, &[x], d, None);
            start(g, c, vec![O(x)]);
            remove(g, y);
            add(g, A, Creature);
            add(g, A, Creature);
            pop(g, d);
            assert_eq!(g.damage_on(x), 3)
        }
        47428 => {
            let s = g.create_object_from_definition(&c.def, A, Hand);
            for _ in 0..2 {
                let x = g.create_object_from_definition(&real("Memnite"), A, Hand);
                let k = g.object(x).unwrap().stable_id;
                cast(g, x, d);
                let z = g.find_object_by_stable_id(k).unwrap();
                let counter = g.create_object_from_definition(&real("Counterspell"), B, Stack);
                g.push_to_stack(StackEntry::new(counter, B).with_targets(vec![O(z)]));
                pop(g, d);
                assert!(g.stack.is_empty());
            }
            fund(g, "3u");
            cast(g, s, d);
            pop(g, d);
            drain(g, d);
            pop(g, d);
            assert_eq!(g.counter_count(tokens(g)[0], PLUS), 4)
        }
        47436 => {
            put(g, c);
            step(g, Step::Upkeep, d);
            assert!(tokens(g).is_empty());
            let mode = g.stack[0].chosen_modes.clone().unwrap();
            assert_eq!(mode.len(), 1);
            pop(g, d);
            assert_eq!(g.current_power(tokens(g)[0]), Some([3, 2, 1][mode[0]]))
        }
        47437 | 47438 => {
            let x = add(g, A, Creature);
            let b = add(g, B, Creature);
            let w = walker(g);
            let pw = c.id == 47438;
            attacks(g, &[x], d, pw.then_some(AttackTarget::Planeswalker(w)));
            blocks(g, vec![(b, x)]);
            let s = g.create_object_from_definition(&c.def, A, Stack);
            g.push_to_stack(StackEntry::new(s, A).with_x(1).with_targets(vec![O(x)]));
            pop(g, d);
            if !pw {
                remove(g, b);
            }
            damage(g, d);
            assert_eq!(g.player(B).unwrap().life, if pw { 20 } else { 18 });
            assert_eq!(
                g.counter_count(w, CounterType::Loyalty),
                if pw { 6 } else { 8 }
            )
        }
        _ => unreachable!(),
    }
}

fn other(g: &mut GameState, n: &str, ts: Vec<Target>, d: &mut Pick) {
    let x = g.create_object_from_definition(&real(n), A, Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(ts));
    pop(g, d)
}
fn over(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        47579 => {
            let s = put(g, c);
            let y = add(g, A, Creature);
            g.add_counters(s, CounterType::Quest, 6);
            step(g, Step::BeginCombat, d);
            pop(g, d);
            drain(g, d);
            assert_eq!(g.counter_count(s, CounterType::Quest), 3);
            assert_eq!(g.stack.len(), 1);
            pop(g, d);
            assert_eq!(g.counter_count(y, PLUS), 1)
        }
        47580 => {
            let x = add(g, A, Creature);
            let k = g.object(x).unwrap().stable_id;
            g.set_as_commander(x, A);
            add(g, A, Creature);
            start(g, c, vec![]);
            pop(g, d);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&z));
            let t = tokens(g)
                .into_iter()
                .find(|&t| g.current_controller(t) == Some(A))
                .unwrap();
            assert_eq!(g.counter_count(t, PLUS), 4);
            ironsmith::rules::state_based::apply_state_based_actions_with(g, d).unwrap();
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Zone::Command
            )
        }
        47606 => {
            for affected in [false, true] {
                let g = &mut game();
                let s = put(g, c);
                let x = g.create_object_from_definition(&real("Doomed Traveler"), B, BF);
                assert!(g.attach_object_to_target(
                    s,
                    AttachmentTarget::Player(if affected { B } else { A })
                ));
                fresh(g);
                other(g, "Planar Cleansing", vec![], d);
                assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&x));
                drain(g, d);
                assert_eq!(g.stack.len(), usize::from(!affected))
            }
        }
        47628 => {
            let s = put(g, c);
            add(g, A, Creature);
            ability(g, s, true, 1, vec![]);
            pop(g, d);
            let t = tokens(g)[0];
            assert_eq!(
                (g.current_power(t), g.current_toughness(t)),
                (Some(2), Some(2))
            )
        }
        47630 => {
            let s = put(g, c);
            g.create_object_from_definition(&real("Mycosynth Lattice"), A, BF);
            let x = g.create_object_from_definition(&piece(Creature).build(), A, Hand);
            let k = g.object(x).unwrap().stable_id;
            d.ids = vec![x];
            ability(g, s, true, 0, vec![]);
            pop(g, d);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&y) && g.object_has_card_type(y, Artifact));
            assert_eq!(g.counter_count(y, PLUS), 2)
        }
        47649 => {
            for earlier in [false, true] {
                let g = &mut game();
                let xcard = piece(Artifact)
                    .mana_cost(ManaCost::from_symbols(vec![ironsmith::ManaSymbol::X]))
                    .build();
                if earlier {
                    let x = g.create_object_from_definition(&xcard, A, Hand);
                    cast(g, x, d);
                    pop(g, d);
                }
                let s = put(g, c);
                let y = g.create_object_from_definition(&xcard, A, Hand);
                cast(g, y, d);
                drain(g, d);
                assert_eq!(
                    g.stack.iter().filter(|a| a.object_id == s).count(),
                    usize::from(!earlier)
                )
            }
        }
        47653 | 47654 => {
            let g = &mut table(3);
            let x = add(g, A, Creature);
            let w = walker(g);
            let left = c.id == 47654;
            attacks(g, &[x], d, (!left).then_some(AttackTarget::Planeswalker(w)));
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            if left {
                assert!(g.mark_player_lost(B).unwrap());
            }
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "3rr");
            assert_eq!(castable(g, s), left);
            fund(g, "1");
            assert!(castable(g, s))
        }
        47665 => {
            let a = add(g, A, Artifact);
            start(g, c, vec![]);
            pop(g, d);
            drain(g, d);
            assert_eq!(g.stack[0].targets, vec![O(a)]);
            pop(g, d);
            assert!(!g.battlefield.contains(&a))
        }
        47680 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            change(g, x, Modification::AddAbility(StaticAbility::vigilance()));
            attacks(g, &[x], d, None);
            assert!(!g.is_tapped(x));
            ability(g, s, true, 0, vec![O(x)]);
            pop(g, d);
            assert!(g.is_tapped(x));
            damage(g, d);
            assert_eq!(g.player(B).unwrap().life, 18)
        }
        47684 => {
            let s = put(g, c);
            let x = typed(g, A, Subtype::Dog);
            let b = add(g, B, Creature);
            attacks(g, &[s, x], d, None);
            pop(g, d);
            remove(g, s);
            blocks(g, vec![(b, x)]);
            damage(g, d);
            assert_eq!(g.damage_on(x), 0);
            assert_eq!(g.damage_on(b), 2)
        }
        47689 => {
            typed(g, A, Subtype::Elf);
            g.create_object_from_definition(
                &piece(Enchantment)
                    .card_types(vec![Enchantment, Kindred])
                    .subtypes(vec![Subtype::Elf])
                    .build(),
                A,
                BF,
            );
            let x = add(g, B, Creature);
            start(g, c, vec![O(x)]);
            pop(g, d);
            assert_eq!(g.current_power(x), Some(0));
            assert_eq!(g.current_toughness(x), Some(4))
        }
        _ => unreachable!(),
    }
}

fn pain(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        47704 | 47705 => {
            typed(g, A, Subtype::Elf);
            stock(g, Library, 4);
            let x = g.create_object_from_definition(&c.def, A, Hand);
            d.targets = vec![P(A)];
            fund(g, "1bb");
            cast(g, x, d);
            assert_eq!(g.stack[0].targets, vec![P(A)]);
            assert_eq!(d.typed, 0);
            typed(g, A, Subtype::Elf);
            typed(g, A, Subtype::Dog);
            pop(g, d);
            assert_eq!(d.typed, 1);
            assert_eq!(
                (g.player(A).unwrap().life, g.player(A).unwrap().hand.len()),
                (18, 2)
            )
        }
        47712 | 47713 => {
            put(g, c);
            stock(g, Library, 1);
            add(g, A, Artifact);
            g.create_object_from_definition(
                &piece(Creature).mana_cost(ManaCost::from_generic(8)).build(),
                B,
                BF,
            );
            step(g, Step::Upkeep, d);
            assert_eq!(g.stack.len(), 1);
            if c.id == 47712 {
                g.create_object_from_definition(
                    &piece(Artifact).mana_cost(ManaCost::from_generic(2)).build(),
                    B,
                    BF,
                );
            }
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(c.id == 47713))
        }
        47728 => {
            put(g, c);
            let y = add(g, A, Creature);
            g.create_object_from_definition(&piece(Artifact).build(), B, Hand);
            for n in [1, 2, 3] {
                apply(g, y, Effect::deal_damage(n, ChooseSpec::SpecificPlayer(B)));
                drain(g, d);
                assert_eq!(g.stack.len(), usize::from(n == 3));
            }
            pop(g, d);
            assert!(g.player(B).unwrap().hand.is_empty())
        }
        47736 | 47737 => {
            let x = add(g, A, Creature);
            let a = put(g, c);
            attach(g, a, x);
            if c.id == 47736 {
                let b = add(g, B, Creature);
                let y = add(g, B, Creature);
                attacks(g, &[x], d, None);
                blocks(g, vec![(b, x), (y, x)]);
                damage(g, d);
                assert_eq!(g.damage_on(x), 4);
                assert_eq!(g.stack.len(), 1);
                pop(g, d);
                assert_eq!(g.player(B).unwrap().life, 16)
            } else {
                g.add_counters(x, PLUS, 2).unwrap();
                // Generate the actual Aura ETB so the trigger has its source snapshot.
                g.move_object_by_effect(a, Hand).unwrap();
                start(g, c, vec![O(x)]);
                pop(g, d);
                d.targets = vec![P(B)];
                drain(g, d);
                assert_eq!(g.stack.len(), 1);
                remove(g, x);
                sba(g);
                pop(g, d);
                assert_eq!(g.player(B).unwrap().life, 16)
            }
        }
        47751 | 47752 => {
            start(g, c, vec![]);
            pop(g, d);
            let mut colors = ironsmith::ColorSet::BLUE;
            if c.id == 47751 {
                d.red = true;
                start(g, c, vec![]);
                pop(g, d);
                colors = colors.union(ironsmith::ColorSet::RED);
            }
            let body = piece(Creature).build();
            for z in [BF, Hand, Library, GY, Zone::Exile, Stack] {
                let x = g.create_object_from_definition(&body, B, z);
                if z == Stack {
                    g.push_to_stack(StackEntry::new(x, B));
                }
                fresh(g);
                assert_eq!(g.current_colors(x), Some(colors), "{z:?}")
            }
            let t = g.create_token_object_from_definition(&body, B, BF);
            fresh(g);
            assert_eq!(g.current_colors(t), Some(colors))
        }
        47773 | 47776 | 47780 => {
            let decline = c.id == 47773;
            for _ in 0..5 {
                g.create_object_from_definition(
                    &piece(Land).mana_cost(ManaCost::from_generic(0)).build(),
                    A,
                    GY,
                );
            }
            g.force_next_die_roll(1);
            g.force_next_die_roll(1);
            let x = start(g, c, vec![]);
            let k = g.object(x).unwrap().stable_id;
            assert!(
                requirements(g, c.def.spell_effect.as_ref().unwrap(), A, Some(x), None).is_empty()
            );
            d.no = decline;
            d.all = !decline;
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), if decline { 0 } else { 5 });
            assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()))
        }
        _ => unreachable!(),
    }
}
fn paired(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        47781 | 47782 => {
            let s = put(g, c);
            let x = typed(g, A, Subtype::Warrior);
            let mut ids = vec![s, x];
            let to = if c.id == 47781 {
                ids.push(typed(g, A, Subtype::Warrior));
                None
            } else {
                Some(AttackTarget::Planeswalker(walker(g)))
            };
            attacks(g, &ids, d, to);
            assert_eq!(g.stack.len(), 1);
            pop(g, d);
            assert_eq!(g.counter_count(s, PLUS), 1)
        }
        47783 => {
            let s = put(g, c);
            for p in [A, B] {
                g.create_object_from_definition(&piece(Artifact).build(), p, Library);
            }
            attacks(g, &[s], d, None);
            assert!(g.exile.is_empty());
            assert_eq!(g.counter_count(s, PLUS), 0);
            pop(g, d);
            assert_eq!(g.exile.len(), 2);
            assert_eq!(g.counter_count(s, PLUS), 2);
            assert!(g.stack.is_empty())
        }
        47809 => {
            let s = put(g, c);
            g.set_class_level(s, 3);
            let x = add(g, A, Creature);
            fresh(g);
            let before = (g.current_power(x), g.current_toughness(x));
            attacks(g, &[x], d, None);
            pop(g, d);
            assert_eq!(before, (g.current_power(x), g.current_toughness(x)));
            assert!(g.current_has_static_ability_id(
                x,
                ironsmith::static_abilities::StaticAbilityId::DoubleStrike
            ))
        }
        47833 => {
            put(g, c);
            let x = typed(g, A, Subtype::Egg);
            step(g, Step::BeginCombat, d);
            pop(g, d);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.current_power(tokens(g)[0]), Some(3))
        }
        47835 => {
            let s = g.create_object_from_definition(&c.def, B, BF);
            g.add_counters(s, PLUS, 1);
            let n = g.current_power(s).unwrap();
            let x = add(g, A, Creature);
            change(g, x, Modification::AddAbility(StaticAbility::flying()));
            attacks(g, &[x], d, None);
            remove(g, s);
            pop(g, d);
            assert_eq!(g.damage_on(x), n as u32)
        }
        47854 => {
            for f in &c.faces {
                g.register_linked_face_definition(f);
            }
            let s = put(g, c);
            let x = add(g, A, Creature);
            let y = g.create_object_from_definition(&real("Memnite"), A, BF);
            g.add_counters(y, PLUS, 3);
            let i=g.current_abilities(s).unwrap().iter().position(|a|matches!(&a.kind,AbilityKind::Activated(t) if t.keyword==Some(ironsmith_core::ActivatedAbilityKeyword::Craft))).unwrap();
            fund(g, "5");
            d.ids = vec![y];
            act(
                g,
                A,
                LegalAction::ActivateAbility {
                    source: s,
                    ability_index: i,
                },
                d,
            )
            .unwrap();
            d.ids.clear();
            d.targets = vec![O(x)];
            pop(g, d);
            drain(g, d);
            pop(g, d);
            assert_eq!(g.current_name(x).as_deref(), Some("Memnite"));
            assert_eq!(g.current_power(x), Some(1))
        }
        47864 => {
            let s = put(g, c);
            let x = add(g, B, Creature);
            apply(g, s, Effect::tap(ChooseSpec::SpecificObject(x)));
            drain(g, d);
            pop(g, d);
            assert_eq!(
                g.counter_count(s, CounterType::Named("palliation".into())),
                1
            );
            assert_eq!(g.counter_count(s, CounterType::Shield), 0)
        }
        47865 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(
                &piece(Creature)
                    .subtypes(vec![Subtype::Fungus, Subtype::Saproling])
                    .build(),
                A,
                BF,
            );
            ability(g, s, true, 1, vec![]);
            pop(g, d);
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_toughness(x), Some(7))
        }
        _ => unreachable!(),
    }
}

fn par(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        47903 | 47906 => {
            put(g, c);
            let def = piece(Creature)
                .subtypes(vec![Subtype::Dinosaur])
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let mut ids = vec![];
            for n in [2, 4] {
                let x = g.create_object_from_definition(
                    &piece(Artifact).mana_cost(ManaCost::from_generic(n)).build(),
                    A,
                    Library,
                );
                ids.push(g.object(x).unwrap().stable_id);
            }
            let x = g.create_object_from_definition(&def, A, Stack);
            let k = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, A));
            pop(g, d);
            drain(g, d);
            assert_eq!(g.stack.len(), 1);
            if c.id == 47906 {
                let z = g.find_object_by_stable_id(k).unwrap();
                g.add_counters(z, PLUS, 2);
                remove(g, z);
            }
            pop(g, d);
            let i = usize::from(c.id == 47906);
            assert!(matches!(
                g.object(g.find_object_by_stable_id(ids[i]).unwrap())
                    .unwrap()
                    .zone,
                Hand | Stack
            ));
            if !g.stack.is_empty() {
                pop(g, d)
            }
            if c.id == 47903 {
                let y = g.create_object_from_definition(&def, A, Stack);
                g.push_to_stack(StackEntry::new(y, A));
                pop(g, d);
                drain(g, d);
                assert!(g.stack.is_empty())
            }
        }
        47936 => {
            let x = add(g, B, Creature);
            let y = add(g, A, Creature);
            change(g, x, Modification::ChangeController(A));
            stock(g, Library, 3);
            start(g, c, vec![O(x), O(y)]);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            assert_eq!(g.player(A).unwrap().library.len(), 2);
            assert_eq!(g.player(B).unwrap().hand.len(), 1)
        }
        47938 => {
            let s = put(g, c);
            let n = g.current_power(s).unwrap();
            fund(g, "1ug");
            activate(g, s, d);
            pop(g, d);
            assert_eq!(g.current_power(s), Some(n + 1));
            assert_eq!(g.counter_count(s, PLUS), 0);
            fund(g, "wug");
            activate(g, s, d);
            pop(g, d);
            assert_eq!(g.counter_count(s, PLUS), 1)
        }
        47952 | 47953 => {
            if c.id == 47953 {
                stock(g, Library, 8);
                d.all = true;
                start(g, c, vec![]);
                pop(g, d);
                drain(g, d);
                assert_eq!(g.stack.len(), 1);
                pop(g, d);
                assert_eq!(g.exile.len(), 7);
                for &x in &g.exile {
                    assert!(g.is_face_down(x));
                    for p in [A, B] {
                        assert!(!g.can_player_look_at_face_down_exiled_card(x, p))
                    }
                }
            } else {
                let s = put(g, c);
                stock(g, Library, 1);
                apply(g, s, Effect::draw(1));
                assert_eq!(g.player(A).unwrap().library.len(), 1);
                assert!(g.player(A).unwrap().hand.is_empty())
            }
        }
        47955..=47960 => {
            let x = add(g, A, Creature);
            let a = put(g, c);
            attach(g, a, x);
            g.tap(x);
            if c.id == 47960 {
                apply(g, a, Effect::untap(ChooseSpec::SpecificObject(x)));
                assert!(!g.is_tapped(x));
            } else {
                if c.id == 47957 {
                    let b = put(g, c);
                    attach(g, b, x);
                }
                fund(g, "8");
                step(g, Step::Upkeep, d);
                assert_eq!(g.stack.len(), if c.id == 47957 { 2 } else { 1 });
                assert!(g.stack.iter().any(|e| e.object_id == a));
                d.no = c.id == 47955;
                pop(g, d);
                assert_eq!(g.is_tapped(x), d.no);
                if c.id == 47956 {
                    g.tap(x);
                    drain(g, d);
                    assert!(g.stack.is_empty() && g.is_tapped(x));
                }
            }
        }
        47988 => {
            put(g, c);
            stock(g, Library, 2);
            other(g, "Manifest Dread", vec![], d);
            drain(g, d);
            assert_eq!(g.stack.len(), 1);
            let x = *g
                .player(A)
                .unwrap()
                .graveyard
                .iter()
                .find(|&&x| g.object_has_card_type(x, Artifact))
                .unwrap();
            remove(g, x);
            pop(g, d);
            assert!(g.player(A).unwrap().hand.is_empty())
        }
        47996 => {
            let s = put(g, c);
            stock(g, Library, 4);
            for _ in 0..4 {
                add(g, B, Artifact);
            }
            for i in 0..4 {
                let mut cs = CombatState::default();
                cs.attackers.push(AttackerInfo {
                    creature: s,
                    target: AttackTarget::Player(B),
                });
                g.turn.phase = Phase::Combat;
                g.combat = Some(cs);
                damage(g, d);
                assert_eq!(g.stack.len(), usize::from(i < 3));
                if i < 3 {
                    pop(g, d);
                }
            }
        }
        48002 | 48003 => {
            let same = c.id == 48002;
            let x = add(g, A, Creature);
            let a = g.create_object_from_definition(&c.def, if same { A } else { B }, BF);
            attach(g, a, x);
            if same {
                g.player_mut(A).unwrap().life = 2;
            }
            attacks(g, &[x], d, None);
            pop(g, d);
            sba(g);
            assert_eq!(g.player(A).unwrap().life, if same { 2 } else { 18 });
            assert_eq!(g.player(B).unwrap().life, if same { 20 } else { 22 });
        }
        48009 => {
            let x = add(g, B, Creature);
            let a = put(g, c);
            attach(g, a, x);
            step(g, Step::Upkeep, d);
            pop(g, d);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.current_controller(tokens(g)[0]), Some(A))
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let g = &mut game();
    let d = &mut Pick::default();
    match c.scenario.as_str() {
        "out" => out(c, g, d),
        "over" => over(c, g, d),
        "pain" => pain(c, g, d),
        "paired" => paired(c, g, d),
        "par" => par(c, g, d),
        _ => unreachable!(),
    }
}

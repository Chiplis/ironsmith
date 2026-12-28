//! Parch through Phyrexian Gremlins.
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
    last: bool,
    scries: usize,
    choices: Vec<(PlayerId, usize, usize)>,
}
impl DecisionMaker for Pick {
    fn decide_partition(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        assert_eq!(c.cards.len(), 1);
        self.scries += 1;
        self.choices.push((
            c.player,
            g.battlefield.len(),
            g.player(A).unwrap().hand.len(),
        ));
        vec![]
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Blinkmoth Nexus".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description == "Blinkmoth Nexus")
        {
            return vec![o.index];
        }
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && o.description
                    .to_lowercase()
                    .contains("protection from black")
        }) {
            return vec![o.index];
        }
        if self.last && c.max == 1 && !c.options.is_empty() {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        First.decide_options(g, c)
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        vec![Color::Blue; c.count as usize]
    }
    fn decide_order(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.choices.push((
            c.player,
            g.battlefield.len(),
            g.player(A).unwrap().hand.len(),
        ));
        c.items.iter().map(|v| v.0).collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        if self.targets.len() == 1
            && c.requirements.len() == 1
            && c.requirements[0].legal_targets.len() == 1
            && !c.requirements[0].legal_targets.contains(&self.targets[0])
        {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)))
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.choices.push((
            c.player,
            g.battlefield.len(),
            g.player(A).unwrap().hand.len(),
        ));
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
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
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
use ironsmith::{ColorSet, ManaSymbol};
fn actions(g: &GameState, x: ObjectId, mana: bool) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| match a {
            LegalAction::ActivateManaAbility { source, .. } => mana && *source == x,
            LegalAction::ActivateAbility { source, .. } => !mana && *source == x,
            _ => false,
        })
        .collect()
}
fn mana(g: &mut GameState, x: ObjectId, d: &mut Pick) {
    let a = actions(g, x, true).remove(0);
    act(g, A, a, d).unwrap()
}
fn enters(g: &mut GameState, c: &Case, d: &mut Pick) -> ObjectId {
    let x = start(g, c, vec![]);
    let k = g.object(x).unwrap().stable_id;
    pop(g, d);
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&id));
    drain(g, d);
    id
}
fn path(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        48017 | 48018 => {
            let x = g.create_object_from_definition(
                &piece(Creature).color_indicator(ColorSet::BLUE).build(),
                B,
                BF,
            );
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "1r");
            d.targets = vec![O(x)];
            cast(g, s, d);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize][..]));
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            pop(g, d);
            assert_eq!(g.damage_on(x), 2)
        }
        48054 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            attach(g, s, x);
            stock(g, Library, 1);
            d.no = true;
            step(g, Step::Upkeep, d);
            pop(g, d);
            assert_eq!(g.current_power(x), Some(5))
        }
        48082 => {
            let s = put(g, c);
            g.set_class_level(s, 3);
            let x = add(g, A, Creature);
            stock(g, Hand, 1);
            d.targets = vec![O(x)];
            attacks(g, &[x], d, None);
            stock(g, Hand, 2);
            pop(g, d);
            assert_eq!(g.current_power(x), Some(5));
            stock(g, Hand, 1);
            fresh(g);
            assert_eq!(g.current_power(x), Some(5))
        }
        48132 => {
            let s = put(g, c);
            let faces = subject(
                &json!({"route":"kytheon-hero-of-akros","faces":["Kytheon, Hero of Akros","Gideon, Battle-Forged"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f)
            }
            let x = g.create_object_from_definition(&faces[0], A, GY);
            ability(g, s, true, 0, vec![O(x)]);
            pop(g, d);
            assert_eq!(g.counter_count(s, PLUS), 1);
            let a = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(t) = a.kind {
                        Some(t.is_loyalty_ability())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(a, vec![false, false])
        }
        48140 | 48141 | 48143 | 48146 => {
            let s = put(g, c);
            g.untap(s);
            let mut cmd = piece(Creature)
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
                .build();
            if c.id == 48141 {
                cmd = named("tetsuko-umezawa-fugitive", "Tetsuko Umezawa, Fugitive");
            } else if c.id == 48140 {
                cmd.card.subtypes.push(Subtype::Elf);
            }
            let commander =
                g.create_object_from_definition(&cmd, A, if c.id == 48141 { Hand } else { BF });
            g.set_as_commander(commander, A);
            if c.id == 48140 {
                g.create_object_from_definition(&real("Mana Reflection"), A, BF);
            }
            stock(g, Library, 3);
            fresh(g);
            mana(g, s, d);
            let n = if c.id == 48140 { 2 } else { 1 };
            assert_eq!(g.player(A).unwrap().mana_pool.total(), n);
            if c.id == 48146 {
                change(g, commander, Modification::AddSubtypes(vec![Subtype::Elf]));
            }
            let x = if c.id == 48141 {
                assert_eq!(g.player(A).unwrap().mana_pool.blue, 1);
                fund(g, "1");
                g.turn.priority_player = Some(A);
                commander
            } else {
                g.create_object_from_definition(
                    &piece(Creature)
                        .subtypes(vec![Subtype::Elf])
                        .mana_cost(ManaCost::from_generic(n))
                        .build(),
                    A,
                    Hand,
                )
            };
            cast(g, x, d);
            drain(g, d);
            assert_eq!(
                g.stack.len(),
                if c.id == 48143 { 1 } else { 1 + n as usize }
            );
            while g.stack.len() > 1 {
                pop(g, d)
            }
            assert_eq!(d.scries, if c.id == 48143 { 0 } else { n as usize })
        }
        48151 => {
            let s = put(g, c);
            assert!(actions(g, s, true).is_empty());
            change(g, s, Modification::AddCardTypes(vec![Kindred]));
            change(g, s, Modification::AddSubtypes(vec![Subtype::Eldrazi]));
            mana(g, s, d);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
            assert!(g.is_tapped(s))
        }
        48154 => {
            put(g, c);
            let x = add(g, A, Creature);
            attacks(g, &[x], d, None);
            let y = add(g, A, Creature);
            g.combat.as_mut().unwrap().attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            drain(g, d);
            assert_eq!(g.stack.len(), 1);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().life, 22)
        }
        48155 => {
            put(g, c);
            g.player_mut(A).unwrap().life = 18;
            let x = add(g, A, Creature);
            change(g, x, Modification::AddAbility(StaticAbility::lifelink()));
            let b = g.create_object_from_definition(
                &piece(Creature)
                    .power_toughness(PowerToughness::fixed(6, 7))
                    .build(),
                B,
                BF,
            );
            attacks(g, &[x], d, None);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().life, 19);
            blocks(g, vec![(b, x)]);
            damage(g, d);
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.damage_on(x), 6);
            assert_eq!(g.current_toughness(x), Some(7))
        }
        48164 => {
            put(g, c);
            put(g, c);
            stock(g, Library, 2);
            let h = g.create_object_from_definition(&piece(Creature).build(), A, Hand);
            let x = g.move_object_by_effect(h, BF).unwrap();
            drain(g, d);
            assert_eq!(g.stack.len(), 2);
            pop(g, d);
            assert_eq!(g.counter_count(x, PLUS), 1);
            assert_eq!(g.stack.len(), 1);
            pop(g, d);
            assert_eq!(g.counter_count(x, PLUS), 2)
        }
        _ => unreachable!(),
    }
}

fn shoot(g: &mut GameState, x: ObjectId, d: &mut Pick) -> ObjectId {
    let card = g.create_object_from_definition(&real("Lightning Bolt"), A, Hand);
    fund(g, "r");
    let k = g.object(card).unwrap().stable_id;
    d.targets = vec![O(x)];
    cast(g, card, d);
    let bolt = g.find_object_by_stable_id(k).unwrap();
    drain(g, d);
    bolt
}
fn peace(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        48206 => {
            put(g, c);
            g.create_object_from_definition(&real("Rest in Peace"), A, BF);
            for _ in 0..3 {
                g.create_object_from_definition(&piece(Land).build(), B, Library);
            }
            stock(g, Library, 4);
            d.targets = vec![P(B)];
            step(g, Step::Upkeep, d);
            pop(g, d);
            assert_eq!(g.exile.len(), 3);
            assert!(g.player(A).unwrap().hand.is_empty())
        }
        48230 => {
            let x = add(g, B, Creature);
            d.targets = vec![O(x)];
            let s = enters(g, c, d);
            pop(g, d);
            assert!(!g.battlefield.contains(&x));
            drain(g, d);
            pop(g, d);
            assert_eq!(g.counter_count(s, PLUS), 1);
            assert_eq!(g.exile.len(), 1)
        }
        48240 => {
            put(g, c);
            g.create_object_from_definition(&c.def, A, Library);
            d.all = true;
            enters(g, c, d);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        48264 => {
            let x = g.create_object_from_definition(&c.def, B, BF);
            let y = g.create_token_object_from_definition(&c.def, B, BF);
            shoot(g, x, d);
            assert_eq!(g.stack.len(), 3);
            pop(g, d);
            pop(g, d);
            assert_eq!(g.counter_count(y, PLUS), 2)
        }
        48271 => {
            let x = add(g, A, Creature);
            attacks(g, &[x], d, None);
            damage(g, d);
            g.combat = None;
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "1w");
            cast(g, s, d);
            pop(g, d);
            assert!(!g.can_attack(x))
        }
        48272 => {
            let g = &mut table(3);
            let ids = [A, B, PlayerId(2)].map(|p| add(g, p, Creature));
            start(g, c, vec![]);
            pop(g, d);
            for (i, x) in ids.into_iter().enumerate() {
                fresh(g);
                assert_eq!(g.can_attack(x), i == 2);
                g.next_turn();
            }
        }
        48273 | 48279 => {
            let x = add(g, A, Creature);
            g.remove_summoning_sickness(x);
            if c.id == 48273 {
                start(g, c, vec![]);
                pop(g, d);
            } else {
                put(g, c);
            }
            ironsmith::turn::advance_phase(g).unwrap();
            assert_eq!(g.turn.phase, Phase::Combat);
            if g.turn.step.is_none() {
                g.turn.step = Some(Step::BeginCombat);
            }
            ironsmith::turn::advance_step(g).unwrap();
            assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
            fresh(g);
            assert!(!g.can_attack(x))
        }
        48276 => {
            let s = put(g, c);
            g.add_counters(s, CounterType::Named("peace".into()), 12)
                .unwrap();
            step(g, Step::Upkeep, d);
            assert_eq!(g.stack.len(), 1);
            let mut control = g.clone();
            pop(&mut control, d);
            assert!(!control.player(B).unwrap().is_in_game(), "while present");
            remove(g, s);
            pop(g, d);
            assert!(!g.player(B).unwrap().is_in_game(), "after leaving")
        }
        48307 => {
            for modified in [false, true] {
                let g = &mut game();
                let s = put(g, c);
                let x = add(g, A, Creature);
                if modified {
                    g.add_counters(x, PLUS, 1);
                }
                let a = g.create_object_from_definition(&real("Holy Strength"), A, Hand);
                fund(g, "w");
                d.targets = vec![O(x)];
                cast(g, a, d);
                drain(g, d);
                assert_eq!(
                    g.stack.iter().filter(|e| e.object_id == s).count(),
                    usize::from(modified)
                );
            }
        }
        48342 => {
            let a = named("alhammarret-s-archive", "Alhammarret's Archive");
            g.create_object_from_definition(&a, A, BF);
            stock(g, Library, 8);
            start(g, c, vec![P(A)]);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 8);
            assert_eq!(g.player(A).unwrap().life, 10)
        }
        48361 => {
            let x = add(g, A, Artifact);
            remove(g, x);
            put(g, c);
            step(g, Step::End, d);
            pop(g, d);
            assert!(g.current_has_subtype(tokens(g)[0], Subtype::Pegasus))
        }
        48363 => {
            let x = add(g, A, Creature);
            let k = g.object(x).unwrap().stable_id;
            g.add_counters(x, PLUS, 2);
            let a = g.create_object_from_definition(&real("Holy Strength"), A, BF);
            let ak = g.object(a).unwrap().stable_id;
            let e = g.create_object_from_definition(&real("Bonesplitter"), A, BF);
            attach(g, a, x);
            attach(g, e, x);
            let s = g.create_object_from_definition(&c.faces[1], A, Stack);
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![O(x)]));
            pop(g, d);
            sba(g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(x, y);
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.counter_count(y, PLUS), 0);
            assert_eq!(
                g.object(g.find_object_by_stable_id(ak).unwrap())
                    .unwrap()
                    .zone,
                GY
            );
            assert!(g.battlefield.contains(&e) && g.object(e).unwrap().attached_to.is_none())
        }
        _ => unreachable!(),
    }
}

fn pest(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        48390 => {
            for right in [true, false] {
                let g = &mut game();
                let x = g.create_object_from_definition(&real("Flying Men"), A, BF);
                let s = put(g, c);
                attach(g, s, x);
                fund(g, if right { "u" } else { "g" });
                step(g, Step::Upkeep, d);
                pop(g, d);
                assert_eq!(g.battlefield.contains(&x), right)
            }
        }
        48403 => {
            for add_late in [true, false] {
                let g = &mut game();
                let x = add(g, B, Creature);
                stock(g, Library, 1);
                let y = if add_late {
                    None
                } else {
                    Some(typed(g, A, Subtype::Faerie))
                };
                start(g, c, vec![O(x)]);
                if let Some(y) = y {
                    remove(g, y);
                } else {
                    typed(g, A, Subtype::Faerie);
                }
                pop(g, d);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(add_late));
            }
        }
        48409 => {
            let s = put(g, c);
            stock(g, Library, 3);
            let y = g.create_object_from_definition(&real("Memnite"), A, Library);
            let k = g.object(y).unwrap().stable_id;
            let expensive = piece(Artifact).mana_cost(ManaCost::from_generic(9)).build();
            g.create_object_from_definition(&expensive, A, Library);
            fund(g, "3");
            activate(g, s, d);
            put(g, c);
            d.all = true;
            pop(g, d);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Stack
            )
        }
        48451 => {
            for _ in 0..2 {
                g.create_object_from_definition(&real("Forest"), A, Library);
            }
            stock(g, Library, 4);
            start(g, c, vec![]);
            d.all = true;
            pop(g, d);
            assert_eq!(d.scries, 1);
            assert_eq!(d.choices.last(), Some(&(A, 1, 1)));
            assert!(g.is_tapped(g.battlefield[0]))
        }
        48535 => {
            let ids = [0; 4].map(|_| put(g, c));
            for _ in 0..50 {
                g.create_object_from_definition(&piece(Artifact).build(), B, Library);
            }
            d.targets = vec![P(B)];
            d.all = true;
            activate(g, ids[0], d);
            assert!(
                ids.iter()
                    .all(|&x| g.is_tapped(x) && actions(g, x, false).is_empty())
            );
            pop(g, d);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 12)
        }
        48538 => {
            let s = enters(g, c, d);
            remove(g, s);
            pop(g, d);
            assert!(g.current_has_subtype(tokens(g)[0], Subtype::Detective))
        }
        48561 => {
            let x = add(g, B, Artifact);
            let s = g.create_object_from_definition(&c.def, A, Stack);
            g.push_to_stack(StackEntry::new(s, A).with_x(3).with_targets(vec![O(x)]));
            pop(g, d);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(tokens(g).len(), 6)
        }
        48565 => {
            let pest = piece(Creature).subtypes(vec![Subtype::Pest]).build();
            for before in [true, false] {
                let g = &mut game();
                put(g, c);
                if before {
                    g.create_token_object_from_definition(&pest, A, BF);
                }
                step(g, Step::Upkeep, d);
                assert_eq!(g.stack.len(), usize::from(!before));
                if !before {
                    g.create_token_object_from_definition(&pest, A, BF);
                    pop(g, d)
                }
                assert_eq!(tokens(g).len(), 1)
            }
        }
        48575 => {
            let s = put(g, c);
            fund(g, "4");
            stock(g, GY, 3);
            g.create_object_from_definition(&piece(Creature).build(), B, GY);
            let n = actions(g, s, false).len();
            stock(g, GY, 1);
            assert_eq!(actions(g, s, false).len(), n + 1)
        }
        48577 | 48850 => {
            let x = if c.id == 48577 {
                let x = put(g, c);
                for _ in 0..2 {
                    ability(g, x, true, 0, vec![]);
                    pop(g, d);
                }
                x
            } else {
                let x = add(g, A, Creature);
                for _ in 0..2 {
                    let s = put(g, c);
                    attach(g, s, x);
                }
                x
            };
            let p = g.current_power(x).unwrap();
            attacks(g, &[x], d, None);
            damage(g, d);
            assert_eq!(g.player(B).unwrap().poison_counters as i32, p);
            assert_eq!(g.player(B).unwrap().life, 20)
        }
        48623 => {
            let x = g.create_object_from_definition(&real("Blinkmoth Nexus"), A, BF);
            fund(g, "1");
            assert!(!actions(g, x, false).is_empty());
            enters(g, c, d);
            pop(g, d);
            assert!(actions(g, x, false).is_empty());
            mana(g, x, d);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2)
        }
        48666 => {
            let x = put(g, c);
            let bolt = shoot(g, x, d);
            assert_eq!(g.stack.len(), 2);
            let y = g.create_object_from_definition(&real("Counterspell"), A, Stack);
            g.push_to_stack(StackEntry::new(y, A).with_targets(vec![O(bolt)]));
            pop(g, d);
            assert_eq!(g.stack.len(), 1);
            assert!(g.battlefield.contains(&x));
            pop(g, d);
            assert!(!g.battlefield.contains(&x))
        }
        48688 => {
            let s = enters(g, c, d);
            let x = g.create_object_from_definition(
                &piece(Creature).color_indicator(ColorSet::BLACK).build(),
                B,
                BF,
            );
            assert_eq!(g.counter_count(s, PLUS), 3);
            g.push_to_stack(StackEntry::ability(
                x,
                B,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificObject(s))],
            ));
            pop(g, d);
            assert_eq!(g.damage_on(s), 0);
            assert_eq!(g.counter_count(s, PLUS), 3)
        }
        48695 => {
            put(g, c);
            let body = piece(Creature).build();
            let x = g.create_object_from_definition(&body, A, BF);
            let t = g.create_token_object_from_definition(&body, A, BF);
            fresh(g);
            assert_eq!((g.current_power(x), g.current_power(t)), (Some(2), Some(3)))
        }
        _ => unreachable!(),
    }
}

fn phantom(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        48717 | 48721 | 48724 | 48725 => {
            let g = &mut table(3);
            let land = matches!(c.id, 48721 | 48724);
            let x = if land {
                let x = g.create_object_from_definition(&real("Forest"), A, BF);
                change(g, x, Modification::AddCardTypes(vec![Creature]));
                change(
                    g,
                    x,
                    Modification::SetPowerToughness {
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                        power: 2.into(),
                        toughness: 2.into(),
                    },
                );
                x
            } else {
                g.create_object_from_definition(&real("Grave Titan"), A, BF)
            };
            d.targets = vec![O(x)];
            let s = enters(g, c, d);
            pop(g, d);
            assert!(g.exile.len() == 1);
            d.targets.clear();
            attacks(g, &[s], d, None);
            d.last = c.id == 48725;
            pop(g, d);
            let t = tokens(g)[0];
            assert!(g.is_tapped(t));
            let atk = g
                .combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .find(|a| a.creature == t);
            if land {
                assert!(atk.is_none());
                assert!(g.current_has_card_type(t, Land));
                assert!(!g.current_has_subtype(t, Subtype::Illusion));
                step(g, Step::EndCombat, d);
                pop(g, d);
                assert!(!g.battlefield.contains(&t))
            } else {
                assert!(g.current_has_subtype(t, Subtype::Illusion));
                let target = atk.unwrap().target.clone();
                if c.id == 48725 {
                    assert_eq!(target, AttackTarget::Player(PlayerId(2)))
                }
                drain(g, d);
                assert_eq!(g.stack.len(), 1, "only Grave Titan's entry should trigger");
                pop(g, d);
                assert_eq!(tokens(g).len(), 3)
            }
        }
        48743 => {
            let g = &mut table(3);
            for p in [B, PlayerId(2)] {
                add(g, p, Creature);
                add(g, p, Creature);
            }
            let s = put(g, c);
            ability(g, s, false, 0, vec![]);
            pop(g, d);
            assert_eq!(d.choices, vec![(B, 5, 0), (PlayerId(2), 5, 0)]);
            assert_eq!(g.battlefield.len(), 3)
        }
        48759 | 48760 => {
            let s = put(g, c);
            let x = if c.id == 48759 {
                put(g, c)
            } else {
                add(g, A, Creature)
            };
            attacks(g, &[s, x], d, None);
            if c.id == 48759 {
                assert_eq!(g.stack.len(), 2);
                for e in &g.stack {
                    assert_eq!(e.targets, vec![O(if e.object_id == s { x } else { s })])
                }
                pop(g, d);
            } else {
                remove(g, s);
            }
            pop(g, d);
            assert!(!g.can_be_blocked(x));
            if c.id == 48759 {
                assert!(!g.can_be_blocked(s))
            }
        }
        48761 => {
            let s = put(g, c);
            g.create_object_from_definition(&piece(Artifact).build(), B, Library);
            for n in 0..3 {
                ability(g, s, true, n, vec![P(B)]);
                assert_eq!(g.stack.last().unwrap().target_assignments.len(), 1);
                pop(g, d);
            }
            assert_eq!(tokens(g).len(), 1);
            assert_eq!(g.player(B).unwrap().life, 22);
            assert!(!g.battlefield.contains(&s))
        }
        48771 | 48772 => {
            let s = put(g, c);
            for _ in 0..12 {
                g.create_object_from_definition(&piece(Artifact).build(), B, Library);
            }
            let x = if c.id == 48771 {
                g.create_object_from_definition(
                    &piece(Enchantment)
                        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue; 5]))
                        .build(),
                    A,
                    BF,
                );
                fresh(g);
                assert!(g.current_has_card_type(s, Creature));
                s
            } else {
                add(g, A, Creature)
            };
            g.remove_summoning_sickness(x);
            d.targets = vec![P(B)];
            activate(g, x, d);
            if c.id == 48772 {
                g.add_counters(x, PLUS, 2);
            }
            let n = g.current_toughness(x).unwrap();
            if c.id == 48772 {
                remove(g, x);
            }
            pop(g, d);
            assert_eq!(g.player(B).unwrap().graveyard.len(), n as usize)
        }
        _ => unreachable!(),
    }
}
fn phyrexian(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        48879..=48882 => {
            let n = if c.id == 48882 { 1 } else { 2 };
            let mut xs = vec![];
            for _ in 0..n {
                let witness = if c.id == 48879 {
                    let id = g.create_object_from_definition(&real("Blood Artist"), A, BF);
                    g.add_counters(id, PLUS, 6).unwrap();
                    id
                } else {
                    g.create_object_from_definition(
                        &piece(Creature)
                            .power_toughness(PowerToughness::fixed(6, 6))
                            .build(),
                        A,
                        BF,
                    )
                };
                xs.push(witness);
            }
            let s = enters(g, c, d);
            assert_eq!(g.stack.len(), 1);
            assert!(xs.iter().all(|x| g.battlefield.contains(x)));
            // Dreadnought can normally count itself toward twelve.
            if c.id == 48882 {
                change(
                    g,
                    s,
                    Modification::SetPowerToughness {
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                        power: 1.into(),
                        toughness: 1.into(),
                    },
                );
                assert_eq!(g.current_power(s), Some(1));
            }
            if c.id == 48880 {
                remove(g, s);
            }
            d.ids = xs.clone();
            pop(g, d);
            assert_eq!(g.battlefield.contains(&s), matches!(c.id, 48879 | 48881));
            assert!(xs.iter().all(|x| g.battlefield.contains(x) == (n == 1)));
            if c.id == 48879 {
                assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(g, &mut q).unwrap();
                for id in xs {
                    assert_eq!(
                        q.entries.iter().filter(|e| e.source == id).count(),
                        2,
                        "both Artists see both deaths"
                    );
                }
            }
        }
        48893 => {
            let x = g.create_object_from_definition(&c.def, B, BF);
            shoot(g, x, d);
            assert_eq!(g.stack.len(), 2);
            g.add_counters(x, PLUS, 2);
            let n = g.current_power(x).unwrap();
            remove(g, x);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().life, 20 - n);
            assert_eq!(g.stack.len(), 1)
        }
        48897 | 48898 | 48900 | 48901 => {
            let s = put(g, c);
            g.remove_summoning_sickness(s);
            let x = match c.id {
                48898 => {
                    change(g, s, Modification::AddCardTypes(vec![Artifact]));
                    s
                }
                48900 => {
                    let x = add(g, A, Creature);
                    change(g, x, Modification::AddCardTypes(vec![Artifact]));
                    x
                }
                _ => add(g, A, Artifact),
            };
            if c.id == 48897 {
                g.tap(x);
            }
            d.targets = vec![O(x)];
            activate(g, s, d);
            pop(g, d);
            assert!(g.is_tapped(x) && g.is_tapped(s));
            if c.id == 48900 {
                change(g, x, Modification::RemoveCardTypes(vec![Artifact]));
                assert!(!g.current_has_card_type(x, Artifact));
            }
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(g);
            assert!(g.is_tapped(x));
            if x != s {
                assert!(!g.is_tapped(s));
            }
            apply(g, s, Effect::untap(ChooseSpec::SpecificObject(x)));
            assert!(!g.is_tapped(x))
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let g = &mut game();
    let d = &mut Pick::default();
    match c.scenario.as_str() {
        "path" => path(c, g, d),
        "peace" => peace(c, g, d),
        "pest" => pest(c, g, d),
        "phantom" => phantom(c, g, d),
        "phyrexian" => phyrexian(c, g, d),
        _ => unreachable!(),
    }
}

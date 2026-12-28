//! Phyrexian Hydra through Port Razer.
use super::myriad::{act, fund};
use super::*;
use CardType::*;
use Target::{Object as O, Player as P};
use Zone::{Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction,
    ManaCost, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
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
    decisions::context::{ColorsContext, DistributeContext, NumberContext, SelectOptionsContext},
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
    x: u32,
    divided: bool,
    menus: Vec<(PlayerId, Vec<String>)>,
    seen: Vec<ObjectId>,
    who: Vec<PlayerId>,
    life: Vec<i32>,
    modes: Vec<usize>,
    partition: usize,
    repeat_cost: usize,
    reverse_order: bool,
    skip_targets: bool,
}
impl DecisionMaker for Pick {
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.life.push(g.player(A).unwrap().life);
        self.x.clamp(c.min, c.max)
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert!(!self.divided);
        self.divided = true;
        assert_eq!(c.min_per_target, 1);
        assert_eq!(c.total, self.x);
        if c.targets.len() == 1 {
            vec![(self.targets[0], self.x)]
        } else {
            vec![(self.targets[0], 1), (self.targets[1], self.x - 1)]
        }
    }
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.partition = c.cards.len();
        vec![]
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        _: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        self.seen.extend(ids)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.menus.push((
            c.player,
            c.options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.clone())
                .collect(),
        ));
        if self.repeat_cost > 0 && c.description.starts_with("Choose optional costs") {
            let cost = c.options.iter().find(|o| o.legal && o.repeatable).unwrap();
            return vec![cost.index; self.repeat_cost];
        }
        if let Some(o) = c.options.iter().find(|o| {
            o.legal
                && (o.object_id.is_some_and(|x| self.ids.contains(&x))
                    || o.description.eq_ignore_ascii_case("flying"))
        }) {
            return vec![o.index];
        }
        if !self.modes.is_empty()
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains("entwine"))
        {
            return vec![o.index];
        }
        if !self.modes.is_empty() && c.description.to_lowercase().contains("mode") {
            return self.modes.clone();
        }
        if self.last
            && c.max == 1
            && c.options.len() > 1
            && !c.options.iter().any(|o| o.description == "Confirm payment")
        {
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
        self.who.push(c.player);
        let mut ids = First.decide_order(g, c);
        if self.reverse_order {
            ids.reverse();
        }
        ids
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.who.push(c.player);
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.skip_targets {
            assert!(c.requirements.iter().all(|r| r.min_targets == 0));
            return vec![];
        }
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
        self.who.push(c.player);
        self.seen.extend(c.candidates.iter().map(|v| v.id));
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
fn castable(g: &GameState, s: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==s))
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
use ironsmith::{ManaSymbol, static_abilities::StaticAbilityId as Key};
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
fn spell(g: &mut GameState, def: &CardDefinition, ts: Vec<Target>, d: &mut Pick) {
    let s = g.create_object_from_definition(def, A, Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
    pop(g, d)
}
fn wound(g: &mut GameState, src: ObjectId, x: ObjectId, n: i32, d: &mut Pick) {
    g.push_to_stack(StackEntry::ability(
        src,
        B,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(x))],
    ));
    pop(g, d)
}
fn hydra(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        48905 | 48973 | 48981 => {
            let mut results = vec![];
            for last in [false, true] {
                let g = &mut game();
                let d = &mut Pick {
                    last,
                    ..Default::default()
                };
                let s = put(g, c);
                let x = add(g, B, Creature);
                apply(
                    g,
                    s,
                    Effect::prevent_damage(3, ChooseSpec::SpecificObject(s), Until::EndOfTurn),
                );
                wound(g, x, s, 3, d);
                assert_eq!(g.damage_on(s), 0);
                assert!(
                    d.menus
                        .iter()
                        .any(|(who, opts)| *who == A && opts.len() >= 2)
                );
                drain(g, d);
                results.push(match c.id {
                    48973 => g.stack.len() as u32,
                    48905 => g.counter_count(s, CounterType::MinusOneMinusOne),
                    _ => g.counter_count(s, PLUS),
                });
            }
            results.sort();
            assert_eq!(results, vec![0, if c.id == 48973 { 1 } else { 3 }])
        }
        48922 => {
            let x = g.create_object_from_definition(&real("Sol Ring"), B, BF);
            d.ids = vec![x];
            let s = enters(g, c, d);
            assert_eq!(g.current_name(s), g.current_name(x));
            assert!(g.current_has_card_type(s, Artifact) && !g.current_has_card_type(s, Creature))
        }
        48934 | 48959 => {
            let s = put(g, c);
            if c.id == 48959 {
                fund(g, "2b");
                activate(g, s, d);
                pop(g, d);
                assert!(g.current_has_card_type(s, Creature));
            }
            let a = add(g, A, Artifact);
            let b = add(g, A, Artifact);
            let z = add(g, A, Artifact);
            let x = add(g, B, Creature);
            wound(g, x, s, 3, d);
            drain(g, d);
            if c.id == 48959 {
                remove(g, s);
                d.ids = vec![a, b, z]
            } else {
                d.ids = vec![s, a, b]
            }
            pop(g, d);
            assert!(
                !g.battlefield.contains(&s)
                    && !g.battlefield.contains(&a)
                    && !g.battlefield.contains(&b)
            );
            assert_eq!(g.battlefield.contains(&z), c.id == 48934)
        }
        48939 => {
            g.create_object_from_definition(&real("Festering Goblin"), A, BF);
            add(g, B, Creature);
            start(g, c, vec![]);
            pop(g, d);
            assert!(g.stack.is_empty());
            let t = tokens(g)[0];
            drain(g, d);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            pop(g, d);
            assert_eq!(g.current_power(t), Some(1))
        }
        48950 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            ability(g, s, false, 0, vec![O(x)]);
            pop(g, d);
            remove(g, s);
            g.next_turn();
            fresh(g);
            assert!(g.current_has_card_type(x, Artifact));
            assert_eq!(g.counter_count(x, PLUS), 1)
        }
        48958 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            let y = add(g, A, Creature);
            change(g, x, Modification::AddAbility(StaticAbility::flying()));
            d.targets = vec![O(x), O(y)];
            fund(g, "2");
            activate(g, s, d);
            change(g, x, Modification::RemoveAllAbilities);
            assert!(!g.current_has_static_ability_id(x, Key::Flying));
            pop(g, d);
            assert!(g.current_has_static_ability_id(y, Key::Flying))
        }
        48997 => {
            let s = put(g, c);
            let x = add(g, A, Artifact);
            change(g, x, Modification::ChangeController(B));
            assert_eq!(g.current_controller(x), Some(B));
            g.move_object_by_effect(x, GY).unwrap();
            drain(g, d);
            assert_eq!(g.stack[0].object_id, s);
            d.no = true;
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        49041 => {
            let x = typed(g, A, Subtype::Dragon);
            let y = add(g, A, Creature);
            let z = add(g, B, Creature);
            stock(g, Library, 4);
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "1g");
            d.targets = vec![O(y), O(z)];
            d.ids = vec![x];
            cast(g, s, d);
            remove(g, x);
            pop(g, d);
            assert_eq!(g.damage_on(z), 2);
            assert_eq!(d.partition, 2)
        }
        49047 => {
            g.create_object_from_definition(&real("Fiery Emancipation"), A, BF);
            let x = g.create_object_from_definition(
                &piece(Creature)
                    .power_toughness(PowerToughness::fixed(3, 3))
                    .build(),
                B,
                BF,
            );
            start(g, c, vec![O(x)]);
            pop(g, d);
            assert_eq!(g.damage_on(x), 9);
            assert_eq!(g.player(B).unwrap().life, 14)
        }
        49098 => {
            add(g, A, Land);
            stock(g, Library, 7);
            start(g, c, vec![]);
            add(g, A, Land);
            pop(g, d);
            d.seen.sort();
            d.seen.dedup();
            assert_eq!(d.seen.len(), 4);
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn pit(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        49145 => {
            put(g, c);
            let x = g.create_object_from_definition(
                &piece(Creature)
                    .card_types(vec![Creature, Enchantment])
                    .build(),
                A,
                Hand,
            );
            let y = g.move_object_by_effect(x, BF).unwrap();
            d.targets = vec![O(y)];
            drain(g, d);
            pop(g, d);
            assert_eq!(g.current_power(y), Some(3))
        }
        49156 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            ability(g, s, true, 0, vec![O(x)]);
            pop(g, d);
            let options = d
                .menus
                .iter()
                .flat_map(|(_, v)| v.iter())
                .map(|v| v.to_lowercase())
                .collect::<Vec<_>>();
            for n in [
                "artifact",
                "battle",
                "creature",
                "enchantment",
                "instant",
                "kindred",
                "land",
                "planeswalker",
                "sorcery",
            ] {
                assert!(options.contains(&n.to_owned()), "{options:?}")
            }
            for n in ["basic", "legendary", "halfling", "aura", "forest"] {
                assert!(!options.contains(&n.to_owned()))
            }
        }
        49181 => {
            put(g, c);
            let x = add(g, A, Creature);
            spell(
                g,
                &named("lifecrafter-s-gift", "Lifecrafter's Gift"),
                vec![O(x)],
                d,
            );
            assert_eq!(g.counter_count(x, PLUS), 4)
        }
        49192 => {
            let x = g.create_object_from_definition(&real("Sol Ring"), A, BF);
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
            d.ids = vec![x];
            let s = enters(g, c, d);
            assert_eq!(g.current_name(s), Some("Sol Ring".into()));
            assert!(
                !g.current_has_card_type(s, Creature) && !g.current_has_subtype(s, Subtype::Pirate)
            );
            change(g, s, Modification::AddCardTypes(vec![Creature]));
            change(
                g,
                s,
                Modification::SetPowerToughness {
                    sublayer: ironsmith::continuous::PtSublayer::Setting,
                    power: 2.into(),
                    toughness: 2.into(),
                },
            );
            assert!(!g.current_has_subtype(s, Subtype::Pirate));
            stock(g, Library, 1);
            attacks(g, &[s], d, None);
            damage(g, d);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        49208 => {
            let s = put(g, c);
            g.remove_summoning_sickness(s);
            let x = g.create_object_from_definition(
                &named("loot-the-pathfinder", "Loot, the Pathfinder"),
                A,
                BF,
            );
            fund(g, "2g");
            activate(g, s, d);
            pop(g, d);
            let LegalAction::ActivateManaAbility { ability_index, .. } =
                actions(g, x, true).remove(0)
            else {
                unreachable!()
            };
            ironsmith::special_actions::perform_activate_mana_ability(g, A, x, ability_index, d)
                .unwrap();
            assert!(g.is_tapped(x));
            drain(g, d);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            g.untap(x);
            stock(g, Library, 7);
            activate(g, x, d);
            drain(g, d);
            assert_eq!(g.stack.len(), 2)
        }
        49212 | 49213 => {
            let blue = c.id == 49213;
            let x = g.create_object_from_definition(
                &piece(Creature)
                    .color_indicator(if blue {
                        ironsmith::ColorSet::BLUE
                    } else {
                        ironsmith::ColorSet::COLORLESS
                    })
                    .build(),
                A,
                GY,
            );
            if blue {
                d.targets = vec![O(x)]
            } else {
                d.skip_targets = true;
            }
            let s = enters(g, c, d);
            if !g.stack.is_empty() {
                pop(g, d);
            }
            assert_eq!(g.exile.len(), usize::from(blue));
            g.untap(s);
            let a = actions(g, s, true);
            if blue {
                act(g, A, a.last().unwrap().clone(), d).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
                let y = g.create_object_from_definition(
                    &piece(Artifact)
                        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]))
                        .build(),
                    A,
                    Hand,
                );
                assert!(castable(g, y));
            } else if a.len() == 1 {
                mana(g, s, d);
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 1)
            } else {
                act(g, A, a.last().unwrap().clone(), d).unwrap();
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0)
            }
        }
        49222 => {
            let s = enters(g, c, d);
            assert_eq!(g.stack[0].targets, vec![O(s)]);
            pop(g, d);
            assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 1)
        }
        49231 | 49234 => {
            let x = g.create_object_from_definition(&real("Doomed Traveler"), A, BF);
            stock(g, Library, 2);
            let take = c.id == 49231;
            d.no = !take;
            d.ids = vec![x];
            start(g, c, vec![]);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(take));
            assert!(g.stack.is_empty());
            drain(g, d);
            assert_eq!(g.stack.len(), usize::from(take));
            assert_ne!(g.battlefield.contains(&x), take)
        }
        49259 | 49260 | 49263 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(&real("Bonesplitter"), A, BF);
            let y = add(g, A, Creature);
            attach(g, x, y);
            g.remove_summoning_sickness(x);
            let z = add(g, A, Artifact);
            remove(g, z);
            d.targets = vec![O(x)];
            step(g, Step::End, d);
            pop(g, d);
            sba(g);
            assert!(g.current_has_card_type(x, Creature));
            assert!(g.object(x).unwrap().attached_to.is_none());
            assert_eq!(g.current_power(x), Some(3));
            assert!(
                g.current_abilities(x)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a.kind, AbilityKind::Activated(_)))
            );
            if c.id == 49263 {
                g.turn.phase = Phase::FirstMain;
                g.turn.step = None;
                let mut cs = CombatState::default();
                let mut q = TriggerQueue::new();
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                ironsmith::apply_attacker_declarations(
                    g,
                    &mut cs,
                    &mut q,
                    &[ironsmith::AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(B),
                    }],
                )
                .unwrap();
                assert!(g.is_tapped(x));
            }
            assert!(g.battlefield.contains(&s))
        }
        _ => unreachable!(),
    }
}

fn plague(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        49270 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            ability(g, s, true, 0, vec![O(x)]);
            pop(g, d);
            assert_eq!(g.current_power(x), Some(2));
            attacks(g, &[x], d, None);
            damage(g, d);
            assert_eq!(g.player(B).unwrap().life, 14)
        }
        49277 => {
            let mut values = vec![];
            for last in [true, false] {
                let g = &mut game();
                let s = g.create_object_from_definition(&c.def, B, BF);
                let y = g.create_object_from_definition(
                    &named("alhammarret-s-archive", "Alhammarret's Archive"),
                    A,
                    BF,
                );
                fresh(g);
                let d = &mut Pick {
                    last,
                    ..Default::default()
                };
                g.push_to_stack(StackEntry::ability(y, A, vec![Effect::gain_life(3)]));
                pop(g, d);
                assert!(d.menus.iter().any(|(p, m)| *p == A && m.len() >= 2));
                values.push(g.player(A).unwrap().life);
                assert!(g.battlefield.contains(&s));
            }
            values.sort();
            assert_eq!(values, vec![14, 17])
        }
        49280 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(
                &piece(Creature)
                    .power_toughness(PowerToughness::fixed(0, 6))
                    .build(),
                B,
                BF,
            );
            attacks(g, &[s], d, None);
            blocks(g, vec![(x, s)]);
            damage(g, d);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 2);
            assert_eq!(g.stack.len(), 1);
            d.who.clear();
            pop(g, d);
            assert!(g.battlefield.contains(&x));
            assert!(d.who.contains(&B) || d.menus.iter().any(|(p, _)| *p == B));
            assert_eq!(g.player(B).unwrap().mana_pool.total(), 0)
        }
        49289 | 49290 => {
            let g = &mut table(3);
            let s = put(g, c);
            let k = g.object(s).unwrap().stable_id;
            d.targets = vec![P(B)];
            stock(g, Hand, 2);
            activate(g, s, d);
            pop(g, d);
            let early = c.id == 49290;
            if early {
                g.mark_player_lost(B).unwrap();
            }
            g.next_turn();
            step(g, Step::Upkeep, d);
            if !early {
                pop(g, d);
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(y).unwrap().zone, BF);
                assert_eq!(g.current_controller(y), Some(B));
                g.mark_player_lost(B).unwrap();
            }
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                if early { GY } else { Zone::Exile }
            )
        }
        49302 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(&real("Memnite"), B, BF);
            attacks(g, &[s], d, None);
            let mut cs = g.combat.take().unwrap();
            g.turn.step = Some(Step::DeclareBlockers);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::apply_blocker_declarations(
                g,
                &mut cs,
                &mut q,
                &[ironsmith::decision::BlockerDeclaration {
                    blocker: x,
                    blocking: s,
                }],
                B,
            )
            .unwrap();
            g.combat = Some(cs);
            put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
            pop(g, d);
            sba(g);
            assert!(!g.battlefield.contains(&x));
            damage(g, d);
            assert_eq!(g.player(B).unwrap().life, 20)
        }
        49310 => {
            let s = enters(g, c, d);
            let k = g.object(s).unwrap().stable_id;
            pop(g, d);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                GY
            )
        }
        49317 => {
            let a = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "3u");
            cast(g, a, d);
            pop(g, d);
            drain(g, d);
            if !g.stack.is_empty() {
                pop(g, d)
            }
            let x = g.create_object_from_definition(&real("Sol Ring"), A, Hand);
            fund(g, "1");
            cast(g, x, d);
            drain(g, d);
            assert_eq!(g.stack.len(), 1);
            assert!(tokens(g).is_empty())
        }
        49335 => {
            for p in [A, B] {
                g.create_object_from_definition(&real("Forest"), p, GY);
            }
            g.create_object_from_definition(&real("Blinkmoth Nexus"), B, GY);
            g.create_object_from_definition(&real("Amulet of Vigor"), A, BF);
            start(g, c, vec![]);
            pop(g, d);
            assert_eq!(g.battlefield.iter().filter(|&&i| g.is_tapped(i)).count(), 2);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            drain(g, d);
            assert_eq!(g.stack.len(), 1);
            pop(g, d);
            assert_eq!(g.battlefield.iter().filter(|&&i| g.is_tapped(i)).count(), 1)
        }
        49337 | 49338 => {
            for n in [3, 4, 5] {
                let g = &mut game();
                let s = put(g, c);
                let xs = (0..n).map(|_| add(g, A, Creature)).collect::<Vec<_>>();
                d.no = true;
                step(g, Step::Upkeep, d);
                assert_eq!(g.stack.len(), usize::from(n >= 4));
                if n >= 4 {
                    remove(g, xs[0]);
                    pop(g, d);
                }
                assert_eq!(g.battlefield.contains(&s), n != 5);
                if n == 5 {
                    assert!(g.battlefield.is_empty())
                }
            }
        }
        _ => unreachable!(),
    }
}
fn plane(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        49346 => {
            put(g, c);
            for t in [Artifact, Enchantment] {
                let a = g.create_object_from_definition(
                    &piece(t)
                        .card_types(vec![t, Creature])
                        .mana_cost(ManaCost::from_generic(2))
                        .build(),
                    A,
                    Hand,
                );
                assert!(castable(g, a));
                let b = g.create_object_from_definition(
                    &piece(t).mana_cost(ManaCost::from_generic(2)).build(),
                    A,
                    Hand,
                );
                assert!(!castable(g, b));
            }
        }
        49361 => {
            let s = put(g, c);
            spell(g, &real("Disenchant"), vec![O(s)], d);
            drain(g, d);
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            assert!(g.exile.is_empty())
        }
        49368 | 49370 => {
            let s = put(g, c);
            let x = g.create_object_from_definition(&real("Opt"), B, Hand);
            let k = g.object(x).unwrap().stable_id;
            stock(g, Library, 3);
            ability(g, s, true, 0, vec![P(B)]);
            pop(g, d);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&y));
            remove(g, s);
            assert!(castable(g, y));
            if c.id == 49368 {
                step(g, Step::End, d);
                pop(g, d)
            } else {
                cast(g, y, d);
                pop(g, d);
            }
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                if c.id == 49368 { Hand } else { GY }
            )
        }
        49373 | 49376 => {
            let s = put(g, c);
            stock(g, Library, 4);
            let cost = c.id == 49376;
            let x = g.create_object_from_definition(
                &real(if cost { "Deadly Dispute" } else { "Memnite" }),
                A,
                Library,
            );
            let k = g.object(x).unwrap().stable_id;
            let y = add(g, A, Creature);
            d.ids = vec![y];
            apply(g, s, Effect::scry(1));
            drain(g, d);
            pop(g, d);
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Stack
            );
            if cost {
                assert!(!g.battlefield.contains(&y));
            }
            pop(g, d);
            apply(g, s, Effect::scry(1));
            drain(g, d);
            assert!(g.stack.is_empty())
        }
        49396..=49398 => {
            let s = g.create_object_from_definition(&c.faces[1], A, BF);
            let x = add(g, A, Creature);
            let y = add(g, A, Creature);
            g.tap(y);
            fresh(g);
            for tapped in [false, true] {
                if tapped {
                    g.tap(s);
                    fresh(g);
                }
                assert_eq!(g.current_power(y), Some(3));
                assert_eq!(g.current_toughness(x), Some(7))
            }
            attacks(g, &[x], d, None);
            assert_eq!(g.stack.len(), 1);
            d.no = true;
            pop(g, d);
            assert!([s, x, y].iter().all(|&i| !g.is_tapped(i)))
        }
        49401 => {
            let x = g.create_object_from_definition(
                &piece(Sorcery)
                    .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Red]))
                    .build(),
                B,
                Stack,
            );
            g.object_mut(x).unwrap().x_value = Some(5);
            g.push_to_stack(StackEntry::new(x, B).with_x(5));
            start(g, c, vec![O(x)]);
            pop(g, d);
            assert!(g.stack.is_empty());
            g.next_turn();
            g.next_turn();
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.mark_main_phase_started();
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
            put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
            pop(g, d);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 6)
        }
        49403 | 49404 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            let b = add(g, B, Creature);
            attach(g, s, x);
            attacks(g, &[x], d, None);
            pop(g, d);
            blocks(g, vec![(b, x)]);
            d.targets = vec![O(b)];
            activate(g, s, d);
            let live = c.id == 49403;
            remove(g, if live { s } else { b });
            let n = g.irreversible_random_count();
            pop(g, d);
            if live {
                assert!(!g.battlefield.contains(&b) || g.damage_on(b) == 1);
                assert!(g.irreversible_random_count() > n);
            } else {
                assert_eq!(g.irreversible_random_count(), n)
            }
        }
        _ => unreachable!(),
    }
}

fn plow(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        49458 => {
            let x = add(g, B, Land);
            let y = g.create_object_from_definition(&real("Forest"), B, BF);
            let mut tops = vec![];
            for reverse in [false, true] {
                let mut h = g.clone();
                d.who.clear();
                d.reverse_order = reverse;
                start(&mut h, c, vec![O(x), O(y)]);
                pop(&mut h, d);
                assert!(d.who.contains(&B));
                let lib = &h.player(B).unwrap().library;
                assert_eq!(lib.len(), 2);
                assert!(h.player(A).unwrap().library.is_empty());
                tops.push(h.current_name(*lib.last().unwrap()).unwrap());
            }
            assert_ne!(tops[0], tops[1]);
        }
        49459 | 49460 => {
            let m = g.create_object_from_definition(&real("Storm-Kiln Artist"), A, BF);
            let x = add(g, A, Creature);
            let y = add(g, A, Creature);
            stock(g, Library, 6);
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "1b");
            let loses = c.id == 49460;
            d.x = 2;
            d.repeat_cost = 2;
            d.ids = vec![if loses { m } else { x }, y];
            cast(g, s, d);
            d.ids.clear();
            drain(g, d);
            assert!(!g.battlefield.contains(&y));
            for _ in 0..12 {
                if g.stack.is_empty() {
                    break;
                }
                pop(g, d);
                drain(g, d);
            }
            assert!(g.stack.is_empty());
            assert_eq!(g.player(A).unwrap().life, 17);
            assert_eq!(tokens(g).len(), if loses { 0 } else { 3 })
        }
        49478 | 49479 => {
            let x = add(g, A, Creature);
            let y = add(g, A, Creature);
            stock(g, Library, 6);
            let s = g.create_object_from_definition(&c.def, A, Hand);
            fund(g, "1bb");
            // Announce the base mode. Paying entwine then expands it to both.
            d.modes = vec![0];
            d.x = 4;
            cast(g, s, d);
            assert_eq!(g.player(A).unwrap().life, 20);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
            assert!(d.life.is_empty());
            d.all = true;
            pop(g, d);
            assert!(d.life.contains(&26));
            assert_eq!(g.player(A).unwrap().life, 22);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(g.exile.len(), 3)
        }
        49503 => {
            put(g, c);
            for p in [A, B] {
                let x = g.create_object_from_definition(&piece(Creature).build(), p, Hand);
                g.move_object_by_effect(x, BF).unwrap();
                drain(g, d);
                pop(g, d);
                assert_eq!(g.player(p).unwrap().life, 19)
            }
        }
        49504 => {
            let x = add(g, B, Creature);
            d.targets = vec![O(x)];
            let s = enters(g, c, d);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            apply(g, s, Effect::gain_life(1));
            pop(g, d);
            assert_eq!(g.current_toughness(x), Some(2))
        }
        49510 => {
            for monstrous in [false, true] {
                let g = &mut game();
                let s = put(g, c);
                let x = add(g, B, Enchantment);
                if monstrous {
                    fund(g, "4rg");
                    activate(g, s, d);
                    pop(g, d);
                }
                attacks(g, &[s], d, None);
                damage(g, d);
                assert_eq!(g.stack.len(), usize::from(monstrous));
                if monstrous {
                    assert_eq!(g.stack[0].targets, vec![O(x)]);
                    remove(g, s);
                    pop(g, d);
                    assert!(!g.battlefield.contains(&x));
                }
            }
        }
        49558 => {
            let s = put(g, c);
            stock(g, Library, 2);
            g.add_counters(s, PLUS, 2);
            let x = g.create_object_from_definition(&real("Sol Ring"), B, Hand);
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 1);
            let a = ironsmith::compute_legal_actions(g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                .unwrap();
            act(g, B, a, d).unwrap();
            drain(g, d);
            assert_eq!(g.stack.len(), 2);
            remove(g, s);
            pop(g, d);
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        49565 => {
            put(g, c);
            stock(g, Library, 1);
            let x = g.create_object_from_definition(&real("Gemrazer"), A, Hand);
            fund(g, "2g");
            cast(g, x, d);
            drain(g, d);
            assert_eq!(g.stack.len(), 2);
            pop(g, d);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            let y = g.create_object_from_definition(&real("Opt"), A, Hand);
            fund(g, "u");
            g.turn.priority_player = Some(A);
            assert!(castable(g, y));
            cast(g, y, d);
            assert_eq!(g.stack.len(), 2)
        }
        _ => unreachable!(),
    }
}
fn poly(c: &Case, g: &mut GameState, d: &mut Pick) {
    match c.id {
        49580 | 49581 | 49584 | 49585 => {
            let g = &mut table(3);
            let s = put(g, c);
            let x = add(g, B, Creature);
            let y = add(g, PlayerId(2), Creature);
            if c.id == 49580 {
                change(g, s, Modification::AddAbility(StaticAbility::infect()));
            }
            d.targets = vec![O(x), O(y)];
            d.x = 3;
            fund(g, "6g");
            activate(g, s, d);
            pop(g, d);
            drain(g, d);
            assert_eq!(g.counter_count(s, PLUS), 3);
            assert!(d.divided);
            assert_eq!(
                g.stack[0].target_distributions[0].allocations,
                vec![(O(x), 1), (O(y), 2)]
            );
            if c.id == 49581 {
                remove(g, x);
            }
            pop(g, d);
            if c.id == 49580 {
                assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1);
                assert_eq!(g.counter_count(y, CounterType::MinusOneMinusOne), 2);
                assert_eq!(g.damage_on(s), 1)
            } else {
                assert_eq!(g.damage_on(y), 2);
                if c.id != 49581 {
                    assert_eq!(g.damage_on(x), 1)
                }
                assert_eq!(g.damage_on(s), if c.id == 49581 { 2 } else { 4 })
            }
        }
        49644 => {
            let s = put(g, c);
            let x = add(g, B, Creature);
            let y = add(g, B, Creature);
            assert!(g.set_face_down(x));
            fresh(g);
            attacks(g, &[s], d, None);
            g.turn.step = Some(Step::DeclareBlockers);
            let cs = g.combat.clone().unwrap();
            for t in [x, y] {
                assert_eq!(
                    ironsmith::combat_state::declare_blockers(g, &mut cs.clone(), vec![(t, s)])
                        .is_ok(),
                    t == y
                )
            }
        }
        49671 => {
            put(g, c);
            add(g, A, Creature);
            let src = add(g, A, Artifact);
            apply(
                g,
                src,
                Effect::sacrifice(ironsmith::ObjectFilter::creature(), 2),
            );
            drain(g, d);
            assert_eq!(g.stack.len(), 2);
            pop(g, d);
            pop(g, d);
            assert_eq!(g.player(B).unwrap().life, 18);
            assert_eq!(g.player(A).unwrap().life, 22)
        }
        49689 => {
            let s = put(g, c);
            let x = add(g, A, Creature);
            spell(g, &real("Momentary Blink"), vec![O(x)], d);
            assert_eq!(g.battlefield.len(), 2);
            drain(g, d);
            assert_eq!(g.stack.len(), 1);
            pop(g, d);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.battlefield.len(), 1)
        }
        49694 => {
            let s = put(g, c);
            let w = add(g, B, Planeswalker);
            g.add_counters(w, CounterType::Loyalty, 10);
            attacks(g, &[s], d, None);
            damage(g, d);
            pop(g, d);
            assert!(!g.is_tapped(s));
            g.combat = None;
            attacks(g, &[s], d, Some(AttackTarget::Planeswalker(w)));
            assert_eq!(
                g.combat.as_ref().unwrap().attackers[0].target,
                AttackTarget::Planeswalker(w)
            )
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let g = &mut game();
    let d = &mut Pick::default();
    match c.scenario.as_str() {
        "hydra" => hydra(c, g, d),
        "pit" => pit(c, g, d),
        "plague" => plague(c, g, d),
        "plane" => plane(c, g, d),
        "plow" => plow(c, g, d),
        "poly" => poly(c, g, d),
        _ => unreachable!(),
    }
}

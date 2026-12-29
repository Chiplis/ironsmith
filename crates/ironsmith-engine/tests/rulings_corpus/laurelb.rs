//! Mockingbird through Moonsilver Key.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AttackTarget,
    CardType::*,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, StaticAbility, Step,
    Subtype, Supertype, Target, TriggerQueue, Until, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::AttachmentTarget::Object,
    resolution::ResolutionProgram as Program,
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace('\'',"-").replace(' ',"-"),"faces":[n]}))
        .remove(0)
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn put(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, A, Zone::Battlefield)
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let e = StackEntry::new(x, A);
    if ts.is_empty() {
        g.push_to_stack(e)
    } else {
        aim(g, e, d.spell_effect.as_ref().unwrap(), ts)
    }
    resolve(g)
}
fn card(types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Artifact, Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn unit(g: &mut GameState, types: &[Subtype]) -> ObjectId {
    put(g, &card(types))
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    let k = key(g, x);
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g);
    g.refresh_continuous_state().unwrap();
    let x = now(g, k);
    assert!(g.battlefield.contains(&x));
    x
}
fn sba(g: &mut GameState) {
    ironsmith::game_loop::check_and_apply_sbas_with(g, &mut TriggerQueue::new(), &mut First)
        .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn make(n: &str, types: &[CardType], ts: &[Subtype], legend: bool) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(types.to_vec())
        .subtypes(ts.to_vec());
    if legend {
        b = b.supertypes(vec![Supertype::Legendary]);
    }
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 3));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn legend_body() -> CardDefinition {
    make("Legend", &[Creature], &[], true)
}
fn upkeep(g: &mut GameState, p: PlayerId) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn from(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize) {
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn cast_action(g: &GameState, s: ObjectId) -> Option<LegalAction> {
    let menu = if g.object(s).unwrap().zone == Zone::Command {
        ironsmith::decision::compute_commander_actions(g, A)
    } else {
        compute_legal_actions(g, A)
    };
    menu.unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==s))
}
const BF: Zone = Zone::Battlefield;
const GY: Zone = Zone::Graveyard;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn inert(ts: &[CardType]) -> CardDefinition {
    make("Typed", ts, &[], false)
}
fn stock(g: &mut GameState, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&inert(&[Land]), A, Zone::Library);
    }
}
fn activate(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
fn zone(g: &GameState, k: StableId) -> Zone {
    g.object(now(g, k)).unwrap().zone
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
}
const EX: Zone = Zone::Exile;
const L: Zone = Zone::Library;
const H: Zone = Zone::Hand;
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.turn_number = 2;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g
}
fn play(g: &mut GameState, id: ObjectId) {
    let a = cast_action(&*g, id).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn use_now(g: &mut GameState, x: ObjectId) {
    let a = activate(g, x).unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn end(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn effect(g: &mut GameState, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, A, vec![e]));
    resolve(g);
}
fn simple_spell() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Metal")
        .card_types(vec![Artifact])
        .mana_cost(ManaCost::from_generic(1))
        .build()
}
fn move_all(g: &mut GameState, from: Zone, to: Zone) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::move_to_zone(
            ironsmith::ChooseSpec::All(ironsmith::ObjectFilter::default().in_zone(from)),
            to,
            false,
        )],
    ));
    resolve(g);
}
fn batch(g: &mut GameState, defs: &[(&CardDefinition, PlayerId)], from: Zone) -> Vec<ObjectId> {
    let keys = defs
        .iter()
        .map(|&(d, p)| {
            let id = g.create_object_from_definition(d, p, from);
            g.object(id).unwrap().stable_id
        })
        .collect::<Vec<_>>();
    move_all(g, from, BF);
    keys.iter()
        .zip(defs)
        .map(|(&key, &(_, p))| {
            let x = g.find_object_by_stable_id(key).expect("missing card");
            assert!(g.battlefield.contains(&x));
            assert_eq!(g.current_controller(x), Some(p));
            x
        })
        .collect()
}
fn combat_damage(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    let mut co = CombatState::default();
    for &x in ids {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.combat = Some(co.clone());
    let ev = execute_combat_damage_step(g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn advance(g: &mut GameState, from: TurnRunnerState, to: TurnRunnerState) {
    let mut runner = TurnRunner::from_state_for_sync(from);
    let mut q = TriggerQueue::new();
    runner.advance(g, &mut q).unwrap();
    assert_eq!(runner.state().sync_name(), to.sync_name());
}
use ironsmith::{
    AttackerInfo, TurnRunner, TurnRunnerState,
    decisions::context::{SelectOptionsContext, TargetsContext},
    game_loop::{execute_combat_damage_step, queue_combat_damage_triggers},
};
struct CopyChoice(ObjectId);
impl DecisionMaker for CopyChoice {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if c.candidates.iter().any(|a| a.legal && a.id == self.0) {
            vec![self.0]
        } else {
            First.decide_objects(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(a) = c
            .options
            .iter()
            .find(|a| a.legal && a.object_id == Some(self.0))
        {
            vec![a.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn bird(c: &Case) {
    for n in [2, 3] {
        let mut g = game();
        let d = CardDefinitionBuilder::new(CardId::new(), "Three")
            .card_types(vec![Creature])
            .mana_cost(ManaCost::from_generic(3))
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        let donor = put(&mut g, &d);
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let k = key(&g, x);
        let o = g.object_mut(x).unwrap();
        o.x_value = Some(1);
        o.mana_spent_to_cast.add(ironsmith::ManaSymbol::Blue, 1);
        o.mana_spent_to_cast
            .add(ironsmith::ManaSymbol::Colorless, n - 1);
        o.caster_mana_spent_to_cast = Some(n);
        g.push_to_stack(StackEntry::new(x, A).with_x(1));
        resolve_stack_entry_with(&mut g, &mut CopyChoice(donor))
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap();
        assert_eq!(
            g.current_name(now(&g, k)).as_deref(),
            Some(if n == 3 { "Three" } else { "Mockingbird" })
        );
    }
}
fn moderation(c: &Case) {
    let mut g = game();
    stock(&mut g, 3);
    let x = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "1wu");
    play(&mut g, x);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    assert!(g.player(A).unwrap().hand.is_empty());
    let mut h = game();
    put(&mut h, &c.def);
    stock(&mut h, 3);
    let x = h.create_object_from_definition(&simple_spell(), A, H);
    fund(&mut h, "1");
    play(&mut h, x);
    assert_eq!(h.stack.len(), 2);
    resolve(&mut h);
    assert_eq!(h.player(A).unwrap().hand.len(), 1);
}
fn mog(c: &Case) {
    for kind in [Creature, Artifact] {
        let mut g = three();
        let x = put(&mut g, &c.def);
        for (p, t) in [(A, Creature), (B, Artifact), (C, kind)] {
            g.create_object_from_definition(&inert(&[t]), p, H);
            g.create_object_from_definition(&simple_spell(), p, L);
        }
        let q = end(&mut g);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        for p in [A, B, C] {
            assert_eq!(g.player(p).unwrap().graveyard.len(), 1);
        }
        assert_eq!(tokens(&g).len(), 1);
        assert_eq!(
            g.object(tokens(&g)[0])
                .unwrap()
                .counters
                .get(&PLUS)
                .copied(),
            Some(1)
        );
    }
}
fn assassin(c: &Case) {
    struct Order(Vec<PlayerId>);
    impl DecisionMaker for Order {
        fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
            self.0.push(c.player);
            First.decide_targets(g, c)
        }
    }
    let mut g = game();
    let x = put(&mut g, &c.def);
    g.remove_summoning_sickness(x);
    let y = g.create_object_from_definition(&inert(&[Creature]), B, BF);
    let a = activate(&g, x).unwrap();
    let mut dm = Order(vec![]);
    act(&mut g, A, a, &mut dm).unwrap();
    assert_eq!(dm.0, [A, B]);
    assert_eq!(g.stack.last().unwrap().targets.len(), 2);
    assert!(g.battlefield.contains(&y));
}
fn bomb(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let d = inert(&[Creature]);
    batch(&mut g, &[(&d, A), (&d, B)], GY);
    let q = pending(&mut g);
    from(&mut g, q, x, 2);
    assert_eq!(g.stack.len(), 2);
    if c.id == 43121 {
        g.move_object_by_effect(x, GY).unwrap();
    }
    for n in [37, 34] {
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life + g.player(B).unwrap().life, n);
    }
}
fn conscript(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let d = if yes {
            fixture("Ornithopter")
        } else {
            simple_spell()
        };
        let s = g.create_object_from_definition(&d, A, H);
        fund(&mut g, "1");
        play(&mut g, s);
        resolve(&mut g);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.remove_summoning_sickness(x);
        assert_eq!(super::myriad::attacks(&g, &[(x, B)]), yes);
    }
}
fn clash(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let fanatic = c.id == 43123;
    let y = if fanatic {
        x
    } else {
        put(&mut g, &inert(&[Artifact, Creature]))
    };
    let k = key(&g, y);
    let b = g.create_object_from_definition(&fixture("Craw Wurm"), B, BF);
    if fanatic {
        assert!(activate(&g, x).is_some());
    }
    let mut co = CombatState::default();
    if !fanatic {
        co.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    co.attackers.push(AttackerInfo {
        creature: y,
        target: AttackTarget::Player(B),
    });
    co.blockers.insert(y, vec![b]);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(co.clone());
    let p = g.current_power(x).unwrap();
    let ev = execute_combat_damage_step(&mut g, &co, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(&mut g, &ev, &mut q);
    ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(zone(&g, k), GY);
    if fanatic {
        assert!(activate(&g, x).is_none());
    } else {
        assert_eq!(g.player(B).unwrap().life, 20 - p);
        from(&mut g, q, x, 1);
        resolve(&mut g);
        if c.id == 43172 {
            assert_eq!(zone(&g, k), BF);
        } else {
            assert_eq!(g.current_power(x), Some(p + 2));
            assert_eq!(g.player(B).unwrap().life, 20 - p);
        }
    }
}
fn salvage(c: &Case) {
    let mut g = game();
    let disk = put(&mut g, &fixture("Nevinyrral's Disk"));
    let k = key(&g, disk);
    if c.id == 43134 {
        let a = put(&mut g, &fixture("Mountain"));
        let b = g.create_object_from_definition(&fixture("Island"), B, BF);
        let s = g.create_object_from_definition(&c.def, A, H);
        play(&mut g, s);
        for y in [a, b] {
            g.move_object_by_effect(y, GY).unwrap();
        }
        resolve(&mut g);
        assert_eq!(zone(&g, k), GY);
    } else {
        let s = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "3r");
        assert!(cast_action(&g, s).is_some());
        change(
            &mut g,
            disk,
            Modification::AddAbility(StaticAbility::indestructible()),
        );
        let y = unit(&mut g, &[]);
        use_now(&mut g, disk);
        assert_eq!(zone(&g, k), BF);
        resolve(&mut g);
        assert!(!g.battlefield.contains(&y));
        assert_eq!(zone(&g, k), BF);
    }
}
fn mold(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    let y = put(&mut g, &c.def);
    move_all(&mut g, BF, GY);
    trigger(&mut g);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), 1);
    let z = g.battlefield[0];
    assert!(![x, y].contains(&z));
    for _ in 0..2 {
        g.create_object_from_definition(&inert(&[Creature]), A, GY);
    }
    resolve(&mut g);
    assert!(g.battlefield.contains(&z));
    assert_eq!(g.battlefield.len(), 3);
}
fn birth(c: &Case) {
    let mut both = [false; 2];
    for seed in 1..=32 {
        let mut g = game();
        g.set_random_seed(seed);
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let k = key(&g, x);
        g.push_to_stack(StackEntry::new(x, A));
        resolve(&mut g);
        assert_eq!(tokens(&g).len(), 2);
        let z = zone(&g, k);
        assert!(matches!(z, H | GY));
        both[(z == H) as usize] = true;
        if z == H {
            assert!(g.player(A).unwrap().graveyard.is_empty());
        }
    }
    assert_eq!(both, [true, true]);
}
fn collapse(c: &Case) {
    let mut g = game();
    let b = put(&mut g, &inert(&[Creature]));
    let a = put(&mut g, &simple_spell());
    let x = unit(&mut g, &[]);
    let y = g.move_object_by_effect(x, GY).unwrap();
    g.move_object_by_effect(y, EX).unwrap();
    trigger(&mut g);
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "br");
    play(&mut g, s);
    assert_eq!(
        g.stack.last().unwrap().chosen_modes.as_deref(),
        Some(&[0usize, 1][..])
    );
    resolve(&mut g);
    assert!(!g.battlefield.contains(&b) && !g.battlefield.contains(&a));
}
fn frame(c: &Case) {
    let mut g = game();
    let y = put(&mut g, &inert(&[Creature]));
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "1r");
    assert!(cast_action(&g, s).is_none());
    let x = unit(&mut g, &[]);
    play(&mut g, s);
    resolve(&mut g);
    assert!(g.battlefield.contains(&y) && !g.battlefield.contains(&x));
}
fn inferno(c: &Case) {
    let mut g = game();
    let land = put(&mut g, &fixture("Mountain"));
    let m = g.create_object_from_definition(&fixture("Mountain"), A, L);
    let k = key(&g, m);
    let x = enter(&mut g, &c.def);
    trigger(&mut g);
    assert_eq!(g.stack.len(), 1);
    g.move_object_by_effect(x, GY).unwrap();
    trigger(&mut g);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert!(!g.battlefield.contains(&land));
    assert_eq!(zone(&g, k), L);
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
    assert!(g.is_tapped(now(&g, k)));
}
fn sentry(c: &Case) {
    let mut both = [false; 2];
    let clone = fixture("Clone");
    for seed in 1..=32 {
        let mut g = game();
        g.set_random_seed(seed);
        let x = enter(&mut g, &c.def);
        let id = g.create_object_from_definition(&clone, A, Zone::Stack);
        let k = key(&g, id);
        g.push_to_stack(StackEntry::new(id, A));
        resolve_stack_entry_with(&mut g, &mut CopyChoice(x))
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap();
        let y = now(&g, k);
        assert_eq!(g.current_name(x), g.current_name(y));
        let p = g.current_power(y).unwrap();
        assert!(matches!(p, 2 | 5));
        both[(p == 5) as usize] = true;
    }
    assert_eq!(both, [true, true]);
}
fn craving(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &fixture("Ajani's Pridemate"));
    let k = key(&g, x);
    spell(&mut g, &c.def, vec![Target::Object(x)]);
    assert_eq!(g.player(A).unwrap().life, 22);
    let mut q = pending(&mut g);
    ironsmith::game_loop::check_and_apply_sbas_with(&mut g, &mut q, &mut First).unwrap();
    from(&mut g, q, x, 1);
    assert_eq!(zone(&g, k), GY);
    resolve(&mut g);
    assert_eq!(zone(&g, k), GY);
}
fn unity(c: &Case) {
    use ironsmith::{
        decisions::context::{BooleanContext, PartitionContext},
        effects::VoteOption,
    };
    struct Observe(Vec<PlayerId>);
    impl DecisionMaker for Observe {
        fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
            c.can_accept
        }
        fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
            assert_eq!(c.cards.len(), 2);
            self.0.push(c.player);
            vec![]
        }
    }
    let mut g = game();
    g.turn.active_player = B;
    let x = put(&mut g, &c.def);
    for p in [A, B] {
        for _ in 0..2 {
            g.create_object_from_definition(&simple_spell(), p, L);
        }
    }
    effect(
        &mut g,
        Effect::vote(
            vec![
                VoteOption::new("one", vec![Effect::gain_life(1)]),
                VoteOption::new("two", vec![Effect::gain_life(2)]),
            ],
            0,
        ),
    );
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    let mut dm = Observe(vec![]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(dm.0, [B, A]);
}
fn reckon(c: &Case) {
    let mut g = game();
    let t = unit(&mut g, &[]);
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    e.chosen_modes = Some(vec![0]);
    aim(
        &mut g,
        e,
        c.def.spell_effect.as_ref().unwrap(),
        vec![Target::Object(t)],
    );
    spell(&mut g, &fixture("Twincast"), vec![Target::Object(s)]);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(
        g.stack.last().unwrap().chosen_modes.as_deref(),
        Some(&[0usize][..])
    );
    resolve(&mut g);
    assert!(!g.battlefield.contains(&t));
}
fn silence(c: &Case) {
    use TurnRunnerState::*;
    let mut g = game();
    if c.id == 43319 {
        advance(&mut g, BeginCombat, BeginCombatPriority);
    }
    spell(
        &mut g,
        &c.def,
        vec![Target::Player(if c.id == 43318 { B } else { A })],
    );
    match c.id {
        43318 => {
            advance(&mut g, BeginCombat, BeginCombatPriority);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.turn.active_player = B;
            advance(&mut g, BeginCombat, BeginCombatPriority);
        }
        43319 => {
            assert_eq!(g.turn.phase, Phase::Combat);
            advance(&mut g, BeginCombatPriority, DeclareAttackersDecision);
        }
        _ => {
            advance(&mut g, BeginCombat, NextMain);
            g.turn.phase = Phase::NextMain;
            g.turn_store.additional_phases.push(Phase::Combat);
            advance(&mut g, NextMainPriority, BeginCombat);
            advance(&mut g, BeginCombat, BeginCombatPriority);
        }
    }
}
fn mentor(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    fund(&mut g, "2");
    for i in 1..=2 {
        let s = g.create_object_from_definition(&simple_spell(), A, H);
        play(&mut g, s);
        assert_eq!(g.stack.len(), i + 2);
        while !g.stack.is_empty() {
            resolve(&mut g);
        }
        let mut powers = tokens(&g)
            .into_iter()
            .map(|t| g.current_power(t).unwrap())
            .collect::<Vec<_>>();
        powers.sort();
        assert_eq!(powers, if i == 1 { vec![1] } else { vec![1, 2] });
    }
}
fn siege(c: &Case) {
    struct Dragons;
    impl DecisionMaker for Dragons {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            vec![c.options.iter().filter(|o| o.legal).last().unwrap().index]
        }
    }
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
    resolve_stack_entry_with(&mut g, &mut Dragons)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    let y = unit(&mut g, &[]);
    let s = g.create_object_from_definition(&fixture("Forked Bolt"), B, H);
    let base = ManaCost::from_generic(1);
    for t in [
        vec![Target::Player(B)],
        vec![Target::Player(A)],
        vec![Target::Player(A), Target::Object(y)],
    ] {
        let price = ironsmith::decision::calculate_effective_mana_cost_with_chosen_targets(
            &g,
            B,
            g.object(s).unwrap(),
            &base,
            &t,
        );
        assert_eq!(
            price.generic_mana_total(),
            if t[0] == Target::Player(B) { 1 } else { 3 }
        );
    }
}
fn mage(c: &Case) {
    let mut g = three();
    g.player_mut(A).unwrap().life = 2;
    g.create_object_from_definition(&c.faces[1], B, BF);
    let s = g.create_object_from_definition(&simple_spell(), A, H);
    fund(&mut g, "1");
    play(&mut g, s);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 0);
    sba(&mut g);
    assert!(g.stack.is_empty());
}
fn monitor(c: &Case) {
    let mut g = game();
    put(&mut g, &c.def);
    fund(&mut g, "3");
    if c.id == 43393 {
        put(&mut g, &c.def);
    }
    match c.id {
        43395 => {
            use ironsmith::PlanarCardKind;
            let deck = |p: &str| {
                (0..10)
                    .map(|i| {
                        (
                            CardDefinitionBuilder::new(CardId::new(), format!("{p} Plane {i}"))
                                .card_types(vec![CardType::Sorcery])
                                .build(),
                            PlanarCardKind::Plane,
                        )
                    })
                    .collect::<Vec<_>>()
            };
            g.enable_planechase(vec![(A, deck("A")), (B, deck("B"))])
                .unwrap();
            g.reveal_starting_plane().unwrap();
            g.roll_planar_die_with_decision_maker(A, false, &mut First)
                .unwrap();
        }
        43394 => effect(
            &mut g,
            Effect::new(ironsmith::effects::RollDiceChooseResultEffect::new(
                ironsmith::PlayerFilter::You,
                3,
                6,
            )),
        ),
        _ => effect(&mut g, Effect::roll_die(6, ironsmith::PlayerFilter::You)),
    }
    let left = if c.id == 43393 { 1 } else { 2 };
    assert_eq!(g.player(A).unwrap().mana_pool.total(), left);
    effect(&mut g, Effect::roll_die(6, ironsmith::PlayerFilter::You));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), left);
}
fn air(c: &Case) {
    let mut g = game();
    let d = fixture(match c.id {
        43406 => "Stonecoil Serpent",
        43407 => "Forest",
        43408 => "Kavu Titan",
        _ => "Craw Wurm",
    });
    let x = put(&mut g, &d);
    let k = key(&g, x);
    if c.id == 43406 {
        g.add_counters(x, PLUS, 1).unwrap();
    }
    if c.id == 43407 {
        animate(&mut g, x);
    }
    put(&mut g, &c.def);
    let s = g.create_object_from_definition(&fixture("Giant Growth"), A, H);
    fund(&mut g, "g");
    play(&mut g, s);
    assert_eq!(g.stack.len(), 2);
    resolve(&mut g);
    assert_eq!(zone(&g, k), EX);
    resolve(&mut g);
    let x = now(&g, k);
    fund(&mut g, "2");
    if c.id == 43407 {
        assert!(
            !compute_legal_actions(&g, A)
                .unwrap()
                .contains(&LegalAction::PlayLand { land_id: x })
        );
        assert!(cast_action(&g, x).is_none());
    } else {
        if c.id == 43408 {
            fund(&mut g, "2g");
        }
        if c.id == 43406 {
            fund(&mut g, "1");
            // The ordinary {X} price must not be offered alongside the fixed
            // price. Check before SelectFirst can announce an unbounded X.
            assert!(!compute_legal_actions(&g, A).unwrap().iter().any(|action| {
                matches!(action, LegalAction::CastSpell { spell_id, casting_method, .. }
                    if *spell_id == x && matches!(casting_method.origin_method(),
                        ironsmith::CastingMethod::PlayFrom { use_alternative: None, .. }))
            }), "airbend offered the printed X cost");
        }
        play(&mut g, x);
        assert_eq!(g.stack.len(), 1);
        if c.id == 43406 {
            assert_eq!(g.stack.last().unwrap().x_value.unwrap_or(0), 0);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        }
        if c.id == 43408 {
            assert!(g.stack.last().unwrap().optional_costs_paid.was_kicked());
        }
        resolve(&mut g);
        assert_eq!(zone(&g, k), BF);
    }
}
fn feeder(c: &Case) {
    let mut g = game();
    let y = unit(&mut g, &[]);
    let x = enter(&mut g, &c.def);
    let q = pending(&mut g);
    from(&mut g, q, x, 1);
    assert!(g.stack.is_empty());
    assert_eq!(g.current_power(y), Some(2));
}
fn emergence(c: &Case) {
    for gone in [true, false] {
        let mut g = game();
        let x = unit(&mut g, &[]);
        let y = g.create_object_from_definition(&card(&[]), B, BF);
        let s = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "1g");
        struct Aim(ObjectId);
        impl DecisionMaker for Aim {
            fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                assert!(
                    c.requirements[0]
                        .legal_targets
                        .contains(&Target::Object(self.0))
                );
                vec![Target::Object(self.0)]
            }
        }
        let a = cast_action(&g, s).unwrap();
        act(&mut g, A, a, &mut Aim(y)).unwrap();
        g.add_counters(x, PLUS, 2).unwrap();
        assert_eq!(g.current_power(x), Some(4));
        if gone {
            g.move_object_by_effect(x, EX).unwrap();
        }
        resolve(&mut g);
        assert_eq!(g.damage_on(y), 4);
    }
}
fn onslaught(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, &[]);
    change(
        &mut g,
        x,
        Modification::AddAbility(StaticAbility::lifelink()),
    );
    let s = g.create_object_from_definition(&c.def, A, H);
    fund(&mut g, "3gg");
    struct Divide;
    impl DecisionMaker for Divide {
        fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
            First.decide_targets(g, c)
        }
        fn decide_distribute(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::DistributeContext,
        ) -> Vec<(Target, u32)> {
            assert_eq!(c.targets.len(), 1);
            vec![(c.targets[0].target, c.total)]
        }
    }
    let a = cast_action(&g, s).unwrap();
    act(&mut g, A, a, &mut Divide).unwrap();
    resolve(&mut g);
    assert_eq!(g.damage_on(x), 2);
    assert_eq!(g.player(A).unwrap().life, 20);
}
fn leech(c: &Case) {
    let mut g = game();
    for _ in 0..4 {
        g.create_object_from_definition(&simple_spell(), A, L);
    }
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let k = key(&g, x);
    let o = g.object_mut(x).unwrap();
    let mut paid = ironsmith::OptionalCostsPaid::from_costs(&o.optional_costs);
    paid.pay_times(0, 1);
    o.optional_costs_paid = paid.clone();
    g.push_to_stack(StackEntry::new(x, A).with_optional_costs_paid(paid));
    resolve(&mut g);
    assert_eq!(zone(&g, k), BF);
    assert_eq!(g.player(A).unwrap().graveyard.len(), 4);
    trigger(&mut g);
    assert!(g.stack.is_empty());
}
fn endurance(c: &Case) {
    let mut g = game();
    stock(&mut g, 3);
    put(&mut g, &c.def);
    for i in 0..4 {
        g.create_object_from_definition(&simple_spell(), A, H);
        effect(&mut g, Effect::discard(1));
        trigger(&mut g);
        if i < 3 {
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
        } else {
            assert!(g.stack.is_empty());
        }
    }
    assert_eq!(g.player(A).unwrap().hand.len(), 1);
    assert_eq!(tokens(&g).len(), 1);
    assert_eq!(g.player(B).unwrap().life, 17);
}
fn perfection(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    for i in 0..9 {
        let l = CardDefinitionBuilder::new(CardId::new(), format!("Basic {i}"))
            .card_types(vec![Land])
            .supertypes(vec![Supertype::Basic])
            .build();
        put(&mut g, &l);
    }
    g.tap(x);
    fund(&mut g, "6");
    use_now(&mut g, x);
    if c.id == 43486 {
        use_now(&mut g, x);
        resolve(&mut g);
    }
    resolve(&mut g);
    if c.id == 43490 {
        ironsmith::turn::execute_cleanup_step(&mut g);
    }
    assert_eq!(g.current_power(x), Some(9));
    assert_eq!(g.current_toughness(x), Some(9));
    assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
    if c.id == 43485 {
        change(
            &mut g,
            x,
            Modification::AddAbility(StaticAbility::lifelink()),
        );
    }
    g.untap(x);
    g.remove_summoning_sickness(x);
    combat_damage(&mut g, &[x]);
    assert_eq!(g.player(B).unwrap().life, 11);
    assert_eq!(g.player(B).unwrap().poison_counters, 9);
    assert_eq!(
        g.player(A).unwrap().life,
        if c.id == 43485 { 29 } else { 20 }
    );
}
fn moonlace(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &fixture("Craw Wurm"));
    assert_eq!(g.current_colors(x), Some(ironsmith::ColorSet::GREEN));
    spell(&mut g, &c.def, vec![Target::Object(x)]);
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(g.current_colors(x), Some(ironsmith::ColorSet::COLORLESS));
}
fn meditation(c: &Case) {
    let mut g = game();
    let d = if c.id == 43522 {
        legend_body()
    } else {
        fixture("Triskelion")
    };
    let x = enter(&mut g, &d);
    let aura = put(&mut g, &c.def);
    assert!(g.attach_object_to_target(aura, Object(x)));
    g.refresh_continuous_state().unwrap();
    effect(
        &mut g,
        Effect::new(ironsmith::effects::CreateTokenEffect::you(
            inert(&[Artifact]),
            1,
        )),
    );
    assert_eq!(tokens(&g).len(), 1);
    let y = tokens(&g)[0];
    assert_eq!(g.current_name(y), g.current_name(x));
    if c.id == 43522 {
        sba(&mut g);
        assert_eq!(
            [x, y]
                .into_iter()
                .filter(|o| g.battlefield.contains(o))
                .count(),
            1
        );
    } else {
        assert_eq!(g.object(y).unwrap().counters.get(&PLUS).copied(), Some(3));
    }
}
fn night(c: &Case) {
    for day in [true, false] {
        let mut g = game();
        g.set_daytime(day);
        let s = g.create_object_from_definition(&c.def, A, H);
        fund(&mut g, "r");
        assert_eq!(cast_action(&g, s).is_some(), !day);
        if day {
            fund(&mut g, "2");
        }
        play(&mut g, s);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn moonring(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def);
    stock(&mut g, 4);
    effect(&mut g, Effect::draw(1));
    trigger(&mut g);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.player(A).unwrap().library.len(), 3);
    let h = key(&g, g.player(A).unwrap().hand[0]);
    let l = key(&g, *g.player(A).unwrap().library.last().unwrap());
    resolve(&mut g);
    assert_eq!(zone(&g, l), EX);
    assert_eq!(zone(&g, h), H);
    if c.id == 43534 {
        for (a, b) in [(l, h), (h, l)] {
            let q = upkeep(&mut g, A);
            from(&mut g, q, x, 1);
            resolve(&mut g);
            assert_eq!(zone(&g, a), H);
            assert_eq!(zone(&g, b), EX);
        }
    }
}
fn pixie(c: &Case) {
    for leave in [false, true] {
        let mut g = three();
        stock(&mut g, 3);
        let x = unit(&mut g, &[]);
        combat_damage(&mut g, &[x]);
        assert_eq!(g.player(B).unwrap().life, 18);
        if leave {
            assert!(g.leave_game(B).unwrap());
        }
        g.turn.phase = Phase::NextMain;
        g.turn.step = None;
        let y = enter(&mut g, &c.def);
        let q = pending(&mut g);
        from(&mut g, q, y, 1);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), 1, "leave={leave}");
    }
}
fn silver(c: &Case) {
    for mana in [false, true] {
        let mut g = game();
        let x = put(&mut g, &c.def);
        let d = if mana {
            fixture(if c.id == 43550 {
                "Sol Ring"
            } else {
                "Gauntlet of Power"
            })
        } else {
            simple_spell()
        };
        let y = g.create_object_from_definition(&d, A, L);
        let k = key(&g, y);
        fund(&mut g, "1");
        use_now(&mut g, x);
        resolve(&mut g);
        assert_eq!(zone(&g, k), if mana { H } else { L });
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "bird" => bird(c),
        "unity" => unity(c),
        "moderation" => moderation(c),
        "mog" => mog(c),
        "assassin" => assassin(c),
        "bomb" => bomb(c),
        "conscript" => conscript(c),
        "clash" => clash(c),
        "salvage" => salvage(c),
        "mold" => mold(c),
        "birth" => birth(c),
        "collapse" => collapse(c),
        "frame" => frame(c),
        "inferno" => inferno(c),
        "sentry" => sentry(c),
        "craving" => craving(c),
        "reckon" => reckon(c),
        "silence" => silence(c),
        "mentor" => mentor(c),
        "siege" => siege(c),
        "mage" => mage(c),
        "monitor" => monitor(c),
        "air" => air(c),
        "feeder" => feeder(c),
        "emergence" => emergence(c),
        "onslaught" => onslaught(c),
        "leech" => leech(c),
        "endurance" => endurance(c),
        "perfection" => perfection(c),
        "moonlace" => moonlace(c),
        "meditation" => meditation(c),
        "night" => night(c),
        "moonring" => moonring(c),
        "pixie" => pixie(c),
        "silver" => silver(c),
        _ => unreachable!(),
    }
}

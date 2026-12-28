//! Ruling probes from Endrek Sahr through Escape Protocol.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::{ApplyContinuousEffect, RuntimeModification},
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::AttachmentTarget::Object,
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .mana_cost(ManaCost::from_generic(1));
    if types.contains(&Creature) {
        b.power_toughness(PowerToughness::fixed(1, 4)).build()
    } else {
        b.build()
    }
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn unit(g: &mut GameState, p: PlayerId) -> ObjectId {
    add(g, p, &piece(&[Creature]))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, act: bool, index: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(x, A, p.clone())
        .with_ability_index(i)
        .with_source_info(
            g.object(x).unwrap().stable_id,
            g.object(x).unwrap().name.to_string(),
        );
    if !ts.is_empty() {
        let req = requirements(g, &p, A, Some(x), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    g.push_to_stack(e);
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    // Duration-end returns need a decision maker for entry choices.
    drain_pending_trigger_events_with_dm(g, &mut q, &mut Choose(true)).unwrap();
    q
}
fn hits(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
struct Choose(bool);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.index)
            .take(c.min.max(usize::from(self.0)))
            .collect()
    }
}
fn choose(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}

fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .collect()
}
fn use_one(g: &mut GameState, x: ObjectId) {
    let a = options(g, x)
        .into_iter()
        .next()
        .expect("payable activation");
    act(g, A, a, &mut First).unwrap();
}
fn finish(g: &mut GameState) {
    for _ in 0..10 {
        if g.stack.is_empty() {
            return;
        }
        resolve(g);
    }
    panic!("undrained stack");
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if !e.targets.is_empty() {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    id
}

fn die(g: &mut GameState, x: ObjectId) -> ObjectId {
    g.move_object_by_effect(x, Zone::Graveyard).unwrap()
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::apply_state_based_actions(g).unwrap() {
            return;
        }
    }
    panic!("state-based actions failed to settle")
}
fn attach(g: &mut GameState, id: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(id, Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn arrive(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    let x = place(g, d, p, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    let e = g
        .move_object_with_etb_processing(x, Zone::Battlefield)
        .unwrap();
    assert!(!e.pending && e.programs.is_empty());
    g.refresh_continuous_state().unwrap();
    let y = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&y));
    y
}
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id)
        })
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    action(g, A, id).is_some()
}
fn probe(ty: CardType, n: u32) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(n));
    match ty {
        CardType::Creature => b.power_toughness(PowerToughness::fixed(2, 3)),
        CardType::Instant | CardType::Sorcery => b.with_spell_effect(vec![Effect::gain_life(1)]),
        _ => b,
    }
    .build()
}

struct Aim(Target);
impl DecisionMaker for Aim {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            c.requirements
                .iter()
                .any(|r| r.legal_targets.contains(&self.0)),
            "target not offered"
        );
        vec![self.0]
    }
}
fn target(g: &mut GameState, t: Target) {
    let mut q = pending(g);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(t)).unwrap();
    assert_eq!(g.stack.last().unwrap().targets, vec![t]);
}
fn mutate(g: &mut GameState, y: ObjectId, n: i32) {
    change(
        g,
        y,
        Modification::ModifyPowerToughness {
            power: n,
            toughness: n,
        },
    );
}
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn play(g: &mut GameState, x: ObjectId) {
    let a = action(g, A, x).expect("expected permission to play");
    act(g, A, a, &mut First).unwrap();
}
use CounterType::PlusOnePlusOne as Plus;
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Stack as S};
fn stat(g: &GameState, x: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(p), Some(t))
    );
}
fn step(g: &mut GameState, end: bool) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Beginning };
    g.turn.step = Some(if end { Step::End } else { Step::Upkeep });
    let ev = ironsmith::generate_step_trigger_events(g).unwrap();
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q.entries
        .extend(ironsmith::triggers::check_delayed_triggers(g, &ev));
    stack(g, q);
}
fn declare(g: &mut GameState, ids: &[ObjectId], target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let ds = ids
        .iter()
        .map(|&creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ds).unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ironsmith::ObjectKind::Token)
        .collect()
}
fn main_phase(g: &mut GameState) {
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![Creature]),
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
    assert!(g.object_has_card_type(x, Creature));
}
const C: PlayerId = PlayerId(2);
fn three() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
use ironsmith::AttackerInfo;
fn apply(g: &mut GameState, p: PlayerId, e: Effect) {
    let s = g.new_object_id();
    g.push_to_stack(StackEntry::ability(s, p, vec![e]));
    resolve(g);
}
fn pending_to_stack(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
}
fn states(g: &mut GameState) -> usize {
    let mut q = TriggerQueue::new();
    ironsmith::check_and_apply_sbas(g, &mut q).unwrap();
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    let n = q.entries.len();
    stack(g, q);
    n
}
struct Select(Vec<ObjectId>);
impl DecisionMaker for Select {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let ids = self
            .0
            .iter()
            .copied()
            .filter(|&x| c.candidates.iter().any(|d| d.legal && d.id == x))
            .take(c.max.unwrap_or(3))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            First.decide_objects(g, c)
        } else {
            ids
        }
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.0
            .iter()
            .copied()
            .map(Target::Object)
            .filter(|t| c.requirements.iter().any(|r| r.legal_targets.contains(t)))
            .collect()
    }
}
fn breeder(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let k = key(&g, s);
    let d = CardDefinitionBuilder::new(CardId::new(), "Thrull")
        .card_types(vec![Creature])
        .subtypes(vec![Subtype::Thrull])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    for _ in 0..6 {
        add(&mut g, A, &d);
    }
    assert_eq!(states(&mut g), 0);
    let t = add(&mut g, A, &d);
    assert_eq!(states(&mut g), 1);
    assert_eq!(states(&mut g), 0);
    if c.id == 20741 {
        let id = g.stack.last().unwrap().target_id();
        apply(&mut g, B, Effect::counter(ChooseSpec::SpecificObject(id)));
        assert!(g.stack.is_empty());
        assert_eq!(states(&mut g), 1);
    }
    die(&mut g, t);
    resolve(&mut g);
    get(&g, k, G);
}
fn enduring(c: &Case) {
    let mut g = game();
    match c.id {
        20758 => {
            let s = add(&mut g, A, &c.def);
            let b = add(&mut g, A, &real("Strength Bobblehead"));
            let x = unit(&mut g, A);
            let y = unit(&mut g, A);
            fund(&mut g, "3");
            let a = options(&g, s).remove(0);
            act(&mut g, A, a, &mut Select(vec![x, y])).unwrap();
            assert_eq!(g.stack.last().unwrap().targets.len(), 2);
            die(&mut g, b);
            resolve(&mut g);
            for id in [x, y] {
                stat(&g, id, 2, 4);
                assert!(g.object_has_ability(id, &StaticAbility::indestructible()));
            }
        }
        20761 => {
            let fs = subject(
                &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
            );
            for f in fs.iter().chain(c.faces.iter()) {
                g.register_linked_face_definition(f);
            }
            let x = add(&mut g, A, &fs[0]);
            let y = add(&mut g, A, &c.def);
            copy_as(&mut g, x, y);
            die(&mut g, y);
            g.refresh_continuous_state().unwrap();
            for n in [21, 4] {
                apply(&mut g, A, Effect::lose_life(n));
                assert_eq!(g.player(A).unwrap().life, 3);
                assert!(!g.player(A).unwrap().has_lost);
                assert_eq!(g.current_name(x).as_deref(), Some("Enduring Angel"));
            }
        }
        20782 => {
            add(&mut g, A, &c.def);
            let x = add(&mut g, A, &real("Forest"));
            let k = key(&g, x);
            animate(&mut g, x);
            apply(&mut g, A, Effect::destroy(ChooseSpec::SpecificObject(x)));
            assert_eq!(states(&mut g), 1);
            resolve(&mut g);
            get(&g, k, H);
        }
        20793 => {
            add(&mut g, A, &c.def);
            add(&mut g, A, &real("Exquisite Blood"));
            g.write_life_total(B, 3);
            apply(&mut g, A, Effect::gain_life(1));
            for _ in 0..5 {
                pending_to_stack(&mut g);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g);
            }
            assert_eq!(g.player(B).unwrap().life, 0);
            sba(&mut g);
            assert!(g.player(B).unwrap().has_lost);
        }
        20803 => {
            let s = add(&mut g, A, &c.def);
            let n = g.current_toughness(s).unwrap();
            for _ in 0..n - 2 {
                place(&mut g, &real("Island"), B, H);
            }
            for _ in 0..3 {
                top(&mut g, B, &real("Forest"));
            }
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_toughness(s), Some(2));
            cast(&mut g, &real("Brainstorm"), B, vec![]);
            resolve(&mut g);
            sba(&mut g);
            assert_eq!(g.current_toughness(s), Some(1));
        }
        20816 => {
            let s = arrive(&mut g, A, &c.def);
            g.add_counters(s, CounterType::Named("vortex".into()), 4)
                .unwrap();
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            step(&mut g, false);
            choose(&mut g, false);
            assert_eq!(g.player(B).unwrap().life, 17);
        }
        _ => unreachable!(),
    }
}
fn block(g: &mut GameState, x: ObjectId, b: ObjectId) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut combat,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: x,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(combat);
    stack(g, q);
}
fn deal(g: &mut GameState, t: &CombatState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let events = ironsmith::execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &events, &mut q);
    ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
    stack(g, q);
}
fn battle(c: &Case) {
    let mut g = game();
    let b = unit(&mut g, B);
    match c.id {
        20812 | 20813 => {
            let x = unit(&mut g, A);
            let mut combat = combat(x);
            combat.blockers.insert(x, vec![b]);
            combat.blocked_attackers.insert(x);
            let none = c.id == 20813;
            cast(
                &mut g,
                &c.def,
                A,
                if none {
                    vec![]
                } else {
                    vec![Target::Object(x)]
                },
            );
            resolve(&mut g);
            deal(&mut g, &combat);
            for id in [x, b] {
                assert_eq!(g.damage_on(id), u32::from(none));
            }
        }
        20828 | 20830 | 20831 => {
            let s = add(&mut g, A, &c.def);
            declare(&mut g, &[s], AttackTarget::Player(B));
            block(&mut g, s, b);
            assert_eq!(g.stack.len(), 1);
            mutate(&mut g, b, 1);
            if c.id == 20831 {
                die(&mut g, b);
            }
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 25);
            assert!(!g.battlefield.contains(&b));
            let mut t = g.combat.clone().unwrap();
            t.blockers.clear();
            assert!(t.blocked_attackers.contains(&s));
            deal(&mut g, &t);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        20991 => {
            let x = creature(&mut g, "Doomed", 1, 1);
            let y = unit(&mut g, A);
            declare(&mut g, &[x, y], AttackTarget::Player(B));
            block(&mut g, x, b);
            let co = g.combat.clone().unwrap();
            deal(&mut g, &co);
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
            cast(&mut g, &c.def, A, vec![Target::Player(A)]);
            resolve(&mut g);
            assert_eq!(tokens(&g).len(), 4);
            assert!(!g.battlefield.contains(&y));
        }
        21143 => {
            let s = add(&mut g, A, &c.def);
            let power = g.current_power(s).unwrap();
            deal(&mut g, &combat(s));
            assert_eq!(g.player(B).unwrap().life, 20 - power);
            assert_eq!(g.counter_count(s, Plus), 0);
            resolve(&mut g);
            assert_eq!(g.counter_count(s, Plus), 1);
        }
        _ => unreachable!(),
    }
}
fn enigma(c: &Case) {
    if c.id == 20837 {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let k = key(&g, s);
        let dead = die(&mut g, s);
        pending_to_stack(&mut g);
        g.move_object_by_effect(dead, X).unwrap();
        resolve(&mut g);
        get(&g, k, X);
        return;
    }
    let mut g = three();
    if c.id == 20849 {
        let x = unit(&mut g, B);
        let y = unit(&mut g, C);
        let ky = key(&g, y);
        let s = add(&mut g, A, &c.def);
        ability(
            &mut g,
            s,
            false,
            0,
            vec![Target::Object(x), Target::Object(y)],
        );
        change(&mut g, x, Modification::ChangeController(A));
        resolve(&mut g);
        assert!(g.battlefield.contains(&x));
        get(&g, ky, H);
        return;
    }
    let x = place(&mut g, &c.def, A, H);
    let y = unit(&mut g, A);
    let ty = if c.id == 20850 {
        Subtype::Human
    } else {
        Subtype::Rogue
    };
    change(&mut g, y, Modification::AddSubtypes(vec![ty]));
    if c.id == 20850 {
        change(&mut g, x, Modification::AddSubtypes(vec![ty]));
    }
    fund(&mut g, "3u");
    assert!(!legal(&g, x));
    deal(&mut g, &combat(y));
    assert_eq!(g.player(B).unwrap().life, 19);
    die(&mut g, y);
    if c.id == 20852 {
        assert!(g.leave_game(B).unwrap());
    }
    g.combat = None;
    main_phase(&mut g);
    play(&mut g, x);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
#[derive(Default)]
struct Reveal(Vec<ObjectId>);
impl DecisionMaker for Reveal {
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        c.cards.iter().map(|x| x.0).collect()
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        cards: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if c.public {
            self.0.extend_from_slice(cards);
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .take(c.max.unwrap_or(1))
            .collect()
    }
}
fn library(c: &Case) {
    let mut g = game();
    let mut dm = Reveal::default();
    if c.id == 20858 {
        add(&mut g, A, &c.def);
        apply(&mut g, A, Effect::gain_life(1));
        let x = top(&mut g, A, &real("Fireball"));
        let k = key(&g, x);
        step(&mut g, true);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        get(&g, k, H);
        return;
    }
    let mut v = vec![];
    for _ in 0..4 {
        v.push(top(&mut g, A, &real("Island")));
    }
    let a = top(&mut g, A, &real("Ornithopter"));
    let k = key(&g, a);
    add(&mut g, A, &real("Garruk's Horde"));
    g.refresh_continuous_state().unwrap();
    cast(&mut g, &c.def, A, vec![]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    if c.id == 20859 {
        let t = get(&g, k, Zone::Library);
        assert_eq!(g.player(A).unwrap().library.last(), Some(&t));
        assert!(dm.0.iter().all(|x| !v.contains(x)));
        // physical_card_viewable_by always hides library cards. Check the public tutor reveal.
        assert!(dm.0.contains(&a) || dm.0.contains(&t));
    } else {
        assert_eq!(g.player(A).unwrap().hand.len(), 4);
        assert_eq!(g.player(A).unwrap().library.len(), 1);
        for x in v {
            assert!(dm.0.contains(&x), "library draw missing public reveal");
        }
    }
}
fn aura(c: &Case) {
    let mut g = game();
    let x = unit(&mut g, B);
    let k = key(&g, x);
    match c.id {
        20903 => {
            let s = add(&mut g, A, &c.def);
            attach(&mut g, s, x);
            assert_eq!(g.current_controller(x), Some(A));
            step(&mut g, false);
            resolve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 19);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        20915 | 20916 => {
            let s = place(&mut g, &c.def, A, H);
            fund(&mut g, "3g");
            assert!(!legal(&g, s));
            g.tap(x);
            assert!(legal(&g, s));
            play(&mut g, s);
            let mut h = g.clone();
            h.untap(x);
            resolve(&mut h);
            assert_eq!(h.player(A).unwrap().graveyard.len(), 1);
            resolve(&mut g);
            assert_eq!(g.object(x).unwrap().attachments.len(), 1);
            g.untap(x);
            sba(&mut g);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
        }
        21034 => {
            let s = add(&mut g, A, &c.def);
            let ks = key(&g, s);
            attach(&mut g, s, x);
            arrive(&mut g, A, &real("Grizzly Bears"));
            pending_to_stack(&mut g);
            let mut h = g.clone();
            die(&mut h, s);
            choose(&mut h, true);
            get(&h, ks, G);
            choose(&mut g, true);
            get(&g, ks, H);
        }
        21150 => {
            let s = place(&mut g, &c.def, A, S);
            g.object_mut(s).unwrap().apply_bestow_cast_overlay();
            g.object_mut(s).unwrap().ensure_aura_cast_spell_effect();
            let ks = key(&g, s);
            g.push_to_stack(
                StackEntry::new(s, A)
                    .with_casting_method(ironsmith::CastingMethod::Alternative(0))
                    .with_targets(vec![Target::Object(x)]),
            );
            resolve(&mut g);
            let a = get(&g, ks, F);
            assert_eq!(g.object(a).unwrap().attached_to, Some(Object(x)));
            for p in [A, B] {
                place(&mut g, &real("Grizzly Bears"), p, H);
                g.turn.priority_player = Some(p);
                let opts = ironsmith::compute_legal_actions(&g, p).unwrap();
                assert_eq!(
                    opts.iter()
                        .any(|q| matches!(q,LegalAction::ActivateAbility{source,..}if *source==a)),
                    p == A
                );
            }
        }
        _ => unreachable!(),
    }
    get(&g, k, F);
}
fn eon(c: &Case) {
    if c.id == 21027 {
        use ironsmith::{TurnRunner, TurnRunnerState};
        let mut g = game();
        add(&mut g, A, &c.def);
        let orb = add(&mut g, A, &real("Mesmeric Orb"));
        g.tap(orb);
        for _ in 0..3 {
            top(&mut g, A, &real("Island"));
        }
        g.refresh_continuous_state().unwrap();
        assert!(g.player_skips_upkeep_step(A));
        let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::Untap);
        let mut q = TriggerQueue::new();
        for _ in 0..8 {
            runner.advance(&mut g, &mut q).unwrap();
            assert!(!matches!(runner.state(), TurnRunnerState::UpkeepPriority));
            if matches!(runner.state(), TurnRunnerState::DrawPriority) {
                break;
            }
        }
        assert!(matches!(runner.state(), TurnRunnerState::DrawPriority));
        assert!(g.stack.iter().any(|e| e.object_id == orb) || hits(&q, orb) == 1);
        return;
    }
    let mut g = game();
    if c.id == 21025 {
        let x = place(&mut g, &c.def, A, H);
        fund(&mut g, "2uu");
        play(&mut g, x);
        resolve(&mut g);
        target(&mut g, Target::Player(B));
        resolve(&mut g);
        let y = unit(&mut g, B);
        g.next_turn();
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        let mut co = combat(y);
        co.attackers[0].target = AttackTarget::Player(A);
        deal(&mut g, &co);
        assert_eq!(g.player(A).unwrap().life, 20);
        return;
    }
    let s = add(&mut g, A, &c.def);
    if c.id == 21040 {
        let x = arrive(&mut g, A, &real("Island"));
        animate(&mut g, x);
    } else {
        let x = arrive(&mut g, A, &real("Grizzly Bears"));
        die(&mut g, x);
    }
    top(&mut g, A, &real("Island"));
    g.next_turn();
    step(&mut g, false);
    assert_eq!(
        g.stack.iter().filter(|e| e.object_id == s).count(),
        usize::from(c.id == 21041)
    );
    finish(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(c.id == 21041));
}
fn epic(c: &Case) {
    let mut g = game();
    let x = top(
        &mut g,
        A,
        &real(if c.id == 21068 {
            "Murder"
        } else {
            "Savage Beating"
        }),
    );
    let k = key(&g, x);
    let y = top(&mut g, A, &probe(Sorcery, 1));
    let ky = key(&g, y);
    let src = cast(&mut g, &c.def, A, vec![]);
    g.object_mut(src).unwrap().x_value = Some(5);
    g.stack.last_mut().unwrap().x_value = Some(5);
    if c.id == 21070 {
        // Request all offered spells, including the ordinary sorcery.
        // Picking the first candidate alone can select just the combat-only
        // instant, making the positive timing control impossible.
        struct CastOffered;
        impl DecisionMaker for CastOffered {
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                c.candidates.iter().filter(|candidate| candidate.legal)
                    .map(|candidate| candidate.id).take(c.max.unwrap_or(usize::MAX)).collect()
            }
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                c.can_accept
            }
        }
        resolve_stack_entry_with(&mut g, &mut CastOffered).unwrap().expect_complete();
        g.refresh_continuous_state().unwrap();
    } else {
        choose(&mut g, false);
    }
    get(&g, k, G);
    get(&g, ky, if c.id == 21068 { G } else { S });
}
fn era(c: &Case) {
    let mut g = game();
    match c.id {
        21095 => {
            let s = add(&mut g, A, &c.def);
            let x = unit(&mut g, A);
            let y = place(&mut g, &real("Ornithopter"), A, H);
            let k = key(&g, y);
            play(&mut g, y);
            pending_to_stack(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, s);
            assert_eq!(g.stack[1].targets, vec![Target::Object(x)]);
            get(&g, k, S);
        }
        21114 => {
            let s = add(&mut g, A, &c.def);
            let d = CardDefinitionBuilder::new(CardId::new(), "Maker")
                .card_types(vec![Artifact, Creature])
                .subtypes(vec![Subtype::Artificer])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            arrive(&mut g, A, &d);
            let q = pending(&mut g);
            assert_eq!(hits(&q, s), 1);
            stack(&mut g, q);
            fund(&mut g, "2");
            choose(&mut g, true);
            assert_eq!(g.player(A).unwrap().energy_counters, 2);
        }
        21126 | 21127 => {
            let y = add(&mut g, A, &real("Grizzly Bears"));
            let x = add(&mut g, B, &real("Clone"));
            copy_as(&mut g, x, y);
            let k = key(&g, x);
            let z = place(&mut g, &real("Clone"), B, G);
            let mut ks = vec![];
            for zone in [G, H, Zone::Library] {
                let t = place(&mut g, &real("Grizzly Bears"), B, zone);
                ks.push(key(&g, t));
            }
            cast(&mut g, &c.def, A, vec![Target::Object(x)]);
            resolve_stack_entry_with(&mut g, &mut Reveal::default())
                .unwrap()
                .expect_complete();
            get(&g, k, X);
            for key in ks {
                get(&g, key, X);
            }
            assert!(g.player(B).unwrap().graveyard.contains(&z));
        }
        21133 => {
            let s = add(&mut g, B, &c.def);
            let mut h = g.clone();
            let y = add(&mut h, A, &real("Royal Assassin"));
            h.remove_summoning_sickness(y);
            h.tap(s);
            assert!(!options(&h, y).is_empty());
            let pw = add(&mut g, A, &real("Chandra, Torch of Defiance"));
            let control = unit(&mut g, B);
            let programs = g
                .current_abilities(pw)
                .unwrap()
                .into_iter()
                .filter_map(|a| {
                    if let AbilityKind::Activated(v) = a.kind {
                        Some(v.effects)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let targets = programs
                .iter()
                .flat_map(|p| requirements(&g, p, A, Some(pw), None))
                .flat_map(|r| r.legal_targets)
                .collect::<Vec<_>>();
            assert!(targets.contains(&Target::Object(control)));
            assert!(!targets.contains(&Target::Object(s)));
        }
        21137 => {
            let s = add(&mut g, B, &real("Glorious Anthem"));
            let k = key(&g, s);
            let w = add(&mut g, B, &real("Warehouse Tabby"));
            cast(&mut g, &c.def, A, vec![Target::Object(s)]);
            resolve(&mut g);
            get(&g, k, X);
            assert_eq!(hits(&pending(&mut g), w), 0);
        }
        _ => unreachable!(),
    }
}
fn announce(g: &mut GameState, p: PlayerId) {
    let x = place(g, &probe(Instant, 0), p, H);
    g.turn.priority_player = Some(p);
    let a = action(g, p, x).unwrap();
    act(g, p, a, &mut First).unwrap();
    pending_to_stack(g);
}
fn erayo(c: &Case) {
    let mut g = three();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    if c.id == 21138 {
        let id = top(&mut g, A, &c.def);
        let k = key(&g, id);
        cast(&mut g, &real("Time of Need"), A, vec![]);
        choose(&mut g, true);
        get(&g, k, H);
    }
    let s = add(&mut g, A, &c.def);
    assert!(g.current_has_supertype(s, Supertype::Legendary));
    if c.id == 21140 {
        for _ in 0..3 {
            announce(&mut g, A);
            finish(&mut g);
        }
        announce(&mut g, B);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        assert!(g.is_flipped(s));
        pending_to_stack(&mut g);
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 21);
        return;
    }
    assert!(g.flip_permanent(s));
    g.refresh_continuous_state().unwrap();
    assert!(g.current_has_supertype(s, Supertype::Legendary));
    assert!(g.current_has_card_type(s, Enchantment));
    for p in [B, C] {
        for first in [true, false] {
            announce(&mut g, p);
            assert_eq!(g.stack.len(), if first { 2 } else { 1 });
            finish(&mut g);
            assert_eq!(g.player(p).unwrap().life, if first { 20 } else { 21 });
        }
    }
}
fn erebos(c: &Case) {
    let mut g = three();
    match c.id {
        21153 => {
            let s = place(&mut g, &c.def, A, G);
            let id = place(&mut g, &real("Grizzly Bears"), B, G);
            let mut h = g.clone();
            h.move_object_by_effect(id, X).unwrap();
            assert_eq!(hits(&pending(&mut h), s), 1);
            assert!(g.leave_game(B).unwrap());
            assert_eq!(hits(&pending(&mut g), s), 0);
        }
        21170 => {
            add(&mut g, A, &c.def);
            let x = unit(&mut g, A);
            for _ in 0..3 {
                top(&mut g, A, &real("Island"));
            }
            die(&mut g, x);
            pending_to_stack(&mut g);
            choose(&mut g, true);
            assert_eq!(g.player(A).unwrap().life, 18);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        21185 => {
            let s = arrive(&mut g, A, &c.def);
            step(&mut g, true);
            finish(&mut g);
            assert_eq!(g.player(A).unwrap().life, 20);
            for _ in 0..3 {
                g.next_turn();
            }
            main_phase(&mut g);
            step(&mut g, true);
            finish(&mut g);
            assert_eq!(g.player(A).unwrap().life, 18);
            assert!(g.battlefield.contains(&s));
        }
        21187 => {
            for _ in 0..2 {
                add(&mut g, A, &c.def);
            }
            let y = unit(&mut g, B);
            step(&mut g, false);
            assert_eq!(g.stack.len(), 2);
            for e in &g.stack {
                assert_eq!(e.targets, vec![Target::Object(y)]);
            }
        }
        21190 => {
            let x = add(&mut g, A, &real("Island"));
            let k = key(&g, x);
            let y = place(&mut g, &real("Forest"), A, H);
            let ky = key(&g, y);
            let s = add(&mut g, A, &c.def);
            declare(&mut g, &[s], AttackTarget::Player(B));
            choose(&mut g, true);
            get(&g, ky, F);
            step(&mut g, true);
            resolve_stack_entry_with(&mut g, &mut Select(vec![x]))
                .unwrap()
                .expect_complete();
            get(&g, k, H);
            get(&g, ky, F);
        }
        21254 => {
            let land = arrive(&mut g, A, &real("Secluded Steppe"));
            assert!(g.is_tapped(land));
            g.add_counters(land, CounterType::Stun, 1).unwrap();
            apply(&mut g, A, Effect::untap(ChooseSpec::SpecificObject(land)));
            assert!(g.stack.is_empty());
            assert!(g.is_tapped(land));
            let s = add(&mut g, A, &c.def);
            let d = g
                .current_abilities(s)
                .unwrap()
                .into_iter()
                .find_map(|a| {
                    if let AbilityKind::Triggered(t) = a.kind {
                        Some(t.effects)
                    } else {
                        None
                    }
                })
                .unwrap();
            assert!(
                requirements(&g, &d, A, Some(s), Some(&[0]))
                    .iter()
                    .all(|r| r.legal_targets.is_empty())
            );
            let x = cast(&mut g, &real("Opt"), B, vec![]);
            assert!(
                requirements(&g, &d, A, Some(s), Some(&[0]))
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(x)))
            );
        }
        _ => unreachable!(),
    }
}
fn escape(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let x = unit(&mut g, A);
    let k = key(&g, x);
    let a = add(&mut g, A, &real("Holy Strength"));
    let ka = key(&g, a);
    let e = add(&mut g, A, &real("Leonin Scimitar"));
    attach(&mut g, a, x);
    attach(&mut g, e, x);
    g.add_counters(x, Plus, 1).unwrap();
    let t = place(&mut g, &real("Secluded Steppe"), A, H);
    fund(&mut g, "3w");
    use_one(&mut g, t);
    pending_to_stack(&mut g);
    assert_eq!(g.stack.len(), 2);
    let top = g.stack.last().unwrap();
    assert_eq!(top.object_id, s);
    assert!(top.targets.is_empty());
    choose(&mut g, true);
    if g.stack.len() == 1 {
        target(&mut g, Target::Object(x));
    }
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
    resolve(&mut g);
    sba(&mut g);
    let back = get(&g, k, F);
    assert_ne!(back, x);
    assert_eq!(g.counter_count(back, Plus), 0);
    get(&g, ka, G);
    assert_eq!(g.object(e).unwrap().attached_to, None);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
    assert_eq!(g.stack.len(), 1);
}
struct Divide(ObjectId, ObjectId);
impl DecisionMaker for Divide {
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.0), Target::Object(self.1)]
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        vec![(Target::Object(self.0), 1), (Target::Object(self.1), 1)]
    }
}
fn jo(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let x = unit(&mut g, A);
    let y = unit(&mut g, A);
    let kx = key(&g, x);
    let ky = key(&g, y);
    let src = add(
        &mut g,
        A,
        &real(match c.id {
            21275 => "Helvault",
            21276 => "Arc Mage",
            _ => "Razorfin Hunter",
        }),
    );
    g.remove_summoning_sickness(src);
    if c.id == 21276 {
        fund(&mut g, "2r");
        place(&mut g, &real("Forest"), A, H);
        let a = options(&g, src).remove(0);
        act(&mut g, A, a, &mut Divide(x, y)).unwrap();
    } else {
        fund(&mut g, "1");
        let a = options(&g, src).remove(0);
        act(&mut g, A, a, &mut Aim(Target::Object(x))).unwrap();
    }
    pending_to_stack(&mut g);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack.last().unwrap().object_id, s);
    if c.id == 21275 {
        resolve_stack_entry_with(&mut g, &mut Aim(Target::Object(y)))
            .unwrap()
            .expect_complete();
    } else {
        choose(&mut g, false);
    }
    assert_eq!(g.stack.len(), 2);
    // Stack copies have independent IDs. Their ability source is preserved separately.
    assert_eq!(g.stack[0].object_id, src);
    assert!(g.stack[1].is_ability);
    assert_eq!(g.stack[1].source_stable_id, Some(key(&g, src)));
    assert_eq!(hits(&pending(&mut g), s), 0);
    if c.id == 21276 {
        for e in &g.stack {
            assert_eq!(e.targets.len(), 2);
            assert_eq!(
                e.target_distributions[0].allocations,
                vec![(Target::Object(x), 1), (Target::Object(y), 1)]
            );
        }
    }
    finish(&mut g);
    if c.id == 21275 {
        get(&g, kx, X);
        get(&g, ky, X);
        die(&mut g, src);
        pending_to_stack(&mut g);
        finish(&mut g);
        get(&g, kx, F);
        get(&g, ky, F);
    } else {
        assert_eq!(g.damage_on(x), 2);
        if c.id == 21276 {
            assert_eq!(g.damage_on(y), 2);
        }
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "breeder" => breeder(c),
        "enduring" => enduring(c),
        "battle" => battle(c),
        "enigma" => enigma(c),
        "library" => library(c),
        "aura" => aura(c),
        "eon" => eon(c),
        "epic" => epic(c),
        "era" => era(c),
        "erayo" => erayo(c),
        "erebos" => erebos(c),
        "jo" => jo(c),
        "escape" => escape(c),
        _ => unreachable!(),
    }
}

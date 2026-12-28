//! Linked permissions and private cards in exile.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry, Step,
    Subtype, Target, TriggerQueue, Until,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        build_target_assignments, drain_pending_trigger_events_with_dm,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
    },
    object::ObjectKind,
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
fn remove(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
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
fn top(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    place(g, d, p, Zone::Library)
}
fn stack(g: &mut GameState, mut q: TriggerQueue) {
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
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
fn control(g: &GameState, x: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(x), Some(p), "controller of {x:?}");
}
fn take(g: &mut GameState, p: PlayerId, x: ObjectId) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        src,
        p,
        vec![Effect::gain_control_with_duration(
            ChooseSpec::SpecificObject(x),
            Until::Forever,
        )],
    ));
    resolve(g);
    control(g, x, p);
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
fn fire(g: &mut GameState, id: ObjectId, active: bool, i: usize, target: Option<ObjectId>) {
    ability(
        g,
        id,
        active,
        i,
        target.into_iter().map(Target::Object).collect(),
    );
    choose(g, true);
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
fn drain(g: &mut GameState) {
    let q = pending(g);
    stack(g, q);
    finish(g);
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

fn end(g: &mut GameState) {
    step(g, true);
    finish(g);
}
fn key(g: &GameState, id: ObjectId) -> ironsmith::ids::StableId {
    g.object(id).unwrap().stable_id
}
fn get(g: &GameState, k: ironsmith::ids::StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(k).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn damage(g: &mut GameState, src: ObjectId) {
    use ironsmith::{
        TriggerEvent,
        events::{DamageEvent, DamageTarget, EventCause},
    };
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            src,
            DamageTarget::Player(B),
            2,
            true,
            EventCause::combat_damage(src),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    stack(g, q);
}
fn see(g: &GameState, x: ObjectId, p: PlayerId) -> bool {
    assert!(g.exile.contains(&x) && g.is_face_down(x));
    g.can_player_look_at_face_down_exiled_card(x, p)
}
fn play(g: &mut GameState, x: ObjectId) {
    let a = action(g, A, x).expect("expected permission to play");
    act(g, A, a, &mut First).unwrap();
}
fn depart(g: &mut GameState, x: ObjectId) {
    assert!(see(g, x, A));
    let before = [B, C].map(|p| see(g, x, p));
    assert_eq!(before, [false, false], "survivors had no inspection rights");
    assert!(g.leave_game(A).unwrap());
    assert_eq!(
        [B, C].map(|p| see(g, x, p)),
        before,
        "surviving viewers after A leaves"
    );
    for p in [B, C] {
        assert!(action(g, p, x).is_none());
    }
}
fn alt() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Alternate")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_generic(6))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .overload(ManaCost::from_generic(1))
        .build()
}
fn main_phase(g: &mut GameState) {
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn stolen(c: &Case) {
    let mut g = three();
    let d = match c.id {
        36666 | 42296 => real("Forest"),
        36667 | 42298 | 34667 => alt(),
        _ => probe(Instant, 1),
    };
    let x = place(
        &mut g,
        &d,
        B,
        if (36663..=36667).contains(&c.id) {
            Zone::Hand
        } else {
            Zone::Library
        },
    );
    let k = key(&g, x);
    let s = add(&mut g, A, &c.def);
    match c.id {
        36663..=36667 => {
            damage(&mut g, s);
            resolve(&mut g);
        }
        42293..=42298 => {
            top(&mut g, C, &real("Forest"));
            fire(&mut g, s, false, 0, None);
        }
        34662..=34667 => {
            g.player_mut(B).unwrap().poison_counters = 3;
            top(&mut g, C, &real("Forest"));
            end(&mut g);
            assert_eq!(g.exile.len(), 1);
            main_phase(&mut g);
        }
        19523 => {
            let v = add(
                &mut g,
                A,
                &CardDefinitionBuilder::new(CardId::new(), "Crewed")
                    .card_types(vec![Artifact, Creature])
                    .subtypes(vec![Subtype::Vehicle])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .build(),
            );
            damage(&mut g, v);
            resolve(&mut g);
        }
        _ => unreachable!(),
    }
    let ex = get(&g, k, Zone::Exile);
    assert!(see(&g, ex, A));
    assert!(!see(&g, ex, C));
    match c.id {
        19523 | 34662 => depart(&mut g, ex),
        36666 | 42296 => {
            assert!(legal(&g, ex));
            g.player_mut(A).unwrap().lands_played_this_turn = 1;
            assert!(!legal(&g, ex));
        }
        36667 | 42298 | 34667 => {
            assert!(!legal(&g, ex));
            fund(&mut g, "1");
            play(&mut g, ex);
            let spell = get(&g, k, Zone::Stack);
            // Six generic mana is unavailable. Verify the alternative actually paid.
            assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack.last().unwrap().controller, A);
        }
        36663 | 42297 => {
            fund(&mut g, "1");
            assert!(legal(&g, ex));
            take(&mut g, C, s);
            let transfer = c.id == 36663;
            assert!(see(&g, ex, A));
            assert_eq!(see(&g, ex, C), transfer);
            assert_eq!(legal(&g, ex), !transfer);
            g.player_mut(C)
                .unwrap()
                .mana_pool
                .add(ironsmith::ManaSymbol::Colorless, 1);
            g.turn.priority_player = Some(C);
            assert_eq!(action(&g, C, ex).is_some(), transfer);
            if !transfer {
                main_phase(&mut g);
                remove(&mut g, s);
                assert!(legal(&g, ex));
            }
        }
        36665 => {
            fund(&mut g, "1");
            assert!(legal(&g, ex));
            remove(&mut g, s);
            add(&mut g, A, &c.def);
            assert!(!legal(&g, ex));
        }
        42294 => {
            let mut h = g.clone();
            assert!(h.leave_game(B).unwrap());
            assert!(!h.exile.contains(&ex));
            fund(&mut g, "1");
            play(&mut g, ex);
            let other = *g.exile.first().unwrap();
            depart(&mut g, other);
            assert!(g.stack.is_empty());
            get(&g, k, Zone::Exile);
        }
        _ => {
            if c.id == 34666 {
                remove(&mut g, s);
                assert!(see(&g, ex, A));
            }
            fund(&mut g, "2");
            play(&mut g, ex);
            get(&g, k, Zone::Stack);
            assert!(!legal(&g, ex));
            if c.id == 36664 {
                take(&mut g, C, s);
            }
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
            get(&g, k, Zone::Graveyard);
        }
    }
}
fn apple(c: &Case) {
    let mut g = three();
    let a = place(&mut g, &real("Forest"), B, Zone::Hand);
    let ka = key(&g, a);
    let b = place(&mut g, &real("Island"), B, Zone::Hand);
    let kb = key(&g, b);
    let z = top(&mut g, B, &real("Swamp"));
    let kz = key(&g, z);
    let src = add(&mut g, A, &c.def);
    use_one(&mut g, src);
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Player(B)]);
    assert_eq!(g.player(A).unwrap().life, 16);
    assert!(!g.battlefield.contains(&src));
    resolve(&mut g);
    let x = get(&g, ka, Zone::Exile);
    let y = get(&g, kb, Zone::Exile);
    assert!(g.is_face_down(x) && g.is_face_down(y));
    if c.id == 2713 {
        depart(&mut g, x);
        end(&mut g);
        assert!(!see(&g, y, B));
        return;
    }
    play(&mut g, x);
    drain(&mut g);
    let back = get(&g, ka, Zone::Battlefield);
    let drawn = get(&g, kz, Zone::Hand);
    assert!(!legal(&g, drawn));
    if c.id == 2715 {
        let again = g.move_object_by_effect(back, Zone::Exile).unwrap();
        assert!(g.set_face_down(again));
    }
    end(&mut g);
    get(&g, kb, Zone::Hand);
    get(
        &g,
        ka,
        if c.id == 2715 {
            Zone::Exile
        } else {
            Zone::Battlefield
        },
    );
    assert_eq!(g.player(B).unwrap().hand.len(), 2);
}
fn private(c: &Case) {
    let mut g = three();
    let s = add(&mut g, A, &c.def);
    let x = top(
        &mut g,
        if matches!(c.id, 39369 | 39372 | 39373) {
            B
        } else {
            A
        },
        &real("Forest"),
    );
    let k = key(&g, x);
    match c.id {
        30176 | 30177 => {
            step(&mut g, false);
            finish(&mut g);
            main_phase(&mut g);
            remove(&mut g, s);
            let id = get(&g, k, Zone::Exile);
            assert!(legal(&g, id) && see(&g, id, A));
            ironsmith::turn::execute_cleanup_step(&mut g);
            for _ in 0..3 {
                g.next_turn();
            }
            main_phase(&mut g);
            assert!(!legal(&g, id));
            if c.id == 30177 {
                // CR 406.3 supersedes this older ruling. The play grant
                // expires but inspection survives on this unshuffled card.
                assert!(see(&g, id, A));
                assert!(!see(&g, id, B));
                assert!(!see(&g, id, C));
            }
        }
        36263 | 70826 => {
            fire(&mut g, s, true, 0, None);
            let id = get(&g, k, Zone::Exile);
            assert!(see(&g, id, A));
            let y = if c.id == 70826 {
                *g.battlefield.iter().find(|&&y| y != s).unwrap()
            } else {
                s
            };
            take(&mut g, B, y);
            assert!(see(&g, id, A));
            assert!(!see(&g, id, B));
        }
        _ => {
            fire(&mut g, s, false, 0, None);
            let id = get(&g, k, Zone::Exile);
            assert!(see(&g, id, A));
            assert!(!legal(&g, id));
            if c.id == 39373 {
                take(&mut g, B, s);
                assert!(!see(&g, id, B));
                assert!(see(&g, id, A));
                return;
            }
            let src = if c.id == 39369 {
                remove(&mut g, s);
                add(&mut g, A, &c.def)
            } else {
                s
            };
            let scrap = add(&mut g, A, &piece(&[Artifact]));
            die(&mut g, scrap);
            g.tap(src);
            let (i, p) = g
                .current_abilities(src)
                .unwrap()
                .into_iter()
                .enumerate()
                .find_map(|(i, a)| match a.kind {
                    AbilityKind::Activated(a) => Some((i, a.effects)),
                    _ => None,
                })
                .unwrap();
            let mut e = StackEntry::ability(src, A, p).with_ability_index(i);
            e.chosen_modes = Some(vec![0]);
            g.push_to_stack(e);
            choose(&mut g, true);
            assert_eq!(legal(&g, id), c.id == 39372);
            if c.id == 39372 {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert!(!legal(&g, id));
                main_phase(&mut g);
                g.player_mut(A).unwrap().lands_played_this_turn = 1;
                assert!(!legal(&g, id));
            }
        }
    }
}
fn egg(c: &Case) {
    let mut g = game();
    let x = place(
        &mut g,
        &real(if c.id == 63962 {
            "Island"
        } else {
            "Den Protector"
        }),
        A,
        Zone::Hand,
    );
    let k = key(&g, x);
    let s = arrive(&mut g, A, &c.def);
    let q = pending(&mut g);
    stack(&mut g, q);
    choose(&mut g, true);
    let id = get(&g, k, Zone::Exile);
    assert!(g.is_face_down(id));
    if c.id == 63963 {
        assert_eq!(
            [A, B].map(|p| see(&g, id, p)),
            [false, false],
            "imprint viewers"
        );
    }
    die(&mut g, s);
    let q = pending(&mut g);
    stack(&mut g, q);
    resolve(&mut g);
    let y = get(
        &g,
        k,
        if c.id == 63962 {
            Zone::Exile
        } else {
            Zone::Battlefield
        },
    );
    assert!(!g.is_face_down(y));
    assert!(pending(&mut g).entries.iter().all(|t| t.source != y));
}
fn chapter(g: &mut GameState, s: ObjectId, n: u32, copies: usize) {
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::add_lore_counters_and_check_chapters(g, s, 1, &mut q).unwrap();
    q.entries.retain(|e| {
        e.source == s
            && e.ability
                .trigger
                .saga_chapters()
                .is_some_and(|ns| ns.contains(&n))
    });
    assert_eq!(q.entries.len(), 1);
    for _ in 0..copies {
        q.entries.push(q.entries[0].clone());
    }
    stack(g, q);
}
fn saga(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        let other = if c.id == 66679 {
            add(&mut g, A, &c.def)
        } else {
            src
        };
        let mut cards = Vec::new();
        chapter(&mut g, src, 1, if src == other { 2 } else { 0 });
        for (i, d) in [probe(Creature, 2), probe(Artifact, 3), probe(Instant, 1)]
            .into_iter()
            .enumerate()
        {
            if i == 1 && src != other {
                chapter(&mut g, other, 1, 1);
            }
            let x = top(&mut g, A, &d);
            let k = key(&g, x);
            choose(&mut g, true);
            let ex = get(&g, k, Zone::Exile);
            assert!(g.is_face_down(ex));
            cards.push(k);
        }
        chapter(&mut g, src, 2, 0);
        choose(&mut g, true);
        assert_eq!(
            g.player(A).unwrap().life,
            if src == other { 14 } else { 18 }
        );
        for (i, k) in cards.iter().enumerate() {
            assert_eq!(
                g.is_face_down(get(&g, *k, Zone::Exile)),
                i > 0 && src != other
            );
        }
        chapter(&mut g, src, 3, 0);
        choose(&mut g, accept);
        for (i, k) in cards.iter().enumerate() {
            get(
                &g,
                *k,
                if i > 0 && src != other {
                    Zone::Exile
                } else if accept && i < 2 {
                    Zone::Battlefield
                } else {
                    Zone::Hand
                },
            );
        }
    }
}
fn lost(c: &Case) {
    let mut g = three();
    top(&mut g, B, &real("Island"));
    top(&mut g, B, &real("Swamp"));
    let s = cast(&mut g, &c.def, A, vec![Target::Player(B)]);
    if c.id == 47463 {
        g.object_mut(s).unwrap().x_value = Some(2);
        g.stack.last_mut().unwrap().x_value = Some(2);
    }
    resolve(&mut g);
    assert_eq!(g.exile.len(), 2);
    let x = g.exile[0];
    depart(&mut g, x);
}
fn etrata(c: &Case) {
    for control in [false, true] {
        let mut g = three();
        let s = add(&mut g, A, &c.def);
        let k = key(&g, s);
        let l = top(&mut g, B, &real("Grizzly Bears"));
        let kl = key(&g, l);
        if c.id == 21614 {
            assert!(g.current_has_subtype(s, Subtype::Assassin));
            damage(&mut g, s);
            assert_eq!(g.stack.len(), 1);
            choose(&mut g, true);
            let x = get(&g, kl, Zone::Battlefield);
            assert!(g.is_face_down(x));
            assert_eq!(g.current_controller(x), Some(A));
            if control {
                assert!(g.leave_game(B).unwrap());
                assert!(!g.battlefield.contains(&x));
            } else {
                assert!(g.leave_game(A).unwrap());
                get(&g, kl, Zone::Exile);
            }
            continue;
        }
        if c.id == 21625 {
            g.set_commander(s);
            g.player_mut(A).unwrap().add_commander(s);
        }
        let w = add(
            &mut g,
            A,
            &CardDefinitionBuilder::new(CardId::new(), "Shuffle observer")
                .card_types(vec![Enchantment])
                .with_trigger(
                    ironsmith::triggers::Trigger::player_shuffles_library(
                        ironsmith::PlayerFilter::Specific(A),
                        false,
                        false,
                    ),
                    vec![Effect::gain_life(1)],
                )
                .build(),
        );
        for _ in 0..3 {
            top(&mut g, A, &real("Island"));
        }
        let hit = CounterType::Hit;
        if c.id == 21623 || c.id == 21621 && control {
            for _ in 0..2 {
                let ex = place(&mut g, &real("Forest"), B, Zone::Exile);
                g.add_counters(ex, hit.clone(), 1).unwrap();
            }
        }
        let t = if c.id == 21624 && control {
            None
        } else {
            Some(unit(&mut g, B))
        };
        if c.id == 21623 && !control {
            g.object_mut(t.unwrap()).unwrap().kind = ObjectKind::Token;
        }
        damage(&mut g, s);
        if let Some(x) = t {
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
            if c.id == 21622 {
                die(&mut g, s);
            } else if c.id == 21624 {
                remove(&mut g, x);
            }
            choose(&mut g, c.id == 21625 && control);
        } else {
            assert!(g.stack.is_empty());
        }
        let z = match c.id {
            21624 => Zone::Battlefield,
            21622 => Zone::Graveyard,
            21625 if control => Zone::Command,
            _ => Zone::Library,
        };
        get(&g, k, z);
        assert_eq!(
            pending(&mut g)
                .entries
                .iter()
                .filter(|e| e.source == w)
                .count(),
            usize::from(c.id != 21624)
        );
        if matches!(c.id, 21621 | 21623) {
            assert_eq!(g.player(B).is_none_or(|p| p.has_lost), control);
        }
    }
}

fn hideaway_action(g: &mut GameState, src: ObjectId, cost: &str) {
    g.untap(src);
    fund(g, cost);
    // The first activated ability is the mana ability on all three lands.
    // The priority action below selects only the nonmana activation.
    use_one(g, src);
    assert!(g.is_tapped(src));
    assert_eq!(g.stack.last().unwrap().object_id, src);
}
fn hide(c: &Case) {
    for good in [false, true] {
        let mut g = three();
        let d = if c.id == 21678 {
            real("Island")
        } else {
            probe(Sorcery, 6)
        };
        let card = top(&mut g, A, &d);
        let k = key(&g, card);
        if (61670..=61672).contains(&c.id) {
            for (p, n) in [(A, 3), (C, if good { 4 } else { 3 })] {
                let from = unit(&mut g, p);
                g.push_to_stack(StackEntry::ability(
                    from,
                    p,
                    vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(B))],
                ));
                resolve(&mut g);
            }
            assert_eq!(g.player(B).unwrap().life, if good { 13 } else { 14 });
            if c.id == 61670 {
                assert!(g.leave_game(B).unwrap());
            }
        }
        let src = add(&mut g, A, &c.def);
        fire(&mut g, src, false, 0, None);
        let ex = get(&g, k, Zone::Exile);
        assert!(g.is_face_down(ex));
        match c.id {
            12319 | 12324 => {
                let x = unit(&mut g, A);
                unit(&mut g, A);
                ability(&mut g, src, true, 0, vec![Target::Object(x)]);
                if good || c.id == 12324 {
                    creature(&mut g, "Big", 4, 5);
                }
                choose(&mut g, good || c.id == 12319);
                assert_eq!(g.current_power(x), Some(2));
            }
            21678 | 21680 => {
                if !good && c.id == 21678 {
                    g.player_mut(A).unwrap().lands_played_this_turn = 1;
                }
                damage(&mut g, src);
                choose(&mut g, good || c.id == 21678);
            }
            58360 => {
                let land = real("Forest");
                for p in [A, B, C] {
                    for _ in 0..21 {
                        top(&mut g, p, &land);
                    }
                }
                hideaway_action(&mut g, src, "u");
                if good {
                    let x = g.player(C).unwrap().library[0];
                    remove(&mut g, x);
                }
                choose(&mut g, true);
            }
            75400 => {
                let mut ids = vec![];
                for _ in 0..if good { 3 } else { 2 } {
                    ids.push(unit(&mut g, A));
                }
                declare(&mut g, &ids, AttackTarget::Player(B));
                for id in ids {
                    die(&mut g, id);
                }
                hideaway_action(&mut g, src, "w");
                choose(&mut g, true);
            }
            _ => {
                hideaway_action(&mut g, src, "r");
                choose(&mut g, true);
            }
        }
        get(
            &g,
            k,
            if !good {
                Zone::Exile
            } else if c.id == 21678 {
                Zone::Battlefield
            } else {
                Zone::Stack
            },
        );
        if !good {
            main_phase(&mut g);
            assert!(!legal(&g, ex));
        }
    }
}
fn tap_mana(g: &mut GameState, id: ObjectId) {
    let i = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find_map(|a| match a {
            LegalAction::ActivateManaAbility {
                source,
                ability_index,
            } if source == id => Some(ability_index),
            _ => None,
        })
        .unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
    assert!(g.is_tapped(id));
}
fn foundry(c: &Case) {
    for n in 1..=2 {
        let mut g = game();
        let s = add(&mut g, A, &c.def);
        let mut keys = vec![];
        for i in 0..if c.id == 24790 { 2 } else { 1 } {
            g.untap(s);
            tap_mana(&mut g, s);
            let d = match c.id {
                24788 => probe(Creature, 1),
                24789 => real("Mind Spring"),
                _ => probe(if i == 0 { Sorcery } else { Instant }, 1),
            };
            let x = place(&mut g, &d, A, Zone::Hand);
            let k = key(&g, x);
            keys.push(k);
            if c.id == 24787 {
                die(&mut g, s);
            }
            if c.id == 24789 {
                for _ in 0..2 {
                    top(&mut g, A, &real("Island"));
                }
                fund(&mut g, if n == 1 { "1u" } else { "2u" });
                cast_x(&mut g, x, n);
            } else {
                play(&mut g, x);
            }
            let q = pending(&mut g);
            stack(&mut g, q);
            if c.id == 24788 {
                finish(&mut g);
                get(&g, k, Zone::Battlefield);
                continue;
            }
            while !g.stack.is_empty() {
                choose(&mut g, true);
            }
            get(
                &g,
                k,
                if c.id == 24789 && n == 2 {
                    Zone::Graveyard
                } else {
                    Zone::Exile
                },
            );
        }
        if c.id >= 24790 {
            g.untap(s);
            fund(&mut g, "3uu");
            use_one(&mut g, s);
            if n == 1 {
                choose(&mut g, false);
                assert!(g.stack.is_empty());
                for k in keys {
                    assert!(!legal(&g, get(&g, k, Zone::Exile)));
                }
            } else {
                resolve_stack_entry_with(&mut g, &mut All)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.stack.len(), keys.len());
                let mut order = g
                    .stack
                    .iter()
                    .map(|e| key(&g, e.object_id))
                    .collect::<Vec<_>>();
                while let Some(k) = order.pop() {
                    resolve(&mut g);
                    get(&g, k, Zone::Graveyard);
                }
            }
        }
    }
}
struct All;
impl DecisionMaker for All {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|i| i.legal)
            .map(|i| i.id)
            .take(c.max.unwrap_or(2))
            .collect()
    }
}

fn reaper(c: &Case) {
    let mut g = game();
    let s = add(&mut g, A, &c.def);
    let x = place(&mut g, &real("Island"), B, Zone::Exile);
    assert!(g.set_face_down(x));
    damage(&mut g, s);
    assert!(g.stack.is_empty());
    let y = place(&mut g, &real("Swamp"), B, Zone::Exile);
    let k = key(&g, y);
    assert!(!g.is_face_down(y));
    damage(&mut g, s);
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
    resolve(&mut g);
    get(&g, k, Zone::Library);
    assert_eq!(g.player(A).unwrap().life, 23);
}
fn cast_x(g: &mut GameState, x: ObjectId, n: u32) -> ObjectId {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::GameProgress,
        decisions::context::DecisionContext,
        game_loop::{
            apply_decision_context_with_dm as answer, apply_priority_response_with_dm as respond,
        },
    };
    let k = key(g, x);
    let a = action(g, A, x).expect("payable X spell");
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut p = respond(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        &mut First,
    )
    .unwrap();
    for _ in 0..20 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("cast stalled")
        };
        p = if matches!(&ctx,DecisionContext::Number(n) if n.is_x_value) {
            respond(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::XValue(n),
                &mut First,
            )
        } else {
            answer(g, &mut q, &mut state, &ctx, &mut First)
        }
        .unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let s = get(g, k, Zone::Stack);
    assert_eq!(g.object(s).unwrap().x_value, Some(n));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    s
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "stolen" => stolen(c),
        "apple" => apple(c),
        "private" => private(c),
        "egg" => egg(c),
        "saga" => saga(c),
        "lost" => lost(c),
        "etrata" => etrata(c),
        "hide" => hide(c),
        "foundry" => foundry(c),
        "reaper" => reaper(c),
        _ => unreachable!(),
    }
}

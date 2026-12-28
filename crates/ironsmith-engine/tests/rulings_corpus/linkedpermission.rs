//! Permissions tied to a source, the player it addressed, or a particular exiled card.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo,
    CardType::*,
    ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry,
    Step, Subtype, Supertype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::ObjectKind,
};
fn real(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace('\'',"-").replace(',',"").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn add(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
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
    try_drain_pending_trigger_events(g, &mut q).unwrap();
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
            ironsmith::Until::Forever,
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

fn announce(g: &mut GameState, x: ObjectId) -> ObjectId {
    let k = g.object(x).unwrap().stable_id;
    let a = action(g, A, x).expect("cast permission");
    act(g, A, a, &mut First).unwrap();
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
    id
}
fn main_phase(g: &mut GameState) {
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g.turn.active_player = A;
}
fn later(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.next_turn();
    main_phase(g);
}
fn hit(g: &mut GameState, x: ObjectId) {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: x,
        target: AttackTarget::Player(B),
    });
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    ironsmith::execute_combat_damage_step(g, &combat, false);
    assert!(g.player(B).unwrap().life < 20);
    let q = pending(g);
    stack(g, q);
    assert_eq!(g.stack.len(), 1);
    choose(g, true);
    main_phase(g);
}
fn paid_spell(ty: CardType) -> CardDefinition {
    let mut d = probe(ty, 1);
    d.additional_cost = ironsmith::TotalCost::from_cost(ironsmith::costs::Cost::life(3));
    d
}
fn exile(g: &GameState) -> ObjectId {
    assert_eq!(g.exile.len(), 1);
    g.exile[0]
}
fn hidden(g: &GameState, x: ObjectId) {
    assert!(g.is_face_down(x));
    assert!(g.can_player_look_at_face_down_exiled_card(x, A));
    assert!(!g.can_player_look_at_face_down_exiled_card(x, B));
}
fn restricted(g: &mut GameState, x: ObjectId) {
    main_phase(g);
    assert!(legal(g, x));
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    assert!(!legal(g, x));
    main_phase(g);
}
fn rashmi(c: &Case) {
    let mut g = game();
    let first = place(&mut g, &probe(Sorcery, 1), A, Zone::Hand);
    if c.id == 52085 {
        fund(&mut g, "1");
        announce(&mut g, first);
        let src = add(&mut g, A, &c.def);
        resolve(&mut g);
        let second = place(&mut g, &probe(Instant, 0), A, Zone::Hand);
        announce(&mut g, second);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(hits(&pending(&mut g), src), 0);
        return;
    }
    let src = add(&mut g, A, &c.def);
    let d = probe(Creature, 1);
    top(&mut g, B, &d);
    if c.id != 52079 {
        add(&mut g, A, &probe(Artifact, 2));
    }
    assert!(!legal(&g, first));
    fund(&mut g, "1");
    let id = announce(&mut g, first);
    let q = pending(&mut g);
    stack(&mut g, q);
    assert_eq!(g.stack.len(), 2);
    assert_eq!(g.stack[0].object_id, id);
    assert_eq!(g.stack[1].object_id, src);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert!(
        !g.battlefield
            .iter()
            .any(|&x| g.current_has_subtype(x, Subtype::Treasure))
    );
    if c.id == 52079 {
        let mut h = g.clone();
        choose(&mut h, true);
        assert_eq!(h.stack.len(), 1);
        assert_eq!(h.exile.len(), 1);
        add(&mut g, A, &probe(Artifact, 1));
    }
    let now = !matches!(c.id, 52083 | 52084);
    choose(&mut g, now);
    assert!(
        g.battlefield
            .iter()
            .any(|&x| g.current_has_subtype(x, Subtype::Treasure))
    );
    assert_eq!(g.stack[0].object_id, id);
    if now {
        assert_eq!(g.stack.len(), 2);
        let s = g.stack[1].object_id;
        assert_eq!(g.object(s).unwrap().owner, B);
        assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), 0);
        resolve(&mut g);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.player(A).unwrap().life, 20);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 21);
    } else {
        let x = exile(&g);
        assert!(!legal(&g, x));
        resolve(&mut g);
        let treasure = *g
            .battlefield
            .iter()
            .find(|&&i| g.current_has_subtype(i, Subtype::Treasure))
            .unwrap();
        remove(&mut g, treasure);
        assert!(!legal(&g, x));
        fund(&mut g, "1");
        assert!(legal(&g, x));
        if c.id == 52083 {
            let spell = announce(&mut g, x);
            assert_eq!(g.object(spell).unwrap().mana_spent_to_cast.total(), 1);
        } else {
            later(&mut g);
            fund(&mut g, "1");
            assert!(g.exile.contains(&x));
            assert!(!legal(&g, x));
        }
    }
}
fn theft(c: &Case) {
    let mut g = three();
    let src = add(&mut g, A, &c.def);
    let land = matches!(c.id, 53646 | 67788);
    let d = if land {
        real("Forest")
    } else {
        real("Grizzly Bears")
    };
    if c.id == 23524 {
        place(&mut g, &d, B, Zone::Hand);
    } else {
        top(&mut g, B, &d);
    }
    match c.id {
        6895 | 6897 => {
            g.turn.active_player = B;
            let first = place(&mut g, &probe(Instant, 0), A, Zone::Hand);
            announce(&mut g, first);
            let q = pending(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            resolve(&mut g);
            main_phase(&mut g);
        }
        28095 => {
            ability(&mut g, src, false, 0, vec![Target::Player(B)]);
            choose(&mut g, true);
        }
        18512 | 18514 => {
            let h = add(&mut g, A, &probe(Creature, 1));
            assert!(g.attach_object_to_target(src, ironsmith::object::AttachmentTarget::Object(h)));
            g.refresh_continuous_state().unwrap();
            hit(&mut g, h);
        }
        _ => hit(&mut g, src),
    }
    let x = exile(&g);
    if matches!(c.id, 45333 | 45335 | 23524) {
        assert!(!g.is_face_down(x));
        fund(&mut g, "1g");
        assert!(legal(&g, x));
        if c.id == 45333 {
            add(&mut g, A, &c.def);
            remove(&mut g, src);
            assert!(!legal(&g, x));
        }
        if c.id == 23524 {
            remove(&mut g, src);
            assert!(legal(&g, x));
        }
    } else {
        hidden(&g, x);
        if matches!(c.id, 28088 | 28095 | 53647 | 67790 | 18512 | 6895) {
            let readers =
                |g: &GameState| [B, C].map(|p| g.can_player_look_at_face_down_exiled_card(x, p));
            assert_eq!(readers(&g), [false, false], "before the viewer leaves");
            assert_eq!(g.object(x).unwrap().owner, B);
            assert!(g.leave_game(A).unwrap());
            assert!(g.exile.contains(&x) && g.is_face_down(x));
            assert_eq!(
                readers(&g),
                [false, false],
                "B owns the card and C is an unrelated opponent after A leaves"
            );
        } else if land {
            assert!(!legal(&g, x));
        } else {
            take(&mut g, C, src);
            hidden(&g, x);
            assert!(!g.can_player_look_at_face_down_exiled_card(x, C));
            remove(&mut g, src);
            hidden(&g, x);
            fund(&mut g, if c.id == 53648 { "1g" } else { "rr" });
            let s = announce(&mut g, x);
            assert_eq!(g.object(s).unwrap().owner, B);
            assert_eq!(g.stack.last().unwrap().controller, A);
        }
    }
}
fn lukka(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    if c.id == 39862 {
        let y = add(&mut g, A, &probe(Creature, 3));
        for ty in [Creature, Land, Instant] {
            top(&mut g, A, &probe(ty, 3));
        }
        fire(&mut g, src, true, 1, Some(y));
        assert_eq!(g.exile.len(), 1);
        assert_eq!(g.player(A).unwrap().library.len(), 3);
        assert_eq!(g.battlefield.len(), 1);
        assert_eq!(
            g.turn_store
                .turn_history
                .event_records
                .iter()
                .filter(|r| r
                    .event
                    .downcast::<ironsmith::events::CardRevealedEvent>()
                    .is_some())
                .count(),
            3
        );
        return;
    }
    let d = if c.id == 39864 {
        let mut d = probe(Creature, 1);
        d.additional_cost = ironsmith::TotalCost::from_cost(ironsmith::costs::Cost::sacrifice(
            ironsmith::ObjectFilter::specific(src),
        ));
        d
    } else if c.id == 39867 {
        paid_spell(Creature)
    } else if c.id == 39866 {
        let faces = subject(
            &json!({"route":"giant-killer-chop-down","faces":["Giant Killer","Chop Down"]}),
        );
        for f in &faces {
            g.register_linked_face_definition(f);
        }
        add(&mut g, B, &real("Serra Angel"));
        faces[0].clone()
    } else {
        probe(Creature, 1)
    };
    let card = top(&mut g, A, &d);
    let key = g.object(card).unwrap().stable_id;
    top(&mut g, A, &probe(Instant, 0));
    top(&mut g, A, &real("Forest"));
    fire(&mut g, src, true, 0, None);
    assert_eq!(g.exile.len(), 3);
    let x = g.find_object_by_stable_id(key).unwrap();
    for &i in g.exile.iter() {
        if i != x {
            assert!(!legal(&g, i));
        }
    }
    if c.id == 39866 {
        fund(&mut g, "2w");
        let alt=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==x&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf|ironsmith::CastingMethod::SplitOtherHalfPlayFrom{..}))).expect("cast Adventure from exile");
        act(&mut g, A, alt, &mut First).unwrap();
        assert_eq!(g.object(g.stack[0].object_id).unwrap().name, "Chop Down");
        return;
    }
    assert!(!legal(&g, x));
    fund(&mut g, "1");
    restricted(&mut g, x);
    if c.id == 39860 {
        remove(&mut g, src);
        assert!(!legal(&g, x));
        add(&mut g, A, &c.def);
        assert!(legal(&g, x));
    }
    let spell = announce(&mut g, x);
    if c.id == 39864 {
        assert!(!g.battlefield.contains(&src));
    }
    assert!(g.object(spell).is_some());
    resolve(&mut g);
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
    if c.id == 39867 {
        assert_eq!(g.player(A).unwrap().life, 17);
    }
}

fn spell_cards(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
        .collect()
}
fn bard(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    g.set_class_level(src, if c.id == 5237 { 2 } else { 3 });
    g.refresh_continuous_state().unwrap();
    let mut d = probe(Creature, 3);
    d.card.supertypes.push(Supertype::Legendary);
    d.card.mana_cost = Some(ManaCost::from_symbols(vec![
        ManaSymbol::Generic(2),
        ManaSymbol::Green,
    ]));
    let id = place(&mut g, &d, A, Zone::Hand);
    if c.id == 5235 {
        let faces = subject(
            &json!({"route":"kolvori-god-of-kinship-the-ringhart-crest","faces":["Kolvori, God of Kinship","The Ringhart Crest"]}),
        );
        for f in &faces {
            g.register_linked_face_definition(f);
        }
        top(&mut g, A, &faces[0]);
    } else {
        top(&mut g, A, &probe(Instant, 0));
    }
    top(&mut g, A, &real("Forest"));
    fund(&mut g, "1");
    assert!(!legal(&g, id));
    fund(&mut g, "1");
    announce(&mut g, id);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    let q = pending(&mut g);
    stack(&mut g, q);
    if c.id == 5237 {
        assert_eq!(g.stack.len(), 1);
    } else {
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 2);
        if c.id == 5235 {
            let x = *g
                .exile
                .iter()
                .find(|&&x| g.object(x).unwrap().name.starts_with("Kolvori"))
                .unwrap();
            fund(&mut g, "2gg");
            let actions = spell_cards(&g, x);
            assert_eq!(actions.len(), 2);
            let mut results = Vec::new();
            for a in actions {
                let mut h = g.clone();
                act(&mut h, A, a, &mut First).unwrap();
                results.push(h.object(h.stack[0].object_id).unwrap().name.to_string());
            }
            assert!(results.iter().any(|s| s == "The Ringhart Crest"));
            assert!(results.iter().any(|s| s == "Kolvori, God of Kinship"));
        } else {
            assert!(g.exile.iter().all(|&x| legal(&g, x)));
            later(&mut g);
            assert_eq!(g.exile.len(), 2);
            assert!(g.exile.iter().all(|&x| !legal(&g, x)));
        }
    }
}
fn kaldring(c: &Case) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    if c.id == 35468 {
        let x = add(&mut g, A, &c.def);
        g.remove_summoning_sickness(x);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        assert!(g.is_tapped(x));
        stack(&mut g, q);
        resolve(&mut g);
        assert!(!g.is_tapped(x));
        return;
    }
    let back = c
        .faces
        .iter()
        .find(|d| d.card.name.starts_with("Kaldring"))
        .unwrap();
    let src = add(&mut g, A, back);
    if c.id == 35460 {
        let mut cards = vec![];
        for ty in [
            Artifact,
            Enchantment,
            Land,
            Creature,
            Planeswalker,
            Instant,
            Sorcery,
        ] {
            let mut d = probe(ty, 1);
            d.card.supertypes.push(Supertype::Snow);
            let x = place(&mut g, &d, A, Zone::Graveyard);
            cards.push((x, !matches!(ty, Instant | Sorcery)));
        }
        let plain = place(&mut g, &real("Forest"), A, Zone::Graveyard);
        cards.push((plain, false));
        let p = g
            .current_abilities(src)
            .unwrap()
            .into_iter()
            .find_map(|a| match a.kind {
                AbilityKind::Activated(t) => Some(t.effects),
                _ => None,
            })
            .unwrap();
        let req = requirements(&g, &p, A, Some(src), None);
        for (x, ok) in cards {
            assert_eq!(
                req.iter()
                    .any(|r| r.legal_targets.contains(&Target::Object(x))),
                ok
            );
        }
        return;
    }
    let mut d = if c.id == 35478 {
        paid_spell(Creature)
    } else {
        probe(Creature, 1)
    };
    d.card.supertypes.push(Supertype::Snow);
    if c.id == 35461 {
        d = CardDefinitionBuilder::new(CardId::new(), "Snow Foreteller")
            .card_types(vec![Creature])
            .supertypes(vec![Supertype::Snow])
            .foretell(ManaCost::from_generic(1))
            .mana_cost(ManaCost::from_generic(1))
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
    }
    let x = place(&mut g, &d, A, Zone::Graveyard);
    let k = g.object(x).unwrap().stable_id;
    fire(&mut g, src, true, 0, Some(x));
    assert!(g.stack.is_empty());
    assert!(g.player(A).unwrap().graveyard.contains(&x));
    assert!(!legal(&g, x));
    fund(&mut g, "1");
    restricted(&mut g, x);
    if c.id == 35466 {
        later(&mut g);
        fund(&mut g, "1");
        assert!(g.player(A).unwrap().graveyard.contains(&x));
        assert!(!legal(&g, x));
    } else {
        if c.id == 35461 {
            fund(&mut g, "2");
            assert!(!ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::SpecialAction(ironsmith::SpecialAction::Foretell{card_id})if *card_id==x)));
        }
        let s = announce(&mut g, x);
        assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), 1);
        resolve(&mut g);
        let y = g.find_object_by_stable_id(k).unwrap();
        assert!(g.battlefield.contains(&y) && g.is_tapped(y));
        if c.id == 35478 {
            assert_eq!(g.player(A).unwrap().life, 17);
        }
    }
}
fn illithid(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let x = add(&mut g, B, &real("Serra Angel"));
    let key = g.object(x).unwrap().stable_id;
    g.tap(x);
    let mut ts = vec![Target::Object(x)];
    let y = if c.id == 32337 {
        let f = subject(
            &json!({"route":"kolvori-god-of-kinship-the-ringhart-crest","faces":["Kolvori, God of Kinship","The Ringhart Crest"]}),
        );
        for d in &f {
            g.register_linked_face_definition(d);
        }
        add(&mut g, B, &f[0])
    } else {
        add(&mut g, B, &real("Grizzly Bears"))
    };
    let ky = g.object(y).unwrap().stable_id;
    g.tap(y);
    ts.push(Target::Object(y));
    ability(&mut g, src, false, 0, ts);
    resolve(&mut g);
    assert!(g.is_face_down(x));
    assert!(g.current_has_subtype(x, Subtype::Horror));
    assert_eq!(g.current_power(x), Some(2));
    assert_eq!(g.is_face_down(y), c.id != 32337);
    match c.id {
        32329 => {
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::create_token_copy(ChooseSpec::SpecificObject(x))],
            ));
            resolve(&mut g);
            let id = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert!(!g.is_face_down(id));
            assert_eq!(g.current_power(id), Some(2));
            assert_eq!(g.current_toughness(id), Some(2));
            assert!(g.current_has_subtype(id, Subtype::Horror));
            // CR 708.2a: test rules-name matching, not the display label
            // used by current_name for a nameless face-down creature.
            let mut nameless = ironsmith::ObjectFilter::creature();
            nameless.nameless = true;
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::destroy_all(nameless)],
            ));
            resolve(&mut g);
            assert!(g.battlefield.contains(&src), "named source");
            assert!(!g.battlefield.contains(&x), "original nameless creature");
            assert!(!g.battlefield.contains(&id), "nameless face-up copy");
        }
        32330 => {
            g.move_object_by_effect(x, Zone::Hand).unwrap();
            assert!(g.public_card_reveals().any(|r| r.stable_id == key));
        }
        32338 => {
            g.untap(y);
            assert_eq!(g.find_object_by_stable_id(key), Some(x));
            assert_eq!(g.find_object_by_stable_id(ky), Some(y));
            assert!(g.is_tapped(x) && !g.is_tapped(y));
        }
        32339 => {
            assert!(g.can_player_look_at_face_down_permanent(x, B));
            assert!(!g.can_player_look_at_face_down_permanent(x, A));
        }
        32340 => {
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::new(ironsmith::effects::TurnFaceUpEffect::new(
                    ChooseSpec::SpecificObject(x),
                ))],
            ));
            resolve(&mut g);
            assert!(!g.is_face_down(x));
            assert_eq!(g.current_power(x), Some(4));
            assert!(!g.current_has_subtype(x, Subtype::Horror));
        }
        _ => {}
    }
}

fn access(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let snow = matches!(c.id, 13662 | 28098);
    let court = c.name == "Court of Locthwain";
    for cold in [false, true] {
        if cold && !snow {
            continue;
        }
        let mut h = g.clone();
        let mut d = paid_spell(Sorcery);
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![if cold {
            ManaSymbol::Snow
        } else {
            ManaSymbol::Green
        }]));
        top(&mut h, B, &d);
        ability(
            &mut h,
            src,
            false,
            usize::from(court),
            vec![Target::Player(B)],
        );
        choose(&mut h, true);
        let x = exile(&h);
        if !court {
            hidden(&h, x);
        }
        assert!(!legal(&h, x));
        fund(&mut h, "r");
        assert_eq!(legal(&h, x), !cold);
        if !cold {
            let s = announce(&mut h, x);
            assert_eq!(h.object(s).unwrap().mana_spent_to_cast.total(), 1);
            assert_eq!(h.player(A).unwrap().life, 17);
        }
    }
}
fn shared(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    let d = real("Grizzly Bears");
    let own = top(&mut g, A, &real("Forest"));
    if c.id != 58235 {
        top(&mut g, B, &d);
    }
    if c.id == 58234 {
        add(&mut g, A, &c.def);
        top(&mut g, B, &d);
    }
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::draw(1)]));
    resolve(&mut g);
    assert!(g.player(A).unwrap().hand.is_empty());
    assert!(g.player(A).unwrap().library.contains(&own));
    if c.id == 58235 {
        assert!(g.exile.is_empty());
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        assert!(!g.player(A).unwrap().has_lost);
    } else {
        let x = exile(&g);
        hidden(&g, x);
        assert_eq!(
            g.player(B).unwrap().library.len(),
            usize::from(c.id == 58234)
        );
        fund(&mut g, "rr");
        assert!(!legal(&g, x));
        fund(&mut g, "g");
        assert!(legal(&g, x));
        if c.id == 58238 {
            remove(&mut g, src);
            add(&mut g, A, &c.def);
            assert!(!legal(&g, x));
        } else {
            let s = announce(&mut g, x);
            assert_eq!(g.object(s).unwrap().owner, B);
        }
    }
}
fn spoils(c: &Case) {
    let mut g = three();
    let own = if c.id == 58228 { C } else { A };
    let src = add(&mut g, own, &c.def);
    if own == C {
        take(&mut g, A, src);
    }
    top(&mut g, A, &real("Forest"));
    top(&mut g, B, &probe(Sorcery, 0));
    fire(&mut g, src, false, 0, None);
    assert_eq!(g.exile.len(), 2);
    for &x in g.exile.iter() {
        assert!(legal(&g, x));
    }
    if c.id == 58230 {
        for x in g.exile.iter().copied() {
            let mut h = g.clone();
            let other = *h.exile.iter().find(|&&z| z != x).unwrap();
            let land = h.object(x).unwrap().owner == A;
            if land {
                ironsmith::special_actions::perform(
                    ironsmith::SpecialAction::PlayLand { card_id: x },
                    &mut h,
                    A,
                    &mut First,
                )
                .unwrap();
            } else {
                announce(&mut h, x);
            }
            let q = pending(&mut h);
            stack(&mut h, q);
            finish(&mut h);
            assert!(h.exile.contains(&other));
            assert!(!legal(&h, other));
        }
    } else {
        if c.id == 58228 {
            assert!(g.leave_game(C).unwrap());
            assert!(!g.battlefield.contains(&src));
            assert_eq!(hits(&pending(&mut g), src), 0);
        } else {
            remove(&mut g, src);
            add(&mut g, A, &c.def);
        }
        for &x in g.exile.iter() {
            if x != src {
                assert!(!legal(&g, x));
            }
        }
    }
}
// A raw zone change does not exercise the destruction replacement path.
fn destroy_for_replacement(g: &mut GameState, src: ObjectId, x: ObjectId) {
    g.refresh_continuous_state().unwrap();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::new(ironsmith::effects::DestroyEffect::with_spec(
            ChooseSpec::SpecificObject(x),
        ))],
    ));
    resolve(g);
    assert!(!g.battlefield.contains(&x));
}

fn activate_for_permission(g: &mut GameState, src: ObjectId, index: usize) {
    g.remove_summoning_sickness(src);
    let i = g
        .current_abilities(src)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(index)
        .unwrap()
        .0;
    let action=ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index}if *source==src&&*ability_index==i)).expect("permission activation is legal");
    act(g, A, action, &mut Choose(true)).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, src);
    choose(g, true);
    main_phase(g);
}
fn timed(c: &Case) {
    let mut g = three();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let src = if matches!(c.id, 50715..=50717) {
        g.new_object_id()
    } else {
        add(&mut g, A, &c.def)
    };
    let mut ty = if matches!(c.id, 10802 | 73830 | 73831 | 73442 | 18364) {
        Sorcery
    } else {
        Instant
    };
    if matches!(c.id, 73441 | 73443 | 18364) {
        ty = Creature;
    }
    let d = probe(ty, 0);
    match c.id {
        50715..=50717 => {
            place(&mut g, &d, B, Zone::Hand);
            cast(&mut g, &c.def, A, vec![Target::Player(B)]);
            resolve(&mut g);
        }
        18364 => {
            let x = add(&mut g, B, &paid_spell(Creature));
            destroy_for_replacement(&mut g, src, x);
            assert_eq!(g.counter_count(exile(&g), CounterType::Ice), 1);
        }
        73441..=73443 => {
            for _ in 0..3 {
                top(&mut g, A, &d);
            }
            if c.id == 73442 {
                fire(&mut g, src, true, 1, None);
            } else {
                let n = g.counter_count(src, CounterType::Loyalty);
                if n < 3 {
                    g.add_counters(src, CounterType::Loyalty, 4 - n).unwrap();
                }
                activate_for_permission(&mut g, src, 1);
                hidden(&g, exile(&g));
            }
        }
        73831 => {
            top(&mut g, A, &d);
            activate_for_permission(&mut g, src, 0);
            assert!(g.is_tapped(src));
        }
        73830 | 10802 => {
            top(&mut g, A, &d);
            fire(&mut g, src, true, 0, None);
        }
        54545 | 54546 => {
            top(&mut g, A, &d);
            top(&mut g, B, &d);
            step(&mut g, true);
            resolve(&mut g);
            assert_eq!(g.exile.len(), 2);
            die(&mut g, src);
            for &x in g.exile.iter() {
                if g.object(x).unwrap().owner == A {
                    assert!(legal(&g, x));
                } else {
                    assert!(!legal(&g, x));
                }
            }
            g.next_turn();
            g.turn.priority_player = Some(A);
            g.turn.phase = Phase::FirstMain;
            let x = *g
                .exile
                .iter()
                .find(|&&x| g.object(x).unwrap().owner == A)
                .unwrap();
            assert!(legal(&g, x));
            g.next_turn();
            g.next_turn();
            g.turn.active_player = A;
            step(&mut g, true);
            assert!(!legal(&g, x));
            assert!(g.exile.contains(&x));
            return;
        }
        67688 | 67689 => {
            top(&mut g, A, &d);
            step(&mut g, false);
            resolve(&mut g);
            main_phase(&mut g);
            let x = exile(&g);
            assert!(!legal(&g, x));
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::deal_damage(1, ChooseSpec::SpecificPlayer(B))],
            ));
            resolve(&mut g);
            assert!(legal(&g, x));
            if c.id == 67689 {
                let turn = g.turn.turn_number;
                assert!(g.turn_store.turn_history.player_lost_life_this_turn(B));
                let mut other = g.clone();
                assert!(other.leave_game(C).unwrap());
                other.turn.priority_player = Some(A);
                assert!(
                    legal(&other, x),
                    "uninjured bystander left, injured opponent remains"
                );
                assert!(g.leave_game(B).unwrap());
                assert_eq!(g.turn.turn_number, turn);
                assert_eq!(g.turn.active_player, A);
                g.turn.priority_player = Some(A);
                let control = place(&mut g, &d, A, Zone::Hand);
                assert!(legal(&g, control), "hand spell still legal after B leaves");
                assert!(
                    legal(&g, x),
                    "Theater should remember the life loss after B leaves; recorded={}",
                    g.turn_store.turn_history.player_lost_life_this_turn(B)
                );
            }
            return;
        }
        _ => {
            top(&mut g, A, &d);
            fire(&mut g, src, false, 0, None);
        }
    }
    let x = exile(&g);
    match c.id {
        18364 => {
            assert!(!legal(&g, x));
            fund(&mut g, "1");
            restricted(&mut g, x);
            announce(&mut g, x);
            assert_eq!(g.player(A).unwrap().life, 17);
        }
        73441 => {
            hidden(&g, x);
            let s = announce(&mut g, x);
            let again = g.move_object_by_effect(s, Zone::Exile).unwrap();
            assert!(!legal(&g, again));
        }
        73442 => {
            hidden(&g, x);
            assert!(!legal(&g, x));
            assert_eq!(g.player(A).unwrap().library.len(), 2);
        }
        73443 => {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(legal(&g, x));
            remove(&mut g, src);
            assert!(!legal(&g, x));
            main_phase(&mut g);
            assert!(legal(&g, x));
        }
        73830 | 10802 => restricted(&mut g, x),
        73831 => {
            let s = announce(&mut g, x);
            let q = pending(&mut g);
            stack(&mut g, q);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g);
            assert_eq!(
                g.current_name(src).as_deref(),
                Some("Volt-Charged Berserker")
            );
            assert_eq!(g.stack[0].object_id, s);
        }
        50715 => {
            assert!(!g.is_face_down(x));
            assert!(legal(&g, x));
        }
        50716 => {
            let s = announce(&mut g, x);
            let new = g.move_object_by_effect(s, Zone::Exile).unwrap();
            assert!(!legal(&g, new));
        }
        50717 | 71940 | 73375 | 73376 => {
            if c.id == 73376 {
                let y = add(&mut g, A, &real("Valakut Exploration"));
                let other = top(&mut g, A, &probe(Instant, 0));
                let k = g.object(other).unwrap().stable_id;
                fire(&mut g, y, false, 0, None);
                let other = g.find_object_by_stable_id(k).unwrap();
                announce(&mut g, other);
                resolve(&mut g);
                die(&mut g, y);
            }
            step(&mut g, true);
            if c.id == 73376 {
                assert!(g.stack.is_empty());
            } else {
                assert_eq!(g.stack.len(), 1);
                if c.id == 73375 {
                    resolve(&mut g);
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&id| g.current_has_subtype(id, Subtype::Powerstone))
                    );
                }
                announce(&mut g, x);
                resolve(&mut g);
                if c.id != 73375 {
                    resolve(&mut g);
                }
                assert_eq!(g.player(A).unwrap().life, 21);
                if c.id == 71940 {
                    assert_eq!(g.player(B).unwrap().life, 20);
                }
                if c.id == 50717 {
                    assert!(g.player(B).unwrap().hand.is_empty());
                    assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
                }
            }
        }
        _ => unreachable!(),
    }
}

fn spelljack(c: &Case) {
    let mut g = game();
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Borrowed")
        .card_types(vec![Instant])
        .mana_cost(ManaCost::from_generic(5))
        .with_spell_effect(vec![Effect::gain_life(1)]);
    if c.id == 61387 {
        b = b.buyback(ironsmith::TotalCost::from_cost(
            ironsmith::costs::Cost::life(2),
        ));
    }
    let y = cast(&mut g, &b.build(), B, vec![]);
    let k = g.object(y).unwrap().stable_id;
    cast(&mut g, &c.def, A, vec![Target::Object(y)]);
    resolve(&mut g);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.exile.contains(&x));
    let a = action(&g, A, x).unwrap();
    act(&mut g, A, a, &mut Choose(true)).unwrap();
    assert_eq!(
        g.player(A).unwrap().life,
        if c.id == 61387 { 18 } else { 20 }
    );
    resolve(&mut g);
    let id = g.find_object_by_stable_id(k).unwrap();
    if c.id == 61387 {
        assert!(g.player(B).unwrap().hand.contains(&id));
    } else {
        assert!(g.player(B).unwrap().graveyard.contains(&id));
    }
}
fn outpost(c: &Case) {
    struct Mode(&'static str);
    impl DecisionMaker for Mode {
        fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
            let o = ctx
                .options
                .iter()
                .find(|o| {
                    o.legal
                        && o.description
                            .to_ascii_lowercase()
                            .contains(&self.0.to_ascii_lowercase())
                })
                .unwrap_or_else(|| {
                    panic!(
                        "expected {} among {:?}",
                        self.0,
                        ctx.options
                            .iter()
                            .map(|o| &o.description)
                            .collect::<Vec<_>>()
                    )
                });
            vec![o.index]
        }
    }
    let mut g = game();
    let mut ids = vec![];
    for n in ["Khans", "Dragons"] {
        let id = place(&mut g, &c.def, A, Zone::Hand);
        let k = g.object(id).unwrap().stable_id;
        let e = g
            .move_object_with_etb_processing_with_dm(id, Zone::Battlefield, &mut Mode(n))
            .unwrap();
        assert!(!e.pending && e.programs.is_empty());
        let siege = g.find_object_by_stable_id(k).unwrap();
        assert!(
            g.chosen_named_option(siege)
                .is_some_and(|o| o.eq_ignore_ascii_case(n)),
            "expected {n}, found {:?}",
            g.chosen_named_option(siege)
        );
        ids.push(siege);
    }
    top(&mut g, A, &probe(Instant, 0));
    step(&mut g, false);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, ids[0]);
    resolve(&mut g);
    let x = exile(&g);
    assert!(legal(&g, x));
    let y = if c.id == 47456 {
        let y = add(&mut g, A, &real("Forest"));
        assert!(g.set_face_down(y));
        g.set_manifested(y);
        y
    } else {
        add(&mut g, A, &real("Grizzly Bears"))
    };
    remove(&mut g, y);
    let q = pending(&mut g);
    assert_eq!(hits(&q, ids[0]), 0);
    assert_eq!(hits(&q, ids[1]), 1);
}
fn voidwalker(c: &Case) {
    let mut g = game();
    let src = add(&mut g, A, &c.def);
    if c.id == 15529 {
        let d = paid_spell(Instant);
        let id = cast(&mut g, &d, B, vec![]);
        resolve(&mut g);
        assert_eq!(g.exile.len(), 1);
        let x = exile(&g);
        assert_ne!(id, x);
        ability(&mut g, src, true, 0, vec![]);
        die(&mut g, src);
        choose(&mut g, true);
        let s = announce(&mut g, x);
        assert_eq!(g.object(s).unwrap().mana_spent_to_cast.total(), 0);
        assert_eq!(g.player(A).unwrap().life, 17);
    } else {
        let d = real("Doomed Traveler");
        let a = add(&mut g, B, &d);
        let b = g.create_token_object_from_definition(&d, B, Zone::Battlefield);
        // Resolve token destruction independently so a failing nontoken
        // replacement cannot hide the token ruling (and vice versa).
        if c.id == 15532 {
            destroy_for_replacement(&mut g, src, b);
            let q = pending(&mut g);
            assert_eq!(hits(&q, b), 1, "token died");
            assert!(g.exile.is_empty());
            stack(&mut g, q);
            resolve(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&i| g.current_controller(i) == Some(B)
                        && g.current_has_subtype(i, Subtype::Spirit))
            );
        } else {
            let k = g.object(a).unwrap().stable_id;
            let mut h = g.clone();
            die(&mut h, src);
            destroy_for_replacement(&mut h, src, a);
            assert_eq!(hits(&pending(&mut h), a), 1, "baseline without Voidwalker");
            destroy_for_replacement(&mut g, src, a);
            assert_eq!(g.find_object_by_stable_id(k), Some(exile(&g)));
            assert_eq!(hits(&pending(&mut g), a), 0, "exiled card did not die");
        }
    }
}
fn chandra(c: &Case) {
    for accept in [false, true] {
        let mut g = game();
        let src = add(&mut g, A, &c.def);
        top(&mut g, A, &probe(Sorcery, 0));
        ability(&mut g, src, true, 0, vec![]);
        choose(&mut g, accept);
        if accept {
            assert_eq!(g.stack.len(), 1);
            assert!(g.exile.is_empty());
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
        } else {
            assert!(!legal(&g, exile(&g)));
            assert_eq!(g.player(B).unwrap().life, 18);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "rashmi" => rashmi(c),
        "theft" => theft(c),
        "lukka" => lukka(c),
        "bard" => bard(c),
        "kaldring" => kaldring(c),
        "illithid" => illithid(c),
        "access" => access(c),
        "shared" => shared(c),
        "spoils" => spoils(c),
        "timed" => timed(c),
        "spelljack" => spelljack(c),
        "outpost" => outpost(c),
        "voidwalker" => voidwalker(c),
        "chandra" => chandra(c),
        _ => unreachable!(),
    }
}

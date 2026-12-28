//! Track the original owner, current controller, and zone-change identity separately.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration,
    CardType::*,
    ChooseSpec, ColorSet, CombatState, DecisionMaker, Effect, LegalAction, ObjectFilter,
    OptionalCostsPaid, PlayerFilter, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue, TurnRunner, TurnRunnerState, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    ids::StableId,
    object::{AttachmentTarget, ObjectKind},
    triggers::Trigger,
};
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
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn piece(types: &[CardType]) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness").card_types(types.to_vec());
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(2, 4));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    b.build()
}
fn add(g: &mut GameState, p: PlayerId, types: &[CardType]) -> ObjectId {
    g.create_object_from_definition(&piece(types), p, Zone::Battlefield)
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn now(g: &GameState, s: StableId) -> ObjectId {
    g.find_object_by_stable_id(s).unwrap()
}
fn zone(g: &GameState, s: StableId) -> Zone {
    g.object(now(g, s)).unwrap().zone
}
fn control(g: &GameState, id: ObjectId, p: PlayerId) {
    assert_eq!(g.current_controller(id), Some(p), "permanent {id:?}");
}
fn modify(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    if e.targets.len() == 2 {
        let req = requirements(g, d.spell_effect.as_ref().unwrap(), p, Some(id), None);
        e.target_assignments =
            build_target_assignments(&req, &e.targets, 0).expect("recipient and permanent");
    }
    g.push_to_stack(e);
    resolve(g);
}
fn effect(g: &mut GameState, p: PlayerId, e: Effect) {
    let src = g.new_object_id();
    g.push_to_stack(StackEntry::ability(src, p, vec![e]));
    resolve(g);
}
fn take(g: &mut GameState, p: PlayerId, id: ObjectId, duration: Until) {
    effect(
        g,
        p,
        Effect::gain_control_with_duration(ChooseSpec::SpecificObject(id), duration),
    );
    control(g, id, p);
}
fn ability(
    g: &GameState,
    src: ObjectId,
    activated: bool,
    index: usize,
    ts: Vec<Target>,
) -> StackEntry {
    let (i, program) = g
        .current_abilities(src)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if activated => Some((i, a.effects)),
            AbilityKind::Triggered(a) if !activated => Some((i, a.effects)),
            _ => None,
        })
        .nth(index)
        .unwrap();
    let mut e = StackEntry::ability(src, g.current_controller(src).unwrap(), program.clone())
        .with_ability_index(i);
    if !ts.is_empty() {
        let req = requirements(g, &program, e.controller, Some(src), None);
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.targets = ts;
    }
    e
}
fn drain(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn spawn(g: &mut GameState, p: PlayerId, creator: PlayerId) {
    effect(
        g,
        p,
        Effect::create_tokens_player(
            piece(&[Artifact, Creature]),
            1,
            PlayerFilter::Specific(creator),
        ),
    );
}
fn creature_spell(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let s = key(g, id);
    g.push_to_stack(StackEntry::new(id, p));
    resolve(g);
    assert!(g.battlefield.contains(&now(g, s)));
    now(g, s)
}
fn warp(c: &Case) {
    let mut g = game();
    if c.id == 74318 {
        use ironsmith::{
            events::zones::matchers::WouldChangeZoneMatcher,
            replacement::{ReplacementAction, ReplacementEffect},
        };
        let x = add(&mut g, A, &[Creature]);
        let s = key(&g, x);
        let land = g.create_object_from_definition(&piece(&[Land]), A, Zone::Library);
        let l = key(&g, land);
        let rep = ReplacementEffect::with_matcher(
            x,
            A,
            WouldChangeZoneMatcher::new(
                ObjectFilter::specific(x),
                Some(Zone::Battlefield),
                Some(Zone::Library),
            ),
            ReplacementAction::ChangeDestination(Zone::Exile),
        );
        g.effect_store.replacement_effects.add_one_shot_effect(rep);
        play(&mut g, &c.def, A, vec![]);
        assert_eq!(zone(&g, s), Zone::Exile);
        assert_eq!(zone(&g, l), Zone::Battlefield);
        return;
    }
    // Exact-size libraries remove shuffle dependence. Two owned tokens fund
    // two extra reveals even though one of them is controlled by Bob.
    let observed = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 5))
        .with_trigger(
            Trigger::enters_battlefield(ObjectFilter::creature(), None),
            vec![Effect::gain_life(1)],
        )
        .build();
    let mut witnesses = vec![];
    for p in [A, B] {
        let x = g.create_object_from_definition(&observed, p, Zone::Battlefield);
        witnesses.push(key(&g, x));
    }
    let mut returns = vec![];
    for ty in [Artifact, Land, Enchantment] {
        let x = add(&mut g, A, &[ty]);
        returns.push(key(&g, x));
    }
    let t = g.create_token_object_from_definition(&piece(&[Creature]), A, Zone::Battlefield);
    take(&mut g, B, t, Until::Forever);
    g.create_token_object_from_definition(&piece(&[Creature]), A, Zone::Battlefield);
    let aura = g.create_object_from_definition(&card("Pacifism"), A, Zone::Library);
    let a = key(&g, aura);
    let other = g.create_object_from_definition(&piece(&[Creature]), A, Zone::Library);
    returns.push(key(&g, other));
    play(&mut g, &c.def, A, vec![]);
    assert!(g.stack.is_empty());
    assert!(tokens(&g).is_empty());
    for s in returns.iter().chain(witnesses.iter()) {
        assert_eq!(zone(&g, *s), Zone::Battlefield, "expected {s:?} back");
    }
    assert_eq!(zone(&g, a), Zone::Battlefield);
    let Some(AttachmentTarget::Object(attached)) = g.object(now(&g, a)).unwrap().attached_to else {
        panic!("Aura lacked a host")
    };
    assert!(g.current_is_creature(attached));
    drain(&mut g);
    assert_eq!(
        g.stack.iter().map(|e| e.controller).collect::<Vec<_>>(),
        [A, A, A, B, B, B]
    );
    // No host exists in this batch. Every card stays in the library.
    let mut h = game();
    for d in [
        piece(&[Instant]),
        piece(&[Sorcery]),
        piece(&[Planeswalker]),
        card("Pacifism"),
    ] {
        h.create_token_object_from_definition(&piece(&[Artifact]), A, Zone::Battlefield);
        h.create_object_from_definition(&d, A, Zone::Library);
    }
    play(&mut h, &c.def, A, vec![]);
    assert!(h.battlefield.is_empty());
    // Tokens cease to exist at the next state-based action checkpoint.
    ironsmith::apply_state_based_actions(&mut h).unwrap();
    assert_eq!(h.player(A).unwrap().library.len(), 4);
}
fn gather(c: &Case) {
    let mut g = three();
    if matches!(c.id, 26043 | 26045) {
        let d = card("Dregscape Zombie");
        let id = g.create_object_from_definition(&d, A, Zone::Graveyard);
        let s = key(&g, id);
        super::myriad::fund(&mut g, "b");
        let act = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==id))
            .unwrap();
        super::myriad::act(&mut g, A, act, &mut First).unwrap();
        play(&mut g, &c.def, B, vec![]);
        resolve(&mut g);
        let x = now(&g, s);
        control(&g, x, B);
        assert!(g.object_has_ability(x, &StaticAbility::haste()));
        let mut h = g.clone();
        effect(
            &mut h,
            B,
            Effect::move_to_zone(ChooseSpec::SpecificObject(x), Zone::Hand, false),
        );
        assert_eq!(zone(&h, s), Zone::Exile);
        let mut q = TriggerQueue::new();
        TurnRunner::from_state_for_sync(TurnRunnerState::EndStep)
            .advance(&mut g, &mut q)
            .unwrap();
        assert_eq!(q.entries.len(), 1);
        assert_eq!(q.entries[0].controller, A);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(zone(&g, s), Zone::Exile);
    } else if matches!(c.id, 26044 | 26047) {
        play(&mut g, &c.def, A, vec![]);
        play(&mut g, &c.def, B, vec![]);
        for p in [A, B] {
            let x = creature_spell(&mut g, &piece(&[Creature]), p);
            control(&g, x, p);
        }
    } else if c.id == 26046 {
        for p in [A, B] {
            let mut h = g.clone();
            h.create_object_from_definition(&card("Sage of Fables"), p, Zone::Battlefield);
            play(&mut h, &c.def, A, vec![]);
            let d = CardDefinitionBuilder::new(CardId::new(), "Apprentice")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Wizard])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let x = creature_spell(&mut h, &d, B);
            control(&h, x, A);
            assert_eq!(
                h.counter_count(x, CounterType::PlusOnePlusOne),
                u32::from(p == A)
            );
        }
    } else if c.id == 26042 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Kicked")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
            .kicker_mana(ironsmith::ManaCost::from_generic(1))
            .with_trigger(
                Trigger::this_enters_battlefield(),
                vec![Effect::gain_life(2)],
            )
            .build();
        let id = g.create_object_from_definition(&d, B, Zone::Stack);
        let s = key(&g, id);
        let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(StackEntry::new(id, B).with_optional_costs_paid(paid));
        play(&mut g, &c.def, A, vec![]);
        resolve(&mut g);
        control(&g, now(&g, s), A);
        assert!(
            g.object(now(&g, s))
                .unwrap()
                .optional_costs_paid
                .was_kicked()
        );
        drain(&mut g);
        assert_eq!(g.stack[0].controller, A);
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 22);
    } else {
        let prior = creature_spell(&mut g, &piece(&[Creature]), B);
        play(&mut g, &c.def, A, vec![]);
        control(&g, prior, B);
        for p in [B, C] {
            let x = creature_spell(&mut g, &piece(&[Creature]), p);
            control(&g, x, A);
            assert_eq!(g.object(x).unwrap().owner, p);
            let y = g.create_object_from_definition(&piece(&[Creature]), p, Zone::Graveyard);
            let s = key(&g, y);
            effect(
                &mut g,
                p,
                Effect::move_to_zone(ChooseSpec::SpecificObject(y), Zone::Battlefield, false),
            );
            control(&g, now(&g, s), A);
            spawn(&mut g, p, p);
        }
        assert_eq!(tokens(&g).len(), 2);
        for t in tokens(&g) {
            control(&g, t, A);
        }
        ironsmith::turn::execute_cleanup_step(&mut g);
        g.next_turn();
        let later = creature_spell(&mut g, &piece(&[Creature]), B);
        control(&g, later, B);
    }
}
fn give(c: &Case) {
    use Target::{Object, Player};
    let mut g = three();
    let name = c.name.as_str();
    if name == "Humble Defector" {
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        for _ in 0..3 {
            g.create_object_from_definition(&piece(&[Land]), A, Zone::Library);
        }
        g.remove_summoning_sickness(x);
        if c.id == 31743 {
            let dummy = g.new_object_id();
            g.push_to_stack(StackEntry::ability(dummy, B, vec![Effect::gain_life(1)]));
            for p in [A, B] {
                g.turn.active_player = p;
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x)),
                    p == A
                );
            }
        } else {
            g.push_to_stack(ability(&g, x, true, 0, vec![Player(B)]));
            if c.id == 31745 {
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            }
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
            match c.id {
                31744 => {
                    control(&g, x, B);
                    assert!(g.leave_game(B).unwrap());
                    control(&g, x, A);
                }
                31746 => {
                    control(&g, x, B);
                    assert!(g.leave_game(A).unwrap());
                    assert!(!g.battlefield.contains(&x));
                }
                _ => assert!(!g.battlefield.contains(&x)),
            }
        }
        return;
    }
    let owner = if c.id == 5684 { B } else { A };
    let x = add(&mut g, owner, &[Creature]);
    if name == "Donate" {
        let aura = g.create_object_from_definition(&card("Pacifism"), A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
        play(&mut g, &c.def, A, vec![Player(B), Object(aura)]);
        control(&g, aura, B);
        control(&g, x, A);
        assert_eq!(
            g.object(aura).unwrap().attached_to,
            Some(AttachmentTarget::Object(x))
        );
        return;
    }
    if c.id == 5684 {
        take(&mut g, A, x, Until::EndOfTurn);
    }
    let recipient = if c.id == 5684 { A } else { B };
    let targets = vec![Player(recipient), Object(x)];
    if name == "Harmless Offering" {
        play(&mut g, &c.def, A, targets);
        control(&g, x, B);
        return;
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.push_to_stack(ability(&g, src, true, 0, targets));
    if matches!(c.id, 5682 | 76680) {
        let mut h = g.clone();
        assert!(h.leave_game(B).unwrap());
        resolve(&mut h);
        control(&h, x, A);
        let mut h = g.clone();
        take(&mut h, C, x, Until::Forever);
        resolve(&mut h);
        control(&h, x, C);
    }
    resolve(&mut g);
    control(&g, x, recipient);
    assert_eq!(g.object(x).unwrap().owner, owner);
    if c.id == 76679 {
        assert!(g.leave_game(B).unwrap());
        control(&g, x, A);
    } else if c.id == 76681 {
        assert!(g.leave_game(A).unwrap());
        assert!(!g.battlefield.contains(&x));
    } else {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
        g.next_turn();
        control(&g, x, recipient);
    }
}
fn owner(c: &Case) {
    use Target::{Object, Player};
    let mut g = game();
    let n = c.name.as_str();
    let who = if matches!(n, "Enslave" | "Agent of Treachery") {
        B
    } else {
        A
    };
    let x = if matches!(c.id, 16752 | 31324) {
        let lib = g.create_object_from_definition(&piece(&[Creature]), A, Zone::Library);
        g.move_object_by_effect(lib, Zone::Battlefield).unwrap()
    } else {
        spawn(&mut g, if who == A { B } else { A }, who);
        tokens(&g)[0]
    };
    assert_eq!(g.object(x).unwrap().owner, who);
    if who == A && n != "Jon Irenicus, Shattered One" {
        take(&mut g, B, x, Until::Forever);
    }
    if n == "Brand" || n == "Misfortune's Gain" {
        play(
            &mut g,
            &c.def,
            A,
            if n == "Brand" {
                vec![]
            } else {
                vec![Object(x)]
            },
        );
        if n == "Brand" {
            control(&g, x, A);
        } else {
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.player(A).unwrap().life, 24);
            assert_eq!(g.player(B).unwrap().life, 20);
        }
        return;
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if n == "Enslave" {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        control(&g, x, A);
    }
    let (activated, i, ts) = match n {
        "Homeward Path" => (true, 1, vec![]),
        "Trostani Discordant" => (false, 1, vec![]),
        "Despotic Scepter" => (true, 0, vec![Object(x)]),
        "Enslave" => (false, 0, vec![]),
        "Jon Irenicus, Shattered One" => (false, 0, vec![Player(B), Object(x)]),
        _ => (false, 0, vec![Object(x)]),
    };
    g.push_to_stack(ability(&g, src, activated, i, ts));
    resolve(&mut g);
    match n {
        "Despotic Scepter" => assert!(!g.battlefield.contains(&x)),
        "Enslave" => {
            assert_eq!(g.player(B).unwrap().life, 19);
            assert_eq!(g.player(A).unwrap().life, 20);
        }
        "Jon Irenicus, Shattered One" => control(&g, x, B),
        _ => control(&g, x, A),
    }
    if let Some(o) = g.object(x) {
        assert_eq!(o.owner, who);
    }
}
fn creator(c: &Case) {
    for branch in 0..if c.comment.starts_with("If an effect changes") {
        3
    } else {
        2
    } {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let order = c.comment.starts_with("If an effect changes");
        match (order, branch) {
            (true, 1) => {
                let d = card("Crafty Cutpurse");
                let src = g.create_object_from_definition(&d, B, Zone::Battlefield);
                g.push_to_stack(ability(&g, src, false, 0, vec![]));
                resolve(&mut g);
            }
            (true, 2) => play(&mut g, &card("Gather Specimens"), B, vec![]),
            _ => {}
        }
        if !order && branch == 1 {
            spawn(&mut g, A, B);
        } else {
            spawn(&mut g, B, A);
        }
        let ids = tokens(&g);
        let substitute = matches!(
            c.name.as_str(),
            "Divine Visitation" | "Draconic Visitor" | "Holo-Engineer"
        );
        assert_eq!(
            ids.len(),
            if branch == 1 || substitute { 1 } else { 2 },
            "creation branch {branch}"
        );
        let original = ids
            .iter()
            .filter(|&&i| g.object(i).unwrap().name == "Witness")
            .count();
        assert_eq!(
            original,
            usize::from(branch == 1 || !substitute),
            "creation branch {branch}"
        );
        for id in ids {
            assert_eq!(g.object(id).unwrap().owner, if branch == 1 { B } else { A });
            control(&g, id, if branch == 0 { A } else { B });
        }
    }
}
fn hold(c: &Case) {
    let mut g = three();
    if c.id == 54663 {
        let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        take(&mut g, A, src, Until::EndOfTurn);
        g.push_to_stack(ability(&g, src, false, 0, vec![Target::Object(src)]));
        resolve(&mut g);
        g.next_turn();
        control(&g, src, A);
        return;
    }
    let target = add(&mut g, B, &[Artifact, Creature]);
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.name == "Willbreaker" {
        let shock = card("Shock");
        let spell = g.create_object_from_definition(&shock, A, Zone::Hand);
        super::myriad::fund(&mut g, "r");
        let action = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==spell))
            .unwrap();
        struct Aim(ObjectId);
        impl DecisionMaker for Aim {
            fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
                vec![Target::Object(self.0)]
            }
        }
        super::myriad::act(&mut g, A, action, &mut Aim(target)).unwrap();
        drain(&mut g);
        assert_eq!(g.stack.last().unwrap().object_id, src);
    } else {
        g.push_to_stack(ability(&g, src, false, 0, vec![Target::Object(target)]));
    }
    let temporary = c.name == "Conquering Manticore";
    for early in [true, false] {
        for stolen in [true, false] {
            let mut h = g.clone();
            if !early {
                resolve(&mut h);
                control(&h, target, A);
            }
            if stolen {
                take(&mut h, C, src, Until::Forever);
            } else {
                h.move_object_by_effect(src, Zone::Exile).unwrap();
            }
            if early {
                resolve(&mut h);
            }
            control(&h, target, if temporary { A } else { B });
            if stolen {
                take(&mut h, A, src, Until::Forever);
            }
            ironsmith::turn::execute_cleanup_step(&mut h);
            h.next_turn();
            control(&h, target, B);
        }
    }
}
fn drake(c: &Case) {
    for branch in 0..4 {
        let mut g = game();
        let target = add(&mut g, B, &[Creature]);
        let shield = |h: &mut GameState| {
            modify(
                h,
                target,
                Modification::AddAbility(StaticAbility::protection(
                    ironsmith::ability::ProtectionFrom::Color(ColorSet::BLUE),
                )),
            )
        };
        if branch == 3 {
            shield(&mut g);
        }
        let src = creature_spell(&mut g, &c.def, A);
        drain(&mut g);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(
            g.stack[0].targets.contains(&Target::Object(target)),
            branch != 3
        );
        if branch == 1 {
            g.move_object_by_effect(target, Zone::Exile).unwrap();
        }
        if branch == 2 {
            shield(&mut g);
        }
        resolve(&mut g);
        if branch == 0 {
            control(&g, src, B);
            control(&g, target, A);
        } else {
            assert!(!g.battlefield.contains(&src));
            if branch != 1 {
                control(&g, target, B);
            }
        }
    }
}
fn confusion(c: &Case) {
    let mut g = game();
    let (incoming, prior) = if c.id == 12809 {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let old = add(&mut g, B, &[Land]);
        let origin = g.create_object_from_definition(&piece(&[Artifact, Land]), A, Zone::Hand);
        let s = key(&g, origin);
        effect(
            &mut g,
            A,
            Effect::move_to_zone(ChooseSpec::SpecificObject(origin), Zone::Battlefield, false),
        );
        (now(&g, s), old)
    } else {
        let old = add(&mut g, B, &[Enchantment]);
        (creature_spell(&mut g, &c.def, A), old)
    };
    drain(&mut g);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, vec![Target::Object(prior)]);
    for lost in [incoming, prior] {
        let mut h = g.clone();
        h.move_object_by_effect(lost, Zone::Exile).unwrap();
        resolve(&mut h);
        if lost == incoming {
            control(&h, prior, B);
        } else {
            control(&h, incoming, A);
        }
    }
    let mut h = g.clone();
    modify(&mut h, prior, Modification::SetCardTypes(vec![Creature]));
    resolve(&mut h);
    control(&h, prior, B);
    control(&h, incoming, A);
    resolve(&mut g);
    control(&g, prior, A);
    control(&g, incoming, B);
}
fn currency(c: &Case) {
    let mut g = three();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let target = add(&mut g, B, &[Artifact]);
    let owned = add(&mut g, A, &[Artifact]);
    take(&mut g, B, owned, Until::Forever);
    let held = add(&mut g, B, &[Artifact]);
    take(&mut g, A, held, Until::Forever);
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack[0].targets, vec![Target::Object(target)]);
    for which in [src, target] {
        let mut h = g.clone();
        h.move_object_by_effect(which, Zone::Exile).unwrap();
        resolve(&mut h);
        if which == src {
            control(&h, target, B);
        } else {
            control(&h, src, A);
        }
    }
    take(&mut g, C, src, Until::Forever);
    resolve(&mut g);
    control(&g, target, C);
    control(&g, src, B);
}
fn swap(c: &Case) {
    let mut g = three();
    let n = c.name.as_str();
    let spell = c.def.card.is_instant() || c.def.card.is_sorcery();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let left = if matches!(c.id, 17660 | 58521) { C } else { A };
    let (t, u): (&[CardType], &[CardType]) = match n {
        "Vedalken Plotter" => (&[Land], &[Land]),
        "Daring Thief" if c.id == 15313 => (&[Artifact], &[Artifact, Land]),
        _ => (&[Creature], &[Creature]),
    };
    let x = add(&mut g, left, t);
    let y = add(&mut g, B, u);
    let ts = vec![Target::Object(x), Target::Object(y)];
    let e = if spell {
        let mut e = StackEntry::new(src, A);
        if n == "Shifting Grift" {
            e.chosen_modes = Some(vec![0]);
        }
        let req = requirements(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(src),
            e.chosen_modes.as_deref(),
        );
        e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
        e.with_targets(ts)
    } else {
        let active = matches!(n, "Oko, Thief of Crowns" | "Djinn of Infinite Deceits");
        ability(
            &g,
            src,
            active,
            if n == "Oko, Thief of Crowns" { 2 } else { 0 },
            ts,
        )
    };
    g.push_to_stack(e);
    assert!(!validate_stack_entry_targets(&g, &g.stack[0]).unwrap().2);
    for lost in [x, y] {
        let mut h = g.clone();
        h.move_object_by_effect(lost, Zone::Exile).unwrap();
        resolve(&mut h);
        if lost == x {
            control(&h, y, B);
        } else {
            control(&h, x, left);
        }
    }
    if matches!(n, "Legerdemain" | "Daring Thief" | "Role Reversal") {
        let mut h = g.clone();
        modify(&mut h, y, Modification::SetCardTypes(vec![Enchantment]));
        resolve(&mut h);
        control(&h, x, left);
        control(&h, y, B);
    }
    if matches!(n, "Djinn of Infinite Deceits" | "Shifting Grift") {
        let mut h = g.clone();
        take(&mut h, left, y, Until::EndOfTurn);
        resolve(&mut h);
        ironsmith::turn::execute_cleanup_step(&mut h);
        h.next_turn();
        control(&h, x, left);
        control(&h, y, B);
    }
    resolve(&mut g);
    control(&g, x, B);
    control(&g, y, left);
    if !spell {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    ironsmith::turn::execute_cleanup_step(&mut g);
    g.next_turn();
    if c.id == 58517 {
        modify(&mut g, y, Modification::SetCardTypes(vec![Enchantment]));
    }
    control(&g, x, B);
    control(&g, y, left);
}
fn steal(c: &Case) {
    let mut g = three();
    let x = add(&mut g, B, &[Artifact]);
    let y = add(&mut g, C, &[Land]);
    let z = add(&mut g, B, &[Creature]);
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let ts = vec![Target::Object(x), Target::Object(y)];
    let req = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
    let mut e = StackEntry::new(id, A).with_targets(ts.clone());
    e.target_assignments = build_target_assignments(&req, &ts, 0).unwrap();
    g.push_to_stack(e);
    if c.id == 6720 {
        take(&mut g, C, x, Until::Forever);
    }
    resolve(&mut g);
    control(&g, x, if c.id == 6720 { C } else { A });
    control(&g, y, A);
    control(&g, z, B);
}
struct Select {
    chosen: Vec<ObjectId>,
    steps: usize,
}
impl DecisionMaker for Select {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        ctx.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        self.steps += 1;
        assert!(self.steps < 20, "repeated object choices");
        assert!(
            g.stack.iter().all(|e| !e.is_ability),
            "interleaved an ability during resolution"
        );
        let ids = ctx
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        if let Some(&id) = self.chosen.iter().find(|id| ids.contains(id)) {
            return vec![id];
        }
        ids.into_iter().take(ctx.min.max(1)).collect()
    }
}
fn inniaz(c: &Case) {
    for n in [2, 3, 5] {
        let mut g = if c.id == 33129 { game() } else { three() };
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Bird")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 2))
            .flying()
            .build();
        let mut birds = vec![];
        for _ in 0..n {
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.remove_summoning_sickness(x);
            birds.push(x);
        }
        let b = add(&mut g, B, &[Artifact]);
        let z = (!matches!(c.id, 33129 | 33126)).then(|| add(&mut g, C, &[Creature]));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let attacks = birds
            .iter()
            .map(|&id| AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            })
            .collect::<Vec<_>>();
        let mut combat = CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(&mut g, &mut combat, &mut q, &attacks).unwrap();
        g.combat = Some(combat);
        assert_eq!(q.entries.len(), usize::from(n >= 3));
        if n < 3 {
            continue;
        }
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert!(g.stack[0].targets.is_empty());
        let give = match c.id {
            33131 => {
                for &x in &birds {
                    g.move_object_by_effect(x, Zone::Exile).unwrap();
                }
                src
            }
            33134 => add(&mut g, A, &[Artifact]),
            _ => birds[0],
        };
        let mut dm = Select {
            chosen: vec![give, b],
            steps: 0,
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
        control(&g, give, B);
        control(&g, b, if c.id == 33129 { A } else { C });
        if let Some(x) = z {
            control(&g, x, A);
        }
        if c.id == 33126 {
            assert!(
                g.battlefield
                    .iter()
                    .all(|&id| g.current_controller(id) != Some(A)
                        || g.object(id).unwrap().owner == A)
            );
        }
        if give == birds[0] {
            assert!(g.is_tapped(give));
            assert!(
                !g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|e| e.creature == give)
            );
        }
        if c.id == 33133 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
            g.next_turn();
            control(&g, give, B);
            assert!(g.leave_game(B).unwrap());
            control(&g, give, A);
            assert!(!g.battlefield.contains(&b));
        }
    }
}
fn order(c: &Case) {
    struct Direction(bool);
    impl DecisionMaker for Direction {
        fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if c.options.len() == 2
                && c.options
                    .iter()
                    .any(|o| o.description.to_lowercase().contains("left"))
            {
                return vec![
                    c.options
                        .iter()
                        .find(|o| {
                            o.description.to_lowercase().contains(if self.0 {
                                "left"
                            } else {
                                "right"
                            })
                        })
                        .unwrap()
                        .index,
                ];
            }
            First.decide_options(g, c)
        }
    }
    let mut results = vec![];
    for left in [false, true] {
        let mut g = three();
        let d = CardDefinitionBuilder::new(CardId::new(), "Hidden")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 4))
            .shroud()
            .build();
        let mut creatures = vec![];
        for p in [A, B, C] {
            if p == C && c.id == 47155 {
                continue;
            }
            creatures.push(g.create_object_from_definition(&d, p, Zone::Battlefield));
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        resolve_stack_entry_with(&mut g, &mut Direction(left))
            .unwrap()
            .expect_complete();
        let controllers = creatures
            .iter()
            .map(|&id| g.current_controller(id).unwrap())
            .collect::<Vec<_>>();
        let r = if c.id == 47155 {
            vec![B, C]
        } else {
            vec![B, C, A]
        };
        let l = if c.id == 47155 {
            vec![C, A]
        } else {
            vec![C, A, B]
        };
        assert!(controllers == r || controllers == l);
        results.push(controllers);
    }
    assert_ne!(results[0], results[1]);
}
fn auction(c: &Case) {
    if matches!(c.id, 67797 | 67800 | 67801) {
        for legal in [true, false] {
            let mut g = game();
            let aura = g.create_object_from_definition(&card("Pacifism"), B, Zone::Battlefield);
            let old = if legal {
                g.create_token_object_from_definition(&piece(&[Creature]), B, Zone::Battlefield)
            } else {
                // An animated artifact is a legal host until the auction exiles it.
                // After the zone change it is only an artifact.
                let d = CardDefinitionBuilder::new(CardId::new(), "Vehicle")
                    .card_types(vec![Artifact])
                    .subtypes(vec![Subtype::Vehicle])
                    .power_toughness(PowerToughness::fixed(2, 4))
                    .build();
                let vehicle = g.create_object_from_definition(&d, B, Zone::Battlefield);
                modify(
                    &mut g,
                    vehicle,
                    Modification::SetCardTypes(vec![Artifact, Creature]),
                );
                vehicle
            };
            assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(old)));
            let s = key(&g, aura);
            if legal {
                modify(
                    &mut g,
                    old,
                    Modification::AddAbility(StaticAbility::shroud()),
                );
            }
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(id, A));
            resolve_stack_entry_with(
                &mut g,
                &mut Select {
                    chosen: vec![],
                    steps: 0,
                },
            )
            .unwrap()
            .expect_complete();
            assert_eq!(
                zone(&g, s),
                if legal {
                    Zone::Battlefield
                } else {
                    Zone::Exile
                }
            );
            if legal {
                let x = now(&g, s);
                control(&g, x, A);
                assert_eq!(
                    g.object(x).unwrap().attached_to,
                    Some(AttachmentTarget::Object(old))
                );
            }
        }
        return;
    }
    let mut g = three();
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(1, 2))
        .with_trigger(
            Trigger::this_enters_battlefield(),
            vec![Effect::gain_life(3)],
        )
        .build();
    let mut ids = vec![];
    for p in [C, A, B] {
        let x = g.create_object_from_definition(&d, p, Zone::Battlefield);
        ids.push(key(&g, x));
    }
    let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    resolve_stack_entry_with(
        &mut g,
        &mut Select {
            chosen: vec![],
            steps: 0,
        },
    )
    .unwrap()
    .expect_complete();
    assert!(g.stack.is_empty());
    for p in [A, B, C] {
        assert_eq!(g.player(p).unwrap().life, 20);
        assert_eq!(
            ids.iter()
                .filter(|&&s| {
                    let x = now(&g, s);
                    g.current_controller(x) == Some(p) && g.is_tapped(x)
                })
                .count(),
            1
        );
    }
    drain(&mut g);
    assert_eq!(
        g.stack.iter().map(|e| e.controller).collect::<Vec<_>>(),
        [A, B, C]
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "warp" => warp(c),
        "gather" => gather(c),
        "inniaz" => inniaz(c),
        "give" => give(c),
        "owner" => owner(c),
        "creator" => creator(c),
        "confusion" => confusion(c),
        "auction" => auction(c),
        "swap" => swap(c),
        "drake" => drake(c),
        "hold" => hold(c),
        "currency" => currency(c),
        "steal" => steal(c),
        "order" => order(c),
        _ => unreachable!(),
    }
}

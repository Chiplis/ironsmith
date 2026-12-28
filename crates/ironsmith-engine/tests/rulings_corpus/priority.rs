//! Spell targets, independent cast triggers and the active player's priority.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    PriorityLoopState, PriorityResponse, StackEntry, StaticAbility, Subtype, Target, TriggerQueue,
    check_triggers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        advance_priority_with_dm, apply_priority_response_with_dm, put_triggers_on_stack_with_dm,
        resolve_stack_entry, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::TriggerEvent,
};
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let object = Target::Object(self.0);
        if ctx
            .requirements
            .iter()
            .any(|r| r.legal_targets.contains(&object))
        {
            vec![object]
        } else {
            assert!(
                ctx.requirements
                    .iter()
                    .any(|r| r.legal_targets.contains(&Target::Player(B)))
            );
            vec![Target::Player(B)]
        }
    }
}
fn push(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(targets));
    x
}
fn resolve(g: &mut GameState, who: ObjectId) {
    resolve_stack_entry_with(g, &mut Pick(who))
        .unwrap()
        .expect_complete();
}
fn drain(g: &mut GameState, who: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(who)).unwrap();
}
fn witness(ty: CardType, protected: bool) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Green; 3]));
    if ty == CardType::Creature {
        d = d.power_toughness(PowerToughness::fixed(4, 4));
    }
    if ty == CardType::Instant {
        d = d.with_spell_effect(vec![Effect::gain_life(5)]);
    }
    if protected {
        d = d.with_ability(Ability::static_ability(StaticAbility::uncounterable()));
    }
    d.build()
}
fn remains(g: &GameState, id: ObjectId) -> bool {
    g.stack.iter().any(|s| s.object_id == id && !s.is_ability)
}
fn shield(c: &Case) {
    for protected in [false, true] {
        let mut g = game();
        let granted = c.scenario == "grant";
        let mut d = if protected && !granted {
            c.def.clone()
        } else {
            let ty = if c.name == "Sphinx of the Final Word" {
                CardType::Instant
            } else {
                CardType::Creature
            };
            witness(ty, false)
        };
        if c.name == "Cunning Nightbonder" {
            d = CardDefinitionBuilder::new(CardId::new(), "Quick")
                .card_types(vec![CardType::Creature])
                .mana_cost(ManaCost::from_generic(3))
                .power_toughness(PowerToughness::fixed(4, 4))
                .flash()
                .build();
        }
        if protected && c.name == "Exquisite Firecraft" {
            for _ in 0..2 {
                g.create_object_from_definition(
                    &witness(CardType::Instant, false),
                    A,
                    Zone::Graveyard,
                );
            }
        }
        if c.name == "Thryx, the Sudden Storm" {
            d = CardDefinitionBuilder::new(CardId::new(), "Large")
                .card_types(vec![CardType::Creature])
                .mana_cost(ManaCost::from_generic(5))
                .power_toughness(PowerToughness::fixed(4, 4))
                .build();
        }
        // Both "you cast" filters require actual cast history. The second
        // Thryx ruling specifically puts it into play after costs are paid.
        let thryx = c.name == "Thryx, the Sudden Storm";
        let late = thryx && c.comment.starts_with("If Thryx enters");
        let needs_cast = thryx || c.name == "Cunning Nightbonder";
        let x = if needs_cast {
            if protected && !late {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                g.refresh_continuous_state().unwrap();
            }
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            fund(&mut g, if thryx { "5" } else { "3" });
            let cast = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .unwrap();
            act(&mut g, A, cast, &mut First).unwrap();
            if thryx {
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if protected && !late { 1 } else { 0 },
                    "only preexisting Thryx discounts the cast"
                );
            }
            g.stack.last().unwrap().object_id
        } else {
            push(&mut g, &d, A, vec![])
        };
        if protected && granted && (!needs_cast || late) {
            if c.name == "Veil of Summer" {
                push(&mut g, &c.def, A, vec![]);
                resolve(&mut g, x);
            } else {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
            g.refresh_continuous_state().unwrap();
        }
        if late {
            assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                0,
                "no retroactive discount"
            );
        }
        // Casting the response, instead of inserting a pre-targeted entry,
        // checks target legality separately from success at resolution.
        let response = CardDefinitionBuilder::new(CardId::new(), "Counter and gain")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(1))
            .with_spell_effect(vec![
                Effect::counter(ChooseSpec::target(ChooseSpec::spell())),
                Effect::gain_life(1),
            ])
            .build();
        let id = g.create_object_from_definition(&response, B, Zone::Hand);
        g.turn.priority_player = Some(B);
        g.player_mut(B)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 1);
        let a = ironsmith::compute_legal_actions(&g, B)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
            .expect("counterspell can target uncounterable spell");
        act(&mut g, B, a, &mut Pick(x)).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(x)]);
        resolve(&mut g, x);
        assert_eq!(g.player(B).unwrap().life, 21);
        assert_eq!(remains(&g, x), protected);
    }
}
fn tokens(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| {
            g.current_controller(x) == Some(p)
                && g.object(x).unwrap().kind == ironsmith::ObjectKind::Token
        })
        .collect()
}
fn counter(c: &Case, key: &str) {
    let mut g = game();
    let ty = if matches!(
        c.name.as_str(),
        "An Offer You Can't Refuse" | "Swan Song" | "Countersquall"
    ) {
        CardType::Instant
    } else {
        CardType::Creature
    };
    let x = push(&mut g, &witness(ty, true), B, vec![]);
    for p in [A, B] {
        for _ in 0..5 {
            g.create_object_from_definition(&witness(CardType::Land, false), p, Zone::Library);
        }
    }
    if c.name == "Spell Snuff" {
        g.player_mut(A).unwrap().life = 5;
    }
    let spell = push(&mut g, &c.def, A, vec![Target::Object(x)]);
    let stable = g.object(spell).unwrap().stable_id;
    resolve(&mut g, x);
    assert!(remains(&g, x));
    assert_eq!(g.stack.len(), 1);
    match key {
        "draw" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        "gain" => assert_eq!(g.player(A).unwrap().life, 23),
        "life2" => assert_eq!(g.player(B).unwrap().life, 18),
        "life3" => {
            assert_eq!(g.player(B).unwrap().life, 17);
            assert_eq!(g.player(A).unwrap().life, 23);
        }
        "power" => assert_eq!(g.player(B).unwrap().life, 16),
        "mill3" | "mill4" => assert_eq!(
            g.player(B).unwrap().graveyard.len(),
            if key == "mill3" { 3 } else { 4 }
        ),
        "offer" => assert_eq!(tokens(&g, B).len(), 2),
        "treasures" => assert_eq!(tokens(&g, A).len(), 3),
        "ooze" => {
            let ids = tokens(&g, A);
            assert_eq!(ids.len(), 1);
            assert_eq!(g.calculated_power(ids[0]), Some(3));
        }
        "their_token" => assert_eq!(tokens(&g, B).len(), 1),
        "our_token" => assert_eq!(tokens(&g, A).len(), 1),
        "self_bottom" => assert_eq!(
            g.player(A).unwrap().library.first().copied(),
            g.find_object_by_stable_id(stable)
        ),
        "still" => assert!(g.exile.is_empty()),
        _ => unreachable!(),
    }
}
fn movement(c: &Case, key: &str) {
    let mut g = game();
    let x = push(&mut g, &witness(CardType::Creature, true), B, vec![]);
    let stable = g.object(x).unwrap().stable_id;
    if key.starts_with("enter_") {
        push(&mut g, &c.def, A, vec![]);
        resolve(&mut g, x);
        drain(&mut g, x);
        assert!(g.stack.len() >= 2);
    } else {
        let targets = if c.name == "Summary Dismissal" {
            vec![]
        } else {
            vec![Target::Object(x)]
        };
        push(&mut g, &c.def, A, targets);
    }
    resolve(&mut g, x);
    assert!(!remains(&g, x));
    let new = g.find_object_by_stable_id(stable).unwrap();
    let z = match key.trim_start_matches("enter_") {
        "hand" => Zone::Hand,
        "library" => Zone::Library,
        "exile" => Zone::Exile,
        _ => unreachable!(),
    };
    assert_eq!(g.object(new).unwrap().zone, z);
}
fn completed(
    g: &mut GameState,
    who: PlayerId,
    d: &CardDefinition,
    targets: Vec<Target>,
    observer: Option<ObjectId>,
) -> (ObjectId, TriggerQueue) {
    let spell = g.create_object_from_definition(d, who, Zone::Stack);
    if g.object(spell)
        .unwrap()
        .name
        .starts_with("Drowner of Truth")
    {
        let o = g.object_mut(spell).unwrap();
        o.mana_spent_to_cast.add(ManaSymbol::Colorless, 5);
        o.mana_spent_to_cast.add(ManaSymbol::Green, 2);
        o.caster_mana_spent_to_cast = Some(7);
    }
    g.push_to_stack(StackEntry::new(spell, who).with_targets(targets));
    let event = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(spell, who, Zone::Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for t in check_triggers(g, &event) {
        if t.source == observer.unwrap_or(spell) {
            q.add(t);
        }
    }
    (spell, q)
}

fn counter_pending(g: &mut GameState, spell: ObjectId) {
    let responder = creature(g, "Counter source", 1, 1);
    g.push_to_stack(StackEntry::ability(
        responder,
        A,
        vec![Effect::counter(ChooseSpec::SpecificObject(spell))],
    ));
    resolve_stack_entry(g).unwrap();
    assert!(
        !g.stack
            .iter()
            .any(|e| !e.is_ability && e.object_id == spell)
    );
}

fn cast_trigger(c: &Case) {
    let mut g = game();
    let subject = &c.def;
    let ally = creature(&mut g, "Companion", 2, 4);
    let foe =
        g.create_object_from_definition(&witness(CardType::Creature, false), B, Zone::Battlefield);
    for _ in 0..3 {
        g.create_object_from_definition(&witness(CardType::Land, false), A, Zone::Library);
    }
    let (spell, mut q) = completed(&mut g, A, subject, vec![], None);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(foe)).unwrap();
    assert_eq!(g.stack.len(), 2);
    assert!(g.stack[1].is_ability);
    counter_pending(&mut g, spell);
    assert_eq!(g.stack.len(), 1);
    let before = g
        .battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(A))
        .count();
    resolve(&mut g, foe);
    assert!(g.stack.is_empty());
    match c.name.split(" //").next().unwrap() {
        "Breaker of Creation" => assert_eq!(g.player(A).unwrap().life, 20 + before as i32),
        "Drowner of Truth" => assert_eq!(tokens(&g, A).len(), 2),
        "Eldrazi Repurposer" => assert_eq!(tokens(&g, A).len(), 1),
        "Spawn-Gang Commander" => assert_eq!(tokens(&g, A).len(), 3),
        "Titans' Vanguard" => assert_eq!(g.counter_count(ally, CounterType::PlusOnePlusOne), 1),
        "Emrakul, the World Anew" => assert_eq!(g.current_controller(foe), Some(A)),
        "Petrifying Meddler" => {
            assert!(g.is_tapped(foe));
            assert_eq!(g.counter_count(foe, CounterType::Stun), 1);
        }
        "Nulldrifter" => assert_eq!(g.player(A).unwrap().hand.len(), 2),
        _ => unreachable!(),
    }
}
fn animate_cast(c: &Case, kind: &str) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let ty = match kind {
        "instant" => CardType::Instant,
        "artifact" => CardType::Artifact,
        "enchantment" => CardType::Enchantment,
        _ => CardType::Creature,
    };
    let d = witness(ty, false);
    let (_, control) = completed(&mut g.clone(), A, &d, vec![], Some(source));
    assert!(control.entries.is_empty());
    let (id, mut q) = completed(&mut g, B, &d, vec![], Some(source));
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
    counter_pending(&mut g, id);
    assert!(!g.current_is_creature(source));
    resolve(&mut g, source);
    assert!(g.current_is_creature(source));
    if c.name == "Veiled Sentry" {
        assert_eq!(g.calculated_power(source), Some(3));
    }
}
fn watch(c: &Case) {
    let mut g = game();
    let name = c.name.split(" //").next().unwrap();
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let buddy = creature(&mut g, "Recipient", 1, 2);
    let p = if matches!(
        name,
        "Mold Adder" | "Mindsparker" | "Leyline of Combustion" | "Bonecrusher Giant"
    ) {
        B
    } else {
        A
    };
    let mut target = x;
    let mut builder = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Blue]));
    builder = match name {
        "Sram, Senior Edificer" => builder
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Equipment]),
        "Interplanar Beacon" => builder.card_types(vec![CardType::Planeswalker]).loyalty(4),
        _ => {
            if name == "Brineborn Cutthroat" {
                g.turn.active_player = B;
            }
            let effect = if matches!(name, "Mold Adder" | "Mindsparker" | "Brineborn Cutthroat") {
                Effect::gain_life(5)
            } else {
                target = if matches!(name, "Season of Growth" | "Leyline of Combustion") {
                    buddy
                } else {
                    x
                };
                Effect::tap(ChooseSpec::target(ChooseSpec::creature()))
            };
            builder
                .card_types(vec![CardType::Instant])
                .with_spell_effect(vec![effect])
        }
    };
    for _ in 0..2 {
        g.create_object_from_definition(&witness(CardType::Land, false), A, Zone::Library);
    }
    let card = g.create_object_from_definition(&builder.build(), p, Zone::Hand);
    g.turn.priority_player = Some(p);
    g.player_mut(p).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
    let cast = ironsmith::compute_legal_actions(&g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==card))
        .unwrap();
    act(&mut g, p, cast, &mut Pick(target)).unwrap();
    let spell = g.stack[0].object_id;
    assert_eq!(g.stack.len(), 2);
    counter_pending(&mut g, spell);
    resolve(&mut g, x);
    match name {
        "Sram, Senior Edificer" | "Season of Growth" | "Gnarlback Rhino" => {
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        "Leyline of Combustion" | "Mindsparker" | "Bonecrusher Giant" => {
            assert_eq!(g.player(B).unwrap().life, 18)
        }
        "Skulking Ghost" | "Gossamer Phantasm" => assert!(!g.battlefield.contains(&x)),
        "Interplanar Beacon" => assert_eq!(g.player(A).unwrap().life, 21),
        "Brineborn Cutthroat" | "Tenth District Legionnaire" | "Mold Adder" => {
            assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 1)
        }
        _ => unreachable!(),
    }
}
fn activation(g: &GameState, p: PlayerId, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g,p).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,..}|LegalAction::ActivateManaAbility{source,..} if *source==x))
}
fn first_priority(c: &Case, cost: &str) {
    let mut g = game();
    let sliver = cost == "2";
    let d = if sliver {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        CardDefinitionBuilder::new(CardId::new(), "New Sliver")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .subtypes(vec![Subtype::Sliver])
            .build()
    } else {
        c.def.clone()
    };
    let spell = push(&mut g, &d, A, vec![]);
    let stable = g.object(spell).unwrap().stable_id;
    fund(&mut g, cost);
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    for _ in 0..g.players_in_game() {
        apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut state,
            &PriorityResponse::PriorityAction(LegalAction::PassPriority),
            &mut First,
        )
        .unwrap();
    }
    advance_priority_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.turn.priority_player, Some(A));
    assert!(g.stack.is_empty());
    let id = g.find_object_by_stable_id(stable).unwrap();
    let action = activation(&g, A, id).unwrap();
    // Mana activations can suspend for payment in pending_mana_ability,
    // which the general act helper doesn't drive.
    if !sliver {
        let LegalAction::ActivateManaAbility {
            source,
            ability_index,
        } = action
        else {
            panic!("expected immediate mana ability")
        };
        ironsmith::special_actions::perform_activate_mana_ability(
            &mut g,
            A,
            source,
            ability_index,
            &mut First,
        )
        .unwrap();
    } else {
        act(&mut g, A, action, &mut First).unwrap();
    }
    if sliver {
        assert_eq!(g.stack.len(), 1);
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    } else {
        assert!(g.stack.is_empty());
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Hand
        );
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
    }
}
fn return_effect(c: &Case) {
    for removed in [false, true] {
        let mut g = game();
        let y = creature(&mut g, "Recipient", 2, 4);
        let stable = g.object(y).unwrap().stable_id;
        let source = match c.scenario.as_str() {
            "animate" => {
                let grave = g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                let aura = push(&mut g, &c.def, A, vec![Target::Object(grave)]);
                let key = g.object(aura).unwrap().stable_id;
                resolve(&mut g, grave);
                drain(&mut g, grave);
                g.find_object_by_stable_id(key).unwrap()
            }
            "renewal" => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let grave = g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                drain(&mut g, grave);
                x
            }
            "herd" => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let (_, mut q) = completed(
                    &mut g,
                    A,
                    &witness(CardType::Instant, false),
                    vec![],
                    Some(x),
                );
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                x
            }
            _ => unreachable!(),
        };
        let key = g.object(source).unwrap().stable_id;
        assert!(g.stack.last().unwrap().is_ability);
        if removed {
            g.move_object_by_effect(source, Zone::Graveyard).unwrap();
        }
        resolve(&mut g, y);
        let herd = c.scenario == "herd";
        let returned = g
            .find_object_by_stable_id(if herd { key } else { stable })
            .unwrap();
        let expected = if removed {
            Zone::Graveyard
        } else if herd {
            Zone::Hand
        } else {
            Zone::Battlefield
        };
        assert_eq!(g.object(returned).unwrap().zone, expected);
    }
}
fn wings(c: &Case) {
    let mut g = game();
    let victim =
        g.create_object_from_definition(&witness(CardType::Creature, false), B, Zone::Battlefield);
    let stable = g.object(victim).unwrap().stable_id;
    let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(victim)));
    for p in [A, A, B] {
        g.create_object_from_definition(&witness(CardType::Land, false), p, Zone::Hand);
    }
    g.turn.priority_player = Some(B);
    assert!(activation(&g, B, aura).is_none());
    g.turn.priority_player = Some(A);
    let repeats = if c.scenario == "repeat_wings" { 2 } else { 1 };
    for _ in 0..repeats {
        let a = activation(&g, A, aura).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
    }
    assert_eq!(g.player(A).unwrap().hand.len(), 2 - repeats);
    if c.scenario == "wings" {
        g.move_object_by_effect(aura, Zone::Graveyard).unwrap();
        let mut departed = g.clone();
        departed.move_object_by_effect(victim, Zone::Exile).unwrap();
        resolve_stack_entry(&mut departed).unwrap();
        assert_eq!(
            departed
                .object(departed.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
    }
    for _ in 0..repeats {
        resolve_stack_entry(&mut g).unwrap();
        assert_eq!(g.player(B).unwrap().hand.len(), 2);
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Hand
        );
    }
}
fn illegal(c: &Case) {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Cara".into()], 20);
    let victim = creature(&mut g, "Recipient", 1, 5);
    let target = if c.scenario == "illegal" {
        Target::Object(victim)
    } else {
        Target::Player(B)
    };
    let id = push(&mut g, &c.def, A, vec![target]);
    let stable = g.object(id).unwrap().stable_id;
    if c.scenario == "illegal" {
        g.move_object_by_effect(victim, Zone::Exile).unwrap();
    } else {
        assert!(g.leave_game(B).unwrap());
    }
    resolve_stack_entry(&mut g).unwrap();
    assert!(g.stack.is_empty());
    assert_eq!(
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone,
        Zone::Graveyard
    );
}
pub(super) fn run(c: &Case) {
    let p = c.scenario.split(':').collect::<Vec<_>>();
    match p[0] {
        "counter" => counter(c, p[1]),
        "move" => movement(c, p[1]),
        "printed" | "grant" => shield(c),
        "watch" => watch(c),
        "animate_cast" => animate_cast(c, p[1]),
        "cast_trigger" => cast_trigger(c),
        "priority" => first_priority(c, p[1]),
        "animate" | "renewal" | "herd" => return_effect(c),
        "wings" | "repeat_wings" | "control_wings" => wings(c),
        "illegal" | "illegal_player" => illegal(c),
        _ => unreachable!(),
    }
}

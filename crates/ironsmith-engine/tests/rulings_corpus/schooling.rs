//! Prepare-granting cards operate on another creature's linked spell.
//! Start printed abilities after costs except when the cost is under test.
use super::*;
use super::{myriad::act, prepare as prep};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CastingMethod, ChooseSpec, ColorSet,
    CombatState, Effect, EffectContext, LegalAction, Modification, ObjectFilter, ObjectKind,
    PlayerFilter, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    apply_attacker_declarations, compute_legal_actions,
    continuous::EffectTarget,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::TextInputContext,
    effects::{ApplyContinuousEffect, CreateTokenCopyEffect, PrepareEffect},
    execute_effect,
    filter::FilterContext,
    game_loop::{resolve_stack_entry, try_drain_pending_trigger_events},
};
fn defs(name: &str) -> Vec<CardDefinition> {
    let faces = name.split(" // ").collect::<Vec<_>>();
    subject(&json!({"route":faces[0].to_lowercase().replace(' ',"-"),"faces":faces}))
}
fn register(g: &mut GameState, faces: &[CardDefinition]) {
    for d in faces {
        g.register_linked_face_definition(d);
    }
}
fn teach(g: &mut GameState, c: &Case, src: ObjectId, id: ObjectId, undo: bool) {
    let mode = c.scenario == "modes";
    let (index, p) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if !mode && !a.is_mana_ability() => {
                Some((i, a.effects.clone()))
            }
            AbilityKind::Triggered(a) if mode => Some((i, a.effects.clone())),
            _ => None,
        })
        .last()
        .expect("printed preparation instruction");
    let mut e = StackEntry::ability(src, A, p).with_ability_index(index);
    if mode {
        e.chosen_modes = Some(vec![usize::from(undo)]);
    }
    if !c.name.starts_with("Codie") {
        e.targets.push(Target::Object(id));
    }
    g.push_to_stack(e);
    resolve_stack_entry(g).unwrap();
}
fn trainer(c: &Case, k: &str) {
    let mut g = game();
    let faces = defs(if k == "exceptions" || k == "zones" {
        "Diviner of Victory // Unwind History"
    } else {
        "Emeritus of Conflict // Lightning Bolt"
    });
    register(&mut g, &faces);
    let spell = &faces[1];
    let d = &faces[0];
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let host = g.create_object_from_definition(d, A, Zone::Battlefield);
    let other = creature(&mut g, "Ordinary", 2, 4);
    for p in [A, B] {
        g.player_mut(p).unwrap().mana_pool.red = 1;
    }
    if k == "modes" {
        teach(&mut g, c, src, host, true);
        assert!(!g.is_prepared(host));
    }
    if matches!(k, "absent" | "modes" | "repeat") {
        teach(&mut g, c, src, other, false);
        assert!(!g.is_prepared(other));
        if !c.name.starts_with("Codie") {
            assert!(g.exile.is_empty());
        }
    }
    teach(&mut g, c, src, host, false);
    let copy = prep::waiting(&g, host, spell);
    match k {
        "base" => {
            let physical = g.create_object_from_definition(d, A, Zone::Hand);
            prep::support(&mut g, d);
            let acts = compute_legal_actions(&g, A).unwrap();
            let methods = acts
                .iter()
                .filter_map(|a| {
                    if let LegalAction::CastSpell {
                        spell_id,
                        casting_method,
                        ..
                    } = a
                    {
                        (*spell_id == physical).then_some(casting_method)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(methods, [&CastingMethod::Normal]);
        }
        "zones" => {
            for z in [
                Zone::Hand,
                Zone::Library,
                Zone::Graveyard,
                Zone::Exile,
                Zone::Stack,
                Zone::Battlefield,
            ] {
                let physical = g.create_object_from_definition(d, A, z);
                assert!(g.current_is_creature(physical));
                assert_eq!(g.current_colors(physical), Some(ColorSet::BLUE));
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object(g.object(physical).unwrap(), &g)
                        .mana_value(),
                    1
                );
            }
            assert!(g.current_has_card_type(copy, CardType::Sorcery));
        }
        "modes" | "repeat" | "absent" => {
            teach(&mut g, c, src, host, false);
            assert_eq!(prep::waiting(&g, host, spell), copy);
            assert_eq!(g.exile.as_slice(), &[copy]);
            assert!(!g.is_prepared(other));
            if k == "modes" {
                for _ in 0..2 {
                    teach(&mut g, c, src, host, true);
                    assert!(!g.is_prepared(host));
                    assert!(g.object(copy).is_none());
                }
            }
        }
        "unprepare" => {
            for _ in 0..2 {
                prep::apply(
                    &mut g,
                    src,
                    Effect::new(PrepareEffect::unprepare(ChooseSpec::SpecificObject(host))),
                );
                assert!(!g.is_prepared(host));
                assert!(g.object(copy).is_none() && g.exile.is_empty());
            }
        }
        "name" => {
            let mut prompt = TextInputContext::new(A, Some(src), "Name a card");
            assert!(prompt.allows_card_name(&g, &spell.card.name));
            for ty in [CardType::Creature, CardType::Instant, CardType::Sorcery] {
                prompt.name_filter = Some(Box::new((
                    ObjectFilter::default().with_type(ty),
                    FilterContext::new(A),
                )));
                for f in &faces {
                    assert_eq!(
                        prompt.allows_card_name(&g, &f.card.name),
                        f.card.card_types.contains(&ty)
                    );
                }
            }
        }
        "control" => {
            for p in [A, B] {
                g.set_current_controller(host, p).unwrap();
                assert_eq!(prep::waiting(&g, host, spell), copy);
                for who in [A, B] {
                    assert_eq!(prep::offered(&g, who, copy), who == p);
                }
            }
        }
        "copy" => {
            prep::copy_as(&mut g, other, host);
            assert!(g.has_prepare_spell(other));
            assert!(!g.is_prepared(other));
            teach(&mut g, c, src, other, false);
            assert_ne!(prep::waiting(&g, other, spell), copy);
            assert_eq!(prep::waiting(&g, host, spell), copy);
        }
        "exceptions" => {
            let mut token = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(host));
            token.set_base_power_toughness = Some((1, 1));
            token.set_colors = Some(ColorSet::GREEN);
            token.added_subtypes.push(Subtype::Frog);
            let before = g.battlefield.clone();
            prep::apply(&mut g, src, Effect::new(token));
            let frog = *g
                .battlefield
                .iter()
                .find(|id| !before.contains(id))
                .unwrap();
            assert!(g.current_has_subtype(frog, Subtype::Frog));
            assert_eq!(g.current_colors(frog), Some(ColorSet::GREEN));
            let inset = prep::waiting(&g, frog, spell);
            assert_ne!(inset, copy);
            assert!(!g.current_has_subtype(inset, Subtype::Frog));
            assert_eq!(g.object(inset).unwrap().base_power, None);
            assert_eq!(g.object(inset).unwrap().base_toughness, None);
        }
        "abilities" | "change" => {
            for replace in [false, true] {
                let mut view = g.clone();
                if k == "change" && replace {
                    prep::copy_as(&mut view, host, other);
                    assert!(!view.has_prepare_spell(host));
                } else {
                    let m = if k == "change" {
                        Modification::SetCardTypes(vec![CardType::Artifact])
                    } else {
                        Modification::RemoveAllAbilities
                    };
                    prep::apply(
                        &mut view,
                        src,
                        Effect::new(ApplyContinuousEffect::new(
                            EffectTarget::Specific(host),
                            m,
                            Until::EndOfTurn,
                        )),
                    );
                    if k == "abilities" {
                        assert!(view.current_abilities(host).unwrap().is_empty());
                        assert!(view.has_prepare_spell(host));
                    } else {
                        assert!(!view.current_is_creature(host));
                    }
                }
                assert_eq!(prep::waiting(&view, host, spell), copy);
                assert!(prep::offered(&view, A, copy));
            }
        }
        "sba" => {
            ironsmith::rules::state_based::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(prep::waiting(&g, host, spell), copy);
            g.move_object_by_effect(host, Zone::Graveyard).unwrap();
            assert!(g.object(copy).is_none());
        }
        "cast" | "free" => {
            assert!(prep::offered(&g, A, copy));
            if k == "free" {
                g.player_mut(A).unwrap().mana_pool = Default::default();
                let e = Effect::may_cast_matching_spell_without_paying_mana_cost(
                    PlayerFilter::You,
                    ObjectFilter::nonland(),
                    Zone::Exile,
                );
                execute_effect(&mut g, &e, &mut EffectContext::new(src, A, &mut First)).unwrap();
            } else {
                prep::cast(&mut g, copy);
            }
            assert!(
                g.stack
                    .iter()
                    .any(|e| g.was_cast_as_prepared_spell(e.object_id)
                        && g.object(e.object_id).unwrap().name == spell.card.name)
            );
            assert!(!g.is_prepared(host));
            assert!(!g.is_prepared_spell_copy(copy));
        }
        _ => unreachable!(),
    }
}
fn monitor(c: &Case, k: &str) {
    for route in 0..=2 {
        let mut g = game();
        register(&mut g, &c.faces);
        let host = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(!g.is_prepared(host));
        let active = route > 0;
        let mut tracked = host;
        let filler = &defs("Runeclaw Bear")[0];
        let mut q = TriggerQueue::new();
        match k {
            "life" => {
                if active {
                    prep::apply(&mut g, host, Effect::gain_life(1));
                }
            }
            "dead" => {
                for _ in 0..1 + usize::from(active) {
                    let x = creature(&mut g, "Dying", 1, 1);
                    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                }
            }
            "more" => {
                if active {
                    g.create_object_from_definition(filler, B, Zone::Hand);
                }
            }
            "hand" => {
                for _ in 0..2 {
                    g.create_object_from_definition(filler, A, Zone::Hand);
                }
                for _ in 0..2 - usize::from(active) {
                    g.create_object_from_definition(filler, B, Zone::Hand);
                }
            }
            "grave" => {
                for _ in 0..2 + usize::from(active) {
                    tracked = g.create_object_from_definition(filler, A, Zone::Graveyard);
                }
            }
            "exile" => {
                let faces = defs("Emeritus of Conflict // Lightning Bolt");
                register(&mut g, &faces);
                let x = g.create_object_from_definition(&faces[0], A, Zone::Battlefield);
                prep::prepare(&mut g, x);
                prep::waiting(&g, x, &faces[1]);
                if active {
                    let id = g.create_object_from_definition(filler, A, Zone::Hand);
                    g.move_object_by_effect(id, Zone::Exile).unwrap();
                }
            }
            "lands" | "attackers" => {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                let mut list = vec![];
                if k == "lands" {
                    let land = &defs("Forest")[0];
                    for _ in 0..7 + usize::from(active) {
                        tracked = g.create_object_from_definition(land, A, Zone::Battlefield);
                    }
                    g.remove_summoning_sickness(host);
                    list.push(AttackerDeclaration {
                        creature: host,
                        target: AttackTarget::Player(B),
                    });
                } else {
                    for _ in 0..1 + usize::from(active) {
                        let x = creature(&mut g, "Attacker", 2, 2);
                        g.remove_summoning_sickness(x);
                        list.push(AttackerDeclaration {
                            creature: x,
                            target: AttackTarget::Player(B),
                        });
                    }
                }
                let mut combat = CombatState::default();
                apply_attacker_declarations(&mut g, &mut combat, &mut q, &list).unwrap();
                g.combat = Some(combat);
                if k == "attackers" && route == 2 {
                    for a in list {
                        g.move_object_by_effect(a.creature, Zone::Graveyard)
                            .unwrap();
                    }
                }
            }
            _ => unreachable!(),
        }
        if !matches!(k, "attackers" | "lands") {
            let upkeep = matches!(k, "hand" | "grave");
            g.turn.phase = if upkeep {
                Phase::Beginning
            } else {
                Phase::Ending
            };
            g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
        }
        assert_eq!(
            q.entries.iter().filter(|e| e.source == host).count(),
            usize::from(active)
        );
        if active {
            ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
            let recheck = route == 2 && matches!(k, "lands" | "more" | "hand" | "grave");
            if recheck {
                match k {
                    "more" => {
                        g.create_object_from_definition(filler, A, Zone::Hand);
                    }
                    "hand" => {
                        g.create_object_from_definition(filler, B, Zone::Hand);
                    }
                    _ => {
                        g.move_object_by_effect(tracked, Zone::Exile).unwrap();
                    }
                }
            }
            resolve_stack_entry(&mut g).unwrap();
            if k == "exile" {
                assert_eq!(g.counter_count(host, CounterType::PlusOnePlusOne), 1);
            } else {
                assert_eq!(g.is_prepared(host), !recheck);
                if !recheck {
                    prep::waiting(&g, host, &c.faces[1]);
                }
            }
        }
    }
}
fn cast_hand(g: &mut GameState, n: u32) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Lesson")
        .card_types(vec![CardType::Instant])
        .mana_cost(ironsmith::ManaCost::from_symbols(vec![
            ironsmith::ManaSymbol::Generic(n as _),
        ]))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Hand);
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .unwrap();
    act(g, A, a, &mut First).unwrap();
}
fn order(c: &Case, k: &str) {
    for counter in [false, true] {
        let mut g = game();
        register(&mut g, &c.faces);
        let host = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if matches!(k, "third" | "again") {
            g.player_mut(A).unwrap().mana_pool.colorless = 3;
            for _ in 0..2 {
                cast_hand(&mut g, 1);
                assert_eq!(g.stack.len(), 1);
                resolve_stack_entry(&mut g).unwrap();
            }
            if k == "again" {
                prep::prepare(&mut g, host);
                let copy = prep::waiting(&g, host, &c.faces[1]);
                g.player_mut(A).unwrap().mana_pool.red = 1;
                let a = LegalAction::CastSpell {
                    spell_id: copy,
                    from_zone: Zone::Exile,
                    casting_method: CastingMethod::Normal,
                };
                act(&mut g, A, a, &mut First).unwrap();
            } else {
                cast_hand(&mut g, 1);
            }
        } else if k == "palette" {
            let spell = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
            resolve_stack_entry(&mut g).unwrap();
            g.player_mut(A).unwrap().mana_pool.colorless = 2;
            cast_hand(&mut g, 1);
            assert_eq!(g.stack.len(), 2);
            resolve_stack_entry(&mut g).unwrap();
            assert_eq!(g.stack.len(), 2);
            assert_ne!(g.stack[0].object_id, g.stack[1].object_id);
            for _ in 0..2 {
                resolve_stack_entry(&mut g).unwrap();
            }
            assert_eq!(g.player(A).unwrap().life, 24);
            cast_hand(&mut g, 1);
            assert_eq!(g.stack.len(), 1);
            continue;
        } else {
            g.player_mut(A).unwrap().mana_pool.colorless = 3;
            cast_hand(&mut g, 4);
            assert_eq!(g.stack.len(), 1);
            resolve_stack_entry(&mut g).unwrap();
            assert!(!g.is_prepared(host));
            g.player_mut(A).unwrap().mana_pool.colorless = 4;
            cast_hand(&mut g, 5);
            assert_eq!(g.player(A).unwrap().mana_pool.colorless, 0);
        }
        assert!(!g.is_prepared(host));
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].object_id, host);
        let original = g.stack[0].object_id;
        if counter {
            prep::apply(
                &mut g,
                host,
                Effect::counter(ChooseSpec::SpecificObject(original)),
            );
            assert_eq!(g.stack.len(), 1);
        }
        resolve_stack_entry(&mut g).unwrap();
        prep::waiting(&g, host, &c.faces[1]);
        assert_eq!(g.stack.len(), usize::from(!counter));
    }
}
fn helpers(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    let host = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(host);
    let a = creature(&mut g, "First", 1, 1);
    let b = creature(&mut g, "Second", 1, 1);
    g.set_summoning_sick(a);
    g.set_summoning_sick(b);
    let available = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==host))
    };
    g.tap(a);
    assert!(available(&g).is_none());
    g.untap(a);
    let action = available(&g).unwrap();
    act(&mut g, A, action, &mut First).unwrap();
    for x in [a, b, host] {
        assert!(g.is_tapped(x));
    }
    resolve_stack_entry(&mut g).unwrap();
    prep::waiting(&g, host, &c.faces[1]);
}
fn heartwood(c: &Case) {
    let mut g = game();
    register(&mut g, &c.faces);
    let spell = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    resolve_stack_entry(&mut g).unwrap();
    assert_eq!(g.battlefield.len(), 1);
    let id = g.battlefield[0];
    assert_eq!(g.object(id).unwrap().kind, ObjectKind::Token);
    assert_eq!(
        g.current_colors(id),
        Some(ColorSet::RED.union(ColorSet::GREEN))
    );
    assert!(g.current_has_card_type(id, CardType::Artifact));
    assert!(g.current_has_subtype(id, Subtype::Heartwood));
    let i = compute_legal_actions(&g, A)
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
    ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, id, i, &mut First)
        .unwrap();
    assert!(g.is_tapped(id));
    let m = &g.player(A).unwrap().mana_pool;
    assert_eq!(m.red + m.green, 1);
}
// Copying is optional. Make both choices explicitly, independent of option order.
struct CloneChoice(ObjectId, bool);
impl ironsmith::DecisionMaker for CloneChoice {
    fn decide_options(
        &mut self,
        game: &GameState,
        ctx: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(choice) = ctx.options.iter().find(|o| {
            o.legal
                && if self.1 {
                    o.object_id == Some(self.0)
                } else {
                    o.description == "Don't copy"
                }
        }) {
            return vec![choice.index];
        }
        ironsmith::DecisionMaker::decide_options(&mut First, game, ctx)
    }
    fn decide_boolean(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        self.1 && ctx.can_accept
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        ctx: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if !self.1 && ctx.min == 0 {
            return vec![];
        }
        ironsmith::DecisionMaker::decide_objects(&mut First, g, ctx)
    }
}
fn return_card(c: &Case, k: &str) {
    for alt in [false, true] {
        let mut g = game();
        register(&mut g, &c.faces);
        let d = match k {
            "x" => CardDefinitionBuilder::new(CardId::new(), "Variable")
                .card_types(vec![CardType::Creature])
                .mana_cost(ironsmith::ManaCost::from_symbols(vec![
                    ironsmith::ManaSymbol::X,
                    ironsmith::ManaSymbol::Blue,
                ]))
                .power_toughness(PowerToughness::fixed(2, 2))
                .build(),
            _ => defs(match k {
                "emperor" => "Platinum Emperion",
                "clone" => "Clone",
                "printed" => "Runeclaw Bear",
                "token" if alt => "Phantom Nishoba",
                _ => "Elvish Visionary",
            })
            .remove(0),
        };
        let donor = (k == "clone").then(|| {
            g.create_object_from_definition(&defs("Runeclaw Bear")[0], A, Zone::Battlefield)
        });
        let id = if k == "printed" {
            let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.add_counters(x, CounterType::PlusOnePlusOne, 3);
            g.tap(x);
            assert_eq!(g.current_power(x), Some(5));
            g.move_object_by_effect(x, Zone::Graveyard).unwrap()
        } else {
            g.create_object_from_definition(&d, A, Zone::Graveyard)
        };
        let s = g.object(id).unwrap().stable_id;
        let spell = g.create_object_from_definition(&c.faces[1], A, Zone::Stack);
        let mut e = StackEntry::new(spell, A);
        e.targets.push(Target::Object(id));
        g.push_to_stack(e);
        if k == "trigger" && alt {
            g.player_mut(A).unwrap().life = 2;
        }
        g.create_object_from_definition(&defs("Forest")[0], A, Zone::Library);
        if let Some(bear) = donor {
            ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut CloneChoice(bear, alt))
                .unwrap()
                .expect_complete();
        } else {
            ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut First)
                .unwrap()
                .expect_complete();
        }
        let moved = g.find_object_by_stable_id(s).unwrap();
        let new = if matches!(k, "printed" | "token") {
            assert!(g.exile.contains(&moved));
            let token = *g
                .battlefield
                .iter()
                .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                .unwrap();
            assert_eq!(g.current_name(token).as_deref(), Some(d.card.name.as_str()));
            token
        } else {
            assert!(g.battlefield.contains(&moved));
            moved
        };
        match k {
            "x" => assert_eq!(g.player(A).unwrap().life, 19),
            "clone" => {
                assert_eq!(
                    g.current_name(new).as_deref(),
                    Some(if alt { "Runeclaw Bear" } else { "Clone" })
                );
                assert_eq!(g.player(A).unwrap().life, 16);
            }
            "emperor" => assert_eq!(g.player(A).unwrap().life, 20),
            "printed" => {
                assert_eq!(g.current_power(new), Some(2));
                assert!(!g.is_tapped(new));
                assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 0);
            }
            "token" if alt => assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 7),
            "token" | "trigger" => {
                assert_eq!(
                    g.player(A).unwrap().life,
                    if k == "token" {
                        20
                    } else if alt {
                        0
                    } else {
                        18
                    }
                );
                assert!(g.player(A).unwrap().hand.is_empty());
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(q.entries.iter().any(|e| e.source == new));
                if alt {
                    ironsmith::rules::state_based::apply_state_based_actions(&mut g).unwrap();
                    assert!(!g.player(A).unwrap().is_in_game());
                } else {
                    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
                    resolve_stack_entry(&mut g).unwrap();
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    match k {
        "life" | "dead" | "more" | "hand" | "grave" | "lands" | "attackers" | "exile" => {
            monitor(c, k)
        }
        "third" | "again" | "order" | "discount" | "palette" => order(c, k),
        "helpers" => helpers(c),
        "heartwood" => heartwood(c),
        "x" | "clone" | "trigger" | "emperor" | "token" | "printed" => return_card(c, k),
        _ => trainer(c, k),
    }
}

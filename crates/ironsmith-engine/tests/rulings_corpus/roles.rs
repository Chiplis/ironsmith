//! Resolve actual Bestow casts, exercise Umbra armor, and probe shared Role
//! and modified rules separately from the diverse abilities referring to them.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, ColorSet, Effect, EffectContext, LegalAction, ManaCost, ManaSymbol,
    ObjectFilter, PriorityLoopState, PriorityResponse, StackEntry, Subtype, Target, TriggerQueue,
    Value,
    cards::tokens::*,
    decision::{GameProgress, SelectFirstDecisionMaker},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry_with,
    },
    object::{AttachmentTarget::Object, ObjectKind},
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn sba(g: &mut GameState) {
    ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut SelectFirstDecisionMaker)
        .unwrap();
}

fn cast(g: &mut GameState, d: &CardDefinition, bestow: bool) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    if d.card.mana_cost.as_ref().is_some_and(|m| m.has_x()) {
        // Nyxborn Hydra: pay the green pips and X=1, without generating
        // the unrelated branches of a many-color overpayment.
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Green, if bestow { 3 } else { 2 });
    } else {
        for m in [
            ManaSymbol::White,
            ManaSymbol::Green,
            ManaSymbol::Red,
            ManaSymbol::Blue,
            ManaSymbol::Black,
        ] {
            g.player_mut(A).unwrap().mana_pool.add(m, 3);
        }
    }
    let method = if bestow {
        CastingMethod::Alternative(
            d.alternative_casts
                .iter()
                .position(|m| m.is_bestow())
                .expect("bestow price"),
        )
    } else {
        CastingMethod::Normal
    };
    let action=ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|
        matches!(a, LegalAction::CastSpell {spell_id,casting_method,..} if *spell_id==id && *casting_method==method)).expect("cast offered");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut p = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..32 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = p else {
            panic!("unfinished cast")
        };
        // X prompts may report an unbounded maximum. Announce the intended
        // value explicitly instead of asking the generic chooser to maximize it.
        if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value)
        {
            p = apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::XValue(1),
                dm,
            )
            .unwrap();
            continue;
        }
        p = if let Some(choice) = &state.pending_method_selection {
            let n = choice
                .available_methods
                .iter()
                .position(|candidate| candidate.method == method)
                .unwrap();
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(n),
                dm,
            )
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm)
        }
        .unwrap();
    }
    let spell = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.stack.last().unwrap().object_id, spell);
    let o = g.object(spell).unwrap();
    assert_eq!(o.zone, Zone::Stack);
    assert!(o.card_types.contains(&CardType::Enchantment));
    assert_eq!(o.card_types.contains(&CardType::Creature), !bestow);
    assert_eq!(o.subtypes.contains(&Subtype::Aura), bestow);
    spell
}

fn bestow(c: &Case) {
    let mut g = game();
    let host = creature(&mut g, "Host", 8, 8);
    // Evidence for Detective's Phoenix; also keeps graveyard-dependent
    // enchantment creatures alive independently of the host.
    let fodder = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .mana_cost(ManaCost::from_generic(7))
        .build();
    g.create_object_from_definition(&fodder, A, Zone::Graveyard);
    let k = c.scenario.as_str();
    let old = if k == "bestow_entry" {
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let commit = g
            .move_object_with_etb_processing(id, Zone::Battlefield)
            .unwrap();
        assert!(!commit.pending && commit.programs.is_empty());
        let perm = *g.battlefield.iter().find(|&&x| x != host).unwrap();
        assert!(g.current_is_creature(perm));
        assert!(
            g.current_card_types(perm)
                .unwrap()
                .contains(&CardType::Enchantment)
        );
        assert!(!g.current_has_subtype(perm, Subtype::Aura));
        assert!(g.object(perm).unwrap().attached_to.is_none());
        return;
    } else {
        if k == "bestow_stack" {
            cast(&mut g.clone(), &c.def, false);
        }
        cast(&mut g, &c.def, true)
    };
    let stable = g.object(old).unwrap().stable_id;
    assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(host)]);
    if k == "bestow_illegal" {
        g.move_object_by_effect(host, Zone::Graveyard).unwrap();
    }
    resolve(&mut g);
    let perm = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(perm).unwrap().zone, Zone::Battlefield);
    if k != "bestow_illegal" {
        assert!(g.current_has_subtype(perm, Subtype::Aura));
        assert!(!g.current_is_creature(perm));
        assert_eq!(g.object(perm).unwrap().attached_to, Some(Object(host)));
        g.tap(host);
        assert!(!g.is_tapped(perm));
        g.move_object_by_effect(host, Zone::Graveyard).unwrap();
    }
    sba(&mut g);
    assert_eq!(g.object(perm).unwrap().zone, Zone::Battlefield);
    assert!(g.current_is_creature(perm));
    assert!(
        g.current_card_types(perm)
            .unwrap()
            .contains(&CardType::Enchantment)
    );
    assert!(!g.current_has_subtype(perm, Subtype::Aura));
    assert!(g.object(perm).unwrap().attached_to.is_none());
    assert!(!g.is_tapped(perm));
}

fn armor(c: &Case) {
    let mut g = game();
    let k = c.scenario.as_str();
    let mut body = CardDefinitionBuilder::new(CardId::new(), "Hero")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 5));
    if k == "armor_indestructible" {
        body = body.indestructible();
    }
    let host = g.create_object_from_definition(&body.build(), A, Zone::Battlefield);
    g.add_counters(host, CounterType::PlusOnePlusOne, 1);
    let mut auras = vec![];
    for _ in 0..if k == "armor_multiple" { 2 } else { 1 } {
        let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, Object(host)));
        auras.push(aura);
    }
    g.refresh_continuous_state().unwrap();
    if k == "armor_combat" {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(ironsmith::Step::DeclareAttackers);
        let mut combat = ironsmith::CombatState::default();
        combat.attackers.push(ironsmith::AttackerInfo {
            creature: host,
            target: ironsmith::AttackTarget::Player(B),
        });
        g.combat = Some(combat);
    }
    g.mark_damage(host, if k == "armor_lethal" { 50 } else { 1 });
    if k != "armor_lethal" {
        let effect = if k == "armor_sacrifice" {
            Effect::sacrifice(ObjectFilter::creature(), 1)
        } else {
            Effect::destroy(ChooseSpec::SpecificObject(host))
        };
        g.push_to_stack(StackEntry::ability(auras[0], A, vec![effect]));
        resolve(&mut g);
    }
    sba(&mut g);
    if k == "armor_sacrifice" {
        assert!(g.object(host).is_none());
        assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
    } else {
        assert_eq!(g.object(host).unwrap().zone, Zone::Battlefield);
        assert_eq!(g.damage_on(host), u32::from(k == "armor_indestructible"));
        assert_eq!(
            g.player(A).unwrap().graveyard.len(),
            usize::from(k != "armor_indestructible")
        );
        assert!(!g.is_tapped(host));
        if k == "armor_combat" {
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == host)
            );
        }
    }
}

fn shared_attachment(c: &Case) {
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let host = creature(&mut g, "Host", 3, 3);
    let aura = c.scenario == "shared:aura";
    let d = if aura {
        CardDefinitionBuilder::new(CardId::new(), "Adornment")
            .card_types(vec![CardType::Enchantment])
            .subtypes(vec![Subtype::Aura])
            .enchants(ObjectFilter::creature())
            .build()
    } else {
        CardDefinitionBuilder::new(CardId::new(), "Sword")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Equipment])
            .build()
    };
    let item = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let modified = |g: &GameState| {
        ironsmith::effects::resolve_value(
            g,
            &Value::Count(ObjectFilter::creature().you_control().modified()),
            &EffectContext::new_default(source, A),
        )
        .unwrap()
    };
    assert_eq!(modified(&g), 0);
    assert!(g.attach_object_to_target(item, Object(host)));
    assert_eq!(modified(&g), i32::from(!aura));
    g.set_current_controller(item, A).unwrap();
    assert_eq!(modified(&g), 1);
    g.tap(host);
    assert!(!g.is_tapped(item));
    g.untap(host);
    g.tap(item);
    assert!(!g.is_tapped(host));
    assert_eq!(g.object(item).unwrap().attached_to, Some(Object(host)));
}

fn roles(c: &Case, mode: &str, name: &str) {
    let d = match name {
        "wicked" => wicked_role_token_definition(),
        "cursed" => cursed_role_token_definition(),
        "monster" => monster_role_token_definition(),
        "royal" => royal_role_token_definition(),
        "sorcerer" => sorcerer_role_token_definition(),
        "young hero" => young_hero_role_token_definition(),
        _ => panic!("unknown Role"),
    };
    let mut g = game();
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let body = CardDefinitionBuilder::new(CardId::new(), "Host")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 4));
    let body = match mode {
        "shroud" => body.shroud().hexproof(),
        "protected" => body.protection_from_card_type(CardType::Enchantment),
        _ => body,
    }
    .build();
    let host = g.create_object_from_definition(&body, B, Zone::Battlefield);
    let tokens = |g: &GameState| {
        g.battlefield
            .iter()
            .copied()
            .filter(|&x| g.current_has_subtype(x, Subtype::Role))
            .collect::<Vec<_>>()
    };
    let make = |g: &mut GameState, who| {
        g.push_to_stack(StackEntry::ability(
            source,
            who,
            vec![Effect::create_tokens(d.clone(), 1)],
        ));
        resolve(g);
    };
    if mode == "illegal" {
        let spell=ironsmith_compiler_runtime::compile_to_runtime_definition("Role probe",&format!("Mana cost: {{U}}\nType: Sorcery\nCreate a {} Role token attached to target creature.",d.card.name),false).unwrap();
        for valid in [false, true] {
            let mut probe = g.clone();
            let id = probe.create_object_from_definition(&spell, A, Zone::Stack);
            probe.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(host)]));
            if !valid {
                probe.move_object_by_effect(host, Zone::Graveyard).unwrap();
            }
            resolve(&mut probe);
            assert_eq!(tokens(&probe).len(), usize::from(valid));
        }
    } else if mode == "protected" {
        make(&mut g, A);
        assert!(
            tokens(&g).is_empty(),
            "cannot create an Aura with no legal host"
        );
        let legal = creature(&mut g, "Legal", 2, 2);
        make(&mut g, A);
        assert_eq!(
            g.object(tokens(&g)[0]).unwrap().attached_to,
            Some(Object(legal))
        );
    } else {
        make(&mut g, A);
        assert_eq!(tokens(&g).len(), 1);
        let old = tokens(&g)[0];
        assert_eq!(g.object(old).unwrap().kind, ObjectKind::Token);
        assert_eq!(g.object(old).unwrap().attached_to, Some(Object(host)));
        assert_eq!(g.current_colors(old), Some(ColorSet::COLORLESS));
        assert!(g.current_has_subtype(old, Subtype::Aura));
        assert!(
            g.current_card_types(old)
                .unwrap()
                .contains(&CardType::Enchantment)
        );
        if matches!(mode, "other" | "newest") {
            make(&mut g, B);
            let second = tokens(&g);
            assert_eq!(second.len(), 2);
            let theirs = *second.iter().find(|&&x| x != old).unwrap();
            assert_eq!(g.current_controller(theirs), Some(B));
            sba(&mut g);
            assert_eq!(tokens(&g).len(), 2);
            make(&mut g, A);
            let newest = *tokens(&g)
                .iter()
                .find(|&&x| x != old && x != theirs)
                .unwrap();
            sba(&mut g);
            let remaining = tokens(&g);
            assert_eq!(remaining.len(), 2);
            assert!(remaining.contains(&newest) && remaining.contains(&theirs));
            assert!(!remaining.contains(&old));
        }
    }
}

pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    if k.starts_with("bestow_") {
        bestow(c);
    } else if k.starts_with("armor_") {
        armor(c);
    } else if let Some(s) = k.strip_prefix("shared:role:") {
        let (mode, name) = s.split_once(':').unwrap();
        roles(c, mode, name);
    } else if matches!(k, "shared:gear" | "shared:aura" | "shared:tap") {
        shared_attachment(c);
    } else if k == "aura_illegal" {
        let aura = ironsmith_compiler_runtime::compile_to_runtime_definition(
            "Adornment", "Mana cost: {U}\nType: Enchantment — Aura\nEnchant creature\nEnchanted creature has flying.", false
        ).unwrap();
        for valid in [false, true] {
            let mut g = game();
            let host = creature(&mut g, "Host", 2, 2);
            let observer = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.take_pending_trigger_events();
            let spell = g.create_object_from_definition(&aura, A, Zone::Stack);
            let stable = g.object(spell).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(host)]));
            if !valid {
                g.move_object_by_effect(host, Zone::Graveyard).unwrap();
            }
            resolve(&mut g);
            let id = g.find_object_by_stable_id(stable).unwrap();
            assert_eq!(
                g.object(id).unwrap().zone,
                if valid {
                    Zone::Battlefield
                } else {
                    Zone::Graveyard
                }
            );
            let mut queue = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut queue).unwrap();
            assert_eq!(queue.entries.iter().any(|e| e.source == observer), valid);
        }
    } else {
        panic!("unknown attachment case {k}");
    }
}

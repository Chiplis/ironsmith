//! Prepare spell copies are distinct from the creature and its designation.
use super::*;
use ironsmith::continuous::EffectTarget;
use ironsmith::decision::{GameProgress, SelectFirstDecisionMaker};
use ironsmith::decisions::context::TextInputContext;
use ironsmith::effects::{
    ApplyContinuousEffect, CreateTokenCopyEffect, PrepareEffect, RuntimeModification,
};
use ironsmith::filter::FilterContext;
use ironsmith::game_loop::{
    apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry,
    validate_stack_entry_targets,
};
use ironsmith::{
    CastingMethod, ChooseSpec, ColorSet, Effect, EffectContext, LegalAction, Modification,
    ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse, StackEntry, Subtype, Target,
    TriggerQueue, Until, compute_legal_actions, execute_effect,
};

pub(super) fn apply(g: &mut GameState, source: ObjectId, effect: Effect) {
    g.push_to_stack(StackEntry::ability(source, A, vec![effect]));
    resolve_stack_entry(g).unwrap();
}

pub(super) fn prepare(g: &mut GameState, source: ObjectId) {
    apply(
        g,
        source,
        Effect::new(PrepareEffect::new(ChooseSpec::SpecificObject(source))),
    );
}

pub(super) fn copy_as(g: &mut GameState, subject: ObjectId, donor: ObjectId) {
    apply(
        g,
        subject,
        Effect::new(ApplyContinuousEffect::new_runtime(
            EffectTarget::Specific(subject),
            RuntimeModification::CopyOf {
                source: ChooseSpec::SpecificObject(donor),
                preserve_source_abilities: false,
                name_override: None,
                name_override_surface: None,
                add_supertypes: vec![],
                copy_exception_surface: None,
            },
            Until::EndOfTurn,
        )),
    );
    assert_eq!(g.current_name(subject), g.current_name(donor));
}

pub(super) fn waiting(g: &GameState, subject: ObjectId, spell: &CardDefinition) -> ObjectId {
    assert!(g.is_prepared(subject));
    let copies: Vec<_> = g
        .exile
        .iter()
        .copied()
        .filter(|&id| g.prepared_spell_source(id) == Some(subject))
        .collect();
    assert_eq!(
        copies.len(),
        1,
        "exactly one waiting copy per prepared creature"
    );
    let id = copies[0];
    assert_eq!(g.object(id).unwrap().name, spell.card.name);
    assert_eq!(g.current_colors(id), Some(spell.card.colors()));
    assert!(!g.current_is_creature(id));
    for &ty in &spell.card.card_types {
        assert!(g.current_has_card_type(id, ty));
    }
    id
}

fn normal(copy: ObjectId) -> LegalAction {
    LegalAction::CastSpell {
        spell_id: copy,
        from_zone: Zone::Exile,
        casting_method: CastingMethod::Normal,
    }
}

pub(super) fn offered(g: &GameState, p: PlayerId, copy: ObjectId) -> bool {
    let mut view = g.clone();
    view.turn.active_player = p;
    view.turn.priority_player = Some(p);
    compute_legal_actions(&view, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==copy))
}

pub(super) fn cast(g: &mut GameState, copy: ObjectId) {
    let action = normal(copy);
    assert!(
        compute_legal_actions(g, A).unwrap().contains(&action),
        "normal cast not offered"
    );
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action),
        dm,
    )
    .unwrap();
    for _ in 0..64 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("incomplete cast")
        };
        // X prompts may report an unbounded maximum. Announce the intended
        // value explicitly instead of asking the generic chooser to maximize it.
        if matches!(&ctx, ironsmith::decisions::context::DecisionContext::Number(n) if n.is_x_value)
        {
            progress = apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::XValue(1),
                dm,
            )
            .unwrap();
            continue;
        }
        progress = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
}

pub(super) fn support(g: &mut GameState, price: &CardDefinition) {
    let body = CardDefinitionBuilder::new(CardId::new(), "Construct")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    let land = CardDefinitionBuilder::new(CardId::new(), "Nonbasic")
        .card_types(vec![CardType::Land])
        .build();
    for p in [A, B] {
        g.create_object_from_definition(&body, p, Zone::Battlefield);
        g.create_object_from_definition(&body, p, Zone::Graveyard);
        g.create_object_from_definition(&land, p, Zone::Battlefield);
        g.create_object_from_definition(&land, p, Zone::Library);
        let m = &mut g.player_mut(p).unwrap().mana_pool;
        // Cap the variable part at X=1 (one per X symbol). Twenty floating
        // mana otherwise makes cost discovery enumerate huge payment trees.
        if let Some(cost) = price.card.mana_cost.as_ref().filter(|cost| cost.has_x()) {
            m.colorless = u64::from(cost.generic_mana_total_at_x(1));
            for pip in cost.pips() {
                if let [symbol] = pip.as_slice() {
                    if !matches!(
                        symbol,
                        ironsmith::ManaSymbol::Generic(_) | ironsmith::ManaSymbol::X
                    ) {
                        m.add(*symbol, 1);
                    }
                }
            }
            continue;
        }
        m.white = 4;
        m.green = 4;
        m.red = 4;
        m.blue = 4;
        m.black = 4;
    }
}

fn names(g: &mut GameState, c: &Case, source: ObjectId) {
    let mut prompt = TextInputContext::new(A, Some(source), "Choose a card name");
    let inset = &c.faces[1].card;
    assert!(prompt.allows_card_name(g, &inset.name));
    for ty in [CardType::Instant, CardType::Sorcery, CardType::Creature] {
        prompt.name_filter = Some(Box::new((
            ObjectFilter::default().with_type(ty),
            FilterContext::new(A),
        )));
        for face in &c.faces {
            assert_eq!(
                prompt.allows_card_name(g, &face.card.name),
                face.card.card_types.contains(&ty),
                "{ty:?} {}",
                face.card.name
            );
        }
    }
}

pub(super) fn run(c: &Case) {
    let mut g = game();
    let spell = &c.faces[1];
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    support(&mut g, if c.scenario == "base" { &c.def } else { spell });
    if c.scenario == "base" {
        let physical = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let actions = compute_legal_actions(&g, A).unwrap();
        assert!(actions.contains(&LegalAction::CastSpell {
            spell_id: physical,
            from_zone: Zone::Hand,
            casting_method: CastingMethod::Normal
        }));
        assert!(!actions.iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::SplitOtherHalf|CastingMethod::SplitOtherHalfPlayFrom{..},..} if *spell_id==physical)));
        return;
    }
    let host = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let other = creature(&mut g, "Unprepared witness", 2, 4);
    prepare(&mut g, host);
    let copy = waiting(&g, host, spell);
    match c.scenario.as_str() {
        "absent" => {
            prepare(&mut g, other);
            assert!(!g.is_prepared(other));
            assert_eq!(g.exile.as_slice(), &[copy]);
        }
        "repeat" => {
            prepare(&mut g, host);
            assert_eq!(waiting(&g, host, spell), copy);
            assert_eq!(g.exile.as_slice(), &[copy]);
        }
        "unprepare" => {
            for _ in 0..2 {
                apply(
                    &mut g,
                    other,
                    Effect::new(PrepareEffect::unprepare(ChooseSpec::SpecificObject(host))),
                );
                assert!(!g.is_prepared(host));
                assert!(g.object(copy).is_none() && g.exile.is_empty());
            }
        }
        "control" => {
            assert!(offered(&g, A, copy));
            assert!(!offered(&g, B, copy));
            g.set_current_controller(host, B).unwrap();
            assert_eq!(g.current_controller(host), Some(B));
            assert_eq!(waiting(&g, host, spell), copy);
            assert!(offered(&g, B, copy));
            assert!(!offered(&g, A, copy));
        }
        "sba" => {
            ironsmith::rules::state_based::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(waiting(&g, host, spell), copy);
            g.move_object_by_effect(host, Zone::Graveyard).unwrap();
            assert!(g.object(copy).is_none());
        }
        "copy" => {
            // Copy in place, avoiding an independent "enters prepared" effect.
            copy_as(&mut g, other, host);
            assert!(!g.is_prepared(other));
            assert!(g.has_prepare_spell(other));
            prepare(&mut g, other);
            assert_ne!(waiting(&g, other, spell), copy);
            assert_eq!(waiting(&g, host, spell), copy);
        }
        "exceptions" => {
            let mut token = CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(host));
            token.set_base_power_toughness = Some((1, 1));
            token.set_colors = Some(ColorSet::GREEN);
            token.added_subtypes.push(Subtype::Frog);
            let before = g.battlefield.clone();
            apply(&mut g, other, Effect::new(token));
            let frog = *g
                .battlefield
                .iter()
                .find(|id| !before.contains(id))
                .unwrap();
            assert!(g.current_has_subtype(frog, Subtype::Frog));
            assert_eq!(g.current_colors(frog), Some(ColorSet::GREEN));
            if !g.is_prepared(frog) {
                prepare(&mut g, frog);
            }
            let inset = waiting(&g, frog, spell);
            assert_ne!(inset, copy);
            assert!(!g.current_has_subtype(inset, Subtype::Frog));
            assert_eq!(g.object(inset).unwrap().base_power, None);
            assert_eq!(g.object(inset).unwrap().base_toughness, None);
        }
        "abilities" => {
            apply(
                &mut g,
                other,
                Effect::new(ApplyContinuousEffect::new(
                    EffectTarget::Specific(host),
                    Modification::RemoveAllAbilities,
                    Until::EndOfTurn,
                )),
            );
            assert!(g.current_abilities(host).unwrap().is_empty());
            assert!(g.has_prepare_spell(host));
            assert_eq!(waiting(&g, host, spell), copy);
        }
        "change" => {
            for replace in [false, true] {
                let mut changed = g.clone();
                if replace {
                    copy_as(&mut changed, host, other);
                    assert!(!changed.has_prepare_spell(host));
                } else {
                    apply(
                        &mut changed,
                        other,
                        Effect::new(ApplyContinuousEffect::new(
                            EffectTarget::Specific(host),
                            Modification::SetCardTypes(vec![CardType::Artifact]),
                            Until::EndOfTurn,
                        )),
                    );
                    assert!(!changed.current_is_creature(host));
                }
                assert_eq!(waiting(&changed, host, spell), copy);
                assert!(offered(&changed, A, copy));
            }
        }
        "name" => names(&mut g, c, host),
        "cast" | "free" | "fizzle" => {
            if c.scenario == "free" {
                g.player_mut(A).unwrap().mana_pool = Default::default();
                let effect = Effect::may_cast_matching_spell_without_paying_mana_cost(
                    PlayerFilter::You,
                    ObjectFilter::nonland(),
                    Zone::Exile,
                );
                let mut dm = SelectFirstDecisionMaker;
                execute_effect(&mut g, &effect, &mut EffectContext::new(other, A, &mut dm))
                    .unwrap();
            } else {
                cast(&mut g, copy);
            }
            // Prowess triggers may already be stacked above the prepared spell.
            let entry = g
                .stack
                .iter()
                .find(|e| g.was_cast_as_prepared_spell(e.object_id))
                .expect("cast waiting copy");
            assert_eq!(g.object(entry.object_id).unwrap().name, spell.card.name);
            assert!(g.was_cast_as_prepared_spell(entry.object_id));
            assert!(!g.is_prepared(host));
            assert!(!g.is_prepared_spell_copy(copy));
            if c.scenario == "fizzle" {
                let targets = entry.targets.clone();
                assert!(!targets.is_empty());
                assert!(!validate_stack_entry_targets(&g, entry).unwrap().2);
                for target in targets {
                    match target {
                        Target::Player(p) => {
                            // Use the actual player-shroud ability rather than a
                            // hand-built prohibition with an unrelated source.
                            let mask = super::subject(
                                &serde_json::json!({"route":"ivory-mask","faces":["Ivory Mask"]}),
                            )
                            .remove(0);
                            g.create_object_from_definition(&mask, p, Zone::Battlefield);
                        }
                        Target::Object(id) if id == host => apply(
                            &mut g,
                            other,
                            Effect::new(ApplyContinuousEffect::new(
                                EffectTarget::Specific(host),
                                Modification::AddAbility(ironsmith::StaticAbility::shroud()),
                                Until::EndOfTurn,
                            )),
                        ),
                        Target::Object(id) => {
                            if g.object(id).is_some() {
                                g.move_object_by_effect(id, Zone::Exile).unwrap();
                            }
                        }
                    }
                }
                g.refresh_continuous_state().unwrap();
                assert!(
                    validate_stack_entry_targets(&g, g.stack.last().unwrap())
                        .unwrap()
                        .2
                );
                let before = [A, B].map(|p| g.player(p).unwrap().life);
                let libraries = [A, B].map(|p| g.player(p).unwrap().library.len());
                resolve_stack_entry(&mut g).unwrap();
                assert!(g.stack.is_empty());
                assert_eq!(before, [A, B].map(|p| g.player(p).unwrap().life));
                assert_eq!(
                    libraries,
                    [A, B].map(|p| g.player(p).unwrap().library.len())
                );
                assert!(!g.is_prepared(host));
                assert!(g.battlefield.contains(&host));
            }
        }
        _ => unreachable!(),
    }
}

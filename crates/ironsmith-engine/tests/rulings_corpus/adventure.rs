//! Alternative characteristics (CR 715 and 720). These scenarios use linked
//! faces from the same physical card, not unrelated creature and spell cards.
use super::*;
use ironsmith::decisions::context::{BooleanContext, SelectOptionsContext, TextInputContext};
use ironsmith::effects::{CreateTokenCopyEffect, execute_effect};
use ironsmith::filter::FilterContext;
use ironsmith::game_loop::resolve_stack_entry;
use ironsmith::{
    CastingMethod, ChooseSpec, DecisionMaker, Effect, EffectContext, LegalAction, ObjectFilter,
    PlayerFilter, StackEntry, Subtype, Value,
};

fn available(g: &GameState, card: ObjectId) -> bool {
    let actions = ironsmith::compute_legal_actions(g, A).unwrap();
    assert!(!actions.iter().any(|a| matches!(a,LegalAction::CastSpell{spell_id, casting_method:CastingMethod::SplitOtherHalf,..} if *spell_id==card)));
    actions.iter().any(|a| matches!(a,LegalAction::CastSpell{spell_id,from_zone:Zone::Exile,casting_method:CastingMethod::Normal} if *spell_id==card)
        || matches!(a, LegalAction::PlayLand{land_id} if *land_id==card))
}

fn permission(g: &mut GameState, c: &Case) {
    let pool = &mut g.player_mut(A).unwrap().mana_pool;
    pool.white = 10;
    pool.blue = 10;
    pool.black = 10;
    pool.red = 10;
    pool.green = 10;
    let id = g.create_object_from_definition(&c.def, A, Zone::Exile);
    assert!(!available(g, id));
    g.set_adventure_exiled(id);
    assert!(available(g, id));
    let observer = creature(g, "Observer", 1, 1);
    g.push_to_stack(StackEntry::ability(observer, A, vec![Effect::gain_life(1)]));
    if c.scenario != "unrelated_exile" {
        assert_eq!(available(g, id), c.scenario == "flash");
        resolve_stack_entry(g).unwrap();
        g.turn.active_player = B;
        g.turn.priority_player = Some(A);
        assert_eq!(available(g, id), c.scenario == "flash");
    }
}

fn names(g: &mut GameState, c: &Case) {
    let front = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let other = &c.faces[1];
    // Provide both names to the physical-card fallback of the name validator.
    g.create_object_from_definition(other, A, Zone::Stack);
    let mut input = TextInputContext::new(A, Some(front), "Choose a name");
    assert!(input.allows_card_name(g, &other.card.name));
    assert!(!input.allows_card_name(g, &format!("{} // {}", c.def.card.name, other.card.name)));
    for ty in [
        CardType::Instant,
        CardType::Sorcery,
        CardType::Creature,
        CardType::Land,
        CardType::Artifact,
        CardType::Enchantment,
    ] {
        input.name_filter = Some(Box::new((
            ObjectFilter::default().with_type(ty),
            FilterContext::new(A),
        )));
        for face in &c.faces {
            assert_eq!(
                input.allows_card_name(g, &face.card.name),
                face.card.card_types.contains(&ty),
                "{ty:?} {}",
                face.card.name
            );
        }
    }
}

fn has(g: &mut GameState, source: ObjectId, id: ObjectId, expected: bool) {
    let mut f = ObjectFilter::default()
        .in_zone(g.object(id).unwrap().zone)
        .with_subtype(Subtype::Adventure);
    f.specific = Some(id);
    let before = g.player(A).unwrap().life;
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::gain_life(Value::Count(f))],
    ));
    resolve_stack_entry(g).unwrap();
    assert_eq!(g.player(A).unwrap().life - before, i32::from(expected));
}

fn characteristic(g: &mut GameState, c: &Case) {
    let observer = creature(g, "Observer", 1, 1);
    // Keep */* subjects alive when state-based actions remove the token.
    let land = CardDefinitionBuilder::new(CardId::new(), "Foothill")
        .card_types(vec![CardType::Land])
        .build();
    g.create_object_from_definition(&land, A, Zone::Battlefield);
    let dead = CardDefinitionBuilder::new(CardId::new(), "Fallen")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 1))
        .build();
    g.create_object_from_definition(&dead, A, Zone::Graveyard);
    has(g, observer, observer, false);
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    has(g, observer, id, true);
    assert!(
        !g.current_characteristics(id)
            .unwrap()
            .subtypes
            .contains(&Subtype::Adventure)
    );
    if c.scenario == "token" {
        let before = g.battlefield.clone();
        g.push_to_stack(StackEntry::ability(
            observer,
            A,
            vec![Effect::new(CreateTokenCopyEffect::one(
                ChooseSpec::SpecificObject(id),
            ))],
        ));
        resolve_stack_entry(g).unwrap();
        let token = *g.battlefield.iter().find(|o| !before.contains(o)).unwrap();
        let stable = g.object(token).unwrap().stable_id;
        has(g, observer, token, true);
        g.move_object_by_effect(token, Zone::Exile).unwrap();
        ironsmith::apply_state_based_actions(g).unwrap();
        assert!(g.find_object_by_stable_id(stable).is_none());
        assert!(g.battlefield.contains(&id));
    } else {
        for zone in [Zone::Hand, Zone::Graveyard, Zone::Exile] {
            let card = g.create_object_from_definition(&c.def, A, zone);
            has(g, observer, card, true);
        }
    }
}

fn counter(g: &mut GameState, c: &Case) {
    let source = creature(g, "Observer", 1, 1);
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    g.object_mut(id).unwrap().apply_definition_face(&c.faces[1]);
    g.push_to_stack(StackEntry::new(id, A).with_casting_method(CastingMethod::SplitOtherHalf));
    assert_eq!(g.current_name(id).unwrap(), c.faces[1].card.name);
    g.push_to_stack(StackEntry::ability(
        source,
        B,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve_stack_entry(g).unwrap();
    assert!(g.stack.is_empty());
    let grave = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(grave).unwrap().zone, Zone::Graveyard);
    assert_eq!(g.current_name(grave).unwrap(), c.def.card.name);
    assert!(!g.is_adventure_exiled(grave));
}

struct Inset<'a>(&'a str);
impl DecisionMaker for Inset<'_> {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        ctx.options
            .iter()
            .find(|o| o.legal && o.description.contains(self.0))
            .map(|o| vec![o.index])
            .unwrap_or_else(|| {
                ctx.options
                    .iter()
                    .filter(|o| o.legal)
                    .take(ctx.min)
                    .map(|o| o.index)
                    .collect()
            })
    }
}

fn free(g: &mut GameState, c: &Case) {
    let source = creature(g, "Witness", 4, 6);
    g.tap(source);
    creature(g, "Witness 2", 2, 2);
    let body = CardDefinitionBuilder::new(CardId::new(), "Construct")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .power_toughness(PowerToughness::fixed(2, 4))
        .build();
    g.create_object_from_definition(&body, B, Zone::Battlefield);
    g.create_object_from_definition(&body, A, Zone::Graveyard);
    for p in [A, B] {
        for _ in 0..6 {
            g.create_object_from_definition(&body, p, Zone::Library);
        }
    }
    for (ty, zone) in [
        (CardType::Instant, Zone::Graveyard),
        (CardType::Artifact, Zone::Graveyard),
        (CardType::Enchantment, Zone::Graveyard),
        (CardType::Artifact, Zone::Battlefield),
    ] {
        let def = CardDefinitionBuilder::new(CardId::new(), "Extra target")
            .card_types(vec![ty])
            .build();
        g.create_object_from_definition(&def, A, zone);
    }
    let inset = &c.faces[1].card;
    // Rob the Hoard can return any legendary artifact. Provide one so the
    // cast and copy tests do not depend on disjunctive filter handling.
    let relic = CardDefinitionBuilder::new(CardId::new(), "Ancestral relic")
        .card_types(vec![CardType::Artifact])
        .supertypes(vec![ironsmith::Supertype::Legendary])
        .build();
    g.create_object_from_definition(&relic, A, Zone::Graveyard);
    let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let stable = g.object(hand).unwrap().stable_id;
    let spell = if matches!(c.scenario.as_str(), "copy" | "omen_copy" | "omen_resolve") {
        // Isolate resolution from the separate question of free-cast permission.
        use ironsmith::game_loop::{
            build_target_assignments, extract_target_requirements_from_program_with_modes,
        };
        let spell = g.move_object_by_effect(hand, Zone::Stack).unwrap();
        g.object_mut(spell)
            .unwrap()
            .apply_definition_face(&c.faces[1]);
        let mut e = StackEntry::new(spell, A).with_casting_method(CastingMethod::SplitOtherHalf);
        if inset.mana_cost.as_ref().is_some_and(|cost| cost.has_x()) {
            g.object_mut(spell).unwrap().x_value = Some(0);
            e.x_value = Some(0);
        }
        let reqs = extract_target_requirements_from_program_with_modes(
            g,
            c.faces[1].spell_effect.as_ref().unwrap(),
            A,
            Some(spell),
            None,
        );
        for req in &reqs {
            for _ in 0..req.min_targets {
                let t = req
                    .legal_targets
                    .iter()
                    .find(|t| !e.targets.contains(t))
                    .expect("missing legal target in copy fixture");
                e.targets.push(*t);
            }
        }
        e.target_assignments = build_target_assignments(&reqs, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        spell
    } else {
        let filter = if c.scenario == "permission" {
            ObjectFilter::default()
                .with_type(CardType::Instant)
                .with_type(CardType::Sorcery)
        } else {
            ObjectFilter::nonland()
        };
        let effect = Effect::may_cast_matching_spell_without_paying_mana_cost(
            PlayerFilter::You,
            filter,
            Zone::Hand,
        );
        if c.scenario == "permission" {
            // A normal spell of the same type must be accepted by this filter.
            let mut control = game();
            let caster = creature(&mut control, "Witness", 1, 1);
            let d = CardDefinitionBuilder::new(CardId::new(), "Control spell")
                .card_types(vec![inset.card_types[0]])
                .with_spell_effect(vec![Effect::gain_life(1)])
                .build();
            control.create_object_from_definition(&d, A, Zone::Hand);
            let mut dm = Inset("Control spell");
            execute_effect(
                &mut control,
                &effect,
                &mut EffectContext::new(caster, A, &mut dm),
            )
            .unwrap();
            assert_eq!(control.stack.len(), 1, "plain spell control");
        }
        let mut dm = Inset(&inset.name);
        execute_effect(g, &effect, &mut EffectContext::new(source, A, &mut dm)).unwrap();
        assert_eq!(g.stack.len(), 1, "expected a free cast");
        let entry = &g.stack[0];
        assert_eq!(entry.casting_method, CastingMethod::SplitOtherHalf);
        assert_eq!(
            g.object(entry.object_id)
                .unwrap()
                .mana_spent_to_cast
                .total(),
            0
        );
        entry.object_id
    };
    let obj = g.object(spell).unwrap();
    assert_eq!(obj.stable_id, stable);
    assert_eq!(obj.name, inset.name);
    assert!(!obj.card_types.contains(&CardType::Creature));
    if matches!(c.scenario.as_str(), "copy" | "omen_copy") {
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::copy_spell(ChooseSpec::SpecificObject(spell))],
        ));
        resolve_stack_entry(g).unwrap();
        assert_eq!(g.stack.len(), 2);
        let copy = g.stack.last().unwrap().object_id;
        let copied = g.object(copy).unwrap().stable_id;
        assert_ne!(copied, stable);
        resolve_stack_entry(g).unwrap();
        let moved = g.find_object_by_stable_id(copied).unwrap();
        assert_eq!(
            g.object(moved).unwrap().zone,
            if c.scenario == "copy" {
                Zone::Exile
            } else {
                Zone::Library
            }
        );
        ironsmith::apply_state_based_actions(g).unwrap();
        assert!(g.find_object_by_stable_id(copied).is_none());
        assert_eq!(g.object(spell).unwrap().zone, Zone::Stack);
    } else if c.scenario == "omen_resolve" {
        resolve_stack_entry(g).unwrap();
        let moved = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(moved).unwrap().zone, Zone::Library);
        assert_eq!(g.current_name(moved).unwrap(), c.def.card.name);
    }
}

pub(super) fn run(c: &Case) {
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    match c.scenario.as_str() {
        "name" => names(&mut g, c),
        "timing" | "flash" | "unrelated_exile" => permission(&mut g, c),
        "departures" | "countered" => counter(&mut g, c),
        "has_adventure" | "token" => characteristic(&mut g, c),
        "free" | "permission" | "copy" | "omen_copy" | "omen_resolve" => free(&mut g, c),
        other => panic!("unknown adventure scenario {other}"),
    }
}

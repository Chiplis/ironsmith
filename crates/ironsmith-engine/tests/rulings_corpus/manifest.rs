//! Face-down cards and animation. Shared cases isolate the rules instruction
//! from the card-specific event that causes the instruction.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, CastingMethod, ChooseSpec, ColorSet,
    CombatState, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, ManaCost,
    ManaSymbol, ObjectFilter, PlayerFilter, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerEvent, TriggerQueue, Until, apply_state_based_actions, check_triggers,
    compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    cost::TotalCost,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectObjectsContext,
    effect::ChoiceCount,
    effects::{MoveToZoneEffect, TurnFaceDownEffect},
    events::SpellCastEvent,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    object::AttachmentTarget,
    special_actions::{SpecialAction, TurnFaceUpMethod as Method, can_perform, perform},
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(targets));
    resolve(g);
}
fn ability(g: &mut GameState, src: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(src, A, vec![e]));
    resolve(g);
}
fn triggers(g: &mut GameState, source: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == source);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn morph(id: ObjectId) -> SpecialAction {
    SpecialAction::TurnFaceUp {
        permanent_id: id,
        method: Method::TurnFaceUpAbility,
    }
}
fn sample() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 5))
        .mana_cost(ManaCost::from_generic(4))
        .with_ability(Ability::static_ability(StaticAbility::morph(
            TotalCost::mana(ManaCost::from_generic(2)),
        )))
        .build()
}
fn pay(g: &mut GameState, n: u32) {
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, n);
}
fn animate(g: &mut GameState, c: &Case) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.scenario == "restless" {
        g.untap(x);
        g.remove_summoning_sickness(x);
        assert!(!g.current_is_creature(x));
        let src = creature(g, "External animator", 2, 2);
        for m in [
            Modification::AddCardTypes(vec![CardType::Creature]),
            Modification::SetPowerToughness {
                power: 7.into(),
                toughness: 7.into(),
                sublayer: PtSublayer::Setting,
            },
        ] {
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
            );
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(x), Some(7));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            g,
            &mut CombatState::default(),
            &mut q,
            &[AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        assert_eq!(q.entries.iter().filter(|t| t.source == x).count(), 1);
        return;
    }
    assert!(g.current_has_card_type(x, CardType::Enchantment) && !g.current_is_creature(x));
    if matches!(
        c.name.as_str(),
        "Hidden Herd"
            | "Hidden Predators"
            | "Hidden Stag"
            | "Lurking Evil"
            | "Opal Avenger"
            | "Veiled Crocodile"
    ) {
        // For non-cast triggers the ruling concerns only the resolution program.
        if c.name == "Opal Avenger" {
            g.player_mut(A).unwrap().life = 10;
        }
        if c.name == "Hidden Predators" {
            g.create_object_from_definition(&sample(), B, Zone::Battlefield);
        }
        let es = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.flattened_default_effects()),
                AbilityKind::Activated(t) => Some(t.effects.flattened_default_effects()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(x, A, es.to_vec()));
        resolve(g);
    } else {
        let ty = match c.name.as_str() {
            "Hidden Ancients" => CardType::Enchantment,
            "Hidden Gibbons" => CardType::Instant,
            "Hidden Guerrillas" => CardType::Artifact,
            _ => CardType::Creature,
        };
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Triggering spell")
            .card_types(vec![ty])
            .mana_cost(ManaCost::from_generic(3));
        if ty == CardType::Creature {
            b = b
                .power_toughness(PowerToughness::fixed(2, 3))
                .with_ability(Ability::static_ability(StaticAbility::flying()));
        }
        let s = g.create_object_from_definition(&b.build(), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B));
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(s, B, Zone::Hand, g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(g, &event) {
            if t.source == x {
                q.add(t);
            }
        }
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2);
        resolve(g);
        assert_eq!(g.stack.last().unwrap().object_id, s);
        if c.name == "Veiled Sentry" {
            assert_eq!(g.current_power(x), Some(3));
        }
    }
    assert!(g.current_is_creature(x));
    assert!(!g.current_has_card_type(x, CardType::Enchantment));
}
fn legend(g: &mut GameState, c: &Case) {
    let a = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let b = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    if c.def.card.card_types.contains(&CardType::Planeswalker) {
        for id in [a, b] {
            g.add_counters(id, CounterType::Loyalty, 4).unwrap();
        }
    }
    assert!(g.transform_permanent(b).unwrap());
    if g.current_has_card_type(b, CardType::Planeswalker) {
        g.add_counters(b, CounterType::Loyalty, 4).unwrap();
    }
    assert_ne!(g.current_name(a), g.current_name(b));
    assert!(ironsmith::rules::state_based::get_legend_rule_specs(g).is_empty());
    apply_state_based_actions(g).unwrap();
    assert!(g.battlefield.contains(&a) && g.battlefield.contains(&b));
    assert!(g.transform_permanent(b).unwrap());
    assert_eq!(g.current_name(a), g.current_name(b));
    let conflicts = ironsmith::rules::state_based::get_legend_rule_specs(g);
    assert_eq!(conflicts.len(), 1);
    assert!(conflicts[0].1.legends.contains(&a) && conflicts[0].1.legends.contains(&b));
    ironsmith::rules::state_based::apply_legend_rule_choice(g, a).unwrap();
    assert_eq!(g.battlefield.len(), 1);
}
fn permission(g: &mut GameState, c: &Case) {
    let z = if c.scenario == "front" {
        Zone::Hand
    } else {
        Zone::Exile
    };
    let id = g.create_object_from_definition(&c.def, A, z);
    for d in &c.faces {
        if let Some(cost) = &d.card.mana_cost {
            for p in cost.pips() {
                match p[0] {
                    ManaSymbol::Generic(n) => pay(g, n as u32),
                    sym => g.player_mut(A).unwrap().mana_pool.add(sym, 1),
                }
            }
        }
    }
    let list = |g: &GameState| {
        let mut sides = [false, false];
        for a in compute_legal_actions(g, A).unwrap() {
            if let LegalAction::CastSpell {
                spell_id,
                casting_method,
                ..
            } = a
                && spell_id == id
            {
                let other = matches!(
                    casting_method.origin_method(),
                    CastingMethod::SplitOtherHalf | CastingMethod::SplitOtherHalfPlayFrom { .. }
                );
                sides[usize::from(other)] = true;
            }
        }
        sides
    };
    if z == Zone::Exile {
        assert_eq!(list(g), [false, false]);
        let source = creature(g, "Permission", 1, 1);
        g.effect_store.grant_registry.grant_play_from_to_card(
            id,
            z,
            A,
            PlayFromConstraints::default(),
            GrantSource::Effect {
                source_id: source,
                expires_end_of_turn: 2,
            },
        );
        assert_eq!(list(g), [true, true]);
        assert!(!compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,LegalAction::PlayLand{land_id}|LegalAction::PlayLandBackFace{land_id} if *land_id==id)));
    } else {
        assert_eq!(list(g), [true, false]);
    }
}
fn identity(g: &mut GameState, c: &Case) {
    let groups = [
        [
            (
                "Titania, Voice of Gaea",
                "titania-voice-of-gaea",
                ColorSet::GREEN,
            ),
            (
                "Argoth, Sanctum of Nature",
                "argoth-sanctum-of-nature",
                ColorSet::GREEN,
            ),
            (
                "Titania, Gaea Incarnate",
                "titania-gaea-incarnate",
                ColorSet::GREEN,
            ),
        ],
        [
            (
                "Mishra, Claimed by Gix",
                "mishra-claimed-by-gix",
                ColorSet::BLACK.union(ColorSet::RED),
            ),
            (
                "Phyrexian Dragon Engine",
                "phyrexian-dragon-engine",
                ColorSet::RED,
            ),
            (
                "Mishra, Lost to Phyrexia",
                "mishra-lost-to-phyrexia",
                ColorSet::BLACK.union(ColorSet::RED),
            ),
        ],
        [
            (
                "Urza, Lord Protector",
                "urza-lord-protector",
                ColorSet::WHITE.union(ColorSet::BLUE),
            ),
            (
                "The Mightstone and Weakstone",
                "the-mightstone-and-weakstone",
                ColorSet::COLORLESS,
            ),
            (
                "Urza, Planeswalker",
                "urza-planeswalker",
                ColorSet::WHITE.union(ColorSet::BLUE),
            ),
        ],
        [
            (
                "Fang, Fearless l'Cie",
                "fang-fearless-l-cie",
                ColorSet::BLACK,
            ),
            (
                "Vanille, Cheerful l'Cie",
                "vanille-cheerful-l-cie",
                // Front-face payment in the meld trigger is {3}{B}{G}.
                ColorSet::GREEN.union(ColorSet::BLACK),
            ),
            (
                "Ragnarok, Divine Deliverance",
                "ragnarok-divine-deliverance",
                ColorSet::BLACK.union(ColorSet::GREEN),
            ),
        ],
    ];
    let group = groups
        .into_iter()
        .find(|v| v.iter().any(|(name, _, _)| *name == c.name))
        .unwrap();
    let defs = group.map(|(n, r, _)| {
        if n == c.name {
            c.def.clone()
        } else {
            named(r, n)
        }
    });
    for d in &defs {
        g.register_linked_face_definition(d);
    }
    for (d, (_, _, expected)) in defs.iter().zip(group).take(2) {
        let id = g.create_object_from_definition(d, A, Zone::Library);
        assert_eq!(
            g.object_color_identity(g.object(id).unwrap()),
            expected,
            "{}",
            d.card.name
        );
    }
}
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|x| x.id == self.0 && x.legal));
        vec![self.0]
    }
}
fn process(g: &mut GameState, c: &Case) {
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let mut groups = vec![];
    for j in 0..3 {
        let src = if j == 2 {
            creature(g, "Other cause", 1, 1)
        } else {
            source
        };
        let keys = [0, 1].map(|_| {
            let id = g.create_object_from_definition(&sample(), B, Zone::Hand);
            g.object(id).unwrap().stable_id
        });
        let all = ChooseSpec::All(
            ObjectFilter::default()
                .owned_by(PlayerFilter::Opponent)
                .in_zone(Zone::Hand),
        );
        ability(
            g,
            src,
            Effect::new(ironsmith::effects::ExileEffect::with_spec(all).with_face_down(true)),
        );
        groups.push(keys.map(|key| {
            let id = g.find_object_by_stable_id(key).unwrap();
            assert!(g.is_face_down(id) && !g.physical_card_viewable_by(id, A));
            id
        }));
    }
    let spec = ChooseSpec::Object(ObjectFilter::default().in_zone(Zone::Exile))
        .with_count(ChoiceCount::exactly(1));
    for pair in groups {
        let mut t = g.clone();
        let before = t.irreversible_random_count();
        MoveToZoneEffect::new(spec.clone(), Zone::Graveyard, false)
            .execute(
                &mut t,
                &mut EffectContext::new_default(source, A).with_decision_maker(&mut Pick(pair[0])),
            )
            .unwrap();
        assert_eq!(t.players[1].graveyard.len(), 1);
        assert_eq!(pair.iter().filter(|&&id| t.object(id).is_none()).count(), 1);
        assert!(
            t.irreversible_random_count() > before,
            "choosing a blind exile group requires a random draw"
        );
    }
}
fn form(c: &Case) {
    let blink = c.scenario.ends_with("blink");
    let types = if blink {
        vec![CardType::Creature, CardType::Instant, CardType::Sorcery]
    } else {
        vec![CardType::Creature]
    };
    for ty in types {
        let mut g = game();
        let d = if ty == CardType::Creature {
            sample()
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Spell")
                .card_types(vec![ty])
                .build()
        };
        let top = g.create_object_from_definition(&d, A, Zone::Library);
        let key = g.object(top).unwrap().stable_id;
        let mut form = None;
        if c.scenario == "shared:blink" {
            let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
            ability(
                &mut g,
                source,
                Effect::manifest_top_card_of_library(PlayerFilter::You),
            );
        } else {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let stable = g.object(id).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(id, A));
            resolve(&mut g);
            let now = g.find_object_by_stable_id(stable).unwrap();
            triggers(&mut g, now);
            if c.scenario == "form-empty" {
                g.move_object_by_effect(top, Zone::Exile).unwrap();
            }
            if c.scenario == "form-gone" {
                g.move_object_by_effect(now, Zone::Graveyard).unwrap();
            }
            resolve(&mut g);
            if c.scenario == "form-empty" {
                apply_state_based_actions(&mut g).unwrap();
                assert!(
                    g.players[0]
                        .graveyard
                        .contains(&g.find_object_by_stable_id(stable).unwrap())
                );
                continue;
            }
            if c.scenario != "form-gone" {
                form = Some(now);
            }
        }
        let x = g.find_object_by_stable_id(key).unwrap();
        assert!(g.is_manifested(x) && g.is_face_down(x) && g.battlefield.contains(&x));
        if let Some(src) = form {
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        }
        if blink {
            spell(
                &mut g,
                &named("cloudshift", "Cloudshift"),
                A,
                vec![Target::Object(x)],
            );
            let now = g.find_object_by_stable_id(key).unwrap();
            assert_ne!(now, x);
            assert_eq!(
                g.object(now).unwrap().zone,
                if ty == CardType::Creature {
                    Zone::Battlefield
                } else {
                    Zone::Exile
                }
            );
            assert!(!g.is_face_down(now));
        } else if let Some(src) = form {
            pay(&mut g, 2);
            g.turn.priority_player = Some(A);
            perform(morph(x), &mut g, A, &mut First).unwrap();
            apply_state_based_actions(&mut g).unwrap();
            assert!(!g.is_face_down(x));
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        }
    }
}
fn grave(g: &mut GameState, c: &Case) {
    let d = if c.scenario == "yedora" {
        sample()
    } else {
        c.def.clone()
    };
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let stable = g.object(id).unwrap().stable_id;
    let src = if c.scenario == "yedora" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    } else {
        id
    };
    let bystander = g.create_object_from_definition(&sample(), A, Zone::Battlefield);
    g.set_face_down(bystander);
    ability(
        g,
        bystander,
        Effect::move_to_zone(ChooseSpec::SpecificObject(id), Zone::Graveyard, false),
    );
    triggers(g, src);
    resolve(g);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&x) && g.is_face_down(x));
    assert!(g.is_face_down(bystander));
    if c.scenario == "yedora" {
        assert_eq!(g.current_card_types(x).unwrap(), vec![CardType::Land]);
        assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Forest]);
        assert!(g.current_colors(x).unwrap().is_empty());
        let n = g.current_name(x).unwrap();
        assert!(n.is_empty() || n == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
        pay(g, 2);
    } else {
        pay(g, 4);
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Red, 2);
    }
    g.turn.priority_player = Some(A);
    perform(morph(x), g, A, &mut First).unwrap();
    assert!(g.current_is_creature(x) && !g.is_face_down(x));
    assert_eq!(g.current_name(x).as_deref(), Some(d.card.name.as_str()));
    assert!(!g.current_has_card_type(x, CardType::Land));
    assert!(g.is_face_down(bystander));
    assert_eq!(g.players[0].mana_pool.total(), 0);
}
fn hidden_count(c: &Case) {
    for down in [true, false] {
        let mut g = game();
        for (owner, zone) in [(A, Zone::Graveyard), (A, Zone::Exile), (B, Zone::Exile)] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Instant")
                .card_types(vec![CardType::Instant])
                .build();
            let id = g.create_object_from_definition(&d, owner, zone);
            if down && zone == Zone::Exile && owner == A {
                g.set_face_down(id);
            }
        }
        let x = creature(&mut g, "Target", 1, 6);
        let n = if down { 1 } else { 2 };
        if c.id == 13810 {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert_eq!(g.current_power(id), Some(n));
        } else {
            if c.id == 5692 {
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            } else {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let effects = c
                    .def
                    .abilities
                    .iter()
                    .filter_map(|a| {
                        if let AbilityKind::Activated(a) = &a.kind {
                            Some(a.effects.flattened_default_effects())
                        } else {
                            None
                        }
                    })
                    .nth(1)
                    .unwrap();
                g.push_to_stack(
                    StackEntry::ability(id, A, effects.to_vec())
                        .with_targets(vec![Target::Object(x)]),
                );
                resolve(&mut g);
            }
            assert_eq!(g.damage_on(x), n as u32);
        }
    }
}
struct CopyChoice(ObjectId);
impl DecisionMaker for CopyChoice {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        true
    }
    fn decide_options(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
    }
}
fn copy_dies(c: &Case) {
    for copy in [false, true] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let original = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let id = if copy {
            let hand = g.create_object_from_definition(&named("clone", "Clone"), A, Zone::Hand);
            let stable = g.object(hand).unwrap().stable_id;
            let entry = g
                .move_object_with_etb_processing_with_dm(
                    hand,
                    Zone::Battlefield,
                    &mut CopyChoice(original),
                )
                .unwrap();
            assert!(!entry.pending && entry.programs.is_empty());
            g.find_object_by_stable_id(stable).unwrap()
        } else {
            original
        };
        assert_eq!(
            g.current_name(id).as_deref(),
            Some(c.faces[0].card.name.as_str())
        );
        let key = g.object(id).unwrap().stable_id;
        let src = creature(&mut g, "Removal", 2, 2);
        ability(
            &mut g,
            src,
            Effect::move_to_zone(ChooseSpec::SpecificObject(id), Zone::Graveyard, false),
        );
        triggers(&mut g, id);
        resolve(&mut g);
        let now = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(now).unwrap().zone,
            if copy {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            }
        );
        if !copy {
            assert_eq!(
                g.current_name(now).as_deref(),
                Some(c.faces[1].card.name.as_str())
            );
        }
    }
}
fn cyber(g: &mut GameState, c: &Case) {
    let faces = super::subject(
        &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
    );
    for d in &faces {
        g.register_linked_face_definition(d);
    }
    let d = &faces[0];
    let x = g.create_object_from_definition(d, A, Zone::Battlefield);
    let control = creature(g, "Control", 3, 3);
    let source = g.create_object_from_definition(&c.def, A, Zone::Hand);
    for id in [x, control] {
        if c.scenario == "cyber" {
            spell(g, &c.def, A, vec![Target::Object(id)]);
        } else {
            ability(
                g,
                source,
                Effect::new(TurnFaceDownEffect::new(ChooseSpec::SpecificObject(id))),
            );
        }
    }
    assert!(!g.is_face_down(x) && g.is_face_down(control));
    let y = g.create_object_from_definition(d, A, Zone::Exile);
    let key = g.object(y).unwrap().stable_id;
    ability(
        g,
        source,
        Effect::new(
            MoveToZoneEffect::new(ChooseSpec::SpecificObject(y), Zone::Battlefield, false)
                .face_down(),
        ),
    );
    let z = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&z) && g.is_face_down(z));
}
fn library(g: &mut GameState, c: &Case) {
    let card = CardDefinitionBuilder::new(CardId::new(), "Heavy historic")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .power_toughness(PowerToughness::fixed(5, 5))
        .mana_cost(ManaCost::from_generic(6))
        .with_ability(Ability::static_ability(StaticAbility::morph(
            TotalCost::mana(ManaCost::from_generic(2)),
        )))
        .build();
    let top = g.create_object_from_definition(&card, A, Zone::Library);
    let offered = |g: &GameState| {
        compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==top&&matches!(casting_method.origin_method(),CastingMethod::FaceDown|CastingMethod::FaceDownPlayFrom{..})))
    };
    pay(g, 3);
    assert!(!offered(g));
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    creature(g, "Sacrifice", 1, 1);
    if c.id == 33476 {
        let mut control = g.clone();
        pay(&mut control, 3);
        assert!(
            compute_legal_actions(&control, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==top)),
            "normal top-card permission"
        );
        let mut hand = game();
        pay(&mut hand, 3);
        let h = hand.create_object_from_definition(&card, A, Zone::Hand);
        assert!(compute_legal_actions(&hand,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==h&&matches!(casting_method.origin_method(),CastingMethod::FaceDown))),"morph from hand");
    }
    assert_eq!(offered(g), c.id != 14418);
    if c.id == 14418 {
        pay(g, 3);
        assert!(
            compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==top))
        );
        assert!(!offered(g));
    }
}
fn specific(g: &mut GameState, c: &Case, k: &str) {
    let d = if matches!(k, "hydra" | "split" | "moon" | "cavern") {
        c.def.clone()
    } else {
        sample()
    };
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    assert!(g.set_face_down(x));
    match k {
        "ambush" => {
            let [lower, upper] = [0, 1].map(|_| {
                let id = g.create_object_from_definition(&d, A, Zone::Library);
                g.object(id).unwrap().stable_id
            });
            spell(g, &c.def, A, vec![]);
            let ids = [upper, lower].map(|key| g.find_object_by_stable_id(key).unwrap());
            assert_eq!(&g.battlefield.as_slice()[1..], &ids);
            for id in ids {
                assert!(g.is_manifested(id) && g.is_face_down(id));
            }
        }
        "nameless" | "mirror" | "ixidron" => {
            let other = g.create_object_from_definition(&d, A, Zone::Battlefield);
            if k == "ixidron" {
                spell(g, &c.def, A, vec![]);
                for id in [x, other] {
                    assert!(
                        g.is_face_down(id)
                            && g.physical_card_viewable_by(id, A)
                            && !g.physical_card_viewable_by(id, B)
                    );
                }
            } else {
                g.set_face_down(other);
                if k == "mirror" {
                    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                    assert_eq!(g.current_power(x), Some(2));
                    assert_eq!(g.current_power(other), Some(2));
                } else {
                    g.create_object_from_definition(&d, A, Zone::Library);
                    spell(g, &c.def, A, vec![Target::Object(x)]);
                    assert!(!g.battlefield.contains(&x) && g.battlefield.contains(&other));
                    assert_eq!(g.players[0].library.len(), 1);
                }
            }
        }
        "moon" | "cavern" | "detain" => {
            pay(g, 2);
            assert!(can_perform(&morph(x), g, A, &mut First).is_ok());
            if k == "moon" {
                g.create_object_from_definition(
                    &named("blood-moon", "Blood Moon"),
                    B,
                    Zone::Battlefield,
                );
                assert!(can_perform(&morph(x), g, A, &mut First).is_err());
            } else if k == "detain" {
                spell(g, &c.def, B, vec![Target::Object(x)]);
                g.turn.priority_player = Some(A);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&id| g.object(id).unwrap().attached_to
                            == Some(AttachmentTarget::Object(x)))
                );
                perform(morph(x), g, A, &mut First).unwrap();
                assert!(!g.is_face_down(x));
            } else {
                let aura = CardDefinitionBuilder::new(CardId::new(), "Aura")
                    .card_types(vec![CardType::Enchantment])
                    .subtypes(vec![Subtype::Aura])
                    .enchants(ObjectFilter::creature())
                    .build();
                let gear = CardDefinitionBuilder::new(CardId::new(), "Gear")
                    .card_types(vec![CardType::Artifact])
                    .subtypes(vec![Subtype::Equipment])
                    .build();
                let [a, b] = [aura, gear].map(|d| {
                    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
                    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
                    id
                });
                let key = g.object(a).unwrap().stable_id;
                g.add_counters(x, CounterType::Charge, 2).unwrap();
                perform(morph(x), g, A, &mut First).unwrap();
                apply_state_based_actions(g).unwrap();
                assert!(
                    g.players[0]
                        .graveyard
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
                assert!(g.battlefield.contains(&b) && g.object(b).unwrap().attached_to.is_none());
                assert_eq!(g.counter_count(x, CounterType::Charge), 2);
            }
        }
        "watchdog" => {
            let top = g.create_object_from_definition(&d, A, Zone::Library);
            let key = g.object(top).unwrap().stable_id;
            ability(
                g,
                x,
                Effect::manifest_top_card_of_library(PlayerFilter::You),
            );
            let y = g.find_object_by_stable_id(key).unwrap();
            pay(g, 4);
            g.turn.priority_player = Some(A);
            let checks = [
                morph(x),
                SpecialAction::TurnFaceUp {
                    permanent_id: y,
                    method: Method::PrintedManaCost,
                },
            ];
            for a in &checks {
                assert!(can_perform(a, g, A, &mut First).is_ok());
            }
            g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            for a in &checks {
                assert!(
                    can_perform(a, g, A, &mut First).is_ok(),
                    "opponent's Watchdog on our turn"
                );
            }
            g.turn.active_player = B;
            for a in &checks {
                assert!(can_perform(a, g, A, &mut First).is_err());
            }
        }
        "break" | "hydra" | "ixidor" => {
            if k == "ixidor" {
                let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
                let effects = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| {
                        if let AbilityKind::Activated(a) = &a.kind {
                            Some(a.effects.flattened_default_effects())
                        } else {
                            None
                        }
                    })
                    .unwrap();
                g.push_to_stack(
                    StackEntry::ability(src, B, effects.to_vec())
                        .with_targets(vec![Target::Object(x)]),
                );
                resolve(g);
            } else {
                let open = if k == "break" {
                    c.def.clone()
                } else {
                    named("break-open", "Break Open")
                };
                spell(g, &open, B, vec![Target::Object(x)]);
            }
            assert!(!g.is_face_down(x));
            assert_eq!(g.players[0].mana_pool.total(), 0);
            if k == "hydra" {
                assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 5);
            }
        }
        "split" => {
            let spell = g.create_object_from_definition(
                &named("sudden-shock", "Sudden Shock"),
                B,
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(spell, B).with_targets(vec![Target::Player(A)]));
            let n = if c.id == 73621 { 2 } else { 1 };
            pay(g, n);
            g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, n);
            perform(morph(x), g, A, &mut First).unwrap();
            assert!(!g.is_face_down(x));
            triggers(g, x);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(spell)]);
        }
        "void" => {
            let hand = g.create_object_from_definition(&d, A, Zone::Hand);
            pay(g, 3);
            let mut combat = CombatState::default();
            let attacker = g.create_object_from_definition(&sample(), B, Zone::Battlefield);
            combat.attackers.push(ironsmith::AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(A),
            });
            let legal = |g: &GameState| {
                compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::FaceDown,..}if *spell_id==hand))
            };
            let blocks = |g: &GameState| {
                ironsmith::combat_state::declare_blockers(
                    g,
                    &mut combat.clone(),
                    vec![(x, attacker)],
                )
                .is_ok()
            };
            assert!(legal(g) && blocks(g));
            g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            assert!(!legal(g) && !blocks(g));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
    match c.scenario.as_str() {
        "awaken" | "timing" | "restless" => animate(&mut g, c),
        "legend" => legend(&mut g, c),
        "permission" | "front" => permission(&mut g, c),
        "identity" => identity(&mut g, c),
        "shared:process" => process(&mut g, c),
        "form" | "form-blink" | "form-gone" | "form-empty" | "shared:blink" => form(c),
        "shared:cyber" | "cyber" => cyber(&mut g, c),
        "phoenix" | "yedora" => grave(&mut g, c),
        "library" => library(&mut g, c),
        "hidden-count" => hidden_count(c),
        "copy-dies" => copy_dies(c),
        k => specific(&mut g, c, k),
    }
}

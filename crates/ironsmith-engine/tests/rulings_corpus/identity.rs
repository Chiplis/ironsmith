//! Cases about which information a card supplies or exposes in each zone.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ColorSet, DecisionMaker, Effect, EffectContext, EffectExecutor,
    LegalAction, ManaCost, ManaSymbol, ObjectFilter, StackEntry, StaticAbility, Subtype, Supertype,
    Target, TriggerEvent, TriggerQueue, UnifiedObjectSnapshot, Until,
    card::LinkedFaceLayout,
    check_triggers, compute_legal_actions,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TextInputContext,
    },
    effects::{CascadeEffect, MeldEffect},
    events::SpellCastEvent,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    special_actions::{SpecialAction, TurnFaceUpMethod as Method, can_perform, perform},
};
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn body(name: &str, ty: CardType, n: u32) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(n));
    if ty == CardType::Creature {
        b = b.power_toughness(PowerToughness::fixed(2, 5));
    }
    b.build()
}
fn mv(g: &GameState, id: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_id(g, id)
        .unwrap()
        .mana_value()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
    resolve(g);
}
fn program(g: &GameState, id: ObjectId, trigger: bool) -> StackEntry {
    let effects = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some(t.effects.clone()),
            AbilityKind::Activated(a) if !trigger => Some(a.effects.clone()),
            _ => None,
        })
        .unwrap();
    StackEntry::ability(id, A, effects)
}
fn queue(g: &mut GameState, src: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|t| t.source == src);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn offered(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==id&&matches!(casting_method.origin_method(),CastingMethod::FaceDown|CastingMethod::FaceDownPlayFrom{..})))
}
fn morph(c: &Case, key: &str) {
    let mut g = game();
    let d = if matches!(key, "morph" | "rattle") {
        c.def.clone()
    } else {
        named("rattleclaw-mystic", "Rattleclaw Mystic")
    };
    let src = if matches!(key, "low" | "forge" | "aether") {
        Some(g.create_object_from_definition(&c.def, A, Zone::Battlefield))
    } else {
        None
    };
    let mut id = g.create_object_from_definition(
        &d,
        A,
        if matches!(key, "forge" | "plans") {
            Zone::Library
        } else {
            Zone::Hand
        },
    );
    let stable = g.object(id).unwrap().stable_id;
    if key == "plans" {
        // A real entry supplies the linked exile ability's exact source.
        let from = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let plans = g.move_object_by_effect(from, Zone::Battlefield).unwrap();
        queue(&mut g, plans);
        resolve(&mut g);
        id = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
        assert!(g.is_face_down(id));
    }
    if key == "aether" {
        let x = src.unwrap();
        let e = program(&g, x, false);
        g.push_to_stack(e);
        resolve(&mut g);
        assert!(g.is_face_down(x));
        fund(&mut g, "3gg");
        g.turn.priority_player = Some(A);
        for method in [Method::TurnFaceUpAbility, Method::PrintedManaCost] {
            assert!(
                can_perform(
                    &SpecialAction::TurnFaceUp {
                        permanent_id: x,
                        method
                    },
                    &g,
                    A,
                    &mut First
                )
                .is_err()
            );
        }
        return;
    }
    fund(&mut g, "2");
    assert!(offered(&g, id).is_none());
    fund(&mut g, "1");
    let a = offered(&g, id).expect("face-down cast");
    act(&mut g, A, a, &mut First).unwrap();
    let cast = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.is_face_down(cast));
    assert_eq!(mv(&g, cast), 0);
    assert_eq!(g.players[0].mana_pool.total(), 0);
    if key == "low" {
        assert_eq!(g.stack.last().unwrap().object_id, src.unwrap());
        resolve(&mut g);
        if c.name == "Chalice of the Void" {
            assert!(
                g.players[0]
                    .graveyard
                    .contains(&g.find_object_by_stable_id(stable).unwrap())
            );
        } else {
            assert_eq!(g.players[0].life, 18);
        }
        return;
    }
    resolve(&mut g);
    let x = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&x) && g.is_face_down(x));
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(2), Some(2))
    );
    let n = g.current_name(x).unwrap();
    assert!(n.is_empty() || n == ironsmith::object::FACE_DOWN_DISPLAY_NAME);
    assert_eq!(g.current_card_types(x).unwrap(), vec![CardType::Creature]);
    assert!(g.current_subtypes(x).unwrap().is_empty() && g.current_colors(x).unwrap().is_empty());
    assert!(g.object(x).unwrap().mana_cost.is_none() && g.current_abilities(x).unwrap().is_empty());
    assert_eq!(mv(&g, x), 0);
    if matches!(key, "dance" | "rattle") {
        fund(&mut g, "2");
        g.turn.priority_player = Some(A);
        let up = SpecialAction::TurnFaceUp {
            permanent_id: x,
            method: Method::TurnFaceUpAbility,
        };
        assert!(can_perform(&up, &g, A, &mut First).is_ok());
        if key == "dance" {
            spell(&mut g, &c.def, vec![Target::Object(x)]);
            g.turn.priority_player = Some(A);
            assert_eq!(g.current_power(x), Some(4));
            assert!(can_perform(&up, &g, A, &mut First).is_err());
        } else {
            perform(up, &mut g, A, &mut First).unwrap();
            assert!(g.stack.is_empty());
            queue(&mut g, x);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            resolve(&mut g);
            let pool = &g.players[0].mana_pool;
            assert_eq!((pool.green, pool.blue, pool.red), (1, 1, 1));
        }
    } else {
        let src = creature(&mut g, "Continuous effect", 2, 3);
        for m in [
            Modification::SetColors(ColorSet::RED),
            Modification::AddAbility(StaticAbility::flying()),
        ] {
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
            );
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_colors(x), Some(ColorSet::RED));
        assert!(g.object_has_ability(x, &StaticAbility::flying()));
        assert!(g.is_face_down(x));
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
fn emerge(c: &Case, gen_cost: u32, pips: &str) {
    // Keep only the intended sacrifice eligible and compare a genuine back
    // face with a single-faced card that copied its visible characteristics.
    for meld in [false, true] {
        let mut g = game();
        let (material, value) = if meld {
            let a = named("mishra-claimed-by-gix", "Mishra, Claimed by Gix");
            let b = named("phyrexian-dragon-engine", "Phyrexian Dragon Engine");
            let result = named("mishra-lost-to-phyrexia", "Mishra, Lost to Phyrexia");
            for d in [&a, &b, &result] {
                g.register_linked_face_definition(d);
            }
            let src = g.create_object_from_definition(&a, A, Zone::Battlefield);
            g.create_object_from_definition(&b, A, Zone::Battlefield);
            let x = MeldEffect::new(result.card.name.as_str())
                .execute(&mut g, &mut EffectContext::new_default(src, A))
                .unwrap()
                .first_output_object()
                .unwrap();
            // Start after meld has resolved and its unrelated ETB events have
            // left the queue. See identity_findings.md for a separate panic
            // when the engine drains the two-to-one meld event.
            let _ = g.take_pending_trigger_events();
            (x, 7)
        } else {
            let faces = super::subject(
                &json!({"route":"arcee-sharpshooter-arcee-acrobatic-coupe","faces":["Arcee, Sharpshooter","Arcee, Acrobatic Coupe"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            let x = g.create_object_from_definition(&faces[0], A, Zone::Battlefield);
            assert!(g.transform_permanent(x).unwrap());
            assert!(g.current_has_card_type(x, CardType::Artifact) && g.current_is_creature(x));
            (x, 3)
        };
        for copy in [false, true] {
            let mut g = g.clone();
            let id = if copy {
                let hand = g.create_object_from_definition(
                    &named("sculpting-steel", "Sculpting Steel"),
                    A,
                    Zone::Hand,
                );
                let key = g.object(hand).unwrap().stable_id;
                let entry = g
                    .move_object_with_etb_processing_with_dm(
                        hand,
                        Zone::Battlefield,
                        &mut CopyChoice(material),
                    )
                    .unwrap();
                assert!(!entry.pending && entry.programs.is_empty());
                let x = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.current_name(x), g.current_name(material));
                let _ = g.move_object_by_effect(material, Zone::Exile);
                assert!(!g.battlefield.contains(&material));
                x
            } else {
                material
            };
            let expected = if copy { 0 } else { value };
            assert_eq!(mv(&g, id), expected);
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let index = c
                .def
                .alternative_casts
                .iter()
                .position(|m| m.sacrifice_reduces_generic_by_mana_value())
                .unwrap();
            let action = LegalAction::CastSpell {
                spell_id: s,
                from_zone: Zone::Hand,
                casting_method: CastingMethod::Alternative(index),
            };
            let cost = format!(
                "{}{}",
                gen_cost.saturating_sub(expected),
                pips.replace('c', "1")
            );
            fund(&mut g, &cost);
            g.turn.priority_player = Some(A);
            assert!(compute_legal_actions(&g, A).unwrap().contains(&action));
            act(&mut g, A, action, &mut First).unwrap();
            assert!(!g.battlefield.contains(&id));
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
    }
}
fn names(c: &Case, key: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let check = |g: &GameState, n: &str| {
        ironsmith::cards::is_oracle_card_name(n)
            && TextInputContext::new(A, Some(src), "Choose a card name")
                .require_known_value(true)
                .allows_card_name(g, n)
    };
    if key == "split-name" {
        assert!(!check(&g, &c.name));
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        for d in &c.faces {
            assert!(check(&g, &d.card.name));
            assert!(g.object(id).unwrap().has_name(&d.card.name));
        }
    } else if key == "meld-name" {
        let groups = [
            (
                [
                    "Titania, Voice of Gaea",
                    "Argoth, Sanctum of Nature",
                    "Titania, Gaea Incarnate",
                ],
                "titania-gaea-incarnate",
            ),
            (
                [
                    "Mishra, Claimed by Gix",
                    "Phyrexian Dragon Engine",
                    "Mishra, Lost to Phyrexia",
                ],
                "mishra-lost-to-phyrexia",
            ),
            (
                [
                    "Urza, Lord Protector",
                    "The Mightstone and Weakstone",
                    "Urza, Planeswalker",
                ],
                "urza-planeswalker",
            ),
            (
                [
                    "Fang, Fearless l'Cie",
                    "Vanille, Cheerful l'Cie",
                    "Ragnarok, Divine Deliverance",
                ],
                "ragnarok-divine-deliverance",
            ),
        ];
        let (names, route) = groups
            .into_iter()
            .find(|(names, _)| names.contains(&c.name.as_str()))
            .unwrap();
        let d = if c.name == names[2] {
            c.def.clone()
        } else {
            named(route, names[2])
        };
        g.register_linked_face_definition(&d);
        for who in [A, B] {
            let input = TextInputContext::new(who, Some(src), "Choose a card name")
                .require_known_value(true);
            assert!(
                input.allows_card_name(&g, names[2])
                    && ironsmith::cards::is_oracle_card_name(names[2])
            );
            let known = g
                .linked_face_definition_by_name_or_id(Some(names[2]), None)
                .unwrap();
            assert_eq!(known.card.card_types, d.card.card_types);
            assert!(!input.allows_card_name(&g, &format!("{} // {}", names[0], names[1])));
        }
    } else {
        let d = named("forest", "Forest");
        g.create_token_object_from_definition(&d, A, Zone::Battlefield);
        let token = body("Zombie Token", CardType::Creature, 0);
        g.create_token_object_from_definition(&token, A, Zone::Battlefield);
        assert!(check(&g, "Forest"));
        assert!(!check(&g, "Zombie Token"));
        if c.name == "Petrified Hamlet" {
            let mut context = TextInputContext::new(A, Some(src), "Name a land");
            context.name_filter = Some(Box::new((
                ObjectFilter::default().with_type(CardType::Land),
                ironsmith::filter::FilterContext::new(A),
            )));
            assert!(context.allows_card_name(&g, "Forest"));
            assert!(!context.allows_card_name(&g, "Grizzly Bears"));
        } else {
            assert!(check(&g, "Grizzly Bears"));
        }
    }
}
fn vivid(c: &Case) {
    for full in [false, true] {
        let mut g = game();
        let land = named("forest", "Forest");
        let l = g.create_object_from_definition(&land, A, Zone::Battlefield);
        assert!(g.current_colors(l).unwrap().is_empty());
        let target = creature(&mut g, "Colorless", 2, 6);
        let their = g.create_object_from_definition(
            &body("Opponent", CardType::Creature, 1),
            B,
            Zone::Battlefield,
        );
        if full {
            let d = CardDefinitionBuilder::new(CardId::new(), "Spectrum")
                .card_types(vec![CardType::Enchantment])
                .mana_cost(ManaCost::from_symbols(vec![
                    ManaSymbol::White,
                    ManaSymbol::Blue,
                    ManaSymbol::Black,
                    ManaSymbol::Red,
                    ManaSymbol::Green,
                ]))
                .build();
            g.create_object_from_definition(&d, A, Zone::Battlefield);
        }
        for _ in 0..7 {
            g.create_object_from_definition(&land, A, Zone::Library);
        }
        if c.name == "Rime Chill" || c.name == "Wildvine Pummeler" {
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let colored = if c.name == "Rime Chill" { "u" } else { "g" };
            fund(&mut g, colored);
            if !full {
                fund(&mut g, "5");
            }
            let legal = |g: &GameState| {
                compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
            };
            // The Forest is present only for the color count, not payment.
            g.tap(l);
            assert!(!legal(&g));
            fund(&mut g, "1");
            assert!(legal(&g));
            continue;
        }
        let id = if c.name == "Explosive Prodigy" {
            let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.move_object_by_effect(hand, Zone::Battlefield).unwrap()
        } else {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        };
        let n = if full {
            5
        } else if matches!(
            c.name.as_str(),
            "Sanar, Innovative First-Year" | "Glister Bairn"
        ) {
            2
        } else {
            1
        };
        let count = ironsmith::effects::resolve_value(
            &g,
            &ironsmith::Value::ColorsAmong(
                ObjectFilter::default()
                    .you_control()
                    .in_zone(Zone::Battlefield),
            ),
            &EffectContext::new_default(id, A),
        )
        .unwrap();
        assert_eq!(count, n);
        if c.name == "Squawkroaster" {
            assert_eq!(g.current_power(id), Some(n));
            continue;
        }
        if c.name == "Explosive Prodigy" {
            queue(&mut g, id);
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(their)]);
            resolve(&mut g);
            assert_eq!(g.damage_on(their), n as u32);
            continue;
        }
        let mut e = program(&g, id, c.name != "Bloom Tender");
        if matches!(c.name.as_str(), "Glister Bairn" | "Prismabasher") {
            e = e.with_targets(vec![Target::Object(target)]);
        }
        if matches!(
            c.name.as_str(),
            "Sanar, Innovative First-Year" | "Aurora Awakener"
        ) {
            // Distinct physical cards matching each possible color permit
            // one exile per color. Reveal telemetry is not the result zone.
            let d = CardDefinitionBuilder::new(CardId::new(), "Prismatic witness")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 2))
                .mana_cost(ManaCost::from_symbols(vec![
                    ManaSymbol::White,
                    ManaSymbol::Blue,
                    ManaSymbol::Black,
                    ManaSymbol::Red,
                    ManaSymbol::Green,
                ]))
                .build();
            for _ in 0..7 {
                g.create_object_from_definition(&d, A, Zone::Library);
            }
        }
        g.push_to_stack(e);
        resolve(&mut g);
        match c.name.as_str() {
            "Bloom Tender" => assert_eq!(g.players[0].mana_pool.total(), n as u32),
            "Glister Bairn" | "Prismabasher" => assert_eq!(g.current_power(target), Some(2 + n)),
            "Kithkeeper" => assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Kithkin) && x != id)
                    .count(),
                n as usize
            ),
            "Luminollusk" | "Shimmercreep" => assert_eq!(g.players[0].life, 20 + n),
            "Shinestriker" | "Prismatic Undercurrents" => {
                assert_eq!(g.players[0].hand.len(), n as usize)
            }
            "Sanar, Innovative First-Year" | "Aurora Awakener" => {
                let zone = if c.name == "Aurora Awakener" {
                    Zone::Battlefield
                } else {
                    Zone::Exile
                };
                let result = g
                    .objects_in_zone(zone)
                    .into_iter()
                    .filter(|&x| g.object(x).unwrap().name == "Prismatic witness")
                    .count();
                assert_eq!(result, n as usize);
                assert_eq!(g.player(A).unwrap().library.len(), 14 - n as usize);
            }
            _ => unreachable!(),
        }
    }
}
fn paint(c: &Case, key: &str) {
    for red in [false, true] {
        let mut g = game();
        let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 5));
        if red {
            b = b.mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]));
        }
        let d = b.build();
        let [x, y] = [0, 1].map(|_| g.create_object_from_definition(&d, A, Zone::Battlefield));
        let z = creature(&mut g, "Always colorless", 2, 5);
        g.create_object_from_definition(&d, A, Zone::Library);
        let name = c.name.as_str();
        if key == "paint" {
            if name == "Prismwake Merrow" {
                let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                let e = program(&g, id, true).with_targets(vec![Target::Object(x)]);
                g.push_to_stack(e);
                resolve(&mut g);
                assert!(!g.current_colors(x).unwrap().is_empty());
            } else {
                spell(&mut g, &c.def, vec![Target::Object(x)]);
                assert_eq!(g.current_colors(x), Some(c.def.card.colors()));
                assert_eq!(g.players[0].hand.len(), 1);
            }
            assert!(g.current_colors(z).unwrap().is_empty());
        } else {
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(id, A)
                    .with_x(2)
                    .with_targets(vec![Target::Object(x)]),
            );
            resolve(&mut g);
            let affected = |i| match name {
                "Bathe in Light" => g
                    .current_abilities(i)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(&a.kind,AbilityKind::Static(s) if s.has_protection())),
                "Incite Hysteria" => !g.can_block(i),
                _ => g.damage_on(i) == 2,
            };
            assert!(affected(x));
            assert_eq!(affected(y), red);
            assert!(!affected(z));
        }
    }
}
fn flashback(c: &Case) {
    let faces = super::subject(&json!({"route":"alive-well","faces":["Alive","Well"]}));
    for (right, cost) in [(false, "3g"), (true, "w")] {
        let mut g = game();
        for d in &faces {
            g.register_linked_face_definition(d);
        }
        let id = g.create_object_from_definition(&faces[0], A, Zone::Graveyard);
        let key = g.object(id).unwrap().stable_id;
        assert_eq!(mv(&g, id), 5);
        fund(&mut g, cost);
        let action = |g: &GameState| {
            compute_legal_actions(g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
        };
        assert!(action(&g).is_none());
        if c.name == "Past in Flames" {
            spell(&mut g, &c.def, vec![]);
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if matches!(
                c.name.as_str(),
                "Backdraft Hellkite" | "Snapcaster Mage" | "Dralnu, Lich Lord"
            ) {
                let mut entry = program(&g, src, c.name != "Dralnu, Lich Lord");
                if c.name != "Backdraft Hellkite" {
                    entry.targets = vec![Target::Object(id)];
                }
                g.push_to_stack(entry);
                resolve(&mut g);
            }
        }
        g.turn.priority_player = Some(A);
        let a = action(&g).expect("affordable flashback half");
        act(&mut g, A, a, &mut First).unwrap();
        let x = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(x).unwrap().zone, Zone::Stack);
        assert_eq!(
            g.current_name(x).as_deref(),
            Some(faces[usize::from(right)].card.name.as_str())
        );
        assert_eq!(mv(&g, x), if right { 1 } else { 4 });
        assert_eq!(g.players[0].mana_pool.total(), 0);
    }
}
struct Fuse(Vec<Vec<String>>);
impl DecisionMaker for Fuse {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.0.push(
            c.options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.to_string())
                .collect(),
        );
        if let Some(o) = c.options.iter().find(|o| {
            let label = o.description.to_lowercase();
            o.legal && (label.contains(" // ") || label.contains("fuse") || label.contains("both"))
        }) {
            vec![o.index]
        } else {
            c.options
                .iter()
                .filter(|o| o.legal)
                .take(c.min)
                .map(|o| o.index)
                .collect()
        }
    }
}
fn expertise(c: &Case) {
    let mut g = game();
    let make = |n| {
        CardDefinitionBuilder::new(CardId::new(), n)
            .card_types(vec![CardType::Sorcery])
            .mana_cost(ManaCost::from_generic(1))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .has_fuse()
            .build()
    };
    let (mut a, mut b) = (make("Northward"), make("Southward"));
    a.card.other_face = Some(b.card.id);
    b.card.other_face = Some(a.card.id);
    a.card.other_face_name = Some(b.card.name.clone());
    b.card.other_face_name = Some(a.card.name.clone());
    for d in [&mut a, &mut b] {
        d.card.linked_face_layout = LinkedFaceLayout::Split;
        g.register_linked_face_definition(d);
    }
    let card = g.create_object_from_definition(&a, A, Zone::Hand);
    let stable = g.object(card).unwrap().stable_id;
    assert_eq!(mv(&g, card), 2);
    let mut normal = g.clone();
    fund(&mut normal, "2");
    assert!(compute_legal_actions(&normal,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==card&&matches!(casting_method.origin_method(),CastingMethod::Fuse))),"ordinary fuse control");
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(id, A);
    if c.name == "Kari Zev's Expertise" {
        e.targets = vec![Target::Object(creature(&mut g, "Target", 2, 3))];
    }
    g.push_to_stack(e);
    let mut chooser = Fuse(Vec::new());
    resolve_stack_entry_with(&mut g, &mut chooser)
        .unwrap()
        .expect_complete();
    let cast = g.stack.last().expect("free cast");
    assert_eq!(g.object(cast.object_id).unwrap().stable_id, stable);
    assert!(
        matches!(cast.casting_method.origin_method(), CastingMethod::Fuse),
        "expected a fused spell, got {:?} after legal options {:?}",
        cast.casting_method,
        chooser.0
    );
    assert_eq!(mv(&g, cast.object_id), 2);
}
fn counter(c: &Case) {
    let faces = super::subject(&json!({"route":"alive-well","faces":["Alive","Well"]}));
    for split in [true, false] {
        let mut g = game();
        for d in &faces {
            g.register_linked_face_definition(d);
        }
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let card = g.create_object_from_definition(&faces[0], A, Zone::Library);
        assert_eq!(mv(&g, card), 5);
        let ordinary = body("Match", CardType::Sorcery, 5);
        let s = g.create_object_from_definition(
            if split { &faces[0] } else { &ordinary },
            B,
            Zone::Stack,
        );
        g.push_to_stack(StackEntry::new(s, B));
        assert_eq!(mv(&g, s), if split { 4 } else { 5 });
        let e = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(s, B, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &e) {
            if t.source == src {
                q.add(t);
            }
        }
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g);
        assert_eq!(g.stack.iter().any(|e| e.object_id == s), split);
    }
}
fn visible(g: &GameState) {
    assert!(!g.exile.is_empty());
    for &id in g.exile.iter() {
        assert!(!g.is_face_down(id));
        assert!(g.physical_card_viewable_by(id, A) && g.physical_card_viewable_by(id, B));
    }
}
struct Observe(bool);
impl DecisionMaker for Observe {
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        if !g.exile.is_empty() {
            visible(g);
            self.0 = true;
            false
        } else {
            c.can_accept
        }
    }
}
fn reveal(c: &Case, key: &str) {
    let mut g = game();
    let name = c.name.as_str();
    let hit = CardDefinitionBuilder::new(CardId::new(), "Hit")
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(1))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build();
    let mut dm = Observe(false);
    if key == "exile" {
        let p = if matches!(
            name,
            "Commune with Lava" | "Chaos Channeler" | "Skyship Weatherlight"
        ) {
            A
        } else {
            B
        };
        let z = match name {
            "Elder Brain" => Zone::Hand,
            "Hedonist's Trove" => Zone::Graveyard,
            _ => Zone::Library,
        };
        for _ in 0..4 {
            g.create_object_from_definition(&body("Card", CardType::Artifact, 2), p, z);
        }
        if name == "Nightmare Incursion" {
            g.create_object_from_definition(&named("swamp", "Swamp"), A, Zone::Battlefield);
        }
        if name == "Chaos Channeler" {
            g.force_next_die_roll(5);
        }
        let spell = c.def.spell_effect.is_some();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        if matches!(name, "Chaos Channeler" | "Elder Brain") {
            g.remove_summoning_sickness(src);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(ironsmith::Step::DeclareAttackers);
            g.mark_combat_phase_started();
            g.refresh_continuous_state().unwrap();
            let mut q = TriggerQueue::new();
            let mut combat = ironsmith::CombatState::default();
            ironsmith::apply_attacker_declarations(
                &mut g,
                &mut combat,
                &mut q,
                &[ironsmith::AttackerDeclaration {
                    creature: src,
                    target: ironsmith::AttackTarget::Player(B),
                }],
            )
            .unwrap();
            g.combat = Some(combat);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g);
            visible(&g);
            return;
        }
        let mut e = if spell {
            StackEntry::new(src, A).with_x(2)
        } else {
            program(&g, src, true)
        };
        if p == B {
            e.targets = vec![Target::Player(B)];
        }
        g.push_to_stack(e);
        resolve(&mut g);
        visible(&g);
        return;
    }
    if key == "pseudo" {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        if name == "Codie, Vociferous Codex" {
            let e = program(&g, src, false);
            g.push_to_stack(e);
            resolve(&mut g);
        }
        let ty = if name == "Codie, Vociferous Codex" {
            CardType::Sorcery
        } else {
            CardType::Artifact
        };
        let make = |n| {
            CardDefinitionBuilder::new(CardId::new(), "Legend")
                .card_types(vec![ty])
                .supertypes(vec![Supertype::Legendary])
                .mana_cost(ManaCost::from_generic(n))
                .build()
        };
        g.create_object_from_definition(&make(1), A, Zone::Library);
        let s = g.create_object_from_definition(&make(4), A, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, A));
        let event = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(s, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in check_triggers(&g, &event) {
            q.add(t);
        }
        q.entries
            .extend(ironsmith::triggers::check_delayed_triggers(&mut g, &event));
        assert!(!q.entries.is_empty());
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        if name == "Codie, Vociferous Codex" {
            visible(&g);
        } else {
            assert!(dm.0);
        }
        return;
    }
    g.create_object_from_definition(&hit, A, Zone::Library);
    if name != "Zoyowa's Justice" {
        g.create_object_from_definition(&body("Land", CardType::Land, 0), A, Zone::Library);
    }
    if key == "discover" {
        let targets = match name {
            "Hurl into History" => {
                let s = g.create_object_from_definition(
                    &body("Target", CardType::Artifact, 3),
                    B,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(s, B));
                vec![Target::Object(s)]
            }
            "Contest of Claws" => vec![
                Target::Object(creature(&mut g, "Source", 5, 4)),
                Target::Object(creature(&mut g, "Victim", 1, 2)),
            ],
            _ => vec![Target::Object(g.create_object_from_definition(
                &body("Target", CardType::Artifact, 2),
                A,
                Zone::Battlefield,
            ))],
        };
        let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut entry = StackEntry::new(s, A).with_targets(targets);
        if name == "Contest of Claws" {
            let requirements =
                ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                );
            entry.target_assignments =
                ironsmith::game_loop::build_target_assignments(&requirements, &entry.targets, 0)
                    .unwrap();
        }
        g.push_to_stack(entry);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
    } else {
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let effect = if key == "shared:cascade" {
            Effect::new(CascadeEffect::new())
        } else {
            Effect::discover(3)
        };
        ironsmith::execute_effect(&mut g, &effect, &mut EffectContext::new(src, A, &mut dm))
            .unwrap();
    }
    assert!(dm.0, "must inspect exile before cleanup");
}
pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.split(':');
    match parts.next().unwrap() {
        k @ ("morph" | "rattle" | "plans" | "aether" | "low" | "dance" | "forge") => morph(c, k),
        "emerge" => emerge(
            c,
            parts.next().unwrap().parse().unwrap(),
            parts.next().unwrap(),
        ),
        k @ ("meld-name" | "split-name" | "name") => names(c, k),
        "vivid" => vivid(c),
        k @ ("paint" | "radiance") => paint(c, k),
        "flashback" => flashback(c),
        "expertise" => expertise(c),
        "counter" => counter(c),
        _ => reveal(c, &c.scenario),
    }
}

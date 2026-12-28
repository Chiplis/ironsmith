//! Copy offers, cast timing, inherited choices and copy resolution.
//! Shared probes start at the copy instruction itself.
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost,
    ManaSymbol, StackEntry, Target, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effect::EffectId,
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    game_state::TargetAssignment,
    rules::state_based::apply_state_based_actions_with,
};
fn load(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(",", "").replace([' ', '\''],"-"),"faces":[name]})).remove(0)
}
fn witness(symbol: ManaSymbol) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Catalyst")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_symbols(vec![symbol]))
        .with_spell_effect(vec![Effect::gain_life(2)])
        .build()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn copy(g: &mut GameState, src: ObjectId, id: ObjectId) {
    let n = g.stack.len();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1)],
    ));
    resolve(g);
    assert_eq!(g.stack.len(), n + 1);
    assert_ne!(g.stack[n].target_id(), id);
}
#[derive(Default)]
struct Choice {
    accept: bool,
    answers: Vec<PlayerId>,
    replacements: Vec<Target>,
}
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, x: &BooleanContext) -> bool {
        self.answers.push(x.player);
        self.accept
    }
    fn decide_targets(&mut self, g: &GameState, x: &TargetsContext) -> Vec<Target> {
        if !self.replacements.is_empty() {
            let next = self.replacements.remove(0);
            assert!(x.requirements[0].legal_targets.contains(&next));
            vec![next]
        } else {
            First.decide_targets(g, x)
        }
    }
    fn decide_objects(&mut self, g: &GameState, x: &SelectObjectsContext) -> Vec<ObjectId> {
        if x.min == 0 {
            return x
                .candidates
                .iter()
                .filter(|o| o.legal)
                .take(x.max.unwrap_or(4).min(4))
                .map(|o| o.id)
                .collect();
        }
        First.decide_objects(g, x)
    }
}
fn ability(d: &CardDefinition, id: ObjectId, active: bool) -> StackEntry {
    let (i, p) = d
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if active => Some((i, a.effects.clone())),
            AbilityKind::Triggered(t) if !active => Some((i, t.effects.clone())),
            _ => None,
        })
        .expect("printed ability");
    StackEntry::ability(id, A, p).with_ability_index(i)
}
fn cast(c: &Case, key: &str) {
    let watch = matches!(key, "staff" | "paradox");
    let proxy;
    let d = if key == "shared:cast" || watch {
        proxy = load("Shiko, Paragon of the Way");
        &proxy
    } else {
        &c.def
    };
    for yes in [false, true] {
        let mut g = game();
        let observer = watch.then(|| g.create_object_from_definition(&c.def, A, Zone::Battlefield));
        let fuel = witness(match c.name.as_str() {
            "Staff of the Mind Magus" => ManaSymbol::Blue,
            "Staff of the Flame Magus" => ManaSymbol::Red,
            "Staff of the Wild Magus" => ManaSymbol::Green,
            "Staff of the Sun Magus" => ManaSymbol::White,
            _ => ManaSymbol::Black,
        });
        let name = d.card.name.as_str();
        let spell = d.card.is_instant() || d.card.is_sorcery();
        let src = g.create_object_from_definition(
            d,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let mut e = if spell {
            StackEntry::new(src, A)
        } else {
            ability(d, src, name == "Isochron Scepter")
        };
        let original = match name {
            "Isochron Scepter" => {
                let card = g.create_object_from_definition(&fuel, A, Zone::Exile);
                g.add_exiled_with_source_link(src, card);
                card
            }
            "Reversal of Fortune" => {
                e.targets.push(Target::Player(B));
                g.create_object_from_definition(&fuel, B, Zone::Hand)
            }
            _ => {
                let hand = g.create_object_from_definition(&fuel, A, Zone::Hand);
                let id = g.move_object_by_effect(hand, Zone::Graveyard).unwrap();
                e.targets.push(Target::Object(id));
                id
            }
        };
        let stable = g.object(original).unwrap().stable_id;
        if name == "Kaervek, the Punisher" {
            g.player_mut(A).unwrap().mana_pool.black = 1;
        }
        g.push_to_stack(e);
        let mut dm = Choice {
            accept: yes,
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        let original = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(
            g.object(original).unwrap().zone,
            if name == "Reversal of Fortune" {
                Zone::Hand
            } else {
                Zone::Exile
            }
        );
        assert_eq!(
            g.stack.len(),
            usize::from(yes),
            "copy must be cast during resolution"
        );
        if yes {
            let copied = g.stack[0].object_id;
            assert_ne!(original, copied);
            assert_eq!(g.object(copied).unwrap().name, "Catalyst");
            if let Some(o) = observer {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(q.entries.iter().filter(|t| t.source == o).count(), 1);
                copy(&mut g, o, copied);
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(
                    !q.entries.iter().any(|t| t.source == o),
                    "copying is not casting"
                );
                resolve(&mut g);
            }
            let before = g.player(A).unwrap().life;
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, before + 2);
        }
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert!(g.stack.is_empty());
        for zone in [Zone::Exile, Zone::Hand, Zone::Graveyard] {
            for id in g.objects_in_zone(zone) {
                if g.object(id).unwrap().name == "Catalyst" {
                    assert_eq!(id, original);
                }
            }
        }
        assert!(
            !compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==original))
        );
    }
}
fn demonstrate(c: &Case, key: &str) {
    let d = if key.starts_with("shared:") {
        load("Excavation Technique")
    } else {
        c.def.clone()
    };
    for accept in [false, true] {
        let mut g = game();
        let p = if d.card.name == "Transforming Flourish" {
            B
        } else {
            A
        };
        let zone = if d.card.name == "Healing Technique" {
            Zone::Graveyard
        } else {
            Zone::Battlefield
        };
        let donor = CardDefinitionBuilder::new(CardId::new(), "Relic")
            .card_types(vec![CardType::Artifact])
            .build();
        let original = g.create_object_from_definition(&donor, p, zone);
        let own = g.create_object_from_definition(&donor, p, zone);
        let theirs = g.create_object_from_definition(&donor, if p == A { B } else { A }, zone);
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        let targeted = !matches!(
            d.card.name.as_str(),
            "Creative Technique" | "Incarnation Technique"
        );
        let mut e = StackEntry::new(spell, A);
        if targeted {
            e.targets.push(Target::Object(original));
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                d.spell_effect.as_ref().unwrap(),
                A,
                Some(spell),
                None,
            );
            e.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
        }
        let old = e.targets.clone();
        g.push_to_stack(e);
        g.push_to_stack(ability(&d, spell, false));
        let mut dm = Choice {
            accept,
            replacements: if targeted {
                vec![Target::Object(own), Target::Object(theirs)]
            } else {
                vec![]
            },
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(g.stack[0].object_id, spell);
        assert_eq!(g.stack[0].targets, old);
        assert_eq!(g.stack.len(), if accept { 3 } else { 1 });
        assert_eq!(dm.answers.first(), Some(&A));
        if accept {
            assert_eq!(g.stack[1].controller, A);
            assert_eq!(g.stack[2].controller, B);
            if targeted {
                assert_eq!(g.stack[1].targets, [Target::Object(own)]);
                assert_eq!(g.stack[2].targets, [Target::Object(theirs)]);
            }
        } else {
            assert!(!dm.answers.contains(&B));
        }
    }
}
fn fill(g: &mut GameState) {
    let d = witness(ManaSymbol::Blue);
    for p in [A, B] {
        for _ in 0..10 {
            g.create_object_from_definition(&d, p, Zone::Library);
        }
    }
}
fn cost(loyal: bool) {
    let mut g = game();
    fill(&mut g);
    let d = load(if loyal {
        "Jace Beleren"
    } else {
        "Greater Good"
    });
    let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
    if loyal && g.counter_count(src, CounterType::Loyalty) == 0 {
        g.add_counters(src, CounterType::Loyalty, 3);
    }
    let before = g.counter_count(src, CounterType::Loyalty);
    let payment = (!loyal).then(|| creature(&mut g, "Payment", 4, 4));
    let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index}if *source==src&&*ability_index==0)).expect("activation");
    super::myriad::act(&mut g, A, a, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    if let Some(body) = payment {
        assert!(!g.battlefield.contains(&body));
    }
    let id = g.stack[0].target_id();
    copy(&mut g, src, id);
    for count in 1..=2 {
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().hand.len(), count);
        if loyal {
            assert_eq!(g.counter_count(src, CounterType::Loyalty), before + 2);
            assert_eq!(g.player(B).unwrap().hand.len(), count);
        } else {
            assert_eq!(g.player(A).unwrap().library.len(), 10 - 4 * count);
        }
    }
}
fn choices(modal: bool) {
    for accept in [true, false] {
        let mut g = game();
        let src = creature(&mut g, "Source", 1, 1);
        let effect = if modal {
            Effect::choose_one(vec![
                ironsmith_core::EffectMode::new("one", vec![Effect::gain_life(1)]),
                ironsmith_core::EffectMode::new("three", vec![Effect::gain_life(3)]),
            ])
        } else {
            Effect::may(vec![Effect::gain_life(3)])
        };
        let mut e = StackEntry::ability(src, A, vec![effect]);
        if modal {
            e.chosen_modes = Some(vec![1]);
        }
        g.push_to_stack(e);
        let id = g.stack[0].target_id();
        copy(&mut g, src, id);
        if modal {
            assert_eq!(g.stack[1].chosen_modes, Some(vec![1]));
        }
        for yes in [accept, !accept] {
            let mut dm = Choice {
                accept: yes,
                ..Default::default()
            };
            let before = g.player(A).unwrap().life;
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            if !modal {
                assert_eq!(dm.answers, [A]);
            }
            assert_eq!(
                g.player(A).unwrap().life,
                before + if modal || yes { 3 } else { 0 }
            );
        }
    }
}
fn retarget(hero: Option<&CardDefinition>) {
    for yes in [false, true] {
        let mut g = game();
        let old = creature(&mut g, "Old", 1, 1);
        let new = if let Some(d) = hero {
            g.create_object_from_definition(d, A, Zone::Battlefield)
        } else {
            creature(&mut g, "New", 1, 1)
        };
        let spec = ChooseSpec::target(ChooseSpec::creature());
        let effects = vec![Effect::tap(spec.clone())];
        let mut e = if hero.is_some() {
            let d = CardDefinitionBuilder::new(CardId::new(), "Tap")
                .card_types(vec![CardType::Instant])
                .with_spell_effect(effects)
                .build();
            StackEntry::new(g.create_object_from_definition(&d, A, Zone::Stack), A)
        } else {
            StackEntry::ability(old, A, effects)
        };
        e.targets.push(Target::Object(old));
        e.target_assignments
            .push(TargetAssignment { spec, range: 0..1 });
        g.push_to_stack(e);
        let id = g.stack[0].target_id();
        for i in 0..2 {
            g.push_to_stack(StackEntry::ability(
                old,
                A,
                vec![
                    Effect::with_id(0, Effect::copy_spell_n(ChooseSpec::SpecificObject(id), 1)),
                    Effect::may_choose_new_targets(EffectId(0)),
                ],
            ));
            let mut dm = Choice {
                accept: yes,
                replacements: vec![Target::Object(new)],
                ..Default::default()
            };
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            assert_eq!(g.stack[0].targets, [Target::Object(old)]);
            assert_eq!(
                g.stack[1].targets,
                [Target::Object(if yes { new } else { old })]
            );
            if hero.is_some() {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(
                    q.entries.iter().filter(|t| t.source == new).count(),
                    usize::from(yes && i == 0)
                );
            }
            resolve(&mut g);
            assert_eq!(g.is_tapped(new), yes);
            assert_eq!(g.is_tapped(old), !yes);
        }
        resolve(&mut g);
        assert!(g.is_tapped(old));
    }
}
fn bounce(c: &Case) {
    let mut g = game();
    let src = creature(&mut g, "Source", 1, 1);
    let orig = g.create_object_from_definition(&witness(ManaSymbol::Blue), A, Zone::Stack);
    g.push_to_stack(StackEntry::new(orig, A));
    copy(&mut g, src, orig);
    let cloned = g.stack[1].object_id;
    let stable = g.object(cloned).unwrap().stable_id;
    // Jeskai draws twice. An empty library would eliminate A at the
    // same state-based action checkpoint that removes the returned copy.
    if c.name == "Jeskai Revelation" {
        for _ in 0..2 {
            g.create_object_from_definition(&witness(ManaSymbol::White), A, Zone::Library);
        }
    }
    let d = if c.name.starts_with("Spellscorn") {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let mut e = if c.name.starts_with("Venser") {
        ability(
            d,
            g.create_object_from_definition(d, A, Zone::Battlefield),
            false,
        )
    } else {
        let caster = if c.name.starts_with("Sink into Stupor") {
            B
        } else {
            A
        };
        StackEntry::new(
            g.create_object_from_definition(d, caster, Zone::Stack),
            caster,
        )
    };
    e.targets.push(Target::Object(cloned));
    if c.name == "Jeskai Revelation" {
        e.targets.push(Target::Player(B));
    }
    g.push_to_stack(e);
    resolve(&mut g);
    assert!(!g.stack.iter().any(|e| e.object_id == cloned));
    let bounced = g
        .find_object_by_stable_id(stable)
        .expect("must enter hand before SBA");
    assert!(g.player(A).unwrap().hand.contains(&bounced));
    apply_state_based_actions_with(&mut g, &mut First).unwrap();
    assert!(g.find_object_by_stable_id(stable).is_none());
    assert_eq!(g.stack[0].object_id, orig);
}
fn mastery(c: &Case) {
    let mut g = game();
    let name = c.name.as_str();
    let mana = match name {
        "Baleful Mastery" => "1b",
        "Devastating Mastery" => "2ww",
        "Fervent Mastery" => "2rr",
        "Ingenious Mastery" => "2u",
        "Verdant Mastery" => "3g",
        _ => unreachable!(),
    };
    let donor = if name == "Verdant Mastery" {
        load("Forest")
    } else {
        witness(ManaSymbol::Blue)
    };
    for _ in 0..6 {
        g.create_object_from_definition(&donor, A, Zone::Library);
        g.create_object_from_definition(&donor, B, Zone::Library);
    }
    let victim = creature(&mut g, "Cost witness", 2, 2);
    let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
        .card_types(vec![CardType::Artifact])
        .build();
    let relic = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let saved = g.object(relic).unwrap().stable_id;
    let old = g.create_object_from_definition(&donor, B, Zone::Hand);
    let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
    super::myriad::fund(&mut g, mana);
    let act=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..}if *spell_id==spell)).expect("alternative payment");
    super::myriad::act(&mut g, A, act, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    let original = g.stack[0].target_id();
    copy(&mut g, victim, original);
    let mut dm = Choice {
        accept: true,
        ..Default::default()
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert_eq!(g.stack.len(), 1);
    let opp = g.player(B).unwrap();
    match name {
        "Baleful Mastery" => {
            assert_eq!(opp.hand.len(), 2);
            assert!(!g.battlefield.contains(&victim));
        }
        "Devastating Mastery" => {
            assert!(
                opp.hand
                    .contains(&g.find_object_by_stable_id(saved).unwrap())
            );
            assert!(!g.battlefield.contains(&victim));
        }
        "Fervent Mastery" => {
            assert_eq!(opp.hand.len(), 1);
            assert!(!opp.hand.contains(&old));
            assert_eq!(opp.library.len(), 5);
        }
        "Ingenious Mastery" => {
            assert_eq!(g.player(A).unwrap().hand.len(), 3);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g
                        .object(id)
                        .is_some_and(|o| g.current_controller(id) == Some(B)
                            && o.kind == ironsmith::ObjectKind::Token
                            && g.current_has_subtype(id, ironsmith::Subtype::Treasure)))
                    .count(),
                2
            );
        }
        "Verdant Mastery" => assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g
                    .object(id)
                    .is_some_and(|o| g.current_controller(id) == Some(B) && o.name == "Forest")
                    && g.is_tapped(id))
                .count(),
            1
        ),
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.as_str();
    match key.strip_prefix("shared:").unwrap_or(key) {
        "division" => super::modes::copy(true),
        "cast" | "paradox" | "staff" => cast(c, key),
        "demonstrate" | "retarget" => demonstrate(c, key),
        "loyalty" => cost(true),
        "sacrifice" => cost(false),
        "modal" => choices(true),
        "independent" => choices(false),
        "target" => retarget(None),
        "valiant" => retarget(Some(&c.def)),
        "bounce" => bounce(c),
        "mastery" => mastery(c),
        _ => panic!("unknown scenario {key}"),
    }
}

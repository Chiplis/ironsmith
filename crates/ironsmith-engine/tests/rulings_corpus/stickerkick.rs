//! Grant sticker kicker at cast time. Ordinary kicker resolution cases start
//! with the announced target list and the engine's optional payment receipt.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, ManaCost,
    ObjectKind, OptionalCostsPaid, StackEntry, StaticAbility as SA, Step, Subtype, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        TextInputContext,
    },
    effects::{CopySpellEffect, CreateTokenCopyEffect},
    events::{KeywordActionKind as K, SpellCastEvent},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::TriggerEvent,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn load(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
#[derive(Default)]
struct Pick {
    targets: Option<Vec<Target>>,
    pay: bool,
    decline: bool,
    offered: usize,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        "Runeclaw Bear".into()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(ts) = &self.targets {
            for t in ts {
                assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
            }
            return ts.clone();
        }
        First.decide_targets(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.min == 0 && !self.decline {
            return c
                .candidates
                .iter()
                .filter(|v| v.legal)
                .take(c.max.unwrap_or(2))
                .map(|v| v.id)
                .collect();
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let opts = c
            .options
            .iter()
            .filter(|o| o.legal && o.description.to_lowercase().contains("sticker kicker"))
            .map(|o| o.index)
            .collect::<Vec<_>>();
        if !opts.is_empty() {
            self.offered = opts.len();
            return if self.pay { opts } else { vec![] };
        }
        First.decide_options(g, c)
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Pick::default())
        .unwrap()
        .expect_complete();
}
fn pending(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, targets: Option<Vec<Target>>) {
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            targets,
            ..Default::default()
        },
    )
    .unwrap();
}
fn apply(g: &mut GameState, id: ObjectId, e: Effect) {
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g);
}
fn enter(g: &mut GameState, d: &CardDefinition, targets: Vec<Target>) -> ObjectId {
    // Reflexive triggers require the original event and resolution context.
    let spell = announce(g, d, A, 0, targets);
    let key = g.object(spell).unwrap().stable_id;
    resolve(g);
    let src = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&src));
    let q = pending(g, src);
    assert_eq!(q.entries.len(), 1);
    stack(g, q, None);
    src
}
fn art(g: &mut GameState, id: ObjectId) {
    let owner = g.object(id).unwrap().owner;
    let s = g.add_accessible_art_sticker(owner);
    g.apply_art_sticker(id, s).unwrap();
    // Direct sticker setup bypasses the normal game action.
    g.invalidate_continuous_state_public();
    assert_eq!(
        g.sticker_count_on_object(id, K::Sticker, None),
        g.sticker_count_on_object(id, K::ArtSticker, None)
    );
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &mut GameState, id: ObjectId, p: i32, t: i32) {
    let owner = g.object(id).unwrap().owner;
    let s = g.add_accessible_pt_sticker(owner, 0, p, t);
    g.apply_pt_sticker(id, s).unwrap();
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn ambassador(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, BF);
    let witness = creature(&mut g, "Donor", 9, 8);
    let enemy = g.create_object_from_definition(&load("Runeclaw Bear"), B, BF);
    let artifact = g.create_object_from_definition(&load("Sol Ring"), A, BF);
    pt(&mut g, enemy, 8, 8);
    pt(&mut g, artifact, 2, 3);
    pt(&mut g, witness, 1, 2);
    pt(&mut g, witness, 3, 1);
    g.add_counters(witness, PLUS, 4);
    g.add_counters(src, PLUS, 1);
    if c.id == 1910 {
        pt(&mut g, src, 2, 1);
    }
    let total = if c.id == 1910 { (9, 8) } else { (7, 7) };
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
    assert_eq!(q.entries.len(), 1);
    stack(&mut g, q, None);
    resolve(&mut g);
    assert_eq!(stats(&g, src), total);
    assert_eq!(
        g.sticker_count_on_object(src, K::PowerToughnessSticker, None),
        u32::from(c.id == 1910)
    );
    g.move_object_by_effect(witness, Zone::Graveyard).unwrap();
    ironsmith::turn::execute_cleanup_step(&mut g);
    assert_eq!(stats(&g, src), total);
}
fn on_art(c: &Case) {
    for me in [false, true] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, BF);
        let a = match c.id {
            6249 => SA::trample(),
            14082 => SA::flying(),
            28214 => SA::vigilance(),
            56038 => SA::lifelink(),
            56500 => SA::menace(),
            _ => unreachable!(),
        };
        let foreign = g.create_object_from_definition(&load("Runeclaw Bear"), B, BF);
        art(&mut g, foreign);
        assert!(!g.object_has_ability(x, &a));
        let id = if me {
            x
        } else {
            creature(&mut g, "Friend", 1, 1)
        };
        art(&mut g, id);
        assert!(g.object_has_ability(x, &a));
        g.set_current_controller(id, B).unwrap();
        if !me {
            assert!(!g.object_has_ability(x, &a));
        }
    }
}
fn chameleon(c: &Case) {
    let mut g = game();
    let x = g.create_object_from_definition(&c.def, A, BF);
    let other = creature(&mut g, "Donor", 1, 1);
    let flying = load("Flying Men").abilities;
    let sticker = g.add_accessible_ability_sticker(A, 0, flying, "Flying");
    assert!(!g.object_has_ability(x, &SA::flying()));
    g.apply_ability_sticker(other, sticker).unwrap();
    assert!(g.object_has_ability(other, &SA::flying()));
    assert!(g.object_has_ability(x, &SA::flying()));
    assert_eq!(g.sticker_count_on_object(x, K::AbilitySticker, None), 0);
    g.set_current_controller(other, B).unwrap();
    assert!(g.object_has_ability(x, &SA::flying()));
    if c.id == 11620 {
        apply(
            &mut g,
            x,
            Effect::new(ironsmith::effects::ApplyContinuousEffect::new(
                ironsmith::continuous::EffectTarget::Specific(other),
                ironsmith::Modification::RemoveAllAbilities,
                ironsmith::Until::EndOfTurn,
            )),
        );
        assert!(!g.object_has_ability(other, &SA::flying()));
        assert!(g.object_has_ability(x, &SA::flying()));
    }
    let id = g.move_object_by_effect(other, Zone::Graveyard).unwrap();
    assert!(g.object_has_ability(x, &SA::flying()));
    g.move_object_by_effect(id, Zone::Hand).unwrap();
    assert!(!g.object_has_ability(x, &SA::flying()));
}
fn roxi(c: &Case) {
    let mut g = game();
    if c.id == 55058 {
        for _ in 0..2 {
            g.add_accessible_art_sticker(A);
        }
        let src = enter(&mut g, &c.def, vec![]);
        resolve(&mut g);
        assert_eq!(g.sticker_count_on_object(src, K::ArtSticker, None), 2);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(src), Some(1));
    } else {
        let x = creature(&mut g, "Art", 1, 1);
        art(&mut g, x);
        art(&mut g, x);
        let y = g.create_object_from_definition(&load("Runeclaw Bear"), A, Zone::Graveyard);
        art(&mut g, y);
        for z in [
            Zone::Hand,
            Zone::Library,
            Zone::Graveyard,
            BF,
            Zone::Exile,
            Zone::Stack,
        ] {
            let id = g.create_object_from_definition(&c.def, A, z);
            assert_eq!(g.current_power(id), Some(2), "{z:?}");
        }
    }
}
fn picker(c: &Case) {
    for pay in [false, true] {
        let mut g = game();
        let source = g.create_object_from_definition(&c.def, A, BF);
        let foreign = c.id == 75091;
        let n = if c.id == 75089 {
            g.create_object_from_definition(&c.def, A, BF);
            2
        } else {
            1
        };
        let d = load(if c.id == 75090 {
            "Bog Badger"
        } else {
            "Runeclaw Bear"
        });
        let owner = if foreign { B } else { A };
        let x = g.create_object_from_definition(
            &d,
            owner,
            if foreign { Zone::Exile } else { Zone::Hand },
        );
        if foreign {
            g.effect_store
                .grant_registry
                .grant_to_filter_until_end_of_turn(
                    ironsmith::ObjectFilter::default(),
                    Zone::Exile,
                    A,
                    ironsmith::grant::Grantable::play_from(),
                    source,
                    g.turn.turn_number,
                );
        }
        if c.id == 75095 {
            let watch = CardDefinitionBuilder::new(CardId::new(), "Check name")
                .card_types(vec![CardType::Artifact])
                .with_trigger(
                    ironsmith::triggers::Trigger::spell_cast(
                        Some(
                            ironsmith::ObjectFilter::creature()
                                .in_zone(Zone::Stack)
                                .named("Runeclaw Bear"),
                        ),
                        ironsmith::PlayerFilter::You,
                    ),
                    vec![Effect::gain_life(1)],
                )
                .build();
            g.create_object_from_definition(&watch, A, BF);
            g.add_accessible_name_sticker(A, "Buddy");
        } else if matches!(c.id, 75093 | 75089 | 75091) {
            for _ in 0..n {
                g.add_accessible_art_sticker(A);
            }
        }
        let mv = if c.id == 75090 { 3 } else { 2 };
        g.player_mut(A).unwrap().mana_pool.green = mv as u64 + n;
        if c.id == 75088 {
            g.add_accessible_name_sticker(A, "Friendly");
            if pay {
                let mage = g.create_object_from_definition(&load("Meddling Mage"), B, Zone::Stack);
                g.push_to_stack(StackEntry::new(mage, B));
                resolve(&mut g);
            }
            assert_eq!(
                ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)),
                !pay
            );
            continue;
        }
        let tickets = |g: &GameState| {
            g.player(A)
                .unwrap()
                .counter_count(CounterType::Named("ticket".into()))
        };
        if c.id == 75092 && !pay {
            let id = g.move_object_by_effect(x, BF).unwrap();
            assert!(!g.object(id).unwrap().optional_costs_paid.was_kicked());
            assert_eq!(tickets(&g), 0);
            continue;
        }
        let action = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
            .unwrap();
        let mut dm = Pick {
            pay,
            ..Default::default()
        };
        super::myriad::act(&mut g, A, action, &mut dm).unwrap();
        let entry = &g.stack[0];
        let spell = entry.object_id;
        assert_eq!(entry.optional_costs_paid.was_kicked(), pay);
        assert_eq!(
            entry.optional_costs_paid.kick_count(),
            if pay { n as u32 } else { 0 }
        );
        assert_eq!(tickets(&g), if pay { n as u32 } else { 0 });
        assert_eq!(
            g.player(A).unwrap().mana_pool.green,
            if pay { 0 } else { n }
        );
        assert_eq!(
            ironsmith::UnifiedObjectSnapshot::from_object(g.object(spell).unwrap(), &g)
                .mana_value(),
            mv
        );
        if matches!(c.id, 75093 | 75089 | 75091) {
            assert_eq!(
                g.sticker_count_on_object(spell, K::ArtSticker, None),
                if pay && !foreign { n as u32 } else { 0 }
            );
        }
        if c.id == 75095 {
            assert_eq!(
                g.sticker_count_on_object(spell, K::NameSticker, None),
                u32::from(pay)
            );
            assert_eq!(g.stack.len(), if pay { 1 } else { 2 });
        }
        if c.id == 75098 {
            let mut ctx = EffectContext::new_default(source, A);
            CopySpellEffect::single(ChooseSpec::SpecificObject(spell))
                .execute(&mut g, &mut ctx)
                .unwrap();
            assert_eq!(g.stack[1].optional_costs_paid.was_kicked(), pay);
            resolve(&mut g);
            let token = g
                .battlefield
                .iter()
                .find_map(|&id| g.object(id).filter(|o| o.kind == ObjectKind::Token))
                .unwrap();
            assert_eq!(token.optional_costs_paid.was_kicked(), pay);
        }
        if matches!(c.id, 75096 | 75090) {
            let key = g.object(spell).unwrap().stable_id;
            resolve(&mut g);
            let body = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(body).unwrap().optional_costs_paid.was_kicked(),
                pay
            );
            if c.id == 75090 {
                if pay {
                    // Positive control: its own printed kicker must grant menace.
                    let mut printed = game();
                    let id = announce(&mut printed, &d, A, 1, vec![]);
                    let stable = printed.object(id).unwrap().stable_id;
                    resolve(&mut printed);
                    let arrived = printed.find_object_by_stable_id(stable).unwrap();
                    let triggers = pending(&mut printed, arrived);
                    stack(&mut printed, triggers, None);
                    assert_eq!(printed.stack.len(), 1);
                    resolve(&mut printed);
                    assert!(printed.object_has_ability(arrived, &SA::menace()));
                }
                // Neither the unpaid printed kicker nor a paid sticker
                // kicker creates an entry trigger here.
                let q = pending(&mut g, body);
                assert!(q.entries.is_empty());
                stack(&mut g, q, None);
                while !g.stack.is_empty() {
                    resolve(&mut g);
                }
                assert!(
                    !g.object_has_ability(body, &SA::menace()),
                    "sticker kicker cannot satisfy printed kicker"
                );
            } else {
                apply(
                    &mut g,
                    source,
                    Effect::new(CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(body))),
                );
                let token = g
                    .battlefield
                    .iter()
                    .find_map(|&id| g.object(id).filter(|o| o.kind == ObjectKind::Token))
                    .unwrap();
                assert!(!token.optional_costs_paid.was_kicked());
            }
        }
    }
}
fn letters(c: &Case) {
    let fire = c.id > 70000;
    for leave in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, BF);
        let x = creature(&mut g, "First", 1, 2);
        let y = creature(&mut g, "Second", 1, 2);
        let _third = creature(&mut g, "Third", 1, 2);
        g.put_name_sticker_on_object(src, if fire { "Moon" } else { "Tutu" });
        g.add_accessible_art_sticker(A);
        apply(
            &mut g,
            src,
            Effect::put_sticker(ChooseSpec::SpecificObject(src), K::ArtSticker),
        );
        let q = pending(&mut g, src);
        assert_eq!(q.entries.len(), 1);
        let ts = if fire {
            vec![Target::Player(B)]
        } else {
            vec![Target::Object(x), Target::Object(y)]
        };
        stack(&mut g, q, Some(ts.clone()));
        assert_eq!(g.stack[0].targets, ts);
        g.put_name_sticker_on_object(src, if fire { "One" } else { "Up" });
        if fire {
            assert_eq!(g.name_sticker_character_count_on_object(src, 'o'), 3);
        }
        if leave && fire {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        resolve(&mut g);
        if fire {
            assert_eq!(g.player(B).unwrap().life, 17, "source left = {leave}");
        } else {
            assert!(g.is_tapped(x) && g.is_tapped(y));
            assert!(!g.is_tapped(_third));
        }
    }
}
fn optional(c: &Case) {
    for yes in [false, true] {
        let mut g = game();

        let host = creature(&mut g, "Host", 2, 4);
        let foe = g.create_object_from_definition(&load("Runeclaw Bear"), B, BF);

        let corpse = g.create_object_from_definition(&load("Runeclaw Bear"), A, Zone::Graveyard);
        let key = g.object(corpse).unwrap().stable_id;
        if yes {
            g.add_accessible_name_sticker(A, "Bee");
        }
        let src = enter(
            &mut g,
            &c.def,
            if c.id == 23629 {
                vec![Target::Object(host)]
            } else {
                vec![]
            },
        );
        if c.id == 23629 {
            assert!(g.object(host).unwrap().attachments.contains(&src));
        }
        assert!(g.stack[0].targets.is_empty());
        if c.id == 38041 {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
        let ts = vec![Target::Object(foe)];
        let mut dm = Pick {
            decline: !yes,
            targets: if matches!(c.id, 38041 | 38042) {
                None
            } else {
                Some(ts.clone())
            },
            ..Default::default()
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        if matches!(c.id, 38041 | 38042) {
            let revived = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&revived));
            if c.id == 38042 {
                assert!(g.current_has_subtype(src, Subtype::Aura));
                assert!(g.object(revived).unwrap().attachments.contains(&src));
                assert_eq!(g.current_power(revived), Some(if yes { 4 } else { 2 }));
            }
            continue;
        }
        let q = pending(&mut g, src);
        stack(&mut g, q, Some(ts.clone()));
        assert_eq!(g.stack.len(), usize::from(yes));
        if yes {
            assert_eq!(g.stack[0].targets, ts);
            resolve(&mut g);
            if c.id == 23629 {
                assert_eq!(g.damage_on(foe), 2);
            } else {
                assert_eq!(g.current_power(foe), Some(1));
            }
        } else if c.id == 75780 {
            g.add_accessible_name_sticker(A, "Bee");
            apply(
                &mut g,
                src,
                Effect::put_sticker(ChooseSpec::SpecificObject(src), K::NameSticker),
            );
            assert_eq!(g.sticker_count_on_object(src, K::NameSticker, None), 1);
            assert!(pending(&mut g, src).entries.is_empty());
        }
    }
}
fn pin(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, BF);
    let host = creature(&mut g, "Wearer", 1, 2);
    assert!(g.attach_object_to_target(src, AttachmentTarget::Object(host)));
    let ability = load("Llanowar Elves").abilities;
    let s = g.add_accessible_ability_sticker(A, 0, ability, "Tap for green");
    g.apply_ability_sticker(src, s).unwrap();
    for id in [src, host] {
        g.remove_summoning_sickness(id);
        let a = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
            .unwrap();
        super::myriad::act(&mut g, A, a, &mut First).unwrap();
        assert!(g.is_tapped(id));
    }
    assert_eq!(g.player(A).unwrap().mana_pool.green, 2);
}
fn announce(
    g: &mut GameState,
    d: &CardDefinition,
    owner: PlayerId,
    n: u32,
    ts: Vec<Target>,
) -> ObjectId {
    use ironsmith_core::OptionalCostKind::{Kicker, Multikicker};
    let id = g.create_object_from_definition(d, owner, Zone::Stack);
    let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
    let mut left = n;
    for (i, price) in d.optional_costs.iter().enumerate() {
        if left != 0 && matches!(price.kind, Kicker | Multikicker) {
            let m = if price.kind == Kicker { 1 } else { left };
            paid.pay_times(i, m);
            left -= m;
        }
    }
    assert_eq!(left, 0, "missing printed kicker");
    g.object_mut(id).unwrap().optional_costs_paid = paid.clone();
    g.push_to_stack(
        StackEntry::new(id, owner)
            .with_optional_costs_paid(paid)
            .with_targets(ts),
    );
    id
}
fn watch(c: &Case) {
    for n in [0, 1, 3] {
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, A, BF);
        let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .multikicker_mana(ManaCost::from_generic(1))
            .build();
        let id = announce(&mut g, &d, A, n, vec![]);
        let event = TriggerEvent::new(
            SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        for t in ironsmith::check_triggers(&g, &event)
            .into_iter()
            .filter(|e| e.source == x)
        {
            q.add(t);
        }
        assert_eq!(q.entries.len(), usize::from(n > 0));
        if n > 0 {
            stack(
                &mut g,
                q,
                (c.id != 39876).then_some(vec![Target::Player(B)]),
            );
            assert_eq!(g.stack[0].object_id, id);
            assert_eq!(g.stack[1].object_id, x);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, id);
            if c.id == 39876 {
                assert_eq!(g.player(A).unwrap().life, 22);
            } else {
                assert_eq!(g.player(B).unwrap().life, 20 - n as i32);
            }
        }
    }
}
fn library(g: &mut GameState) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Probe")
        .card_types(vec![CardType::Creature])
        .mana_cost(ManaCost::from_generic(5))
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    for _ in 0..8 {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn permanent(c: &Case) {
    for n in 0..=if matches!(c.id, 3096 | 71724) { 2 } else { 1 } {
        let mut g = game();
        library(&mut g);
        let spell = announce(&mut g, &c.def, A, n, vec![]);
        let key = g.object(spell).unwrap().stable_id;
        resolve(&mut g);
        let id = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&id));
        let mut q = pending(&mut g, id);
        match c.id {
            36217 | 49246 | 49754 | 49761 | 50269 => {
                assert!(q.entries.is_empty());
                let count = match c.id {
                    36217 | 49761 => 3,
                    50269 => 1,
                    _ => 2,
                };
                assert_eq!(g.counter_count(id, PLUS), count * n);
                ironsmith::turn::execute_cleanup_step(&mut g);
                match c.id {
                    36217 => assert_eq!(g.object_has_ability(id, &SA::trample()), n > 0),
                    49754 | 49761 => assert_eq!(g.object_has_ability(id, &SA::haste()), n > 0),
                    50269 => {
                        g.remove_summoning_sickness(id);
                        assert_eq!(ironsmith::can_attack(g.object(id).unwrap(), &g), n > 0);
                    }
                    _ => {}
                }
            }
            43474 | 71724 => {
                assert!(q.entries.is_empty());
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if c.id == 43474 {
                        4 * n as usize
                    } else {
                        3 * n as usize
                    }
                );
                let p = if c.id == 43474 {
                    5 * n as i32
                } else {
                    3 * n as i32
                };
                assert_eq!(stats(&g, id), (p, p + i32::from(c.id == 71724)));
            }
            59645 => {
                for _ in 0..2 {
                    g.turn.phase = Phase::Ending;
                    g.turn.step = Some(Step::End);
                    ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                    assert_eq!(q.entries.len(), usize::from(n == 0));
                    if n == 0 {
                        stack(&mut g, q, None);
                        resolve(&mut g);
                        assert!(!g.battlefield.contains(&id));
                        break;
                    }
                    g.next_turn();
                }
            }
            61490 => {
                assert_eq!(q.entries.len(), 1);
                stack(&mut g, q, None);
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().library.len(), 5);
                assert_eq!(g.player(A).unwrap().hand.len(), 3 * n as usize);
            }
            3096 => {
                assert_eq!(q.entries.len(), n as usize);
                stack(&mut g, q, Some(vec![Target::Player(B)]));
                for i in 1..=n {
                    resolve(&mut g);
                    assert_eq!(g.player(B).unwrap().life, 20 - 2 * i as i32);
                }
            }
            65777 => {
                assert_eq!(q.entries.len(), n as usize);
                if n > 0 {
                    let x = creature(&mut g, "X", 2, 2);
                    let y = creature(&mut g, "Y", 2, 2);
                    let ids = [x, y, id];
                    for k in 0..=3 {
                        let mut state = g.clone();
                        let queue = q.clone();
                        let ts = ids[..k].iter().copied().map(Target::Object).collect();
                        stack(&mut state, queue, Some(ts));
                        resolve(&mut state);
                        for (i, x) in ids.iter().enumerate() {
                            assert_eq!(state.is_tapped(*x), i < k);
                        }
                    }
                }
            }
            6035 | 20187 | 36430 | 66135 => {
                assert_eq!(q.entries.len(), n as usize);
                if n == 1 {
                    let own = if c.id == 66135 {
                        Some(creature(&mut g, "Friendly", 1, 9))
                    } else {
                        None
                    };
                    let targets = match c.id {
                        20187 => Some(vec![Target::Object(id)]),
                        66135 => Some(vec![Target::Object(own.unwrap())]),
                        _ => None,
                    };
                    stack(&mut g, q, targets);
                    resolve(&mut g);
                    match c.id {
                        6035 => assert!(!g.battlefield.contains(&id)),
                        20187 => {
                            let tok = *g
                                .battlefield
                                .iter()
                                .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                                .unwrap();
                            assert!(!g.object(tok).unwrap().optional_costs_paid.was_kicked());
                            assert!(pending(&mut g, tok).entries.is_empty());
                        }
                        66135 => {
                            assert_eq!(g.damage_on(id), 1);
                            assert_eq!(g.damage_on(own.unwrap()), 5);
                        }
                        _ => {}
                    }
                }
                if c.id == 36430 {
                    let after = creature(&mut g, "Late", 1, 2);
                    assert_eq!(g.battlefield.len(), 2 + 2 * n as usize);
                    for &x in &g.battlefield {
                        assert!(g.object_has_ability(x, &SA::haste()));
                    }
                    g.move_object_by_effect(id, Zone::Exile).unwrap();
                    assert!(!g.object_has_ability(after, &SA::haste()));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn spell(c: &Case) {
    for test in [false, true] {
        let mut g = game();
        library(&mut g);
        let d = load("Runeclaw Bear");
        let host = creature(&mut g, "A", 2, 8);
        let other = creature(&mut g, "B", 2, 8);
        let invalid = test && matches!(c.id, 31881 | 63277 | 71581);
        let n = if matches!(c.id, 31881 | 63277 | 71581) {
            1
        } else if c.id == 61316 {
            2
        } else {
            u32::from(test)
        };
        let mut ts = vec![Target::Object(host)];
        match c.id {
            19836 => ts.clear(),
            21270 | 61316 => {
                let probe = CardDefinitionBuilder::new(CardId::new(), "Probe")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .kicker_mana(ManaCost::from_generic(1))
                    .build();
                let id = announce(&mut g, &probe, B, if c.id == 21270 { n } else { 0 }, vec![]);
                ts = vec![Target::Object(id)];
                if test && c.id == 61316 {
                    g.player_mut(B).unwrap().mana_pool.colorless = 2;
                }
            }
            23985 => {
                g.create_object_from_definition(&d, A, Zone::Hand);
            }
            26777 => g.tap(host),
            71581 => ts = vec![Target::Player(B)],
            74382 => {
                let x = g.create_object_from_definition(&d, B, Zone::Graveyard);
                g.create_object_from_definition(&d, B, Zone::Graveyard);
                let y = g.create_object_from_definition(&load("Forest"), B, Zone::Graveyard);
                ts = if test {
                    vec![Target::Player(B)]
                } else {
                    vec![Target::Object(x), Target::Object(y)]
                };
            }
            _ => {}
        }
        announce(&mut g, &c.def, A, if c.id == 21270 { 0 } else { n }, ts);
        if invalid {
            if c.id == 71581 {
                g.create_object_from_definition(&load("Leyline of Sanctity"), B, BF);
            } else {
                g.move_object_by_effect(host, Zone::Exile).unwrap();
            }
        }
        resolve(&mut g);
        match c.id {
            19836 => {
                let x = *g
                    .battlefield
                    .iter()
                    .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
                    .unwrap();
                assert_eq!(stats(&g, x), (if test { 14 } else { 7 }, 1));
                assert!(g.object_has_ability(x, &SA::haste()));
                assert!(g.object_has_ability(x, &SA::trample()));
                let before = g.battlefield.clone();
                apply(
                    &mut g,
                    host,
                    Effect::new(CreateTokenCopyEffect::one(ChooseSpec::SpecificObject(x))),
                );
                let copy = *g.battlefield.iter().find(|x| !before.contains(x)).unwrap();
                assert_eq!(stats(&g, copy), (7, 1));
            }
            21270 => assert_eq!(g.stack.is_empty(), test),
            61316 => {
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
                assert_eq!(g.stack.len(), usize::from(test));
            }
            23985 => {
                assert_eq!(g.player(A).unwrap().hand.len(), 1 + test as usize);
                assert_eq!(g.damage_on(host), 1 + n);
            }
            26777 => {
                assert!(!g.is_tapped(host), "Gift of Growth, kicked={test}");
                assert_eq!(stats(&g, host), if test { (6, 12) } else { (4, 10) });
            }
            31881 => {
                assert_eq!(g.player(A).unwrap().life, if invalid { 20 } else { 24 });
                if !invalid {
                    assert_eq!(g.damage_on(host), 4);
                }
            }
            63276 | 63277 => {
                assert_eq!(g.counter_count(other, PLUS), if invalid { 0 } else { n });
                if !invalid {
                    assert_eq!(stats(&g, host), (4 + n as i32, 10 + n as i32));
                    assert_eq!(g.counter_count(host, PLUS), n);
                }
            }
            71581 => {
                assert_eq!(g.player(B).unwrap().life, if invalid { 20 } else { 15 });
                apply(
                    &mut g,
                    host,
                    Effect::prevent_all_damage(ironsmith::Until::EndOfTurn),
                );
                apply(
                    &mut g,
                    host,
                    Effect::deal_damage(3, ChooseSpec::SpecificObject(other)),
                );
                assert_eq!(g.damage_on(other), if invalid { 0 } else { 3 });
            }
            74382 => {
                assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(!test));
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&x| g.current_has_subtype(x, Subtype::Rogue)
                            && stats(&g, x) == (2, 2))
                        .count(),
                    if test { 2 } else { 1 }
                );
            }
            _ => unreachable!(),
        }
    }
}
fn receipt(c: &Case) {
    for kicked in [false, true] {
        let mut g = game();
        let host = creature(&mut g, "Wearer", 2, 2);
        let id = announce(
            &mut g,
            &c.def,
            A,
            u32::from(kicked),
            if c.id == 67908 {
                vec![]
            } else {
                vec![Target::Object(host)]
            },
        );
        if c.id == 67908 {
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), &g)
                    .mana_value(),
                3
            );
            assert_eq!(
                g.object(id).unwrap().mana_cost_owned(),
                c.def.card.mana_cost
            );
            continue;
        }
        let mut ctx = EffectContext::new_default(host, A);
        CopySpellEffect::single(ChooseSpec::SpecificObject(id))
            .execute(&mut g, &mut ctx)
            .unwrap();
        assert_eq!(g.stack[1].optional_costs_paid.was_kicked(), kicked);
        resolve(&mut g);
        let token = g
            .battlefield
            .iter()
            .find_map(|&id| g.object(id).filter(|o| o.kind == ObjectKind::Token))
            .unwrap();
        assert_eq!(token.optional_costs_paid.was_kicked(), kicked);
        assert!(g.object(host).unwrap().attachments.contains(&token.id));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "picker" => picker(c),
        "ambassador" => ambassador(c),
        "art" => on_art(c),
        "chameleon" => chameleon(c),
        "roxi" => roxi(c),
        "letters" => letters(c),
        "wolf" | "voyage" => optional(c),
        "pin" => pin(c),
        "trespass" => {
            let mut g = game();
            let src = g.create_object_from_definition(&c.def, A, BF);
            let before = stats(&g, src);
            super::myriad::fund(&mut g, "3u");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
                .unwrap();
            super::myriad::act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
            assert_eq!(stats(&g, src), before);
        }
        "spell" => spell(c),
        "permanent" => permanent(c),
        "watch" => watch(c),
        "receipt" => receipt(c),
        "once" | "paid" => super::kicker::run(c),
        _ => unreachable!(),
    }
}

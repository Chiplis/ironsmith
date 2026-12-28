//! Draft records belong to players and are shared by copies with the same name.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, CardType, ChooseSpec, Color, ColorSet, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol as M, ObjectFilter, StackEntry,
    StaticAbility, Step, Target, TotalCost, TriggerQueue, compute_legal_actions,
    compute_legal_targets,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext},
    declare_attackers,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as K,
};
const BF: Zone = Zone::Battlefield;
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn permanent(g: &mut GameState, d: &CardDefinition, owner: PlayerId) -> ObjectId {
    let id = g.create_object_from_definition(d, owner, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    if owner != A {
        g.set_current_controller(id, A).unwrap();
    }
    g.push_to_stack(StackEntry::new(id, A));
    resolve(g);
    let new = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(new).unwrap().owner, owner);
    assert_eq!(g.current_controller(new), Some(A));
    assert!(g.battlefield.contains(&new));
    new
}
fn queue(g: &mut GameState, src: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert!(g.stack[0].is_ability);
    assert_eq!(g.stack[0].object_id, src);
}
fn simple(name: &str, value: u32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_generic(value))
        .build()
}
fn counters(c: &Case) {
    let mut g = game();
    let n = if c.id >= 50956 { 4 } else { 6 };
    let grinder = c.name == "Cogwork Grinder";
    let note = |g: &mut GameState, p, count| {
        if grinder {
            for _ in 0..count {
                let x =
                    g.create_object_from_definition(&simple("Removed", 1), p, Zone::OutsideGame);
                assert!(g.record_card_removed_from_draft(p, x, &c.name));
            }
        } else {
            g.set_draft_noted_highest_number(p, &c.name, count);
        }
    };
    note(&mut g, B, 3);
    let mut t = g.clone();
    let zero = permanent(&mut t, &c.def, B);
    assert_eq!(t.counter_count(zero, CounterType::PlusOnePlusOne), 0);
    if c.id == 50957 {
        let key = t.object(zero).unwrap().stable_id;
        ironsmith::apply_state_based_actions(&mut t).unwrap();
        assert!(
            t.player(B)
                .unwrap()
                .graveyard
                .contains(&t.find_object_by_stable_id(key).unwrap())
        );
    }
    note(&mut g, A, n);
    for owner in [B, A] {
        let x = permanent(&mut g, &c.def, owner);
        assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), n);
    }
}
fn power(c: &Case) {
    for n in [0, 6] {
        let mut g = game();
        g.set_draft_noted_highest_number(B, &c.name, 9);
        if n != 0 {
            g.set_draft_noted_highest_number(A, &c.name, n);
        }
        let ok = creature(&mut g, "Boundary", n as i32, 2);
        let no = creature(&mut g, "Above", n as i32 + 1, 2);
        for owner in [A, B] {
            let src = g.create_object_from_definition(&c.def, owner, BF);
            g.set_current_controller(src, A).unwrap();
            let ability = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(x) => Some(x),
                    _ => None,
                })
                .unwrap();
            let targets = compute_legal_targets(&g, &ability.choices[0], A, Some(src));
            assert!(targets.contains(&Target::Object(ok)));
            assert!(!targets.contains(&Target::Object(no)));
            g.push_to_stack(
                StackEntry::ability(src, A, ability.effects.clone())
                    .with_targets(vec![Target::Object(ok)]),
            );
            resolve(&mut g);
            assert!(g.is_tapped(ok));
            assert!(!g.is_tapped(no));
            g.untap(ok);
        }
    }
}
fn damage(c: &Case) {
    let mut g = game();
    g.set_draft_noted_highest_number(B, &c.name, 7);
    for n in [0, 12, 12] {
        if n > 0 {
            g.set_draft_noted_highest_number(A, &c.name, n);
        }
        let y = creature(&mut g, "Victim", 2, 15);
        let x = g.create_object_from_definition(&c.def, B, Zone::Stack);
        g.set_current_controller(x, A).unwrap();
        g.push_to_stack(StackEntry::new(x, A).with_targets(vec![Target::Object(y)]));
        resolve(&mut g);
        assert_eq!(g.damage_on(y), n);
    }
}
fn tracker(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let x = put(&mut g, &c.def, BF);
    let legal = |state: &GameState, d: Vec<(ObjectId, AttackTarget)>| {
        declare_attackers(&mut state.clone(), &mut CombatState::default(), d).is_ok()
    };
    let player = AttackTarget::Player;
    let walker = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(4)
        .build();
    let w = g.create_object_from_definition(&walker, D, BF);
    if c.id == 12205 {
        g.set_summoning_sick(x);
        g.record_draft_noted_player(A, &c.name, B);
        assert!(legal(&g, vec![]));
        g.remove_summoning_sickness(x);
        assert!(!legal(&g, vec![]));
        g.tap(x);
        assert!(legal(&g, vec![]));
        g.untap(x);
        let aura = g.create_object_from_definition(&named("pacifism", "Pacifism"), B, BF);
        assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
        g.refresh_continuous_state().unwrap();
        g.update_cant_effects();
        assert!(legal(&g, vec![]));
        assert!(!legal(&g, vec![(x, player(B))]));
        let mut t = game();
        t.turn.phase = Phase::Combat;
        t.turn.step = Some(Step::DeclareAttackers);
        let y = put(&mut t, &c.def, BF);
        t.remove_summoning_sickness(y);
        t.record_draft_noted_player(A, &c.name, B);
        t.create_object_from_definition(&named("ghostly-prison", "Ghostly Prison"), B, BF);
        t.refresh_continuous_state().unwrap();
        assert!(legal(&t, vec![]));
        return;
    }
    g.remove_summoning_sickness(x);
    if c.id == 12202 {
        g.record_draft_noted_player(A, &c.name, PlayerId(7));
    }
    assert!(!legal(&g, vec![]));
    for target in [player(B), player(C), AttackTarget::Planeswalker(w)] {
        assert!(legal(&g, vec![(x, target)]));
    }
    g.record_draft_noted_player(A, &c.name, B);
    assert!(legal(&g, vec![(x, player(B))]));
    assert!(!legal(&g, vec![(x, player(C))]));
    if c.id == 12203 {
        g.record_draft_noted_player(A, &c.name, C);
        let y = put(&mut g, &c.def, BF);
        g.remove_summoning_sickness(y);
        for target in [B, C, D] {
            assert_eq!(
                legal(&g, vec![(x, player(B)), (y, player(target))]),
                target != D
            );
        }
    }
}
fn colors(c: &Case) {
    use Color::*;
    let mut g = game();
    let chosen = ColorSet::from(White)
        .union(ColorSet::from(Red))
        .union(ColorSet::from(Green));
    g.set_draft_chosen_colors(B, &c.name, chosen);
    let body = |g: &mut GameState, colors: ColorSet| {
        let def = CardDefinitionBuilder::new(CardId::new(), "Color")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .color_indicator(colors)
            .build();
        g.create_object_from_definition(&def, B, BF)
    };
    let white = body(&mut g, ColorSet::from(White).union(ColorSet::from(Black)));
    let blue = body(&mut g, ColorSet::from(Blue));
    let plain = creature(&mut g, "Plain", 1, 1);
    let hand = put(&mut g, &c.def, Zone::Hand);
    fund(&mut g, "b");
    let can = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==hand))
    };
    assert!(!can(&g));
    fn destroy(e: &Effect) -> Option<ChooseSpec> {
        if let Some(d) = e.downcast_ref::<ironsmith::effects::DestroyEffect>() {
            return Some(d.spec.clone());
        }
        let mut found = None;
        e.visit_child_effects(&mut |child| {
            if found.is_none() {
                found = destroy(child);
            }
        });
        found
    }
    let spec = c
        .def
        .spell_effect
        .as_ref()
        .unwrap()
        .flattened_default_effects()
        .iter()
        .find_map(destroy)
        .unwrap();
    let src = g.create_object_from_definition(&c.def, B, Zone::Stack);
    let old = compute_legal_targets(&g, &spec, B, Some(src));
    assert!(old.contains(&Target::Object(white)));
    g.set_current_controller(src, A).unwrap();
    g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(white)]));
    assert!(compute_legal_targets(&g, &spec, A, Some(src)).is_empty());
    let mut t = g.clone();
    resolve(&mut t);
    assert!(t.battlefield.contains(&white));
    g.set_draft_chosen_colors(A, &c.name, chosen);
    let legal = compute_legal_targets(&g, &spec, A, Some(src));
    assert!(legal.contains(&Target::Object(white)));
    assert!(!legal.contains(&Target::Object(blue)));
    assert!(!legal.contains(&Target::Object(plain)));
    let combined = chosen.union(ColorSet::from(Blue));
    g.set_draft_chosen_colors(A, &c.name, combined);
    for x in [src, hand] {
        let choices = compute_legal_targets(&g, &spec, A, Some(x));
        assert!(choices.contains(&Target::Object(white)));
        assert!(choices.contains(&Target::Object(blue)));
        assert!(!choices.contains(&Target::Object(plain)));
    }
    resolve(&mut g);
    assert!(!g.battlefield.contains(&white));
    assert!(can(&g));
}
fn banner(c: &Case) {
    let mut g = game();
    let spy = c.name == "Spy Kit";
    let banner = if spy {
        named("noble-banneret", "Noble Banneret")
    } else {
        c.def.clone()
    };
    let src = g.create_object_from_definition(&banner, B, BF);
    g.set_current_controller(src, A).unwrap();
    g.record_draft_noted_name(B, "Noble Banneret", "Noble Banneret");
    let check = |g: &mut GameState, yes: bool, equipped: bool| {
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_has_static_ability_id(src, K::Lifelink), yes);
        assert_eq!(
            g.current_power(src),
            Some(3 + i32::from(yes) + i32::from(equipped))
        );
        assert_eq!(
            g.current_toughness(src),
            Some(3 + i32::from(yes) + i32::from(equipped))
        );
    };
    check(&mut g, false, false);
    if spy {
        g.record_draft_noted_name(A, "Smuggler Captain", "Noble Banneret");
        let equipment = put(&mut g, &c.def, BF);
        assert!(g.attach_object_to_target(equipment, AttachmentTarget::Object(src)));
        check(&mut g, false, true);
        put(&mut g, &simple("Grizzly Bears", 2), Zone::Library);
        g.record_draft_noted_name(A, "Noble Banneret", "Grizzly Bears");
        g.move_object_by_effect(equipment, Zone::Graveyard).unwrap();
        check(&mut g, false, false);
        let equipment = put(&mut g, &c.def, BF);
        assert!(g.attach_object_to_target(equipment, AttachmentTarget::Object(src)));
    } else {
        g.record_draft_noted_name(A, "Noble Banneret", "Noble Banneret");
    }
    check(&mut g, true, spy);
}
fn mana(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let colors = ColorSet::from(Color::Green)
            .union(ColorSet::from(Color::Red))
            .union(ColorSet::from(Color::Blue));
        g.set_draft_chosen_colors(B, &c.name, colors);
        if yes {
            g.set_draft_chosen_colors(A, &c.name, colors);
        }
        let x = g.create_object_from_definition(&c.def, B, BF);
        g.set_current_controller(x, A).unwrap();
        let offers = compute_legal_actions(&g, A).unwrap();
        let action = offers.iter().find_map(|a| match a {
            LegalAction::ActivateManaAbility {
                source,
                ability_index,
            } if *source == x => Some(*ability_index),
            _ => None,
        });
        if yes {
            assert!(action.is_some());
        }
        if let Some(i) = action {
            ironsmith::special_actions::perform_activate_mana_ability(&mut g, A, x, i, &mut First)
                .unwrap();
        }
        let pool = &g.player(A).unwrap().mana_pool;
        assert_eq!(pool.total(), u32::from(yes));
        assert_eq!(pool.red + pool.blue + pool.green, u64::from(yes));
    }
}
fn animus(c: &Case) {
    let mut g = game();
    let white = ColorSet::from(Color::White);
    let d = CardDefinitionBuilder::new(CardId::new(), "Flier")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .flying()
        .with_ability(Ability::static_ability(StaticAbility::hexproof_from(
            ObjectFilter::default().with_colors(white),
        )))
        .build();
    let card = put(&mut g, &d, Zone::OutsideGame);
    assert!(g.record_card_removed_from_draft(A, card, &c.name));
    for z in [Zone::Library, Zone::Graveyard, BF] {
        let x = put(&mut g, &c.def, z);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_has_static_ability_id(x, K::Flying), z == BF);
        if c.id == 2492 && z == BF {
            let abilities = g.current_abilities(x).unwrap();
            assert!(abilities.iter().any(|a|matches!(&a.kind,AbilityKind::Static(s) if s.hexproof_from_filter().is_some_and(|f|f.colors==Some(white)))));
        }
    }
}
struct Pick(Option<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        // Aether Searcher offers hand and library separately. Include both.
        if c.description == "Choose zones to search" {
            return c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.index)
                .collect();
        }
        First.decide_options(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, b: &BooleanContext) -> bool {
        b.can_accept
    }
    fn decide_number(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        if c.is_x_value && self.0.is_some_and(|x| g.exile.contains(&x)) {
            g.player(A).unwrap().mana_pool.total().min(c.max)
        } else {
            c.min
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        ids.sort_by_key(|id| Some(*id) != self.0);
        ids.truncate(1);
        ids
    }
}
fn search(c: &Case) {
    for allow in [true, false] {
        let mut g = game();
        let captain = c.id == 60347;
        let d = match (allow, c.id) {
            (false, 847) => CardDefinitionBuilder::new(CardId::new(), "Named")
                .card_types(vec![CardType::Land])
                .build(),
            (false, 849) => named("mandate-of-peace", "Mandate of Peace"),
            _ => simple("Named", 6),
        };
        let name = d.card.name.to_string();
        let id = put(&mut g, &d, Zone::Library);
        let stable = g.object(id).unwrap().stable_id;
        let decoy = put(&mut g, &simple("Decoy", 2), Zone::Library);
        g.record_draft_noted_name(B, &c.name, "Decoy");
        if allow || matches!(c.id, 847 | 849) {
            g.record_draft_noted_name(A, &c.name, name.as_str());
        }
        let src = permanent(&mut g, &c.def, B);
        queue(&mut g, src);
        if c.id == 844 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        resolve_stack_entry_with(&mut g, &mut Pick(Some(id)))
            .unwrap()
            .expect_complete();
        assert!(g.player(A).unwrap().library.contains(&decoy));
        let got = g.find_object_by_stable_id(stable).unwrap();
        if captain {
            assert_eq!(g.player(A).unwrap().hand.contains(&got), allow);
        } else {
            assert_eq!(g.stack.len(), usize::from(allow));
            if allow {
                assert_eq!(g.stack[0].object_id, got);
                resolve(&mut g);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(stable).unwrap())
                );
            }
        }
        if !allow {
            assert!(g.player(A).unwrap().library.contains(&got));
        }
    }
}
fn setup() -> GameState {
    let mut g = game();
    g.enable_conspiracy(vec![(A, vec![]), (B, vec![])]).unwrap();
    g
}
fn pool(g: &mut GameState, c: &Case, defs: &[CardDefinition]) -> (ObjectId, Vec<ObjectId>) {
    let src = put(g, &c.def, Zone::Library);
    let ids = defs
        .iter()
        .map(|d| put(g, d, Zone::OutsideGame))
        .collect::<Vec<_>>();
    if ids.len() > 1 {
        assert!(
            g.exile_drafted_cards_before_shuffle(A, src, 0, &ids[..2])
                .is_err()
        );
    }
    let out = g
        .exile_drafted_cards_before_shuffle(A, src, 0, &ids)
        .unwrap();
    assert_eq!(out.len(), ids.len());
    assert!(out.iter().all(|x| g.exile.contains(x)));
    (src, out)
}
fn arrive(g: &mut GameState, x: ObjectId) -> ObjectId {
    let receipt = g.move_object_with_etb_processing(x, BF).unwrap();
    assert!(!receipt.pending && receipt.programs.is_empty());
    receipt.original.into_result().unwrap().new_id
}
fn sorcery(name: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Sorcery])
        .mana_cost(ManaCost::from_generic(4))
        .with_spell_effect(vec![Effect::gain_life(3)])
        .build()
}
fn savant(c: &Case) {
    for yes in [true, false] {
        let mut g = setup();
        let mut d = sorcery("Prize");
        match c.id {
            3008 => {
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![M::X]));
                fund(&mut g, "3");
            }
            3010 if !yes => {
                d = named("mandate-of-peace", "Mandate of Peace");
            }
            3011 => {
                d.additional_cost = TotalCost::from_cost(ironsmith::costs::Cost::life(3));
                if !yes {
                    g.player_mut(A).unwrap().life = 2;
                }
            }
            _ => {}
        }
        let (src, first) = pool(&mut g, c, &[d]);
        let multiple = matches!(c.id, 3007 | 3009);
        let wanted = if multiple {
            let (_, other) = pool(&mut g, c, &[sorcery("Other")]);
            assert_eq!(g.exile.len(), 2);
            if yes { first[0] } else { other[0] }
        } else {
            first[0]
        };
        let name = g.object(wanted).unwrap().name.to_string();
        let id = arrive(&mut g, src);
        queue(&mut g, id);
        resolve_stack_entry_with(&mut g, &mut Pick(Some(wanted)))
            .unwrap()
            .expect_complete();
        assert!(g.exile.contains(&wanted));
        if !yes && matches!(c.id, 3010 | 3011) {
            assert!(g.stack.is_empty());
            continue;
        }
        assert_eq!(g.stack.len(), 1);
        let entry = &g.stack[0];
        assert_ne!(entry.object_id, wanted);
        assert_eq!(g.object(entry.object_id).unwrap().name, name);
        if c.id == 3008 {
            assert_eq!(entry.x_value.unwrap_or(0), 0);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
        }
        if c.id == 3010 {
            assert_eq!(
                g.cast_origin_snapshot(entry.object_id).unwrap().zone,
                Zone::Exile
            );
        }
        if c.id == 3011 {
            assert_eq!(g.player(A).unwrap().life, 17);
        }
        let before = g.player(A).unwrap().life;
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, before + 3);
    }
}
fn activate(g: &mut GameState, x: ObjectId, dm: &mut impl DecisionMaker) {
    g.turn.priority_player = Some(A);
    let a = compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .unwrap();
    act(g, A, a, dm).unwrap();
    assert!(g.stack.last().unwrap().is_ability);
}
fn chimera(c: &Case) {
    let mut g = setup();
    let d = CardDefinitionBuilder::new(CardId::new(), "Copy Me")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 7))
        .with_etb(vec![Effect::gain_life(4)])
        .build();
    let (src, ids) = pool(&mut g, c, &[d.clone(), d.clone(), d.clone(), d.clone()]);
    if c.id == 73672 {
        let (_, more) = pool(&mut g, c, &[d.clone(), d.clone(), d.clone()]);
        assert_eq!(more.len(), 3);
        assert_eq!(g.exile.len(), 7);
    }
    let id = arrive(&mut g, src);
    for _ in 0..5 {
        fund(&mut g, "1r");
        activate(&mut g, id, &mut First);
        resolve(&mut g);
        g.refresh_continuous_state().unwrap();
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(q.entries.is_empty());
        assert_eq!(g.current_power(id), Some(5));
        assert_eq!(g.player(A).unwrap().life, 20);
        assert!(ids.iter().all(|x| g.exile.contains(x)));
    }
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    g.turn.turn_number += 1;
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_toughness(id), Some(7));
    let new = g.move_object_by_effect(id, Zone::Hand).unwrap();
    assert_eq!(g.object(new).unwrap().name, "Volatile Chimera");
}
fn caller(c: &Case) {
    for n in [1, 3] {
        let mut g = setup();
        let (src, one) = pool(&mut g, c, &[simple("Small", 1)]);
        let (_, three) = pool(&mut g, c, &[simple("Big", 3)]);
        let id = arrive(&mut g, src);
        g.remove_summoning_sickness(id);
        fund(&mut g, if n == 1 { "1" } else { "3" });
        let wanted = if n == 1 { one[0] } else { three[0] };
        activate(&mut g, id, &mut Pick(Some(wanted)));
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        resolve(&mut g);
        let name = &g.object(wanted).unwrap().name;
        assert!(
            g.battlefield
                .iter()
                .any(|x| g.object(*x).unwrap().name == *name)
        );
        assert!(g.exile.contains(&wanted));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "counters" => counters(c),
        "power" => power(c),
        "damage" => damage(c),
        "tracker" => tracker(c),
        "colors" => colors(c),
        "banner" => banner(c),
        "mana" => mana(c),
        "animus" => animus(c),
        "search" => search(c),
        "savant" => savant(c),
        "chimera" => chimera(c),
        "caller" => caller(c),
        _ => panic!("unexpected draft scenario"),
    }
}

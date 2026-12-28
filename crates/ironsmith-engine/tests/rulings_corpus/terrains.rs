//! Land subtypes, basicness and printed mana costs are independent.
use super::myriad::fund;
use super::*;
use Subtype::{Forest, Gate, Island, Mountain, Plains, Swamp};
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ColorSet, CounterType, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    ability::ActivatedAbilityRuntimeExt,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::SelectOptionsContext,
    game_loop::{generate_and_queue_step_triggers, resolve_stack_entry_with},
    object::AttachmentTarget,
    special_actions::{SpecialAction, can_perform, perform, perform_activate_mana_ability},
};
const BASIC: [Subtype; 5] = [Plains, Island, Swamp, Mountain, Forest];
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn site(name: &str, types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Land])
        .subtypes(types.to_vec())
        .build()
}
fn land(g: &mut GameState, who: PlayerId, types: &[Subtype]) -> ObjectId {
    g.create_object_from_definition(&site("Test site", types), who, Zone::Battlefield)
}
fn color(t: Subtype) -> ManaSymbol {
    match t {
        Plains => ManaSymbol::White,
        Island => ManaSymbol::Blue,
        Swamp => ManaSymbol::Black,
        Mountain => ManaSymbol::Red,
        Forest => ManaSymbol::Green,
        _ => unreachable!(),
    }
}
fn outputs(g: &GameState, id: ObjectId, want: &[ManaSymbol]) {
    let mut got = vec![];
    for (i, a) in g.current_abilities(id).unwrap().iter().enumerate() {
        if let AbilityKind::Activated(action) = &a.kind {
            if action.is_runtime_mana_ability(g, id, A) {
                let mut copy = g.clone();
                copy.remove_summoning_sickness(id);
                copy.untap(id);
                perform_activate_mana_ability(&mut copy, A, id, i, &mut First).unwrap();
                let pool = &copy.player(A).unwrap().mana_pool;
                assert_eq!(pool.total(), 1);
                let sym = BASIC
                    .map(color)
                    .into_iter()
                    .chain([ManaSymbol::Colorless])
                    .find(|&s| pool.amount(s) == 1)
                    .unwrap();
                got.push(sym);
            }
        }
    }
    got.sort();
    got.dedup();
    let mut expected = want.to_vec();
    expected.sort();
    expected.dedup();
    assert_eq!(got, expected);
}
fn manaless(g: &mut GameState, basic: bool) -> ObjectId {
    let mut sups = vec![Supertype::Snow, Supertype::Legendary];
    if basic {
        sups.push(Supertype::Basic);
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Ancient passage")
        .card_types(vec![Artifact, Land])
        .supertypes(sups)
        .subtypes(vec![Gate])
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn attach(g: &mut GameState, id: ObjectId, host: ObjectId) {
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
    g.refresh_continuous_state().unwrap();
}
fn check_identity(g: &GameState, l: ObjectId, basic: bool) {
    assert_eq!(g.current_name(l).as_deref(), Some("Ancient passage"));
    assert_eq!(g.current_has_supertype(l, Supertype::Basic), basic);
    assert!(
        g.current_has_supertype(l, Supertype::Legendary)
            && g.current_has_supertype(l, Supertype::Snow)
    );
    assert!(g.current_has_card_type(l, Artifact) && g.current_has_card_type(l, Land));
}
fn blanket(c: &Case) {
    for first in [false, true] {
        let mut g = game();
        let l = manaless(&mut g, first);
        outputs(&g, l, &[]);
        let old = land(&mut g, A, &[Swamp]);
        let other = land(&mut g, B, &[Forest]);
        let forest = land(&mut g, A, &[Forest]);
        let x = g.create_object_from_definition(&named("Nightmare"), A, Zone::Battlefield);
        assert_eq!(g.current_power(x), Some(1));
        if !first {
            let aura =
                g.create_object_from_definition(&named("Spreading Seas"), A, Zone::Battlefield);
            attach(&mut g, aura, forest);
        }
        for _ in 0..2 {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            check_identity(&g, l, first);
            assert!(g.current_has_subtype(l, Gate) && g.current_has_subtype(l, Swamp));
            assert!(g.current_has_subtype(other, Swamp) && g.current_has_subtype(other, Forest));
            outputs(&g, l, &[color(Swamp)]);
            outputs(&g, old, &[color(Swamp)]);
            outputs(
                &g,
                forest,
                &[color(if first { Forest } else { Island }), color(Swamp)],
            );
            assert_eq!(g.current_power(x), Some(3));
        }
        if first {
            let aura =
                g.create_object_from_definition(&named("Spreading Seas"), A, Zone::Battlefield);
            attach(&mut g, aura, forest);
            outputs(&g, forest, &[color(Island)]);
            assert_eq!(g.current_power(x), Some(2));
        }
    }
}
struct Pick(bool);
impl DecisionMaker for Pick {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(x) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case("Island"))
        {
            for t in BASIC {
                assert!(
                    c.options
                        .iter()
                        .any(|o| o.legal && o.description.eq_ignore_ascii_case(&t.to_string()))
                );
            }
            assert!(
                !c.options
                    .iter()
                    .any(|o| o.legal && o.description.eq_ignore_ascii_case("Gate"))
            );
            self.0 = true;
            vec![x.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn change(c: &Case) {
    let n = c.name.as_str();
    let add = matches!(
        n,
        "Nylea's Presence"
            | "Stormtide Leviathan"
            | "Realmwright"
            | "Eluge, the Shoreless Sea"
            | "Sealock Monster"
            | "Navigator's Compass"
    );
    let all = matches!(
        n,
        "Terraformer" | "Elsewhere Flask" | "Realmwright" | "Stormtide Leviathan"
    );
    for basic in [true, false] {
        let mut g = game();
        let mut sups = vec![Supertype::Snow, Supertype::Legendary];
        if basic {
            sups.push(Supertype::Basic);
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Ancient passage")
            .card_types(vec![Land, Artifact])
            .subtypes(vec![Gate, Mountain])
            .supertypes(sups)
            .taps_for(ManaSymbol::Colorless)
            .with_tap_ability(vec![Effect::gain_life(2)])
            .build();
        let l = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let blank = land(&mut g, A, &[]);
        let opponent = land(&mut g, B, &[Forest]);
        outputs(&g, l, &[color(Mountain), ManaSymbol::Colorless]);
        let mut pick = Pick(false);
        let id = if n == "Convincing Mirage" {
            let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let key = g.object(src).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(l)]));
            resolve_stack_entry_with(&mut g, &mut pick)
                .unwrap()
                .expect_complete();
            g.find_object_by_stable_id(key).unwrap()
        } else if n == "Realmwright" {
            let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let key = g.object(src).unwrap().stable_id;
            let step = g
                .move_object_with_etb_processing_with_dm(src, Zone::Battlefield, &mut pick)
                .unwrap();
            assert!(!step.pending);
            g.find_object_by_stable_id(key).unwrap()
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            match n {
                "Contaminated Ground"
                | "Spreading Seas"
                | "Evil Presence"
                | "Lush Growth"
                | "Nylea's Presence" => attach(&mut g, src, l),
                "Stormtide Leviathan" => (),
                _ => {
                    let triggered = matches!(n, "Eluge, the Shoreless Sea" | "Sealock Monster");
                    let targets = if all { vec![] } else { vec![Target::Object(l)] };
                    stage(
                        &mut g,
                        src,
                        triggered,
                        usize::from(n == "Unstable Frontier"),
                        targets,
                    );
                    assert!(!g.current_has_subtype(l, Island));
                    assert!(g.chosen_land_type(src).is_none());
                    resolve_stack_entry_with(&mut g, &mut pick)
                        .unwrap()
                        .expect_complete();
                    if matches!(
                        n,
                        "Grixis Illusionist"
                            | "Pixie Illusionist"
                            | "Unstable Frontier"
                            | "Elsewhere Flask"
                            | "Terraformer"
                            | "Navigator's Compass"
                    ) {
                        assert!(pick.0, "choose at resolution");
                    }
                }
            }
            src
        };
        g.refresh_continuous_state().unwrap();
        check_identity(&g, l, basic);
        let want = match n {
            "Contaminated Ground" | "Evil Presence" | "Orcish Farmer" => vec![Swamp],
            "Gaea's Liege" => vec![Forest],
            "Lush Growth" => vec![Mountain, Forest, Plains],
            "Nylea's Presence" => BASIC.to_vec(),
            _ => vec![Island],
        };
        assert_eq!(g.current_has_subtype(l, Gate), add);
        let mut mana: Vec<_> = want.iter().copied().map(color).collect();
        if add {
            mana.extend([color(Mountain), ManaSymbol::Colorless]);
        }
        for t in BASIC {
            assert_eq!(
                g.current_has_subtype(l, t),
                want.contains(&t) || add && t == Mountain,
                "{t:?}"
            );
        }
        outputs(&g, l, &mana);
        assert_eq!(g.current_abilities(l).unwrap().iter().any(|a|matches!(&a.kind,AbilityKind::Activated(t) if !t.is_runtime_mana_ability(&g,l,A))),add);
        assert_eq!(g.current_has_subtype(blank, Island), all);
        assert_eq!(
            g.current_has_subtype(opponent, Island),
            n == "Stormtide Leviathan"
        );
        if matches!(n, "Eluge, the Shoreless Sea" | "Sealock Monster") {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::Cleanup);
            ironsmith::turn::execute_cleanup_step(&mut g);
            assert!(g.current_has_subtype(l, Island));
            if n.starts_with("Eluge") {
                g.remove_counters(l, CounterType::Flood, 1, None, None)
                    .unwrap();
                assert!(!g.current_has_subtype(l, Island));
            }
        }
    }
}
fn arbor(c: &Case) {
    let mut g = game();
    for z in [Zone::Library, Zone::Hand, Zone::Graveyard, Zone::Exile] {
        let id = g.create_object_from_definition(&c.def, A, z);
        assert_eq!(g.current_colors(id), Some(ColorSet::GREEN));
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(id).unwrap().stable_id;
    assert!(g.object(id).unwrap().mana_cost.is_none());
    let play = SpecialAction::PlayLand { card_id: id };
    assert!(
        !ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
    );
    perform(play, &mut g, A, &mut First).unwrap();
    assert!(g.stack.is_empty());
    let l = g.find_object_by_stable_id(key).unwrap();
    assert!(
        g.current_is_creature(l)
            && g.current_has_subtype(l, Forest)
            && g.current_has_subtype(l, Subtype::Dryad)
    );
    outputs(&g, l, &[color(Forest)]);
    let aura = g.create_object_from_definition(&named("Spreading Seas"), A, Zone::Battlefield);
    attach(&mut g, aura, l);
    assert!(
        g.current_is_creature(l)
            && g.current_has_subtype(l, Island)
            && !g.current_has_subtype(l, Forest)
            && g.current_has_subtype(l, Subtype::Dryad)
    );
    assert_eq!(g.current_colors(l), Some(ColorSet::GREEN));
    outputs(&g, l, &[color(Island)]);
    let mut d = c.def.clone();
    d.abilities
        .push(Ability::static_ability(StaticAbility::flash()));
    let next = g.create_object_from_definition(&d, A, Zone::Hand);
    g.turn.priority_player = Some(A);
    assert!(
        can_perform(
            &SpecialAction::PlayLand { card_id: next },
            &g,
            A,
            &mut First
        )
        .is_err()
    );
    if c.comment.starts_with("If a Dryad Arbor gains flash") {
        for who in [A, B] {
            let mut g = game();
            g.turn.active_player = who;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let normal = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let fast = g.create_object_from_definition(&d, A, Zone::Hand);
            if who == A {
                let mut main = g.clone();
                main.turn.phase = Phase::FirstMain;
                main.turn.step = None;
                can_perform(
                    &SpecialAction::PlayLand { card_id: fast },
                    &main,
                    A,
                    &mut First,
                )
                .unwrap();
            }
            assert!(
                can_perform(
                    &SpecialAction::PlayLand { card_id: normal },
                    &g,
                    A,
                    &mut First
                )
                .is_err()
            );
            assert_eq!(
                can_perform(
                    &SpecialAction::PlayLand { card_id: fast },
                    &g,
                    A,
                    &mut First
                )
                .is_ok(),
                who == A
            );
        }
    }
}
fn night(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Creature land")
        .card_types(vec![Land, Creature])
        .subtypes(vec![Gate, Forest, Subtype::Elf])
        .supertypes(vec![Supertype::Snow, Supertype::Basic])
        .color_indicator(ColorSet::GREEN.with(ironsmith::Color::Red))
        .power_toughness(PowerToughness::fixed(2, 2))
        .taps_for(ManaSymbol::Colorless)
        .with_ability(Ability::static_ability(StaticAbility::trample()))
        .build();
    let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let l = land(&mut g, B, &[Plains]);
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            source,
            A,
            EffectTarget::Specific(id),
            Modification::AddAbility(StaticAbility::flying()),
        )
        .until(Until::EndOfTurn),
    );
    spell(&mut g, c, vec![]);
    solve(&mut g);
    assert!(
        g.current_has_subtype(id, Swamp)
            && g.current_has_subtype(id, Subtype::Elf)
            && g.current_has_subtype(l, Swamp)
    );
    assert!(
        !g.current_has_subtype(id, Gate)
            && !g.current_has_subtype(id, Forest)
            && !g.current_has_subtype(l, Plains)
    );
    assert!(
        g.current_has_supertype(id, Supertype::Snow)
            && g.current_has_supertype(id, Supertype::Basic)
    );
    assert!(
        g.object_has_ability(id, &StaticAbility::flying())
            && !g.object_has_ability(id, &StaticAbility::trample())
    );
    assert_eq!(g.current_colors(id), Some(ColorSet::BLACK));
    outputs(&g, id, &[color(Swamp)]);
    let later = g.create_object_from_definition(&d, A, Zone::Battlefield);
    assert!(!g.current_has_subtype(later, Swamp));
    assert_eq!(g.current_colors(later), Some(d.card.colors()));
}
fn purify(c: &Case) {
    let mut g = game();
    let l = manaless(&mut g, false);
    let other = land(&mut g, B, &[Gate]);
    let d = CardDefinitionBuilder::new(CardId::new(), "Ancient vault")
        .card_types(vec![Land])
        .subtypes(vec![Gate])
        .supertypes(vec![Supertype::Legendary])
        .build();
    let in_lib = g.create_object_from_definition(&d, A, Zone::Library);
    let in_hand = g.create_object_from_definition(&d, A, Zone::Hand);
    let moon = g.create_object_from_definition(&named("Blood Moon"), B, Zone::Battlefield);
    assert!(g.current_has_subtype(l, Mountain));
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert!(g.current_has_subtype(other, Mountain));
    check_identity(&g, l, true);
    assert!(g.current_has_subtype(l, Gate));
    outputs(&g, l, &[]);
    assert!(
        g.current_has_supertype(in_lib, Supertype::Basic)
            && g.current_has_supertype(in_lib, Supertype::Legendary)
    );
    assert!(!g.current_has_supertype(in_hand, Supertype::Basic));
    assert!(BASIC.iter().all(|&t| !g.current_has_subtype(in_lib, t)));
    g.move_object_by_effect(moon, Zone::Exile).unwrap();
    let filter = ironsmith::ObjectFilter::default()
        .with_type(Land)
        .with_supertype(Supertype::Basic);
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::search_library_to_hand(filter, true)],
    ));
    solve(&mut g);
    assert_eq!(g.player(A).unwrap().hand.len(), 2);
}
fn fake(g: &mut GameState, p: PlayerId, ty: Subtype, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), &ty.to_string())
        .card_types(vec![Land])
        .taps_for(color(ty))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn count(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let ty = match n {
        "Nightmare" | "Cabal Coffers" | "Corrupt" => Swamp,
        "Spawn of Thraxes" => Mountain,
        "Kumena's Speaker" | "Tide Shaper" => Island,
        _ => Forest,
    };
    let p = if n == "Tide Shaper" { B } else { A };
    let other = if p == B { A } else { B };
    let spellcard = c.def.card.is_sorcery();
    let mut src = g.create_object_from_definition(
        &c.def,
        A,
        if spellcard || n == "Spawn of Thraxes" {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    if spellcard {
        let ts = match n {
            "Corrupt" => vec![Target::Player(B)],
            "Allied Strategies" => vec![Target::Player(A)],
            _ => vec![],
        };
        g.push_to_stack(StackEntry::new(src, A).with_targets(ts));
    } else if n == "Spawn of Thraxes" {
        let stable = g.object(src).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(src, A));
        solve(&mut g);
        src = g.find_object_by_stable_id(stable).unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|x| x.source == src);
        assert_eq!(q.entries.len(), 1);
        struct Opp;
        impl DecisionMaker for Opp {
            fn decide_targets(
                &mut self,
                _: &GameState,
                c: &ironsmith::decisions::context::TargetsContext,
            ) -> Vec<Target> {
                assert!(c.requirements[0].legal_targets.contains(&Target::Player(B)));
                vec![Target::Player(B)]
            }
        }
        ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Opp).unwrap();
    }
    fake(&mut g, p, ty, Zone::Battlefield);
    land(&mut g, other, &[ty]);
    let before = g.current_power(src);
    let d = if ty == Mountain { Plains } else { Mountain };
    let x = land(&mut g, p, &[ty, d]);
    land(&mut g, p, &[ty]);
    match n {
        "Kumena's Speaker" | "Tide Shaper" => {
            assert_eq!(g.current_power(src), Some(before.unwrap() + 1))
        }
        "Nightmare" | "Dungrove Elder" => {
            assert_eq!(before, Some(0));
            assert_eq!(g.current_power(src), Some(2));
            assert_eq!(g.current_toughness(src), Some(2));
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            assert_eq!(g.current_power(src), Some(1));
            if n == "Nightmare" {
                let mut zero = game();
                let id = zero.create_object_from_definition(&c.def, A, Zone::Battlefield);
                ironsmith::apply_state_based_actions(&mut zero).unwrap();
                assert!(!zero.battlefield.contains(&id));
            }
        }
        "Cabal Coffers" => {
            fund(&mut g, "2");
            perform_activate_mana_ability(&mut g, A, src, 0, &mut First).unwrap();
            assert_eq!(g.player(A).unwrap().mana_pool.black, 2);
        }
        "Allied Strategies" => {
            for _ in 0..5 {
                g.create_object_from_definition(&site("Draw", &[]), A, Zone::Library);
            }
            solve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), 2);
        }
        "Howl of the Night Pack" => {
            let before = g.battlefield.len();
            solve(&mut g);
            assert_eq!(g.battlefield.len(), before + 2);
        }
        "Corrupt" | "Spawn of Thraxes" => {
            solve(&mut g);
            assert_eq!(g.player(B).unwrap().life, 18);
            if n == "Corrupt" {
                assert_eq!(g.player(A).unwrap().life, 22);
            }
        }
        _ => unreachable!(),
    }
}
fn attack(g: &mut GameState, id: ObjectId) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.remove_summoning_sickness(id);
    let mut cm = ironsmith::CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut cm,
        &mut q,
        &[ironsmith::AttackerDeclaration {
            creature: id,
            target: ironsmith::AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(cm);
}
fn walk(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let id = if n == "Dryad's Favor" {
        let id = creature(&mut g, "Walker", 2, 3);
        attach(&mut g, src, id);
        id
    } else {
        src
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Blocker")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build();
    let blocker = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let ty = match n {
        "Dryad's Favor" => Forest,
        "Sheoldred, Whispering One" => Swamp,
        _ => Island,
    };
    let can =
        |g: &GameState| ironsmith::can_block(g.object(id).unwrap(), g.object(blocker).unwrap(), g);
    let harbor = n == "Harbor Serpent";
    g.remove_summoning_sickness(id);
    assert!(can(&g));
    if harbor {
        for _ in 0..4 {
            land(&mut g, A, &[Island]);
        }
        assert!(!ironsmith::can_attack(g.object(id).unwrap(), &g));
    }
    if !matches!(n, "Dryad Sophisticate" | "Stormtide Leviathan") {
        fake(&mut g, B, ty, Zone::Battlefield);
        assert!(can(&g));
    }
    let l = if n == "Stormtide Leviathan" {
        land(&mut g, B, &[Mountain])
    } else {
        land(&mut g, B, &[ty, Gate])
    };
    assert!(!can(&g));
    if harbor {
        attack(&mut g, id);
    }
    g.move_object_by_effect(l, Zone::Exile).unwrap();
    assert!(can(&g));
    if harbor {
        assert!(ironsmith::combat_state::is_attacking(
            g.combat.as_ref().unwrap(),
            id
        ));
    }
}
fn find(c: &Case) {
    let n = c.name.as_str();
    for allow in [false, true] {
        let mut g = game();
        let ty = if n == "Nature's Lore" { Forest } else { Plains };
        let unrestricted = matches!(n, "Primeval Titan" | "Expedition Map");
        if n == "Gift of Estates" {
            land(&mut g, B, &[]);
        }
        let mut keys = vec![];
        let types = if n == "Shard Convergence" {
            vec![Plains, Island, Swamp, Mountain]
        } else if n == "Gaea's Balance" {
            BASIC.to_vec()
        } else if n == "Slimefoot's Survey" {
            vec![Plains, Plains]
        } else {
            vec![ty]
        };
        for sub in types {
            let traits = if unrestricted {
                vec![Gate]
            } else if n == "Shard Convergence" {
                vec![sub, Forest]
            } else {
                vec![sub, Gate]
            };
            let d = if allow {
                site("Qualifying nonbasic", &traits)
            } else if unrestricted {
                CardDefinitionBuilder::new(CardId::new(), "Not land")
                    .card_types(vec![Artifact])
                    .build()
            } else {
                site(&sub.to_string(), &[Gate])
            };
            let x = g.create_object_from_definition(&d, A, Zone::Library);
            keys.push(g.object(x).unwrap().stable_id);
        }
        if c.def.card.is_sorcery() {
            spell(&mut g, c, vec![]);
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            stage(
                &mut g,
                src,
                !matches!(n, "Expedition Map" | "Perilous Forays"),
                0,
                vec![],
            );
        }
        solve(&mut g);
        for key in keys {
            let id = g.find_object_by_stable_id(key).unwrap();
            let expected = if !allow {
                Zone::Library
            } else if matches!(
                n,
                "Expedition Map" | "Gift of Estates" | "Shard Convergence"
            ) {
                Zone::Hand
            } else {
                Zone::Battlefield
            };
            assert_eq!(g.object(id).unwrap().zone, expected);
            if expected == Zone::Battlefield {
                assert_eq!(
                    g.is_tapped(id),
                    !matches!(n, "Nature's Lore" | "Gaea's Balance")
                );
            }
        }
    }
}
fn values(c: &Case) {
    let n = c.name.as_str();
    for zero in [false, true] {
        let mut g = game();
        let count = if n == "Oskar, Rubbish Reclaimer" {
            2
        } else {
            4
        };
        for i in 1..=count {
            let d = CardDefinitionBuilder::new(CardId::new(), "Other value")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(2, 3))
                .mana_cost(ManaCost::from_generic(i))
                .build();
            g.create_object_from_definition(&d, A, Zone::Graveyard);
        }
        let d = if zero {
            site("Zero", &[Forest])
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Duplicate")
                .card_types(vec![Artifact])
                .mana_cost(ManaCost::from_generic(1))
                .build()
        };
        let x = g.create_object_from_definition(&d, A, Zone::Graveyard);
        for _ in 0..4 {
            g.create_object_from_definition(&site("Draw", &[]), A, Zone::Library);
        }
        let available = |g: &GameState, id: ObjectId| {
            ironsmith::compute_legal_actions(g, A)
                .unwrap()
                .iter()
                .any(|a| {
                    matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                        || matches!(a,LegalAction::ActivateAbility{source,..} if *source==id)
                })
        };
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if matches!(n, "Graveyard Shift" | "Oskar, Rubbish Reclaimer") {
                Zone::Hand
            } else if n == "Tainted Indulgence" {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        match n {
            "Tainted Indulgence" => {
                g.push_to_stack(StackEntry::new(src, A));
                solve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 1 + usize::from(zero));
            }
            "Graveyard Shift" => {
                fund(&mut g, "4b");
                assert!(available(&g, src));
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                assert_eq!(available(&g, src), zero);
            }
            "Oskar, Rubbish Reclaimer" | "Sewer Crocodile" => {
                let oskar = n.starts_with("Oskar");
                fund(&mut g, if oskar { "ub" } else { "u" });
                assert_eq!(available(&g, src), zero);
                fund(&mut g, "3");
                assert!(available(&g, src));
            }
            "Sanguine Spy" => {
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                assert_eq!(
                    q.entries.iter().filter(|t| t.source == src).count(),
                    usize::from(zero)
                );
            }
            "All-Seeing Arbiter" => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Opponent")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(7, 7))
                    .build();
                let t = g.create_object_from_definition(&d, B, Zone::Battlefield);
                stage(&mut g, src, true, 1, vec![Target::Object(t)]);
                solve(&mut g);
                assert_eq!(g.current_power(t), Some(3 - i32::from(zero)));
            }
            _ => {
                let before = g.current_power(src).unwrap();
                g.move_object_by_effect(x, Zone::Exile).unwrap();
                let loss = if !zero {
                    0
                } else if n == "Snooping Newsie" {
                    1
                } else {
                    2
                };
                assert_eq!(g.current_power(src), Some(before - loss));
            }
        }
    }
}
fn reveal(c: &Case) {
    let n = c.name.as_str();
    for price in [0, 3] {
        let mut g = game();
        let eruption = n == "Cerebral Eruption";
        let prophet = n == "Twilight Prophet";
        let d = if price == 0 {
            site("Zero", &[Island])
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Positive")
                .card_types(vec![Artifact])
                .mana_cost(ManaCost::from_generic(price))
                .build()
        };
        let x = g.create_object_from_definition(&d, if eruption { B } else { A }, Zone::Library);
        let key = g.object(x).unwrap().stable_id;
        if eruption {
            spell(&mut g, c, vec![Target::Player(B)]);
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if prophet {
                g.grant_citys_blessing(A);
            }
            if n == "Ruin Raider" {
                attack(&mut g, src);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
            }
            stage(&mut g, src, true, 0, vec![]);
        }
        solve(&mut g);
        let found = g.find_object_by_stable_id(key).unwrap();
        if eruption {
            assert_eq!(g.player(B).unwrap().life, 20 - price as i32);
            assert_eq!(g.player(A).unwrap().hand.len(), usize::from(price == 0));
            assert!(g.player(B).unwrap().library.contains(&found));
        } else {
            assert!(g.player(A).unwrap().hand.contains(&found));
            assert_eq!(
                g.player(A).unwrap().life,
                if prophet {
                    20 + price as i32
                } else {
                    20 - price as i32
                }
            );
            assert_eq!(
                g.player(B).unwrap().life,
                if prophet { 20 - price as i32 } else { 20 }
            );
        }
    }
}
fn subtype(c: &Case) {
    let mut g = game();
    let n = c.name.as_str();
    let ty = match n {
        "Peak Eruption" => Mountain,
        "Dread Presence" => Swamp,
        _ => Forest,
    };
    if matches!(n, "Nissa's Defeat" | "Peak Eruption") {
        let wrong = fake(&mut g, B, ty, Zone::Battlefield);
        let right = land(&mut g, B, &[ty, Gate]);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(id),
            None,
        );
        assert!(req[0].legal_targets.contains(&Target::Object(right)));
        assert!(!req[0].legal_targets.contains(&Target::Object(wrong)));
        g.push_to_stack(StackEntry::new(id, A).with_targets(vec![Target::Object(right)]));
        solve(&mut g);
        assert!(!g.battlefield.contains(&right) && g.battlefield.contains(&wrong));
    } else if n == "Nimbus Maze" {
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        fake(&mut g, A, Island, Zone::Battlefield);
        fake(&mut g, A, Plains, Zone::Battlefield);
        for expected in [1, 2, 3] {
            let count = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..} if *source==id))
                .count();
            assert_eq!(count, expected);
            land(&mut g, A, &[if expected == 1 { Island } else { Plains }]);
        }
    } else {
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if n == "Reach of Branches" {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        for correct in [false, true] {
            let id = if correct {
                g.create_object_from_definition(&site("Dual", &[ty, Island]), A, Zone::Hand)
            } else {
                fake(&mut g, A, ty, Zone::Hand)
            };
            g.move_object_by_effect(id, Zone::Battlefield).unwrap();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.iter().filter(|t| t.source == src).count(),
                usize::from(correct)
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "blanket" => blanket(c),
        "arbor" => arbor(c),
        "change" => change(c),
        "night" => night(c),
        "purify" => purify(c),
        "walk" => walk(c),
        "count" => count(c),
        "reveal" => reveal(c),
        "values" => values(c),
        "find" => find(c),
        "subtype" => subtype(c),
        _ => unreachable!(),
    }
}

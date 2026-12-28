//! Attack-specific rules with explicit declaration and priority windows.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, ColorSet, CombatState, DecisionMaker,
    LegalAction, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    combat_state::{declare_blockers, is_blocked},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::BooleanContext,
    object::AttachmentTarget,
};
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn body(g: &mut GameState, p: PlayerId, abilities: Vec<StaticAbility>) -> ObjectId {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Combatant")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 8));
    for a in abilities {
        b = b.with_ability(Ability::static_ability(a));
    }
    let x = g.create_object_from_definition(&b.build(), p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
struct Exert(bool);
impl DecisionMaker for Exert {
    fn decide_boolean(&mut self, _: &GameState, ctx: &BooleanContext) -> bool {
        self.0 && ctx.can_accept
    }
}
fn declare(g: &mut GameState, ds: &[(ObjectId, AttackTarget)], accept: bool) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(id, target)| {
            g.remove_summoning_sickness(*id);
            AttackerDeclaration {
                creature: *id,
                target: target.clone(),
            }
        })
        .collect::<Vec<_>>();
    g.refresh_continuous_state().unwrap();
    ironsmith::game_loop::apply_attacker_declarations_with_dm(
        g,
        &mut combat,
        &mut q,
        &ds,
        &mut Exert(accept),
    )
    .unwrap();
    g.combat = Some(combat);
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue) {
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, q, &mut First).unwrap();
}
fn finish(g: &mut GameState) {
    for _ in 0..12 {
        if g.stack.is_empty() {
            return;
        }
        ironsmith::game_loop::resolve_stack_entry_with(g, &mut First)
            .unwrap()
            .expect_complete();
    }
    panic!("unexpected trigger loop")
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A).with_targets(targets));
    finish(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let source = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(source, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
use super::myriad::attacks;
use ironsmith::{
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decisions::context::TargetsContext,
};
fn activate(g: &mut GameState, src: ObjectId, p: PlayerId, targets: Vec<Target>) {
    let prog = g
        .current_abilities(src)
        .unwrap()
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a.effects.clone()),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(src, p, prog).with_targets(targets));
    finish(g);
}
fn aura(g: &mut GameState, c: &Case, x: ObjectId) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn curse(c: &Case) {
    for case in 0..3 {
        let mut g = game();
        let curse = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
        assert!(g.attach_object_to_target(curse, AttachmentTarget::Player(B)));
        let x = body(&mut g, A, vec![]);
        let y = body(&mut g, A, vec![]);
        let target = if case == 0 {
            AttackTarget::Planeswalker(walker(&mut g, B))
        } else {
            AttackTarget::Player(B)
        };
        let witnesses = [A, B].map(|p| {
            g.create_object_from_definition(&c.def, p, Zone::Library);
            let z = body(&mut g, p, vec![]);
            g.tap(z);
            z
        });
        let mut q = declare(&mut g, &[(x, target.clone()), (y, target)], false);
        let expected = if case == 0 {
            0
        } else if matches!(
            c.name.as_str(),
            "Curse of Predation" | "Curse of the Forsaken"
        ) {
            2
        } else {
            1
        };
        assert_eq!(
            q.entries.iter().filter(|e| e.source == curse).count(),
            expected
        );
        if case == 0
            || !matches!(
                c.name.as_str(),
                "Curse of Bounty"
                    | "Curse of Disturbance"
                    | "Curse of Vitality"
                    | "Curse of Opulence"
                    | "Curse of Verbosity"
            )
        {
            continue;
        }
        stack(&mut g, &mut q);
        assert_eq!(g.stack.len(), 1);
        if case == 2 {
            for id in [x, y] {
                g.move_object_by_effect(id, Zone::Exile).unwrap();
            }
        }
        let tokens = |g: &GameState, p| {
            g.battlefield
                .iter()
                .filter(|&&id| {
                    let o = g.object(id).unwrap();
                    g.current_controller(id) == Some(p)
                        && o.kind == ironsmith::ObjectKind::Token
                        && if c.name == "Curse of Disturbance" {
                            g.current_has_subtype(id, Subtype::Zombie)
                                && g.current_is_creature(id)
                                && g.current_power(id) == Some(2)
                                && g.current_toughness(id) == Some(2)
                        } else {
                            g.current_has_subtype(id, Subtype::Gold)
                                && g.current_has_card_type(id, CardType::Artifact)
                        }
                })
                .count()
        };
        for p in [A, B] {
            assert_eq!(tokens(&g, p), 0)
        }
        finish(&mut g);
        for (p, w) in [A, B].into_iter().zip(witnesses) {
            let gets = p == B || case == 1;
            match c.name.as_str() {
                "Curse of Bounty" => {
                    assert_eq!(g.is_tapped(w), !gets);
                    if case == 1 {
                        assert!(!g.is_tapped(x));
                        assert!(
                            g.combat
                                .as_ref()
                                .unwrap()
                                .attackers
                                .iter()
                                .any(|a| a.creature == x)
                        )
                    }
                }
                "Curse of Vitality" => {
                    assert_eq!(g.player(p).unwrap().life, if gets { 22 } else { 20 })
                }
                "Curse of Verbosity" => assert_eq!(g.player(p).unwrap().hand.len(), gets as usize),
                _ => assert_eq!(tokens(&g, p), gets as usize),
            }
        }
    }
}
fn force(c: &Case) {
    let mut g = game();
    let x = match c.scenario.as_str() {
        "spell" | "activated" => {
            let x = body(&mut g, A, vec![]);
            let t = if c.name == "Aggravate" {
                Target::Player(A)
            } else {
                Target::Object(x)
            };
            if c.scenario == "spell" {
                let s = g.create_object_from_definition(&c.def, B, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, B).with_targets(vec![t]));
                finish(&mut g);
            } else {
                let s = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
                activate(&mut g, s, B, vec![t]);
            }
            x
        }
        _ if c.name.starts_with("Skin Invasion") => {
            let x = body(&mut g, A, vec![]);
            aura(&mut g, c, x);
            x
        }
        _ if c.name.starts_with("Curse") => {
            let s = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
            body(&mut g, A, vec![])
        }
        _ if matches!(
            c.name.as_str(),
            "Avatar of Slaughter" | "Warmonger Hellkite" | "Hellraiser Goblin"
        ) =>
        {
            let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.tap(s);
            body(&mut g, A, vec![])
        }
        _ => g.create_object_from_definition(
            if c.name.starts_with("Town Gossipmonger") {
                &c.faces[1]
            } else {
                &c.def
            },
            A,
            Zone::Battlefield,
        ),
    };
    if c.name.starts_with("Town Gossipmonger") {
        let mut h = game();
        for face in &c.faces {
            h.register_linked_face_definition(face);
        }
        let id = h.create_object_from_definition(&c.def, A, Zone::Battlefield);
        h.tap(id);
        assert!(h.transform_permanent(id).unwrap());
        assert!(h.is_tapped(id));
    }
    if matches!(c.name.as_str(), "Valley Dasher" | "Zurgo Helmsmasher") {
        let mut h = game();
        h.turn.phase = Phase::NextMain;
        let late = h.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(!h.is_tapped(late));
        h.turn.active_player = B;
        let enemy = body(&mut h, B, vec![]);
        h.refresh_continuous_state().unwrap();
        assert!(ok(&h, enemy, late));
    }
    g.set_summoning_sick(x);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
    if g.object_has_ability(x, &StaticAbility::haste()) {
        assert!(attacks(&g, &[(x, B)]));
    } else {
        assert!(!attacks(&g, &[(x, B)]));
        assert!(attacks(&g, &[]));
    }
    g.remove_summoning_sickness(x);
    g.refresh_continuous_state().unwrap();
    assert!(attacks(&g, &[(x, B)]));
    assert!(!attacks(&g, &[]), "attack required");
    for mode in 0..3 {
        let mut h = g.clone();
        match mode {
            0 => h.tap(x),
            1 => change(
                &mut h,
                x,
                Modification::AddAbility(StaticAbility::cant_attack()),
            ),
            _ => {
                body(
                    &mut h,
                    B,
                    vec![StaticAbility::cant_attack_you_unless_controller_pays_per_attacker(1)],
                );
            }
        }
        h.refresh_continuous_state().unwrap();
        assert!(attacks(&h, &[]), "requirement waived {mode}");
        if mode != 2 {
            assert!(!attacks(&h, &[(x, B)]));
        }
    }
    if c.name == "Reckless Cohort" {
        let mut h = g.clone();
        h.create_object_from_definition(&c.def, A, Zone::Battlefield);
        h.refresh_continuous_state().unwrap();
        assert!(attacks(&h, &[]));
        assert!(attacks(&h, &[(x, B)]));
    }
    let w = walker(&mut g, B);
    declare(&mut g, &[(x, AttackTarget::Planeswalker(w))], false);
}
fn delirium(g: &mut GameState) {
    for ty in [
        CardType::Land,
        CardType::Instant,
        CardType::Sorcery,
        CardType::Artifact,
    ] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Grave")
            .card_types(vec![ty])
            .build();
        g.create_object_from_definition(&d, A, Zone::Graveyard);
    }
    g.refresh_continuous_state().unwrap();
}
fn vigil(c: &Case) {
    for lose in [false, true] {
        let mut g = game();
        let x = if matches!(c.name.as_str(), "Sentinel's Mark" | "Shining Armor") {
            body(&mut g, A, vec![])
        } else {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield)
        };
        let grant = |g: &mut GameState| match c.name.as_str() {
            "Aang, A Lot to Learn" => {
                let d = CardDefinitionBuilder::new(CardId::new(), "Lesson")
                    .card_types(vec![CardType::Sorcery])
                    .subtypes(vec![Subtype::Lesson])
                    .build();
                g.create_object_from_definition(&d, A, Zone::Graveyard)
            }
            "Sun-Crested Pterodon" => g.create_object_from_definition(&c.def, A, Zone::Battlefield),
            "Sentinel's Mark" | "Shining Armor" => {
                let z = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                assert!(g.attach_object_to_target(z, AttachmentTarget::Object(x)));
                z
            }
            "Inquisitor's Ox" => {
                delirium(g);
                x
            }
            _ => {
                activate(g, x, A, vec![]);
                x
            }
        };
        if lose
            && !matches!(
                c.name.as_str(),
                "Aang, A Lot to Learn"
                    | "Sun-Crested Pterodon"
                    | "Sentinel's Mark"
                    | "Shining Armor"
            )
        {
            continue;
        }
        let source = lose.then(|| grant(&mut g));
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.object_has_ability(x, &StaticAbility::vigilance()), lose);
        declare(&mut g, &[(x, AttackTarget::Player(B))], false);
        assert_eq!(g.is_tapped(x), !lose);
        if let Some(id) = source {
            g.move_object_by_effect(id, Zone::Exile).unwrap();
        } else {
            grant(&mut g);
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.object_has_ability(x, &StaticAbility::vigilance()), !lose);
        assert_eq!(g.is_tapped(x), !lose);
    }
}
fn ok(g: &GameState, x: ObjectId, b: ObjectId) -> bool {
    ironsmith::can_block(g.object(x).unwrap(), g.object(b).unwrap(), g)
}
fn block(g: &mut GameState, x: ObjectId, b: ObjectId) {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut state = g.combat.take().unwrap();
    declare_blockers(g, &mut state, vec![(b, x)]).unwrap();
    g.combat = Some(state);
}
fn evasion(c: &Case) {
    let mut g = game();
    let k = c.scenario.as_str();
    let x = match c.name.as_str() {
        "Bower Passage" => {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            body(&mut g, A, vec![])
        }
        "Skyblinder Staff" | "Treetop Bracers" | "Dust Corona" => {
            let x = body(&mut g, A, vec![]);
            aura(&mut g, c, x);
            x
        }
        "Hideous Visage" => {
            let x = body(&mut g, A, vec![]);
            change(
                &mut g,
                x,
                Modification::SetColors(
                    [ironsmith::Color::Red, ironsmith::Color::Black]
                        .into_iter()
                        .collect(),
                ),
            );
            spell(&mut g, c, vec![]);
            x
        }
        _ if k == "reach" => body(&mut g, B, vec![StaticAbility::flying()]),
        _ => g.create_object_from_definition(
            if c.id == 58794 || c.id == 62484 {
                &c.faces[1]
            } else {
                &c.def
            },
            A,
            Zone::Battlefield,
        ),
    };
    if k == "reach" {
        let b = body(&mut g, A, vec![]);
        assert!(!ok(&g, x, b));
        match c.name.as_str() {
            "Frog Tongue" => aura(&mut g, c, b),
            "Crossbow Ambush" => spell(&mut g, c, vec![]),
            _ => spell(&mut g, c, vec![Target::Object(b)]),
        }
        g.refresh_continuous_state().unwrap();
        assert!(g.object_has_ability(b, &StaticAbility::reach()));
        assert!(ok(&g, x, b));
        return;
    }
    g.player_mut(B).unwrap().life = 10;
    declare(&mut g, &[(x, AttackTarget::Player(B))], false);
    let b = match k {
        "power" => {
            let p = g.calculated_power(x).unwrap();
            let d = CardDefinitionBuilder::new(CardId::new(), "Equal")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(p, 8))
                .build();
            let b = g.create_object_from_definition(&d, B, Zone::Battlefield);
            assert!(ok(&g, x, b));
            block(&mut g, x, b);
            let buff = if matches!(c.id, 59182 | 62484) { b } else { x };
            g.add_counters(buff, CounterType::PlusOnePlusOne, 1)
                .unwrap();
            assert!(!ok(&g, x, b));
            b
        }
        "delirium" => {
            let b = body(&mut g, B, vec![]);
            block(&mut g, x, b);
            delirium(&mut g);
            assert!(g.object_has_ability(
                x,
                &if c.name == "Moorland Drifter" {
                    StaticAbility::flying()
                } else {
                    StaticAbility::menace()
                }
            ));
            b
        }
        "intimidate" => {
            let b = body(&mut g, B, vec![]);
            let d = CardDefinitionBuilder::new(CardId::new(), "Machine")
                .card_types(vec![CardType::Artifact, CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 4))
                .build();
            let artifact = g.create_object_from_definition(&d, B, Zone::Battlefield);
            assert!(ok(&g, x, artifact));
            for color in [ColorSet::BLUE, ColorSet::RED, ColorSet::BLACK] {
                change(&mut g, b, Modification::SetColors(color));
                assert_eq!(
                    ok(&g, x, b),
                    if color == ColorSet::BLUE {
                        false
                    } else if c.name == "Hideous Visage" {
                        true
                    } else {
                        (c.name == "Bladetusk Boar") == (color == ColorSet::RED)
                    }
                );
            }
            if c.name == "Bladetusk Boar" {
                change(&mut g, b, Modification::SetColors(ColorSet::RED))
            }
            block(&mut g, x, b);
            change(&mut g, x, Modification::SetColors(ColorSet::BLUE));
            assert!(!ok(&g, x, b));
            b
        }
        _ => {
            let r = body(&mut g, B, vec![StaticAbility::reach()]);
            let f = body(&mut g, B, vec![StaticAbility::flying()]);
            let n = body(&mut g, B, vec![]);
            assert_eq!(ok(&g, x, n), k == "ground");
            assert_eq!(ok(&g, x, r), k == "ground");
            assert_eq!(ok(&g, x, f), k == "air");
            let b = if k == "ground" { r } else { f };
            block(&mut g, x, b);
            if k == "ground" {
                change(&mut g, b, Modification::AddAbility(StaticAbility::flying()));
                assert!(!ok(&g, x, b));
            }
            b
        }
    };
    let combat = g.combat.as_ref().unwrap();
    assert!(is_blocked(combat, x));
    assert!(ironsmith::combat_state::is_blocking(combat, b));
}
struct Choose(ObjectId);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.0)]
    }
}
fn blocked(c: &Case) {
    let mut g = game();
    let x = if c.name == "Laccolith Rig" {
        let x = body(&mut g, A, vec![]);
        aura(&mut g, c, x);
        x
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    };
    let witness = body(&mut g, A, vec![]);
    let bs = [0, 1].map(|_| {
        body(
            &mut g,
            B,
            vec![StaticAbility::flying(), StaticAbility::first_strike()],
        )
    });
    let mut q = declare(&mut g, &[(x, AttackTarget::Player(B))], false);
    stack(&mut g, &mut q);
    finish(&mut g);
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = bs.map(|blocker| BlockerDeclaration {
        blocker,
        blocking: x,
    });
    ironsmith::game_loop::apply_blocker_declarations(&mut g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    let mut dm = Choose(witness);
    ironsmith::game_loop::put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), 1);
    if c.scenario == "laccolith" {
        let power = g.calculated_power(x).unwrap();
        ironsmith::game_loop::resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(g.damage_on(witness), power as u32);
        assert_eq!(g.damage_on(x), 0);
        assert_eq!(g.turn.step, Some(Step::DeclareBlockers));
    }
}
fn lure(c: &Case) {
    use ironsmith::{ManaCost, ManaSymbol, cost::TotalCost, target::ObjectFilter};
    let mut g = game();
    let x = if c.name == "Breaker of Armies" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    } else {
        let x = body(&mut g, A, vec![]);
        if c.name == "Lure" {
            aura(&mut g, c, x)
        } else {
            let s = g.create_object_from_definition(
                if c.name.contains("//") {
                    &c.faces[1]
                } else {
                    &c.def
                },
                A,
                Zone::Stack,
            );
            g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Object(x)]));
            finish(&mut g);
        }
        x
    };
    change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
    let y = body(&mut g, A, vec![]);
    let r = body(&mut g, B, vec![StaticAbility::reach()]);
    let b = body(&mut g, B, vec![]);
    let t = body(&mut g, B, vec![StaticAbility::reach()]);
    g.tap(t);
    body(
        &mut g,
        B,
        vec![StaticAbility::flying(), StaticAbility::cant_block()],
    );
    declare(
        &mut g,
        &[(x, AttackTarget::Player(B)), (y, AttackTarget::Player(B))],
        false,
    );
    g.turn.step = Some(Step::DeclareBlockers);
    let valid = |g: &GameState, ds| declare_blockers(g, &mut g.combat.clone().unwrap(), ds).is_ok();
    assert!(valid(&g, vec![(r, x), (b, y)]));
    assert!(!valid(&g, vec![(r, y)]));
    assert!(!valid(&g, vec![(r, x), (b, x)]));
    change(
        &mut g,
        x,
        Modification::AddAbility(StaticAbility::block_cost(
            ObjectFilter::creature(),
            ObjectFilter::source(),
            TotalCost::mana(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(1)]])),
            "Pay to block",
        )),
    );
    assert!(valid(&g, vec![(r, y)]));
}
fn sneak() {
    let d = subject(&json!({"route":"leonardo-cutting-edge","faces":["Leonardo, Cutting Edge"]}))
        .remove(0);
    for walker_target in [false, true] {
        let mut g = game();
        let x = body(&mut g, A, vec![]);
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let target = if walker_target {
            AttackTarget::Planeswalker(walker(&mut g, B))
        } else {
            AttackTarget::Player(B)
        };
        declare(&mut g, &[(x, target.clone())], false);
        g.turn.step = Some(Step::DeclareBlockers);
        g.combat.as_mut().unwrap().block_declaration_complete = true;
        fund(&mut g, "w");
        let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,
      LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..}if *spell_id==id)).unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        finish(&mut g);
        let combat = g.combat.as_ref().unwrap();
        assert_eq!(combat.attackers.len(), 1);
        let y = combat.attackers[0].creature;
        assert_eq!(g.object(y).unwrap().name, "Leonardo, Cutting Edge");
        assert_eq!(combat.attackers[0].target, target);
        assert!(g.is_tapped(y));
        assert!(!g.creature_attacked_this_turn(y));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "assign" => assign(c),
        "shared:sneak" => sneak(),
        "force" | "spell" | "activated" => force(c),
        "curse" => curse(c),
        "vigil" => vigil(c),
        "air" | "ground" | "power" | "reach" | "intimidate" | "delirium" => evasion(c),
        "lure" => lure(c),
        "blocked" | "laccolith" => blocked(c),
        _ => unreachable!(),
    }
}
fn assign(c: &Case) {
    let mut g = game();
    if c.name == "Char-Rumbler" {
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        activate(&mut g, x, A, vec![]);
        activate(&mut g, x, A, vec![]);
        assert_eq!(g.calculated_power(x), Some(1));
        declare(&mut g, &[(x, AttackTarget::Player(B))], false);
        let combat = g.combat.clone().unwrap();
        ironsmith::execute_combat_damage_step(&mut g, &combat, true);
        assert_eq!(g.player(B).unwrap().life, 19);
        activate(&mut g, x, A, vec![]);
        ironsmith::execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, 17);
        return;
    }
    if c.name.starts_with("Thrasta") {
        let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
            .card_types(vec![CardType::Planeswalker])
            .loyalty(2)
            .build();
        let w = g.create_object_from_definition(&d, B, Zone::Battlefield);
        if g.counter_count(w, CounterType::Loyalty) == 0 {
            g.add_counters(w, CounterType::Loyalty, 2).unwrap();
        }
        let x = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let b = if c.id == 68103 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Bear")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(3, 3))
                .build();
            Some(g.create_object_from_definition(&d, B, Zone::Battlefield))
        } else {
            change(
                &mut g,
                x,
                Modification::AddAbility(StaticAbility::deathtouch()),
            );
            None
        };
        declare(&mut g, &[(x, AttackTarget::Planeswalker(w))], false);
        if let Some(id) = b {
            block(&mut g, x, id);
        }
        let combat = g.combat.clone().unwrap();
        ironsmith::execute_combat_damage_step(&mut g, &combat, false);
        assert_eq!(g.player(B).unwrap().life, if b.is_some() { 18 } else { 15 });
        assert_eq!(g.counter_count(w, CounterType::Loyalty), 0);
        if let Some(id) = b {
            assert_eq!(g.damage_on(id), 3);
        }
        return;
    }
    let (p, t, marked, over) = match c.name.as_str() {
        "Everdawn Champion" => (4, 2, 0, 2),
        "Fog Bank" => (5, 2, 0, 3),
        "Temple Altisaur" => (5, 3, 1, 2),
        "City on Fire" | "Isengard Unleashed" | "Fiery Emancipation" => (3, 2, 6, 3),
        _ => (3, 2, 4, 2),
    };
    let d = CardDefinitionBuilder::new(CardId::new(), "Trampler")
        .card_types(vec![CardType::Creature])
        .mana_cost(ironsmith::ManaCost::from_generic(3))
        .power_toughness(PowerToughness::fixed(p, p))
        .with_ability(Ability::static_ability(StaticAbility::trample()))
        .build();
    let x = g.create_object_from_definition(&d, A, Zone::Battlefield);
    let b = if matches!(c.name.as_str(), "Everdawn Champion" | "Fog Bank") {
        g.create_object_from_definition(&c.def, B, Zone::Battlefield)
    } else {
        match c.name.as_str() {
            "Temple Altisaur" => {
                g.create_object_from_definition(&c.def, B, Zone::Battlefield);
            }
            "Inquisitor's Flail" => aura(&mut g, c, x),
            "Insult // Injury" | "Isengard Unleashed" => spell(&mut g, c, vec![]),
            _ => {
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            }
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Dinosaur")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Dinosaur])
            .power_toughness(PowerToughness::fixed(t, t))
            .build();
        g.create_object_from_definition(&d, B, Zone::Battlefield)
    };
    declare(&mut g, &[(x, AttackTarget::Player(B))], false);
    block(&mut g, x, b);
    let combat = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(&mut g, &combat, false);
    assert_eq!(g.player(B).unwrap().life, 20 - over);
    assert_eq!(g.damage_on(b), marked);
}

//! Choose an unequal split during announcement. In independent clones, make
//! each target illegal or both illegal without moving them from the battlefield.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState, DecisionMaker,
    Effect, LegalAction, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerQueue,
    decisions::context::{BooleanContext, DistributeContext, NumberContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Split {
    chosen: Vec<Target>,
    total: u32,
    x: u32,
    divided: bool,
}
impl Split {
    fn amounts(&self) -> Vec<(Target, u32)> {
        vec![(self.chosen[0], 1), (self.chosen[1], self.total - 1)]
    }
}
impl DecisionMaker for Split {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.min(c.max).max(c.min)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert_eq!(c.requirements.len(), 1);
        let req = &c.requirements[0];
        for t in &self.chosen {
            assert!(req.legal_targets.contains(t), "not offered {t:?}");
        }
        self.chosen.clone()
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        assert_eq!(c.total, self.total);
        assert_eq!(c.min_per_target, 1);
        assert_eq!(c.targets.len(), 2);
        self.divided = true;
        self.amounts()
    }
}
struct Resolve;
impl DecisionMaker for Resolve {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_distribute(&mut self, _: &GameState, _: &DistributeContext) -> Vec<(Target, u32)> {
        panic!("asked to redistribute on resolution")
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut Resolve)
        .unwrap()
        .expect_complete();
}
fn effect(g: &mut GameState, id: ObjectId, effects: Vec<Effect>) {
    g.push_to_stack(StackEntry::ability(id, A, effects));
    resolve(g)
}
fn shroud(g: &mut GameState, id: ObjectId) {
    use ironsmith::{
        EffectContext, EffectExecutor, Modification, Until, continuous::EffectTarget,
        effects::ApplyContinuousEffect,
    };
    ApplyContinuousEffect::new(
        EffectTarget::Specific(id),
        Modification::AddAbility(StaticAbility::shroud()),
        Until::EndOfTurn,
    )
    .execute(g, &mut EffectContext::new_default(id, A))
    .unwrap();
    g.refresh_continuous_state().unwrap();
}
fn unit(g: &mut GameState, p: PlayerId, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, t))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn cast(g: &mut GameState, c: &Case, dm: &mut Split, adventure: bool) -> ObjectId {
    let d = if adventure { &c.faces[1] } else { &c.def };
    let name = c.name.as_str();
    if c.id == 64081 {
        fund(g, "rrrrrrr");
    } else {
        for pip in d.card.mana_cost.as_ref().unwrap().pips() {
            let (symbol, n) = match pip[0] {
                ManaSymbol::Generic(n) => (ManaSymbol::Colorless, n as u32),
                ManaSymbol::X => (ManaSymbol::Colorless, dm.x),
                s => (s, 1),
            };
            g.player_mut(A).unwrap().mana_pool.add(symbol, n);
        }
        if name == "Fireball" {
            fund(g, "1");
        }
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let action = LegalAction::CastSpell {
        spell_id: id,
        casting_method: if adventure {
            CastingMethod::SplitOtherHalf
        } else {
            CastingMethod::Normal
        },
        from_zone: Zone::Hand,
    };
    assert!(
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .contains(&action),
        "missing cast action"
    );
    act(g, A, action, dm).unwrap();
    g.stack[0].object_id
}
fn activate(g: &mut GameState, c: &Case, k: &str, dm: &mut Split) -> ObjectId {
    let d = if c.name.starts_with("Ral, Monsoon") {
        &c.faces[1]
    } else {
        &c.def
    };
    let src = g.create_object_from_definition(d, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    if d.card.card_types.contains(&CardType::Planeswalker) {
        g.add_counters(src, CounterType::Loyalty, 8).unwrap();
    }
    match c.name.as_str() {
        "Skarrgan Hellkite" => {
            g.add_counters(src, PLUS, 1).unwrap();
            fund(g, "3r");
        }
        "The Earth Crystal" => fund(g, "4gg"),
        "Myojin of Towering Might" => {
            g.add_counters(src, CounterType::Indestructible, 1).unwrap();
        }
        "Living Inferno" => dm.total = g.current_power(src).unwrap() as u32,
        _ => (),
    }
    let index = d
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(k[1..].parse().unwrap())
        .unwrap()
        .0;
    act(
        g,
        A,
        LegalAction::ActivateAbility {
            source: src,
            ability_index: index,
        },
        dm,
    )
    .unwrap();
    src
}
fn trigger(g: &mut GameState, c: &Case, k: &str, dm: &mut Split) -> ObjectId {
    let n = c.name.as_str();
    let mut q = TriggerQueue::new();
    let mut src = g.create_object_from_definition(
        &c.def,
        A,
        if k == "etb" {
            Zone::Hand
        } else {
            Zone::Battlefield
        },
    );
    if k == "step" {
        if n == "Magmatic Core" {
            g.add_counters(src, CounterType::Age, 4).unwrap();
        }
        if n.starts_with("Lathiel,") {
            effect(g, src, vec![Effect::gain_life(5), Effect::lose_life(7)]);
        }
        let upkeep = n == "Court of Garenbrig";
        g.turn.phase = if upkeep {
            Phase::Beginning
        } else {
            Phase::Ending
        };
        g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
        ironsmith::generate_and_queue_step_triggers(g, &mut q);
    } else {
        if k == "etb" {
            src = g.move_object_by_effect(src, Zone::Battlefield).unwrap();
            if matches!(c.id, 3471 | 72725) {
                dm.chosen[1] = Target::Object(src);
            }
        } else {
            if n == "Quirion Beastcaller" {
                g.add_counters(src, PLUS, 4).unwrap();
            }
        }
        if dm.total == 0 {
            dm.total = g.current_power(src).unwrap() as u32;
        }
        if k == "dies" {
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        }
    }
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    src
}
fn even(g: &mut GameState, c: &Case, dm: &mut Split, ids: [ObjectId; 2]) {
    let catapult = c.name == "Dwarven Catapult";
    if catapult {
        dm.chosen = vec![Target::Player(B)];
    }
    cast(g, c, dm, false);
    assert!(!dm.divided && g.stack[0].target_distributions.is_empty());
    assert_eq!(g.stack[0].x_value, Some(5));
    let mut changed = g.clone();
    let extra = if catapult {
        Some(unit(&mut changed, B, 10))
    } else {
        shroud(&mut changed, ids[0]);
        None
    };
    resolve(g);
    resolve(&mut changed);
    for id in ids {
        assert_eq!(g.damage_on(id), 2);
    }
    if let Some(x) = extra {
        for id in [ids[0], ids[1], x] {
            assert_eq!(changed.damage_on(id), 1);
        }
    } else {
        assert_eq!(changed.damage_on(ids[0]), 0);
        assert_eq!(changed.damage_on(ids[1]), 5);
    }
}
pub(super) fn run(c: &Case) {
    let [k, kind, num]: [&str; 3] = c
        .scenario
        .split(':')
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let n = c.name.as_str();
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    let owner = if kind == "p" { A } else { B };
    let first = unit(&mut g, owner, if c.id == 52245 { 1 } else { 18 });
    let mut second = unit(&mut g, owner, 18);
    let mut dm = Split {
        chosen: vec![Target::Object(first), Target::Object(second)],
        total: num.parse().unwrap(),
        x: 3,
        divided: false,
    };
    if k == "even" {
        dm.x = 5;
        even(&mut g, c, &mut dm, [first, second]);
        return;
    }
    if n.starts_with("Shatterskull Smashing") {
        dm.x = if c.id == 58317 { 6 } else { 4 };
    }
    if matches!(n, "Meteor Shower" | "Meteor Swarm") {
        dm.x = 2;
    }
    let artifact = CardDefinitionBuilder::new(CardId::new(), "Fuel")
        .card_types(vec![CardType::Artifact])
        .build();
    let fuel = g.create_object_from_definition(&artifact, A, Zone::Battlefield);
    let mut watch = None;
    match n {
        "Hail of Arrows" | "Fire at Will" => {
            let mut combat = CombatState::default();
            for creature in [first, second] {
                combat.attackers.push(AttackerInfo {
                    creature,
                    target: AttackTarget::Player(A),
                });
            }
            g.combat = Some(combat);
        }
        "Undercity Upheaval" => {
            for _ in 0..4 {
                let d = CardDefinitionBuilder::new(CardId::new(), "Buried")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Graveyard);
            }
        }
        "Jaws of Stone" | "Ureni, the Song Unending" => {
            let land = CardDefinitionBuilder::new(CardId::new(), "Peak")
                .card_types(vec![CardType::Land])
                .subtypes(vec![Subtype::Mountain])
                .build();
            for _ in 0..4 {
                watch = Some(g.create_object_from_definition(&land, A, Zone::Battlefield));
            }
        }
        "Volcanic Wind" => {
            unit(&mut g, A, 3);
            unit(&mut g, B, 4);
        }
        "Monstrous Onslaught" | "Lukka, Bound to Ruin" => {
            watch = Some(creature(&mut g, "Strong", 4, 6));
        }
        "Ral, Monsoon Mage // Ral, Leyline Prodigy" => {
            let blue = CardDefinitionBuilder::new(CardId::new(), "Blue witness")
                .card_types(vec![CardType::Enchantment])
                .mana_cost(ironsmith::ManaCost::from_symbols(vec![ManaSymbol::Blue]))
                .build();
            g.create_object_from_definition(&blue, A, Zone::Battlefield);
            g.create_object_from_definition(&artifact, A, Zone::Library);
        }
        _ => (),
    }
    let src = match k {
        "s" | "adventure" | "copy" => cast(&mut g, c, &mut dm, k == "adventure"),
        "etb" | "dies" | "step" => trigger(&mut g, c, k, &mut dm),
        _ => activate(&mut g, c, k, &mut dm),
    };
    if matches!(c.id, 3471 | 72725) {
        second = src;
    }
    assert!(dm.divided, "no distribution before resolution");
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].targets, dm.chosen);
    assert_eq!(g.stack[0].target_distributions.len(), 1);
    assert_eq!(g.stack[0].target_distributions[0].allocations, dm.amounts());
    if k == "copy" {
        if c.id != 64081 {
            let mut changed = g.clone();
            let new = unit(&mut changed, B, 18);
            let mut retarget = Retarget([Target::Object(second), Target::Object(new)]);
            changed.push_to_stack(StackEntry::ability(
                fuel,
                A,
                vec![
                    Effect::with_id(0, Effect::copy_spell_n(ChooseSpec::SpecificObject(src), 1)),
                    Effect::may_choose_new_targets(ironsmith::effect::EffectId(0)),
                ],
            ));
            resolve_stack_entry_with(&mut changed, &mut retarget)
                .unwrap()
                .expect_complete();
            assert_eq!(changed.stack[0].targets, dm.chosen);
            assert_eq!(changed.stack[1].targets, retarget.0);
            assert_eq!(
                changed.stack[1].target_distributions[0].allocations,
                vec![(retarget.0[0], 1), (retarget.0[1], dm.total - 1)]
            );
            resolve(&mut changed);
            assert_eq!(changed.damage_on(first), 0);
            assert_eq!(changed.damage_on(second), 1);
            assert_eq!(changed.damage_on(new), dm.total - 1);
        }
        effect(
            &mut g,
            fuel,
            vec![Effect::copy_spell_n(ChooseSpec::SpecificObject(src), 1)],
        );
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[1].targets, dm.chosen);
        assert_eq!(g.stack[1].target_distributions[0].allocations, dm.amounts());
        resolve(&mut g);
        assert_eq!(g.damage_on(first), 1);
        assert_eq!(g.damage_on(second), dm.total - 1);
        resolve(&mut g);
        assert_eq!(g.damage_on(first), if c.id == 64081 { 8 } else { 2 });
        assert_eq!(
            g.damage_on(second),
            if c.id == 64081 {
                13
            } else {
                2 * (dm.total - 1)
            }
        );
        return;
    }
    // Change the input after announcement. Allocations stay locked in.
    if let Some(i) = watch {
        g.move_object_by_effect(i, Zone::Exile).unwrap();
    }
    let back = matches!(n, "Living Inferno" | "Ravenous Gigantotherium");
    if back {
        g.add_counters(src, PLUS, 4).unwrap();
        g.add_counters(second, PLUS, 2).unwrap();
    }
    if n == "Volcanic Wind" {
        unit(&mut g, A, 1);
    }
    if n == "Magmatic Core" {
        g.add_counters(src, CounterType::Age, 3).unwrap();
    }
    if n.starts_with("Lathiel,") {
        effect(&mut g, fuel, vec![Effect::gain_life(3)]);
    }
    for mask in 0..4 {
        let mut h = g.clone();
        for (i, id) in [first, second].into_iter().enumerate() {
            if mask & (1 << i) != 0 {
                shroud(&mut h, id);
            }
        }
        resolve(&mut h);
        for (i, id) in [first, second].into_iter().enumerate() {
            let valid = mask & (1 << i) == 0;
            let amt = if valid {
                if i == 0 { 1 } else { dm.total - 1 }
            } else {
                0
            };
            match kind {
                "b" => {
                    effect(
                        &mut h,
                        fuel,
                        vec![Effect::deal_damage(7, ChooseSpec::SpecificObject(id))],
                    );
                    assert_eq!(h.damage_on(id), 7 - amt, "prevention mask {mask}");
                }
                "d" => assert_eq!(h.damage_on(id), amt, "damage mask {mask}, slot {i}"),
                "p" => {
                    let scale = if matches!(n, "Biogenic Upgrade" | "The Earth Crystal") {
                        2
                    } else {
                        1
                    };
                    assert_eq!(
                        h.counter_count(id, PLUS),
                        scale * amt,
                        "counter mask {mask}, slot {i}"
                    );
                    if matches!(n, "Storm the Seedcore" | "Undercity Upheaval") {
                        assert_eq!(
                            h.object_has_ability(id, &StaticAbility::vigilance()),
                            mask != 3
                        );
                    }
                    if matches!(
                        n,
                        "Vivien, Arkbow Ranger" | "Myojin of Towering Might" | "Storm the Seedcore"
                    ) {
                        assert_eq!(
                            h.object_has_ability(id, &StaticAbility::trample()),
                            if n == "Storm the Seedcore" {
                                mask != 3
                            } else {
                                valid
                            }
                        );
                    }
                }
                "m" => assert_eq!(h.counter_count(id, CounterType::MinusOneMinusOne), amt),
                _ => unreachable!(),
            }
        }
        if back {
            assert_eq!(
                h.damage_on(src),
                u32::from(mask & 1 == 0) + 3 * u32::from(mask & 2 == 0)
            );
            if c.id == 52245 {
                ironsmith::apply_state_based_actions(&mut h).unwrap();
                assert_eq!(h.battlefield.contains(&first), mask & 1 != 0);
            }
        }
        if n == "Kuldotha Flamefiend" {
            assert_eq!(h.battlefield.contains(&fuel), mask == 3);
        }
        if n.starts_with("Ral, Monsoon") {
            assert_eq!(h.player(A).unwrap().hand.len(), usize::from(mask != 3));
        }
    }
}
struct Retarget([Target; 2]);
impl DecisionMaker for Retarget {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert_eq!(
            c.requirements.iter().map(|r| r.min_targets).sum::<usize>(),
            2
        );
        assert_eq!(
            c.requirements
                .iter()
                .map(|r| r.max_targets.unwrap())
                .sum::<usize>(),
            2
        );
        self.0.to_vec()
    }
    fn decide_distribute(&mut self, _: &GameState, _: &DistributeContext) -> Vec<(Target, u32)> {
        panic!("division cannot be changed when copying")
    }
}

//! Replacement and prevention interactions. Use the live damage executor with
//! real compiled replacement abilities; inspect results before state-based actions.
use super::*;
use ironsmith::decisions::context::SelectOptionsContext;
use ironsmith::effects::{DealDamageEffect, DealDistributedDamageEffect};
use ironsmith::events::DamageEvent;
use ironsmith::game_state::TargetDistribution;
use ironsmith::{
    ChoiceCount, ChooseSpec, DecisionMaker, EffectContext, EffectExecutor, ManaCost, ManaSymbol,
    ResolvedTarget, Subtype, Target,
};

const PLUS: CounterType = CounterType::PlusOnePlusOne;

fn put(g: &mut GameState, def: &CardDefinition, controller: PlayerId) -> ObjectId {
    g.create_object_from_definition(def, controller, Zone::Battlefield)
}

// The red, odd-cost creature qualifies for the Giant, Lizard, and counter
// filters. For spell-only abilities use a red instant on the stack instead.
fn emitter(g: &mut GameState, spell: bool) -> ObjectId {
    let builder = CardDefinitionBuilder::new(CardId::new(), "Damage source")
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Red]]));
    if spell {
        let d = builder.card_types(vec![CardType::Instant]).build();
        g.create_object_from_definition(&d, A, Zone::Stack)
    } else {
        let d = builder
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(4, 4))
            .subtypes(vec![Subtype::Giant, Subtype::Lizard])
            .build();
        let id = put(g, &d, A);
        g.add_counters(id, PLUS, 1);
        id
    }
}

fn hit(g: &mut GameState, source: ObjectId, n: i32, bypass: bool) {
    DealDamageEffect::new(n, ChooseSpec::SpecificPlayer(B))
        .with_unpreventable(bypass)
        .execute(g, &mut EffectContext::new_default(source, A))
        .unwrap();
}

fn lost(g: &GameState) -> i32 {
    20 - g.player(B).unwrap().life
}

fn cumulative(id: usize, controller: PlayerId, spell: bool, base: i32, expected: &[i32]) {
    let d = card(id);
    for (copies, &damage) in expected.iter().enumerate() {
        let mut g = game();
        for _ in 0..copies {
            put(&mut g, &d, controller);
        }
        let src = emitter(&mut g, spell);
        hit(&mut g, src, base, false);
        assert_eq!(lost(&g), damage, "{copies} copies");
    }
}

fn attributed(id: usize, spell: bool, modified: u32) {
    let d = card(id);
    for active in [false, true] {
        let mut g = game();
        if active {
            put(&mut g, &d, A);
        }
        let src = emitter(&mut g, spell);
        let outcome = DealDamageEffect::new(3, ChooseSpec::SpecificPlayer(B))
            .execute(&mut g, &mut EffectContext::new_default(src, A))
            .unwrap();
        let dealt: Vec<_> = outcome
            .events
            .iter()
            .filter_map(|e| e.downcast::<DamageEvent>())
            .map(|e| (e.source, e.amount))
            .collect();
        let amount = if active { modified } else { 3 };
        assert_eq!(lost(&g), amount as i32);
        assert_eq!(dealt, [(src, amount)]);
    }
}

fn divide(id: usize, spell: bool, modified: [u32; 2]) {
    let d = card(id);
    for active in [false, true] {
        let mut g = game();
        if active {
            put(&mut g, &d, A);
        }
        let src = emitter(&mut g, spell);
        let body = CardDefinitionBuilder::new(CardId::new(), "Recipient")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(1, 10))
            .build();
        let x = put(&mut g, &body, B);
        let y = put(&mut g, &body, B);
        let target = ChooseSpec::target(ChooseSpec::creature()).with_count(ChoiceCount::up_to(2));
        let announced = TargetDistribution {
            spec: target.clone(),
            range: 0..2,
            allocations: vec![(Target::Object(x), 2), (Target::Object(y), 3)],
        };
        let mut ctx = EffectContext::new_default(src, A)
            .with_targets(vec![ResolvedTarget::Object(x), ResolvedTarget::Object(y)])
            .with_target_distributions(vec![announced]);
        DealDistributedDamageEffect::new(5, target)
            .execute(&mut g, &mut ctx)
            .unwrap();
        assert!(ctx.target_distributions.is_empty());
        assert_eq!(
            [g.damage_on(x), g.damage_on(y)],
            if active { modified } else { [2, 3] }
        );
    }
}

// Exercise both legal choices, without assuming a particular presentation order.
struct Pick {
    index: usize,
    calls: usize,
}
impl DecisionMaker for Pick {
    fn decide_options(&mut self, _: &GameState, ctx: &SelectOptionsContext) -> Vec<usize> {
        assert_eq!(ctx.player, B);
        let legal: Vec<_> = ctx.options.iter().filter(|o| o.legal).collect();
        assert_eq!(legal.len(), 2);
        self.calls += 1;
        vec![legal[self.index].index]
    }
}

fn chosen_hit(g: &mut GameState, src: ObjectId, index: usize, n: i32) {
    let mut dm = Pick { index, calls: 0 };
    DealDamageEffect::new(n, ChooseSpec::SpecificPlayer(B))
        .execute(g, &mut EffectContext::new(src, A, &mut dm))
        .unwrap();
    assert_eq!(
        dm.calls, 1,
        "the recipient must get a choice of replacements"
    );
}

// One damage tests the boundary where applying Urza's Armor first prevents
// the entire event. Three also distinguishes doubling before/after prevention.
fn ordering(id: usize, spell: bool, expected_one: [i32; 2], expected_three: [i32; 2]) {
    let d = card(id);
    let armor = card(71798);
    for (amount, expected) in [(1, expected_one), (3, expected_three)] {
        let mut results = [0; 2];
        for (index, value) in results.iter_mut().enumerate() {
            let mut g = game();
            put(&mut g, &d, A);
            put(&mut g, &armor, B);
            let src = emitter(&mut g, spell);
            chosen_hit(&mut g, src, index, amount);
            *value = lost(&g);
        }
        results.sort();
        assert_eq!(results, expected, "original damage {amount}");
    }
}

fn on_creature(id: usize, initial: u32, normal: (u32, u32), unpreventable: (u32, u32)) {
    let d = card(id);
    for (bypass, expected) in [(false, normal), (true, unpreventable)] {
        let mut g = game();
        let body = put(&mut g, &d, B);
        let have = g.counter_count(body, PLUS);
        if have < initial {
            g.add_counters(body, PLUS, initial - have);
        }
        assert_eq!(g.counter_count(body, PLUS), initial);
        let src = emitter(&mut g, false);
        DealDamageEffect::new(2, ChooseSpec::SpecificObject(body))
            .with_unpreventable(bypass)
            .execute(&mut g, &mut EffectContext::new_default(src, A))
            .unwrap();
        assert_eq!(
            (g.damage_on(body), g.counter_count(body, PLUS)),
            expected,
            "unpreventable={bypass}"
        );
    }
}

fn floor(id: usize) {
    let d = card(id);
    for active in [false, true] {
        let mut g = game();
        if active {
            put(&mut g, &d, B);
        }
        let src = emitter(&mut g, false);
        hit(&mut g, src, 3, true);
        assert_eq!(lost(&g), 3);
        hit(&mut g, src, 18, true);
        assert_eq!(lost(&g), if active { 19 } else { 21 });
    }
}

#[test]
fn r2422() {
    divide(2422, true, [4, 6]);
}

#[test]
fn r2423() {
    cumulative(2423, A, false, 1, &[1, 2, 4, 8]);
}

#[test]
fn r2589() {
    divide(2589, false, [4, 6]);
}

#[test]
fn r2590() {
    ordering(2590, false, [0, 1], [4, 5]);
}

#[test]
fn r9277() {
    ordering(9277, false, [0, 1], [4, 5]);
}

#[test]
fn r9278() {
    divide(9278, false, [4, 6]);
}

#[test]
fn r9279() {
    attributed(9279, false, 6);
}

#[test]
fn r11548() {
    divide(11548, true, [6, 9]);
}

#[test]
fn r11549() {
    cumulative(11549, A, false, 1, &[1, 3, 9, 27]);
}

#[test]
fn r16981() {
    cumulative(16981, A, false, 1, &[1, 2, 4, 8, 16]);
}

#[test]
fn r16982() {
    ordering(16982, false, [0, 1], [4, 5]);
}

#[test]
fn r21866() {
    let d = card(21866);
    let giant = card(47861);
    let armor = card(71798);
    for redirect in [false, true] {
        let mut g = game();
        let src = put(&mut g, &d, A);
        if redirect {
            let target = put(&mut g, &giant, B);
            hit(&mut g, src, 3, false);
            assert_eq!((lost(&g), g.damage_on(target)), (0, 3));
        } else {
            put(&mut g, &armor, B);
            hit(&mut g, src, 3, false);
            assert_eq!(lost(&g), 3);
        }
    }
}

#[test]
fn r23576() {
    divide(23576, true, [6, 9]);
}

#[test]
fn r23577() {
    ordering(23577, false, [0, 2], [6, 8]);
}

#[test]
fn r23880() {
    cumulative(23880, A, true, 1, &[1, 2, 4, 8]);
}

#[test]
fn r24924() {
    floor(24924);
}

#[test]
fn r25464() {
    cumulative(25464, A, false, 2, &[2, 4, 8]);
}

#[test]
fn r25465() {
    attributed(25465, false, 6);
}

#[test]
fn r26547() {
    cumulative(26547, A, false, 14, &[14, 7, 3, 1]);
}

#[test]
fn r26548() {
    let ghosts = card(26548);
    let excruciator = card(21866);
    for active in [false, true] {
        let mut g = game();
        let src = put(&mut g, &excruciator, A);
        if active {
            put(&mut g, &ghosts, B);
        }
        hit(&mut g, src, 7, false);
        assert_eq!(lost(&g), if active { 3 } else { 7 });
    }
}

#[test]
fn r26951() {
    divide(26951, false, [4, 6]);
}

#[test]
fn r29195() {
    cumulative(29195, B, false, 3, &[3, 2, 1, 0]);
}

#[test]
fn r35065() {
    ordering(35065, false, [0, 1], [3, 3]);
}

#[test]
fn r35067() {
    attributed(35067, false, 4);
}

#[test]
fn r38569() {
    let leyline = card(38569);
    let giant = card(47861);
    let armor = card(71798);
    for redirect in [false, true] {
        let mut g = game();
        put(&mut g, &leyline, A);
        let src = emitter(&mut g, false);
        if redirect {
            let target = put(&mut g, &giant, B);
            hit(&mut g, src, 4, false);
            assert_eq!((lost(&g), g.damage_on(target)), (0, 4));
        } else {
            put(&mut g, &armor, B);
            hit(&mut g, src, 4, false);
            assert_eq!(lost(&g), 4);
        }
    }
}

#[test]
fn r41455() {
    ordering(41455, false, [0, 1], [3, 3]);
}

#[test]
fn r41456() {
    divide(41456, true, [3, 4]);
}

#[test]
fn r41457() {
    attributed(41457, false, 4);
}

#[test]
fn r46146() {
    on_creature(46146, 4, (0, 3), (2, 3));
}

#[test]
fn r46230() {
    ordering(46230, false, [0, 1], [4, 5]);
}

#[test]
fn r46240() {
    attributed(46240, false, 6);
}

#[test]
fn r47861() {
    let giant = card(47861);
    let mut outcomes = Vec::new();
    for index in 0..2 {
        let mut g = game();
        let x = put(&mut g, &giant, B);
        let y = put(&mut g, &giant, B);
        let src = emitter(&mut g, false);
        chosen_hit(&mut g, src, index, 8);
        assert_eq!(lost(&g), 0);
        outcomes.push((g.damage_on(x), g.damage_on(y)));
    }
    outcomes.sort();
    assert_eq!(outcomes, [(0, 8), (8, 0)]);
}

#[test]
fn r48689() {
    on_creature(48689, 3, (0, 2), (2, 2));
}

#[test]
fn r48982() {
    on_creature(48982, 0, (0, 2), (0, 2));
}

#[test]
fn r49574() {
    on_creature(49574, 6, (0, 4), (2, 4));
}

#[test]
fn r50503() {
    on_creature(50503, 5, (0, 3), (2, 3));
}

#[test]
fn r52042() {
    divide(52042, false, [4, 6]);
}

#[test]
fn r53047() {
    ordering(53047, true, [0, 1], [3, 3]);
}

#[test]
fn r53048() {
    divide(53048, true, [3, 4]);
}

#[test]
fn r53051() {
    attributed(53051, true, 4);
}

#[test]
fn r63140() {
    on_creature(63140, 0, (0, 2), (2, 0));
}

#[test]
fn r64460() {
    floor(64460);
}

#[test]
fn r69152() {
    ordering(69152, false, [0, 2], [4, 4]);
}

#[test]
fn r69154() {
    attributed(69154, false, 5);
}

#[test]
fn r70320() {
    ordering(70320, false, [0, 1], [4, 5]);
}

#[test]
fn r71058() {
    divide(71058, false, [4, 6]);
}

#[test]
fn r71205() {
    on_creature(71205, 3, (0, 2), (2, 2));
}

#[test]
fn r71798() {
    let armor = card(71798);
    for bypass in [false, true] {
        let mut g = game();
        put(&mut g, &armor, B);
        let src = emitter(&mut g, false);
        hit(&mut g, src, 3, bypass);
        assert_eq!(lost(&g), if bypass { 3 } else { 2 });
    }
}

#[test]
fn r72038() {
    ordering(72038, false, [0, 1], [3, 3]);
}

#[test]
fn r72040() {
    attributed(72040, false, 4);
}

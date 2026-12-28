//! Declaration events are distinct from entering attacking and dealing combat damage.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState, DecisionMaker,
    SelectObjectsContext, StaticAbility as S, Step, Subtype, TriggerQueue, Until,
    combat_state::{declare_attackers, get_attack_target, is_attacking},
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const C: PlayerId = PlayerId(2);
const P: CounterType = CounterType::PlusOnePlusOne;
fn table(n: usize) -> GameState {
    let mut g = GameState::new((0..n).map(|i| format!("Player {i}")).collect(), 40);
    g.turn.active_player = A;
    g.turn.turn_number = 2;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn named(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Battlefield);
    g.remove_summoning_sickness(x);
    x
}
fn marker(g: &mut GameState, p: PlayerId, t: T) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Marker")
        .card_types(vec![t])
        .build();
    place(g, &d, p)
}
fn stack(g: &mut GameState, mut q: TriggerQueue, id: ObjectId) -> usize {
    q.entries.retain(|e| e.source == id);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ready(g: &mut GameState) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.refresh_continuous_state().unwrap();
}
fn legal(g: &GameState, ds: &[(ObjectId, At)]) -> bool {
    let mut h = g.clone();
    ready(&mut h);
    declare_attackers(&mut h, &mut CombatState::default(), ds.to_vec()).is_ok()
}
fn attack(g: &mut GameState, ds: &[(ObjectId, At)]) -> TriggerQueue {
    ready(g);
    let mut combat = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = ds
        .iter()
        .map(|(x, t)| AttackerDeclaration {
            creature: *x,
            target: t.clone(),
        })
        .collect::<Vec<_>>();
    apply_attacker_declarations_with_dm(g, &mut combat, &mut q, &ds, &mut First).unwrap();
    g.combat = Some(combat);
    q
}
fn walker(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(10)
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, n: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: n.into(),
            toughness: n.into(),
            sublayer: PtSublayer::Setting,
        },
    );
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn fighter(g: &mut GameState, p: PlayerId, sub: Subtype) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Fighter")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .power_toughness(PowerToughness::fixed(3, 3))
        .build();
    place(g, &d, p)
}
fn named_a(g: &mut GameState, n: &str, r: &str) -> ObjectId {
    place(g, &named(n, r), A)
}
fn vanilla(g: &mut GameState) -> ObjectId {
    fighter(g, A, Subtype::Goblin)
}
fn go(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &ids.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
}
fn count(q: &TriggerQueue, id: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == id).count()
}
fn targets(g: &mut GameState, q: TriggerQueue, id: ObjectId, n: usize) {
    assert_eq!(stack(g, q, id), n);
    assert_eq!(g.stack.len(), n);
}
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
struct Pick {
    walker: bool,
    sac: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(s) = self.sac
            && c.candidates.iter().any(|x| x.legal && x.id == s)
        {
            return vec![s];
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if self.walker
            && let Some(x) = c.options.iter().find(|o| {
                o.legal && (o.description == "Witness" || o.description.contains("Attack Witness"))
            })
        {
            self.walker = false;
            return vec![x.index];
        }
        First.decide_options(g, c)
    }
}
fn finish(g: &mut GameState, mut dm: Pick) {
    let n = g.stack.len();
    for _ in 0..n {
        resolve_stack_entry_with(g, &mut dm)
            .unwrap()
            .expect_complete();
    }
    assert!(g.stack.is_empty());
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    finish(
        g,
        Pick {
            walker: false,
            sac: None,
        },
    );
}
fn token(c: &Case) {
    let adeline = matches!(c.id, 537 | 538 | 540 | 541 | 62296);
    let mut g = table(if adeline { 3 } else { 2 });
    let choice = matches!(
        c.id,
        541 | 2452
            | 4581
            | 8619
            | 9762
            | 22547
            | 26109
            | 26177
            | 29395
            | 29815
            | 30728
            | 32932
            | 33197
            | 34302
            | 35994
            | 36581
            | 38479
            | 40899
            | 44422
            | 59088
            | 59852
    );
    let w = choice.then(|| walker(&mut g, B));
    let s = place(&mut g, &c.def, A);
    let a = vanilla(&mut g);
    let observer = named_a(&mut g, "Druids' Repository", "druids-repository");
    let mut sac = None;
    let mut x = s;
    let mut n = 1;
    match c.id {
        537 | 538 | 540 | 541 => {
            x = a;
            n = 2;
        }
        62296 => n = 2,
        2449 | 2450 | 2452 | 26175 | 26177 | 40898 | 40899 => {
            x = a;
            if c.id == 2452 {
                g.add_counters(s, P, 1).unwrap();
                n = 2;
            }
        }
        4579 | 4581 | 36579 | 36581 => {
            for _ in 0..2 {
                filler(&mut g, A, T::Creature, Zone::Graveyard);
            }
            n = 2;
        }
        9761 | 9762 | 32931 | 32932 | 33196 | 33197 | 34299 | 34300 | 34302 | 59087 | 59088 => {
            x = a;
            attach(&mut g, s, a);
            if matches!(c.id, 32931 | 32932) {
                n = g.current_power(a).unwrap() as usize;
            }
        }
        29379 | 29381 | 29385 | 29387 | 29395 => {
            x = a;
            sac = Some(if c.id == 29387 {
                change(&mut g, s, Modification::AddCardTypes(vec![T::Artifact]));
                s
            } else {
                marker(&mut g, A, T::Artifact)
            });
        }
        29813 | 29815 | 30726 | 30727 | 30728 | 38478 | 38479 => n = 2,
        32916 | 32918 => {
            for t in [T::Land, T::Creature, T::Artifact, T::Instant] {
                filler(&mut g, A, t, Zone::Graveyard);
            }
        }
        44314 | 44317 | 44318 => {
            fighter(&mut g, B, Subtype::Goblin);
            fighter(&mut g, B, Subtype::Goblin);
            n = 2;
        }
        44421 | 44422 => x = fighter(&mut g, A, Subtype::Warrior),
        _ => {}
    }
    if matches!(c.id, 32918 | 34300) {
        named_a(&mut g, "Serra's Guardian", "serra-s-guardian");
    }
    let mut q = go(&mut g, &[x]);
    assert_eq!(count(&q, observer), 1);
    q.entries.retain(|e| e.source == s || e.source == x);
    assert_eq!(
        q.entries.len(),
        if matches!(c.id, 30726 | 30727 | 30728) {
            2
        } else {
            1
        }
    );
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    if c.id == 44314 {
        g.move_object_by_effect(s, Zone::Graveyard).unwrap();
    }
    if matches!(c.id, 22546 | 26107 | 29381 | 44318) {
        place(&mut g, &named("Propaganda", "propaganda"), B);
    }
    let before = g.battlefield.clone();
    for reverse in [false, true] {
        if reverse && c.id != 30727 {
            continue;
        }
        let mut h = g.clone();
        if reverse {
            h.stack.reverse();
        }
        finish(
            &mut h,
            Pick {
                walker: choice,
                sac,
            },
        );
        if let Some(payment) = sac {
            assert!(!h.battlefield.contains(&payment));
        }
        let ts = h
            .battlefield
            .iter()
            .copied()
            .filter(|t| !before.contains(t) && h.current_is_creature(*t))
            .collect::<Vec<_>>();
        assert_eq!(ts.len(), n);
        let co = h.combat.as_ref().unwrap();
        let mut destinations = vec![];
        for &t in &ts {
            assert!(is_attacking(co, t));
            assert!(!h.creature_attacked_this_turn(t));
            destinations.push(get_attack_target(co, t).unwrap().clone());
            assert_eq!(
                h.is_tapped(t),
                !matches!(c.id, 8618 | 8619 | 33196 | 33197 | 59087 | 59088)
            );
            if matches!(c.id, 44314 | 44317 | 44318) {
                assert_eq!(h.object(t).unwrap().name, c.name);
            }
            if matches!(c.id, 32918 | 34300) {
                assert!(h.object_has_ability(t, &S::vigilance()));
            }
        }
        if let Some(w) = w {
            assert!(destinations.contains(&At::Planeswalker(w)));
        }
        if adeline {
            assert!(destinations.contains(&At::Player(C)));
        }
        if c.id == 30727 {
            let power = h.current_power(ts[0]).unwrap();
            assert!(matches!(power, 1 | 2));
            if reverse {
                let mut original = g.clone();
                resolve(&mut original);
                let other = original
                    .battlefield
                    .iter()
                    .find(|t| !before.contains(t))
                    .unwrap();
                assert_eq!(original.current_power(*other).unwrap() + power, 3);
            }
        }
        let post = drain(&mut h);
        assert_eq!(count(&post, observer), 0);
    }
}
fn alone(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    let y = vanilla(&mut g);
    let x = match c.id {
        39967 | 33528 | 41217 => s,
        3746 => fighter(&mut g, A, Subtype::Warrior),
        24049 => fighter(&mut g, A, Subtype::Sliver),
        _ => vanilla(&mut g),
    };
    if matches!(c.id, 21243 | 52520) {
        attach(&mut g, s, x);
    }
    let extra = if matches!(c.id, 21243 | 41217 | 28344 | 39967) {
        Some(named_a(
            &mut g,
            "Adeline, Resplendent Cathar",
            "adeline-resplendent-cathar",
        ))
    } else {
        None
    };
    if matches!(c.id, 21243 | 41217) {
        assert!(!legal(&g, &[(x, At::Player(B)), (y, At::Player(B))]));
    } else {
        let mut h = g.clone();
        let q = go(&mut h, &[x, y]);
        assert_eq!(count(&q, s), usize::from(c.id == 52520));
    }
    let p = g.current_power(x).unwrap();
    let mut q = go(&mut g, &[x]);
    if let Some(id) = extra {
        assert_eq!(stack(&mut g, q.clone(), id), 1);
        resolve(&mut g);
        assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
        assert!(is_attacking(g.combat.as_ref().unwrap(), x));
        q.entries.retain(|e| e.source != id);
    }
    let n = match c.id {
        21243 | 41217 => 0,
        24049 | 52520 => 2,
        63551 => 3,
        _ => 1,
    };
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    if c.id == 3746 {
        fighter(&mut g, A, Subtype::Samurai);
    }
    let before = g.battlefield.len();
    resolve(&mut g);
    match c.id {
        3746 | 24049 | 63551 | 39967 => assert_eq!(
            g.current_power(x),
            Some(p + if c.id == 3746 { 3 } else { n as i32 })
        ),
        28344 => assert!(
            g.object_has_ability(x, &S::lifelink()) && g.object_has_ability(x, &S::deathtouch())
        ),
        33528 => assert_eq!(g.battlefield.len(), before + 1),
        52520 => {
            assert!(g.object_has_ability(x, &S::deathtouch()));
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        _ => assert!(is_attacking(g.combat.as_ref().unwrap(), x)),
    }
}
fn arahbo(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    if c.id == 2816 {
        let a = named_a(&mut g, "Leonin Warleader", "leonin-warleader");
        let q = go(&mut g, &[a]);
        assert_eq!(count(&q, s), 1);
        targets(&mut g, q, a, 1);
        resolve(&mut g);
        assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 3);
        assert_eq!(count(&drain(&mut g), s), 0);
        return;
    }
    let x = fighter(&mut g, A, Subtype::Cat);
    let y = fighter(&mut g, A, Subtype::Cat);
    let ds = if c.id == 2817 { vec![x, y] } else { vec![x] };
    let q = go(&mut g, &ds);
    targets(&mut g, q, s, ds.len());
    fund(&mut g, "2ggww");
    resolve(&mut g);
    if c.id == 2819 {
        g.move_object_by_effect(s, Zone::Graveyard).unwrap();
    }
    for a in ds {
        assert_eq!(g.current_power(a), Some(6));
        assert!(g.object_has_ability(a, &S::trample()));
    }
}
fn counts(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    let k = match c.id {
        4328 => Subtype::Aurochs,
        17167 => Subtype::Pirate,
        19153 => Subtype::Elf,
        11011 => Subtype::Rat,
        _ => Subtype::Goblin,
    };
    let a = fighter(&mut g, A, k);
    let b = fighter(&mut g, A, k);
    let y = fighter(&mut g, A, Subtype::Human);
    if c.id == 58233 {
        for t in [a, b] {
            change(&mut g, t, Modification::AddSubtypes(vec![Subtype::Warrior]));
        }
    }
    let mut ids = vec![a, b, y];
    if c.id == 48156 {
        ids.extend([vanilla(&mut g), vanilla(&mut g)]);
    } else if !matches!(c.id, 38877 | 58233) {
        ids.push(s);
    }
    let before = g.current_power(s);
    let q = go(&mut g, &ids);
    targets(&mut g, q, s, if c.id == 58233 { 3 } else { 1 });
    if !matches!(c.id, 48156 | 58233) {
        g.move_object_by_effect(b, Zone::Graveyard).unwrap();
        assert!(!is_attacking(g.combat.as_ref().unwrap(), b));
    }
    if c.id == 37251 {
        g.untap(a);
    }
    resolve(&mut g);
    match c.id {
        19153 => assert_eq!(g.player(A).unwrap().life, 22),
        48156 => assert_eq!(g.player(A).unwrap().life, 25),
        75465 => assert_eq!(g.player(A).unwrap().life, 23),
        38877 => {
            assert_eq!(g.damage_on(a), 2);
            assert_eq!(g.damage_on(y), 2);
        }
        58233 => {
            assert_eq!(g.current_power(a), Some(4));
            assert_eq!(g.current_power(y), Some(3));
        }
        _ => {
            assert_eq!(
                g.current_power(s),
                Some(
                    before.unwrap()
                        + if matches!(c.id, 1432 | 11011 | 55076) {
                            3
                        } else {
                            1
                        }
                )
            );
            if c.id == 11011 {
                assert!(g.object_has_ability(s, &S::trample()));
            }
        }
    }
}
fn declared(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, if c.id == 40101 { B } else { A });
    let a = vanilla(&mut g);
    let b = vanilla(&mut g);
    let y = fighter(&mut g, A, Subtype::Human);
    let w = walker(&mut g, B);
    let mut ds = vec![
        (a, At::Player(B)),
        (b, At::Player(C)),
        (y, At::Planeswalker(w)),
    ];
    if matches!(c.id, 10300 | 10301 | 51630 | 51631 | 51632 | 40102) {
        for x in [a, b] {
            set(&mut g, x, 1);
        }
    }
    if c.id == 40101 {
        set(&mut g, a, 4);
    }
    if c.id == 2591 {
        filler(&mut g, A, T::Land, Zone::Hand);
    }
    if c.id == 40102 {
        ds[1].1 = At::Player(B);
    }
    let q = attack(&mut g, &ds);
    let n = match c.id {
        2591 | 5783 | 18760 | 30526 => 3,
        40101 => 1,
        _ => 2,
    };
    targets(&mut g, q, s, n);
    match c.id {
        40101 => set(&mut g, a, 1),
        40102 | 10301 | 51632 => set(&mut g, a, 5),
        51630 => {
            g.move_object_by_effect(a, Zone::Graveyard).unwrap();
        }
        75508 => return,
        _ => {}
    }
    resolve(&mut g);
    match c.id {
        2591 => {
            assert_eq!(g.player(A).unwrap().life, 37);
            for x in [a, b, y] {
                assert_eq!(g.current_power(x), Some(5));
            }
        }
        18760 => assert_eq!(g.counter_count(s, CounterType::Charge), 3),
        5783 => assert_eq!(g.counter_count(s, CounterType::Quest), 3),
        40101 => {
            assert_eq!(g.player(A).unwrap().life, 38);
            assert_eq!(g.player(B).unwrap().life, 42);
        }
        40102 => assert!(g.object_has_ability(a, &S::skulk())),
        _ => {
            assert_eq!(g.player(B).unwrap().life, 39);
            assert_eq!(g.player(C).unwrap().life, 39);
            assert_eq!(
                g.counter_count(w, CounterType::Loyalty),
                if c.id == 30526 { 9 } else { 10 }
            );
        }
    }
}
fn players(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let w = walker(&mut g, B);
    let [x, y, z, a] = std::array::from_fn(|_| fighter(&mut g, A, Subtype::Demon));
    let q = attack(
        &mut g,
        &[
            (x, At::Player(B)),
            (y, At::Player(B)),
            (z, At::Player(C)),
            (a, At::Planeswalker(w)),
        ],
    );
    assert_eq!(count(&q, s), 2);
    if c.id == 39494 {
        targets(&mut g, q, s, 2);
        resolve(&mut g);
        assert_eq!(g.counter_count(s, CounterType::Charge), 2);
    }
}
fn walkers(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, B);
    let [x, y, z, a] = std::array::from_fn(|_| vanilla(&mut g));
    let [w, v, u] = std::array::from_fn(|_| walker(&mut g, B));
    let q = attack(
        &mut g,
        &[
            (x, At::Planeswalker(w)),
            (y, At::Planeswalker(w)),
            (z, At::Planeswalker(v)),
            (a, At::Player(B)),
        ],
    );
    let n = match c.id {
        42150 | 42152 => 1,
        46118 => 2,
        _ => 4,
    };
    targets(&mut g, q, s, n);
    if c.id == 39681 {
        return;
    }
    resolve(&mut g);
    match c.id {
        42150 | 42152 => {
            for id in [w, v, u] {
                assert_eq!(g.counter_count(id, CounterType::Loyalty), 11);
            }
        }
        46118 => {
            assert_eq!(g.player(A).unwrap().life, 16);
            assert_eq!(g.player(B).unwrap().life, 24);
        }
        _ => assert_eq!(g.counter_count(s, P), 4),
    }
}
fn equipment(c: &Case) {
    let mut g = game();
    let s = place(&mut g, &c.def, A);
    let a = vanilla(&mut g);
    let b = vanilla(&mut g);
    let y = vanilla(&mut g);
    fighter(&mut g, B, Subtype::Human);
    for x in [a, a, b] {
        let eq = named_a(&mut g, "Bonesplitter", "bonesplitter");
        attach(&mut g, eq, x);
    }
    if c.id == 53777 {
        let aura = named_a(&mut g, "Holy Strength", "holy-strength");
        attach(&mut g, aura, a);
    }
    let q = go(&mut g, &[a, b, y]);
    assert_eq!(count(&q, s), 2);
    if c.id == 53777 {
        targets(&mut g, q, s, 2);
        resolve(&mut g);
        assert!(g.object_has_ability(a, &S::double_strike()));
        assert!(!g.object_has_ability(y, &S::double_strike()));
    }
}
fn hit_queue(g: &mut GameState, first: bool) -> TriggerQueue {
    let state = g.combat.clone().unwrap();
    let e = ironsmith::execute_combat_damage_step(g, &state, first);
    assert!(!e.is_empty());
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &e, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn hits(c: &Case) {
    let mut g = table(3);
    let s = place(&mut g, &c.def, A);
    let ty = match c.id {
        1535 | 22420 | 45016 => Subtype::Faerie,
        2581 | 2582 => Subtype::Rogue,
        30779 => Subtype::Ninja,
        31461 => Subtype::Zombie,
        77022 | 77023 => Subtype::Dragon,
        69299 => Subtype::Wolf,
        _ => Subtype::Goblin,
    };
    let [x, y, z] = std::array::from_fn(|_| fighter(&mut g, A, ty));
    if matches!(c.id, 67857 | 58217) {
        for a in [x, y, z] {
            change(&mut g, a, Modification::AddCardTypes(vec![T::Artifact]));
        }
    }
    if c.id == 23860 {
        for a in [x, y, z] {
            g.add_counters(a, P, 1).unwrap();
        }
        for p in [B, C] {
            filler(&mut g, p, T::Creature, Zone::Graveyard);
        }
    }
    if c.id == 1535 {
        for p in [B, C] {
            fighter(&mut g, p, Subtype::Human);
        }
    }
    let mut ds = vec![(x, At::Player(B)), (y, At::Player(B)), (z, At::Player(C))];
    let twice = matches!(c.id, 31461 | 36339 | 63035 | 67857 | 77022);
    if twice {
        ds[2].1 = At::Player(B);
        change(&mut g, x, Modification::AddAbility(S::first_strike()));
    }
    if matches!(c.id, 345 | 56886) {
        set(&mut g, s, 5);
        ds.push((s, At::Player(B)));
    }
    if c.id == 2582 {
        let a = vanilla(&mut g);
        ds.push((a, At::Player(B)));
        for p in [B, C] {
            for _ in 0..15 {
                filler(&mut g, p, T::Land, Zone::Library);
            }
        }
    }
    attack(&mut g, &ds);
    if twice {
        assert_eq!(count(&hit_queue(&mut g, true), s), 1);
    }
    let q = hit_queue(&mut g, false);
    let n = match c.id {
        345 | 56886 => 1,
        12096 | 38002 | 52667 | 58217 | 69299 => 3,
        _ if twice => 1,
        _ => 2,
    };
    assert_eq!(count(&q, s), n);
    if c.id == 2582 {
        targets(&mut g, q, s, 2);
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().graveyard.len(), 8);
        assert_eq!(g.player(C).unwrap().graveyard.len(), 4);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "token" => token(c),
        "alone" => alone(c),
        "arahbo" => arahbo(c),
        "counts" => counts(c),
        "declared" => declared(c),
        "players" => players(c),
        "walkers" => walkers(c),
        "equipment" => equipment(c),
        "hits" => hits(c),
        _ => unreachable!(),
    }
}

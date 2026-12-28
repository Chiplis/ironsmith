//! Observe both announcements. Give the opponent a real Stifle to respond with.
use super::myriad::{act, fund};
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, EffectContext,
    EffectExecutor, LegalAction, ManaSymbol, StackEntry, StaticAbility, Step, Subtype, Target,
    TriggerEvent, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::EnergyCountersEffect,
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick {
    allow_target: bool,
    prefer: Option<Target>,
    decline: bool,
    chosen: Option<ObjectId>,
    keywords: usize,
}
impl Pick {
    fn new() -> Self {
        Self {
            allow_target: false,
            prefer: None,
            decline: false,
            chosen: None,
            keywords: 0,
        }
    }
    fn aim(t: ObjectId) -> Self {
        Self {
            allow_target: true,
            prefer: Some(Target::Object(t)),
            ..Self::new()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(
            self.allow_target,
            "reflexive target requested before second announcement"
        );
        let mut ts = vec![];
        for r in &c.requirements {
            let t = self
                .prefer
                .filter(|t| r.legal_targets.contains(t) && !ts.contains(t))
                .or_else(|| r.legal_targets.iter().find(|t| !ts.contains(t)).copied());
            if let Some(t) = t {
                ts.push(t)
            }
        }
        ts
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min.max(c.max.min(1))
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut xs: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        xs.sort_by_key(|x| Some(*x) != self.chosen);
        xs.truncate(c.min.max(usize::from(!self.decline)));
        xs
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options
            .iter()
            .any(|o| o.description.to_lowercase().contains("flying"))
        {
            self.keywords += 1;
        }
        if let Some(i) = c
            .options
            .iter()
            .find(|v| v.legal && v.object_id.is_some() && v.object_id == self.chosen)
        {
            return vec![i.index];
        }
        if c.min == 0 && !self.decline {
            return c
                .options
                .iter()
                .filter(|o| o.legal)
                .take(1)
                .map(|o| o.index)
                .collect();
        }
        First.decide_options(g, c)
    }
}
fn pop(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn card(g: &mut GameState, n: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&real(n), p, z)
}
fn cast(g: &mut GameState, p: PlayerId, x: ObjectId, dm: &mut Pick) {
    g.turn.priority_player = Some(p);
    let action = ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .expect("cast should be legal");
    act(g, p, action, dm).unwrap();
}
struct Counter {
    spell: ObjectId,
    trigger: ObjectId,
    announced: bool,
    seen: bool,
}
impl Counter {
    fn observe(&mut self, g: &GameState) {
        if self.announced
            && g.stack
                .last()
                .is_some_and(|e| e.targets == [Target::Object(self.trigger)])
        {
            assert!(g.stack.iter().any(|e| e.target_id() == self.trigger));
            self.seen = true;
        }
    }
}
impl DecisionMaker for Counter {
    fn decide_priority(
        &mut self,
        g: &GameState,
        ctx: &ironsmith::decisions::context::PriorityContext,
    ) -> LegalAction {
        self.observe(g);
        if ctx.player == B
            && !self.announced
            && g.stack
                .last()
                .is_some_and(|e| e.target_id() == self.trigger)
        {
            let action = ctx
                .actions
                .iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==self.spell))
                .expect("Stifle in response menu");
            self.announced = true;
            return action.clone();
        }
        LegalAction::PassPriority
    }
    fn on_auto_pass(&mut self, g: &GameState, _: PlayerId) {
        self.observe(g);
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        Pick::aim(self.trigger).decide_targets(g, c)
    }
}
fn respond(g: &mut GameState) {
    let trigger = g.stack.last().unwrap().target_id();
    let spell = card(g, "Stifle", B, Hand);
    g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Blue, 1);
    let mut dm = Counter {
        spell,
        trigger,
        announced: false,
        seen: false,
    };
    g.turn.priority_player = Some(A);
    ironsmith::game_loop::run_priority_loop_with(g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(
        dm.announced && dm.seen,
        "opponent must receive priority and put Stifle above the trigger"
    );
    assert!(g.stack.is_empty());
    assert!(
        g.player(B)
            .unwrap()
            .graveyard
            .iter()
            .any(|&id| g.object(id).unwrap().name == "Stifle")
    );
}
fn attack(g: &mut GameState, x: ObjectId, y: ObjectId, id: usize) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let ids = match id {
        13869 | 68597 => vec![x, y],
        2568 | 29286 | 33448 | 37816 | 53891 => vec![y],
        _ => vec![x],
    };
    let ads: Vec<_> = ids
        .iter()
        .map(|&id| {
            g.remove_summoning_sickness(id);
            AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }
        })
        .collect();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &ads).unwrap();
    g.combat = Some(combat);
    q
}
fn begin(c: &Case, g: &mut GameState, x: ObjectId, y: ObjectId, dm: &mut Pick) {
    let mut q = TriggerQueue::new();
    match c.scenario.as_str() {
        "entry" => {
            g.push_to_stack(StackEntry::new(x, A));
            pop(g, &mut First);
            q = pending(g);
        }
        "attack" => q = attack(g, x, y, c.id),
        "combat" | "upkeep" | "end" => {
            let (phase, step) = match c.scenario.as_str() {
                "combat" => (Phase::Combat, Step::BeginCombat),
                "upkeep" => (Phase::Beginning, Step::Upkeep),
                _ => (Phase::Ending, Step::End),
            };
            g.turn.phase = phase;
            g.turn.step = Some(step);
            ironsmith::generate_and_queue_step_triggers(g, &mut q);
        }
        "death" => {
            g.move_object_by_effect(x, GY).unwrap();
            q = pending(g);
        }
        "hit" => {
            let e = TriggerEvent::new_with_provenance(
                DamageEvent::with_cause(
                    x,
                    DamageTarget::Player(B),
                    1,
                    true,
                    EventCause::combat_damage(x),
                ),
                Default::default(),
            );
            q.entries.extend(ironsmith::check_triggers(g, &e));
        }
        "spell" => {
            for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
                let pool = &mut g.player_mut(A).unwrap().mana_pool;
                match pip[0] {
                    ManaSymbol::Generic(n) => pool.add(ManaSymbol::Colorless, n as u32),
                    s => pool.add(s, 1),
                }
            }
            if c.id == 14812 {
                cast(g, A, x, &mut Pick::aim(y));
            } else {
                cast(g, A, x, dm);
            }
        }
        "active" => {
            g.remove_summoning_sickness(x);
            let n = match c.id {
                19497 | 44528 | 60864 => 1,
                67428 => 2,
                _ => 0,
            };
            let i = g
                .current_abilities(x)
                .unwrap()
                .iter()
                .enumerate()
                .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
                .nth(n)
                .unwrap()
                .0;
            let action=ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..} if *source==x&& *ability_index==i)).expect("activation should be legal");
            act(g, A, action, dm).unwrap();
        }
        _ => unreachable!(),
    }
    if !matches!(c.scenario.as_str(), "spell" | "active") {
        assert_eq!(q.entries.len(), 1, "initial trigger count");
        put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    }
    assert_eq!(g.stack.len(), 1, "initial stack");
    if c.id == 14812 {
        assert_eq!(g.stack[0].targets, [Target::Object(y)]);
    } else {
        assert!(
            g.stack[0].targets.is_empty(),
            "target on initial stack entry"
        );
    }
}
fn setup(g: &mut GameState, c: &Case, x: ObjectId, y: ObjectId, z: ObjectId, dm: &mut Pick) {
    let id = c.id;
    let cost = match id {
        2568 => "3",
        34600 | 60441 | 60442 | 66095 => "2",
        37816 => "1r",
        45412 | 67983 => "2w",
        65006 => "u",
        66195 => "3b",
        61666 => "2g",
        60100 => "1r",
        61207 => "2r",
        76953 => "wb",
        19497 => "5",
        41836 | 61377 | 64820 | 74695 | 27552 | 27553 | 45059 | 21761 => "1",
        _ => "",
    };
    fund(g, cost);
    let energy = match id {
        4368 | 53891 => 2,
        15014 | 29286 => 3,
        67263 => 4,
        _ => 0,
    };
    if energy > 0 {
        EnergyCountersEffect::you(energy)
            .execute(g, &mut EffectContext::new_default(x, A))
            .unwrap();
    }
    let (counter, n) = match id {
        4169 | 4170 | 57821 => (CounterType::Oil, 3),
        24784 => (CounterType::Oil, 2),
        38262 => (PLUS, 1),
        60200 => (CounterType::MinusOneMinusOne, 2),
        44528 | 60864 | 67428 => (CounterType::Loyalty, 8),
        _ => (PLUS, 0),
    };
    if n > 0 {
        g.add_counters(x, counter, n).unwrap();
    }
    match id {
        2597 => {
            let room = CardDefinitionBuilder::new(CardId::new(), "Room")
                .card_types(vec![CardType::Enchantment])
                .subtypes(vec![Subtype::Room])
                .build();
            g.create_object_from_definition(&room, B, BF);
        }
        67263 => {
            card(g, "Mutavault", B, BF);
        }
        46618 | 64463 => {
            card(g, "Forest", A, BF);
        }
        60442 => {
            g.tap(z);
        }
        27552 | 27553 => {
            let shrine = CardDefinitionBuilder::new(CardId::new(), "Shrine")
                .card_types(vec![CardType::Enchantment])
                .subtypes(vec![Subtype::Shrine])
                .build();
            let t = g.create_object_from_definition(&shrine, A, BF);
            dm.prefer = Some(Target::Object(t));
        }
        24951 | 52145 => {
            card(g, "Bonesplitter", A, GY);
        }
        74695 => {
            card(g, "Bonesplitter", A, BF);
        }
        21383 | 4261 => {
            card(g, "Runeclaw Bear", B, GY);
        }
        _ => {}
    }
    if matches!(id, 2597 | 3392 | 33448 | 43754 | 41988 | 39343) {
        card(
            g,
            if id == 39343 { "Forest" } else { "Serra Angel" },
            A,
            Hand,
        );
    }
    if matches!(
        id,
        36990
            | 37643
            | 39343
            | 41414
            | 53410
            | 55845
            | 59068
            | 60200
            | 64820
            | 66095
            | 66195
            | 66876
            | 76518
            | 76953
            | 4261
            | 47961
    ) {
        for _ in 0..match id {
            37643 => 6,
            59068 | 76518 => 3,
            _ => 1,
        } {
            card(
                g,
                if id == 55845 {
                    "Serra Angel"
                } else {
                    "Runeclaw Bear"
                },
                A,
                GY,
            );
        }
    }
    if id == 36990 {
        card(g, "Opt", A, GY);
    }
    if id == 24450 {
        for _ in 0..2 {
            card(g, "Runeclaw Bear", B, Library);
        }
    }
    if id == 7918 {
        card(g, "Forest", A, Hand);
    }
    if id == 50210 {
        card(g, "Forest", A, Library);
    }
    if id == 60442 {
        dm.prefer = Some(Target::Object(z));
    }
    if matches!(id, 4169 | 4170 | 29286 | 53891 | 74342 | 33448 | 65006) {
        dm.prefer = Some(Target::Object(if id == 65006 { x } else { y }));
    }
    if matches!(
        id,
        10305
            | 7587
            | 7634
            | 15095
            | 26006
            | 27372
            | 33977
            | 55369
            | 57505
            | 58631
            | 58760
            | 59844
            | 71125
            | 71546
            | 23914
            | 46618
            | 64352
            | 68597
            | 68719
            | 60864
            | 13307
            | 26186
            | 41414
    ) {
        dm.chosen = Some(y);
    }
    g.refresh_continuous_state().unwrap();
}
fn witness(g: &GameState, id: usize, x: ObjectId, y: ObjectId) {
    match id {
        1947 | 76953 => assert_eq!(g.player(A).unwrap().life, 18),
        2568 => assert_eq!(g.counter_count(y, PLUS), 0),
        4170 | 4169 => assert_eq!(g.counter_count(x, CounterType::Oil), 2),
        24784 | 57821 => assert_eq!(g.counter_count(x, CounterType::Oil), 0),
        4261 | 53410 | 64820 | 36990 => assert_eq!(g.exile.len(), if id == 4261 { 2 } else { 1 }),
        4338 | 21498 => assert_eq!(g.counter_count(x, PLUS), 1),
        4368 | 53891 | 29286 | 15014 | 67263 => {
            assert_eq!(g.player(A).unwrap().counter_count(CounterType::Energy), 0)
        }
        7587 | 7634 | 10305 | 13307 | 15095 | 23914 | 26006 | 26186 | 27372 | 33977 | 46618
        | 55369 | 57505 | 58631 | 58760 | 59844 | 60864 | 64352 | 68597 | 68719 | 71125 | 71546 => {
            assert!(!g.battlefield.contains(&y), "sacrifice must be completed")
        }
        13869 => assert_eq!(g.counter_count(x, CounterType::Quest), 2),
        19497 | 24305 | 60292 | 66876 => assert!(!g.battlefield.contains(&x)),
        21383 => assert_eq!(g.exile.len(), 1),
        37643 => assert_eq!(g.exile.len(), 5),
        41414 => assert!(g.is_tapped(y)),
        45059 => assert!(g.battlefield.contains(&y)),
        59068 => assert_eq!(g.player(A).unwrap().graveyard.len(), 4),
        60200 => assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1),
        64463 => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        67428 => assert_eq!(g.player(A).unwrap().hand.len(), 4),
        75064 => assert_eq!(g.player(A).unwrap().graveyard.len(), 3),
        76518 => assert_eq!(g.exile.len(), 2),
        _ => {}
    }
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let mut dm = Pick::new();
    for _ in 0..5 {
        card(&mut g, "Runeclaw Bear", A, Library);
    }
    let friend = CardDefinitionBuilder::new(CardId::new(), "Helper")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .subtypes(vec![Subtype::Merfolk, Subtype::Vampire, Subtype::Bear])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    let y = if c.id == 58631 {
        g.create_token_object_from_definition(&friend, A, BF)
    } else {
        g.create_object_from_definition(&friend, A, BF)
    };
    let foe = CardDefinitionBuilder::new(CardId::new(), "Opponent")
        .card_types(vec![CardType::Artifact, CardType::Creature])
        .power_toughness(PowerToughness::fixed(1, 5))
        .build();
    let z = g.create_object_from_definition(&foe, B, BF);
    let zone = match c.scenario.as_str() {
        "entry" => Zone::Stack,
        "spell" => Hand,
        _ => BF,
    };
    let x = g.create_object_from_definition(&c.def, A, zone);
    setup(&mut g, c, x, y, z, &mut dm);
    begin(c, &mut g, x, y, &mut dm);
    if c.id == 43754 {
        let mut no = g.clone();
        pop(
            &mut no,
            &mut Pick {
                decline: true,
                ..Pick::new()
            },
        );
        assert!(pending(&mut no).entries.is_empty());
        assert_eq!(no.player(A).unwrap().hand.len(), 1);
    }
    pop(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    witness(&g, c.id, x, y);
    let mut q = pending(&mut g);
    assert_eq!(
        q.entries.len(),
        if c.id == 33448 { 2 } else { 1 },
        "expected a separate trigger after the first effect"
    );
    dm.allow_target = true;
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
    let targeted = !matches!(c.id, 2568 | 29806 | 45059 | 53410 | 68719);
    let n = if !targeted {
        0
    } else if matches!(c.id, 34600 | 74695) {
        2
    } else {
        1
    };
    // Inti's unrelated discard trigger is also pending. Resolve it first
    // only if it was placed above the targeted trigger.
    if c.id == 33448 {
        assert_eq!(g.stack.len(), 2);
        if g.stack.last().unwrap().targets.is_empty() {
            pop(&mut g, &mut First);
        }
    }
    let e = g.stack.last().expect("reflexive trigger must use stack");
    assert_eq!(e.targets.len(), n, "reflexive targets");
    if let Some(t) = dm.prefer {
        assert!(e.targets.contains(&t));
    }
    match c.id {
        4169 => {
            assert_eq!(dm.keywords, 0);
            pop(&mut g, &mut dm);
            assert_eq!(dm.keywords, 1);
            assert!(
                [
                    StaticAbility::flying(),
                    StaticAbility::vigilance(),
                    StaticAbility::deathtouch(),
                    StaticAbility::lifelink()
                ]
                .iter()
                .any(|a| g.object_has_ability(y, a))
            );
        }
        27552 | 27553 => {
            let Some(Target::Object(t)) = dm.prefer else {
                unreachable!()
            };
            assert!(!g.current_is_creature(t));
            if c.id == 27552 {
                g.move_object_by_effect(x, Zone::Exile).unwrap();
            }
            pop(&mut g, &mut First);
            assert_eq!(g.counter_count(t, PLUS), if c.id == 27552 { 1 } else { 2 });
        }
        60442 => {
            assert!(g.is_tapped(z));
            pop(&mut g, &mut First);
            assert!(g.is_tapped(z));
            assert_eq!(g.counter_count(z, CounterType::Stun), 1);
        }
        _ => {
            respond(&mut g);
            witness(&g, c.id, x, y);
        }
    }
}

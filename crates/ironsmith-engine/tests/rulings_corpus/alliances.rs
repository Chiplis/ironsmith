//! Exercise actual effects at resolution. The observer records public prior
//! votes, who chose for each voter, and the game state during grouped choices.
use super::*;
use ironsmith::{
    AbilityKind, ChooseSpec, DecisionMaker, Effect, LegalAction, ObjectKind, OptionalCostsPaid,
    StackEntry, Step, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, PriorityContext, SelectObjectsContext, SelectOptionsContext,
    },
    effects::VoteOption,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
const PS: [PlayerId; 4] = [A, B, C, D];
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    g.turn.turn_number = 2;
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 8))
        .shroud()
        .build()
}
fn load(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace("'","-").replace(' ',"-"),"faces":[name]}))
        .remove(0)
}
fn entry(g: &mut GameState, c: &Case, p: PlayerId) -> ObjectId {
    let spell = c.def.card.is_instant() || c.def.card.is_sorcery();
    let id = g.create_object_from_definition(&c.def, p, if spell { Zone::Stack } else { BF });
    let e = if spell {
        StackEntry::new(id, p)
    } else {
        let (i, prog) = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match &a.kind {
                AbilityKind::Triggered(t) => Some((i, t.effects.clone())),
                _ => None,
            })
            .last()
            .unwrap();
        StackEntry::ability(id, p, prog).with_ability_index(i)
    };
    g.push_to_stack(e);
    id
}
#[derive(Default)]
struct Choices {
    friends: Vec<PlayerId>,
    designated: Vec<PlayerId>,
    picks: Vec<ObjectId>,
    trace: Vec<(PlayerId, usize, usize, usize)>,
    votes: Vec<usize>,
    asked: Vec<PlayerId>,
    voters: Vec<PlayerId>,
    objects: Vec<ObjectId>,
    object_votes: Vec<ObjectId>,
    prior: Vec<usize>,
    secret: bool,
    players: bool,
    another: bool,
    optional: bool,
    yes: bool,
    booleans: Vec<PlayerId>,
    abstain: bool,
}
impl DecisionMaker for Choices {
    fn decide_priority(&mut self, _: &GameState, _: &PriorityContext) -> LegalAction {
        panic!("priority before resolution finished")
    }
    fn decide_boolean(&mut self, _: &GameState, x: &BooleanContext) -> bool {
        if let Some(p) = x.friend_candidate {
            assert_eq!(x.player, A);
            self.designated.push(p);
            self.friends.contains(&p)
        } else {
            if x.description.contains("vote an additional") && x.player == B {
                assert!(
                    self.voters.contains(&B),
                    "the controlled normal vote precedes the Broker decision"
                );
            }
            self.booleans.push(x.player);
            self.yes && x.can_accept
        }
    }
    fn decide_options(&mut self, g: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        // ChoosePlayerOptionEffect asks the controller once for each seat.
        if !self.friends.is_empty() && x.options.iter().any(|o| o.description == "friend") {
            assert_eq!((x.player, x.min, x.max), (A, 1, 1));
            let p = PS
                .into_iter()
                .find(|&p| x.description == format!("Choose one for {}", g.player(p).unwrap().name))
                .expect("identify seat receiving the designation");
            self.designated.push(p);
            let answer = if self.friends.contains(&p) {
                "friend"
            } else {
                "foe"
            };
            return vec![
                x.options
                    .iter()
                    .find(|o| o.legal && o.description == answer)
                    .expect("legal designation")
                    .index,
            ];
        }
        if let Some(b) = &x.ballot {
            assert_eq!((x.min, x.max), (1, 1));
            assert_eq!(
                b.prior.as_slice(),
                if self.secret {
                    &[][..]
                } else {
                    self.prior.as_slice()
                }
            );
            let pick = self.votes[self.voters.len()];
            assert!(x.options.iter().any(|o| o.legal && o.index == pick));
            self.voters.push(b.voter);
            self.asked.push(x.player);
            self.prior.push(pick);
            return vec![pick];
        }
        if self.players && self.voters.len() < 4 {
            let legal = x.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
            assert_eq!((x.min, x.max), (1, 1));
            assert_eq!(legal.len(), if self.another { 3 } else { 4 });
            let name = |p: PlayerId| g.player(p).unwrap().name.to_string();
            if self.another {
                assert!(!legal.iter().any(|o| o.description == name(x.player)));
            }
            let pick = if x.player == A { B } else { A };
            let option = legal.iter().find(|o| o.description == name(pick)).unwrap();
            self.voters.push(x.player);
            return vec![option.index];
        }
        if let Some(v) = x
            .options
            .iter()
            .find(|o| o.legal && o.object_id.is_some_and(|id| self.picks.contains(&id)))
        {
            return vec![v.index];
        }
        First.decide_options(g, x)
    }
    fn decide_objects(&mut self, g: &GameState, x: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal = x
            .candidates
            .iter()
            .filter(|v| v.legal)
            .map(|v| v.id)
            .collect::<Vec<_>>();
        if let Some(b) = &x.ballot {
            assert_eq!(b.voter, x.player);
            assert_eq!(
                b.prior.as_slice(),
                if self.secret {
                    &[][..]
                } else {
                    self.object_votes.as_slice()
                }
            );
            self.voters.push(b.voter);
            // collect_object_votes permits partial completion if there is
            // no eligible candidate, even on a mandatory ballot.
            if self.objects.is_empty() {
                assert!(legal.is_empty(), "unexpected eligible voter choice");
                return vec![];
            }
            if self.abstain {
                assert_eq!(x.min, 0);
                return vec![];
            }
            if !self.optional {
                assert_eq!((x.min, x.max), (1, Some(1)));
            }
            let id = self.objects[self.object_votes.len()];
            assert!(legal.contains(&id));
            self.object_votes.push(id);
            return vec![id];
        }
        self.trace.push((
            x.player,
            g.battlefield.len(),
            g.battlefield.iter().filter(|&&id| g.is_tapped(id)).count(),
            g.players.iter().map(|p| p.hand.len()).sum(),
        ));
        if let Some(&id) = self.picks.iter().find(|id| legal.contains(id)) {
            return vec![id];
        }
        legal
            .into_iter()
            .take(x.max.unwrap_or(x.min).max(x.min))
            .collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Choices) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn tokens(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| {
            g.current_controller(x) == Some(p) && g.object(x).unwrap().kind == ObjectKind::Token
        })
        .collect()
}
fn groups(c: &Case, key: &str) {
    let mut g = table();
    let d = body();
    let land = load("Forest");
    let artifact = load("Sol Ring");
    for turn in 0..2 {
        let friends = if turn == 0 { vec![A, C] } else { vec![B, D] };
        let mut dm = Choices {
            friends: friends.clone(),
            yes: true,
            ..Default::default()
        };
        let mut seats = vec![];
        let mut empty = vec![];
        let mut previous = vec![];
        for p in PS {
            let absent = p == D && matches!(c.id, 49176 | 52883 | 36694 | 73271 | 76879);
            if absent {
                empty.push(p);
                continue;
            }
            let original = if p == B && matches!(c.id, 76871 | 76875) {
                let observer = CardDefinitionBuilder::new(CardId::new(), "Foe observer")
                    .card_types(vec![CardType::Creature])
                    .power_toughness(PowerToughness::fixed(4, 8))
                    .shroud()
                    .with_trigger(
                        ironsmith::triggers::Trigger::enters_battlefield(
                            ironsmith::ObjectFilter::creature(),
                            None,
                        ),
                        vec![ironsmith::Effect::gain_life(1)],
                    )
                    .build();
                g.create_object_from_definition(&observer, p, BF)
            } else {
                g.create_object_from_definition(&d, p, BF)
            };
            let second = g.create_object_from_definition(&d, p, BF);
            let mut witness = original;
            if key == "judgment" {
                if c.id == 76874 {
                    let clone = load("Clone");
                    let h = g.create_object_from_definition(&clone, p, Zone::Hand);
                    let stable = g.object(h).unwrap().stable_id;
                    let mut select = Choices {
                        picks: vec![original],
                        yes: true,
                        ..Default::default()
                    };
                    let z = g
                        .move_object_with_etb_processing_with_dm(h, BF, &mut select)
                        .unwrap();
                    assert!(!z.pending);
                    witness = g.find_object_by_stable_id(stable).unwrap();
                    assert_eq!(g.current_name(witness), g.current_name(original));
                }
                if c.id != 76877 {
                    // Isolate the stated copy/ordering rule from the selection test.
                    g.move_object_by_effect(second, Zone::Exile).unwrap();
                    if witness != original {
                        g.move_object_by_effect(original, Zone::Exile).unwrap();
                    }
                }
                g.add_counters(witness, PLUS, 3);
                g.tap(witness);
            }
            if key == "fury" {
                for _ in 0..8 {
                    g.create_object_from_definition(&d, p, Zone::Library);
                }
                if p != A {
                    for _ in 0..2 {
                        g.create_object_from_definition(&d, p, Zone::Hand);
                    }
                }
            }
            if key == "whim" {
                g.create_object_from_definition(&artifact, p, BF);
                g.create_object_from_definition(&land, p, Zone::Library);
                let land = g.create_object_from_definition(&land, p, Zone::Library);
                dm.picks.push(land);
                witness = g.create_object_from_definition(&artifact, p, BF);
            }
            if key == "maneuver" {
                g.create_object_from_definition(&d, p, Zone::Graveyard);
                let dead = g.create_object_from_definition(&d, p, Zone::Graveyard);
                dm.picks.push(dead);
            }
            dm.picks.push(witness);
            seats.push((p, witness, second));
            previous.push((
                g.player(p).unwrap().hand.len(),
                g.player(p).unwrap().life,
                g.player(p).unwrap().graveyard.len(),
                tokens(&g, p).len(),
            ));
        }
        entry(&mut g, c, A);
        assert!(g.stack.last().unwrap().targets.is_empty());
        assert!(dm.designated.is_empty());
        resolve(&mut g, &mut dm);
        assert_eq!(dm.designated, PS);
        assert!(g.stack.is_empty());
        for ((p, x, y), (hand, life, grave, count)) in seats.into_iter().zip(previous) {
            let f = friends.contains(&p);
            let player = g.player(p).unwrap();
            if p != A {
                assert!(g.are_opponents(A, p));
            }
            match key {
                "fury" => {
                    assert_eq!(player.hand.len(), hand + usize::from(f));
                    assert_eq!(player.life, life - if f { 0 } else { hand as i32 });
                    assert_eq!(
                        player.graveyard.len(),
                        grave + if f { hand } else { 0 } + usize::from(p == A)
                    );
                }
                "whim" => {
                    assert_eq!(g.battlefield.contains(&x), f);
                    let lands = g
                        .battlefield
                        .iter()
                        .filter(|&&z| {
                            g.current_controller(z) == Some(p)
                                && g.current_has_card_type(z, CardType::Land)
                                && g.is_tapped(z)
                        })
                        .count();
                    assert_eq!(lands, if turn == 0 { usize::from(f) } else { 1 });
                }
                "maneuver" => {
                    assert_eq!(player.hand.len(), hand + usize::from(f));
                    assert_eq!(g.battlefield.contains(&x), f);
                    assert!(g.battlefield.contains(&y));
                }
                "sanction" => {
                    assert_eq!(g.counter_count(x, PLUS), u32::from(f));
                    assert_eq!(g.counter_count(y, PLUS), u32::from(f));
                    assert!(!g.is_tapped(x));
                    assert_eq!(g.is_tapped(y), !f);
                }
                "judgment" => {
                    assert_eq!(player.hand.len(), hand + usize::from(!f));
                    assert_eq!(g.battlefield.contains(&x), f);
                    let made = tokens(&g, p);
                    assert_eq!(made.len(), count + usize::from(f));
                    if f {
                        let token = *made.last().unwrap();
                        assert_eq!(g.current_name(token), g.current_name(x));
                        assert_eq!(g.current_power(token), Some(4));
                        assert!(g.object_has_ability(token, &ironsmith::StaticAbility::shroud()));
                        assert!(!g.is_tapped(token));
                    }
                }
                _ => unreachable!(),
            }
        }
        if turn == 0 && matches!(c.id, 76871 | 76875) {
            let watcher = dm.picks[1];
            assert!(!g.battlefield.contains(&watcher));
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            q.entries.retain(|t| t.source == watcher);
            assert_eq!(
                q.entries.len(),
                2,
                "foe saw both friends' tokens before returning to hand"
            );
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 2);
            for _ in 0..2 {
                resolve(&mut g, &mut dm);
            }
            assert_eq!(g.player(B).unwrap().life, 22);
        }
        if key == "judgment" && !matches!(c.id, 76876 | 76877 | 76879) {
            break;
        }
        if turn == 0 && empty.is_empty() && key != "fury" && (key != "judgment" || c.id == 76877) {
            let actors = dm.trace.iter().map(|t| t.0).collect::<Vec<_>>();
            let expected = if key == "sanction" {
                vec![B, D]
            } else {
                vec![A, C, B, D]
            };
            assert_eq!(actors, expected);
            for pair in dm.trace.chunks_exact(2) {
                let a = pair[0];
                let b = pair[1];
                assert_eq!(
                    (a.1, a.2, a.3),
                    (b.1, b.2, b.3),
                    "commit after all group choices"
                );
            }
            if matches!(key, "judgment" | "whim") {
                assert_eq!(dm.trace[2].1, dm.trace[0].1 + 2);
            }
            if key == "maneuver" {
                assert_eq!(dm.trace[2].3, dm.trace[0].3 + 2);
            }
        }
    }
}
fn split(c: &Case) {
    for votes in [vec![0, 0, 1, 0], vec![0, 1, 1, 0], vec![1, 1, 1, 0]] {
        let mut g = table();
        let d = load("Burst Lightning");
        let mut paid = OptionalCostsPaid::from_costs(&d.optional_costs);
        paid.pay_times(0, 1);
        let x = g.create_object_from_definition(&d, B, Zone::Stack);
        g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(
            StackEntry::new(x, B)
                .with_targets(vec![Target::Player(C)])
                .with_optional_costs_paid(paid),
        );
        let watcher = CardDefinitionBuilder::new(CardId::new(), "Cast witness")
            .card_types(vec![CardType::Artifact])
            .with_trigger(
                ironsmith::triggers::Trigger::spell_cast(None, ironsmith::PlayerFilter::You),
                vec![Effect::gain_life(1)],
            )
            .build();
        let witness = g.create_object_from_definition(&watcher, A, BF);
        entry(&mut g, c, A);
        g.stack.last_mut().unwrap().targets.push(Target::Object(x));
        let deny = votes.iter().filter(|&&v| v == 0).count() > 2;
        let mut dm = Choices {
            votes,
            ..Default::default()
        };
        assert!(dm.voters.is_empty());
        resolve(&mut g, &mut dm);
        assert_eq!(dm.voters, PS);
        assert_eq!(dm.prior, dm.votes);
        if deny {
            assert!(g.stack.is_empty());
            assert_eq!(g.player(B).unwrap().graveyard.len(), 1);
            continue;
        }
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].object_id, x);
        assert_eq!(g.stack[1].controller, A);
        assert_ne!(g.stack[1].object_id, x);
        assert!(g.stack[1].optional_costs_paid.was_kicked());
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| e.source == witness));
        for life in [16, 12] {
            resolve(&mut g, &mut dm);
            assert_eq!(g.player(C).unwrap().life, life);
        }
    }
}
fn object_vote(c: &Case) {
    let squire = matches!(c.id, 14893 | 14898);
    let vault = c.id >= 72318;
    let trap = matches!(c.id, 69517 | 69518);
    for empty in [false, true] {
        let mut g = table();
        let d = body();
        let zone = if squire { Zone::Graveyard } else { BF };
        let mut ids = vec![];
        if !empty || vault || trap {
            for p in [B, C, D] {
                ids.push(g.create_object_from_definition(&d, if squire { A } else { p }, zone));
            }
        }
        if trap && empty {
            g.tap(ids[0]);
        }
        for p in PS {
            g.create_object_from_definition(&d, p, Zone::Library);
        }
        let src = entry(&mut g, c, A);
        if c.id == 14893 {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        assert!(g.stack[0].targets.is_empty());
        let mut dm = Choices {
            secret: vault || trap,
            optional: vault,
            abstain: vault && empty,
            ..Default::default()
        };
        if !ids.is_empty() {
            dm.objects = vec![ids[0], ids[1], ids[1], ids[0]];
        }
        resolve(&mut g, &mut dm);
        if ids.is_empty() {
            assert_eq!(g.exile.len(), usize::from(c.id == 14893));
            assert!(g.player(A).unwrap().hand.is_empty());
            continue;
        }
        assert_eq!(dm.voters, PS);
        if vault && empty {
            for p in PS {
                assert_eq!(g.player(p).unwrap().hand.len(), 1);
            }
            continue;
        }
        for (i, id) in ids.into_iter().enumerate() {
            if trap {
                assert_eq!(g.is_tapped(id), i < 2);
                assert_eq!(
                    g.counter_count(id, CounterType::Stun),
                    if i < 2 { 2 } else { 0 }
                );
            } else if squire {
                assert_eq!(g.player(A).unwrap().graveyard.contains(&id), i == 2);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            } else {
                assert_eq!(g.battlefield.contains(&id), i == 2);
            }
        }
        if !vault && !squire && !trap {
            assert_eq!(g.exile.len(), 2);
        }
    }
}
fn secret(c: &Case) {
    let mut g = table();
    let mob = c.id > 40000;
    for p in PS {
        for _ in 0..4 {
            g.create_object_from_definition(&body(), p, Zone::Library);
        }
        g.create_object_from_definition(&body(), p, Zone::Hand);
    }
    let units = PS.map(|p| g.create_object_from_definition(&body(), p, BF));
    entry(&mut g, c, A);
    let mut dm = Choices {
        players: true,
        secret: true,
        another: mob,
        yes: true,
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert_eq!(dm.voters, PS);
    for (p, id) in PS.into_iter().zip(units) {
        let player = g.player(p).unwrap();
        if mob {
            assert_eq!(player.life, if p == B { 18 } else { 20 });
            assert_eq!(g.damage_on(id), if p == B { 2 } else { 0 });
            assert_eq!(player.hand.len(), if p == A { 4 } else { 1 });
        } else {
            assert_eq!(
                player.hand.len(),
                match p {
                    A => 4,
                    B => 2,
                    _ => 0,
                }
            );
        }
    }
}
fn ballot(g: &mut GameState, source: ObjectId, remove: bool) {
    let action = if remove {
        Effect::exile(ChooseSpec::SpecificObject(source))
    } else {
        Effect::gain_life(1)
    };
    let vote = Effect::vote(
        vec![
            VoteOption::new("one", vec![action.clone()]),
            VoteOption::new("two", vec![action.clone()]),
            VoteOption::new("three", vec![action]),
        ],
        0,
    );
    g.push_to_stack(StackEntry::ability(source, A, vec![vote]));
}
fn watchers(c: &Case, key: &str) {
    let mut g = table();
    for p in PS {
        for _ in 0..5 {
            g.create_object_from_definition(&body(), p, Zone::Library);
        }
    }
    let mut src =
        g.create_object_from_definition(&c.def, A, if key == "illusion" { Zone::Hand } else { BF });
    let mut dm = Choices {
        yes: true,
        votes: vec![0; 7],
        ..Default::default()
    };
    if key == "extra" {
        let extra = if c.id == 68831 {
            load("Ballot Broker")
        } else {
            c.def.clone()
        };
        g.create_object_from_definition(&extra, A, BF);
        g.refresh_continuous_state().unwrap();
        ballot(&mut g, src, false);
        resolve(&mut g, &mut dm);
        assert_eq!(dm.voters, [A, A, A, B, C, D]);
        return;
    }
    if key == "illusion" {
        src = creature(&mut g, "Vote source", 2, 2);
        entry(&mut g, c, A);
        resolve(&mut g, &mut dm);
        if c.id == 32372 {
            g.create_object_from_definition(&load("Ballot Broker"), B, BF);
        } else {
            entry(&mut g, c, C);
            resolve(&mut g, &mut dm);
        }
        g.refresh_continuous_state().unwrap();
        ballot(&mut g, src, false);
        resolve(&mut g, &mut dm);
        if c.id == 32372 {
            assert_eq!(dm.voters, [A, B, B, C, D]);
            assert_eq!(dm.asked, [A; 5]);
            assert!(dm.booleans.contains(&B));
        } else {
            assert_eq!(dm.voters, PS);
            assert_eq!(dm.asked, [C; 4]);
        }
        return;
    }
    let multi = matches!(c.id, 21183 | 29078 | 29079);
    if multi {
        g.create_object_from_definition(
            &load("Brago's Representative"),
            if c.id == 29079 { A } else { B },
            BF,
        );
        g.refresh_continuous_state().unwrap();
    }
    for i in 0..if c.id == 29077 { 2 } else { 1 } {
        let votes = match c.id {
            21183 => vec![0, 0, 1, 0, 0],
            29078 => vec![0, 1, 2, 0, 0],
            29079 => vec![0, 1, 0, 1, 2],
            21184 => vec![0, 0, 0, 0],
            _ if i == 1 => vec![0, 0, 1, 0],
            _ => vec![0, 1, 0, 0],
        };
        let mut dm = Choices {
            votes,
            ..Default::default()
        };
        ballot(&mut g, src, c.id == 29080);
        resolve(&mut g, &mut dm);
        assert!(g.stack.is_empty());
        assert_eq!(dm.prior, dm.votes);
        if c.id == 29080 {
            assert!(!g.battlefield.contains(&src));
        }
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        q.entries.retain(|e| e.source == src);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g, &mut dm);
        if c.id < 25000 {
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
            assert_eq!(tokens(&g, B).len(), 1);
        } else {
            for p in [B, C, D] {
                let loses = if c.id == 29079 {
                    p == D
                } else {
                    p == B || i == 1 && p == C
                };
                assert_eq!(g.player(p).unwrap().life, if loses { 18 } else { 20 });
            }
        }
    }
}
fn choice(c: &Case) {
    for first in [true, false] {
        let mut g = table();
        let d = body();
        let mut units = vec![];
        for p in PS {
            let mut xs = vec![];
            for _ in 0..if c.id == 9686 && p == D { 1 } else { 3 } {
                xs.push(g.create_object_from_definition(&d, p, BF));
                g.create_object_from_definition(&d, p, Zone::Hand);
                g.create_object_from_definition(&d, p, Zone::Graveyard);
            }
            units.push(xs);
            for _ in 0..10 {
                g.create_object_from_definition(&d, p, Zone::Library);
            }
        }
        let votes = match c.id {
            9684 | 9686 | 20518 => vec![0, 1, 0, 1],
            25649 | 25651 | 69569 => vec![1, 1, 0, 1],
            _ if first => vec![0, 1, 0, 0],
            _ => vec![1, 1, 0, 1],
        };
        let mut dm = Choices {
            votes,
            yes: true,
            ..Default::default()
        };
        if matches!(c.id, 25649 | 25651) {
            g.create_object_from_definition(&c.def, A, BF);
            let elf = load("Llanowar Elves");
            let x = g.create_object_from_definition(&elf, A, Zone::Hand);
            if first {
                g.move_object_by_effect(x, BF).unwrap();
            }
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), usize::from(first));
            if !first {
                g.move_object_by_effect(x, BF).unwrap();
                assert!(g.stack.is_empty());
                continue;
            }
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g, &mut dm);
            assert_eq!(dm.voters, PS);
            assert_eq!(g.player(A).unwrap().hand.len(), 4);
            continue;
        }
        if c.id == 69569 {
            g.create_object_from_definition(&load("Forest"), A, Zone::Library);
        }
        let src = entry(&mut g, c, A);
        let blue = if c.id == 13516 {
            g.create_object_from_definition(&load("Unsummon"), B, Zone::Hand)
        } else {
            src
        };
        let mut watcher = None;
        if c.id == 13512 {
            watcher = Some(g.create_object_from_definition(&load("Grudge Keeper"), A, BF));
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        if c.id == 13516 {
            assert!(ironsmith::can_target_object(&g, src, blue, B).is_legal());
        }
        resolve(&mut g, &mut dm);
        assert_eq!(dm.voters, PS);
        assert_eq!(dm.prior, dm.votes);
        for p in [B, C, D] {
            let left = units[p.0 as usize]
                .iter()
                .filter(|x| g.battlefield.contains(x))
                .count();
            let hand = g.player(p).unwrap().hand.len();
            match c.id {
                6470 => {
                    assert_eq!(
                        g.current_power(units[p.0 as usize][0]),
                        Some(if first { 2 } else { 4 })
                    );
                    assert_eq!(hand, if first { 3 } else { 1 });
                }
                9684 | 9686 => {
                    let expected = usize::from(c.id != 9686 || p != D);
                    assert_eq!(left, expected);
                    assert_eq!(hand, expected);
                }
                70545 => {
                    assert_eq!(left, if first { 2 } else { 3 });
                    assert_eq!(g.player(p).unwrap().life, if first { 20 } else { 16 });
                }
                55710..=55712 => assert_eq!(hand, if first { 5 } else { 7 }),
                _ => {}
            }
        }
        match c.id {
            9684 => {
                let who = dm.trace.iter().map(|x| x.0).collect::<Vec<_>>();
                assert_eq!(who, [B, C, D, B, C, D]);
                for x in &dm.trace[..3] {
                    assert_eq!(x.1, 12);
                }
                for x in &dm.trace[3..] {
                    assert_eq!((x.1, x.3), (6, 12));
                }
            }
            13512 => {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert!(q.entries.iter().any(|e| Some(e.source) == watcher));
            }
            13516 => assert_eq!(
                ironsmith::can_target_object(&g, src, blue, B).is_legal(),
                !first
            ),
            20518 => {
                assert_eq!(tokens(&g, A).len(), 4);
                for id in &units[0] {
                    assert_eq!(g.counter_count(*id, PLUS), 2);
                }
            }
            55710..=55712 => {
                if first {
                    assert_eq!(dm.trace.iter().map(|x| x.0).collect::<Vec<_>>(), PS);
                    assert!(dm.trace.iter().all(|x| x.3 == 12));
                } else {
                    assert_eq!(dm.booleans, PS);
                }
            }
            69569 => {
                assert_eq!(g.player(A).unwrap().hand.len(), 6);
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&id| g.is_tapped(id) && g.current_has_card_type(id, CardType::Land))
                );
            }
            _ => {}
        }
    }
}
fn elrond(c: &Case) {
    let mut g = table();
    let units = PS.map(|p| g.create_object_from_definition(&body(), p, BF));
    let extra = c.id == 20037;
    if extra {
        g.create_object_from_definition(&load("Brago's Representative"), B, BF);
    }
    let src = entry(&mut g, c, A);
    let mut dm = Choices {
        votes: if extra {
            vec![1, 0, 0, 0, 1]
        } else {
            vec![1, 0, 0, 1]
        },
        picks: units.to_vec(),
        secret: true,
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert_eq!(
        dm.voters,
        if extra {
            vec![A, B, B, C, D]
        } else {
            PS.to_vec()
        }
    );
    for x in [src, units[0], units[1], units[2]] {
        assert_eq!(g.current_controller(x), Some(A));
        assert_eq!(g.counter_count(x, PLUS), 2);
    }
    assert_eq!(g.current_controller(units[3]), Some(D));
    assert_eq!(g.counter_count(units[3], PLUS), 0);
    for (p, id) in [(B, units[1]), (C, units[2])] {
        g.remove_summoning_sickness(id);
        assert!(!super::myriad::attacks(&g, &[(id, p)]));
        assert!(super::myriad::attacks(&g, &[(id, D)]));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "whim" | "sanction" | "fury" | "maneuver" | "judgment" => groups(c, &c.scenario),
        "extra" | "keeper" | "illusion" => watchers(c, &c.scenario),
        "object" => object_vote(c),
        "secret" => secret(c),
        "choice" => choice(c),
        "split" => split(c),
        "elrond" => elrond(c),
        _ => unreachable!(),
    }
}

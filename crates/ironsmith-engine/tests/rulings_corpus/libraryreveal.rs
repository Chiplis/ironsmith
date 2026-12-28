//! Reveal and exile chains with physical-card tracking and trigger timing.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, Effect, LegalAction, ManaCost, PlayerFilter, StackEntry, Step,
    Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        ViewCardsContext,
    },
    events::{DamageEvent, DamageTarget},
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    ids::StableId,
    object::AttachmentTarget,
    triggers::Trigger,
};
const L: Zone = Zone::Library;
const F: Zone = Zone::Battlefield;
const X: Zone = Zone::Exile;
const H: Zone = Zone::Hand;
const G: Zone = Zone::Graveyard;
const S: Zone = Zone::Stack;
const C: PlayerId = PlayerId(2);
#[derive(Default)]
struct Pick {
    yes: bool,
    allowed: Vec<StableId>,
    only: bool,
    public: Vec<StableId>,
    decisions: Vec<bool>,
    first_pass: bool,
    target: Option<ObjectId>,
}
impl DecisionMaker for Pick {
    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        // Choosing which cards to cast and ordering those casts are separate
        // decisions. Give Counterspell an earlier spell it can target.
        if c.items.iter().any(|(_, name)| name == "Grizzly Bears")
            && c.items.iter().any(|(_, name)| name == "Counterspell")
        {
            let mut items = c.items.clone();
            items.sort_by_key(|(_, name)| name == "Counterspell");
            return items.into_iter().map(|(id, _)| id).collect();
        }
        First.decide_order(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        if !c.can_accept {
            return false;
        }
        if c.player == A && self.first_pass {
            self.first_pass = false;
            return false;
        }
        if !self.decisions.is_empty() {
            return self.decisions.remove(0);
        }
        self.yes
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        c.min
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut v = c.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
        if let Some(x) = v.iter().find(|o| o.description == "Confirm payment") {
            return vec![x.index];
        }
        v.sort_by_key(|o| {
            if o.description.contains("Grizzly Bears") {
                0
            } else if o.description.contains("Counterspell") {
                1
            } else {
                2
            }
        });
        let count = if self.yes { c.max.min(5) } else { c.min };
        v.into_iter().take(count).map(|o| o.index).collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if c.player == A && self.first_pass && c.min == 0 {
            self.first_pass = false;
            return vec![];
        }
        let mut v = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        if self.only {
            v.retain(|&x| self.allowed.contains(&key(g, x)));
            // Reserve the dual-typed card for whichever type has no single-type option.
            v.sort_by_key(|&x| g.current_card_types(x).map(|t| t.len()).unwrap_or_default());
        }
        v.sort_by_key(|&x| g.object(x).is_some_and(|o| o.name == "Counterspell"));
        let count = if self.yes {
            c.max.unwrap_or(v.len())
        } else {
            c.min
        };
        v.truncate(count);
        v
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let legal = &c.requirements[0].legal_targets;
        if let Some(i) = self.target
            && legal.contains(&Target::Object(i))
        {
            return vec![Target::Object(i)];
        }
        if let Some(t)=legal.iter().find(|t|matches!(t,Target::Object(i) if g.object(*i).is_some_and(|o|o.name=="Grizzly Bears"))){return vec![*t]}
        First.decide_targets(g, c)
    }
    fn view_cards(&mut self, g: &GameState, _: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        if c.public {
            self.public.extend(ids.iter().map(|&x| key(g, x)));
        }
    }
}
fn yes() -> Pick {
    Pick {
        yes: true,
        ..Default::default()
    }
}
fn real(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn sample(t: CardType) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Sample")
        .card_types(vec![t])
        .power_toughness(PowerToughness::fixed(2, 2))
}
fn key(g: &GameState, x: ObjectId) -> StableId {
    g.object(x).unwrap().stable_id
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> StableId {
    let x = g.create_object_from_definition(d, p, z);
    key(g, x)
}
fn seed(g: &mut GameState, t: CardType, p: PlayerId) -> StableId {
    put(g, &sample(t).build(), p, L)
}
fn at(g: &GameState, s: StableId, z: Zone) -> ObjectId {
    let x = g.find_object_by_stable_id(s).unwrap();
    assert_eq!(g.object(x).unwrap().zone, z);
    x
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let src = g.create_object_from_definition(d, A, S);
    g.push_to_stack(StackEntry::new(src, A).with_targets(ts));
    src
}
fn resolve(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ability(g: &mut GameState, c: &Case) -> ObjectId {
    let src = g.create_object_from_definition(&c.def, A, F);
    let (i, prog) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(a) => Some((i, a.effects.clone())),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(src, A, prog).with_ability_index(i));
    src
}
fn watch(g: &mut GameState, t: Trigger) -> ObjectId {
    let d = sample(CardType::Enchantment)
        .with_trigger(t, vec![Effect::gain_life(1)])
        .build();
    g.create_object_from_definition(&d, A, F)
}
fn belzenlok(c: &Case) {
    for exhausted in [false, true] {
        let mut g = game();
        let mut hands = vec![];
        if !exhausted {
            seed(&mut g, CardType::Land, A);
            let mut low = sample(CardType::Instant);
            if c.id != 16519 {
                low = low.mana_cost(ManaCost::from_generic(3));
            }
            hands.push(put(&mut g, &low.build(), A, L));
        }
        let mut lands = vec![seed(&mut g, CardType::Land, A)];
        let top = if c.id == 16522 {
            let faces =
                super::subject(&serde_json::json!({"route":"fire-ice","faces":["Fire","Ice"]}));
            for d in &faces {
                g.register_linked_face_definition(d);
            }
            faces[0].clone()
        } else {
            sample(CardType::Artifact)
                .mana_cost(ManaCost::from_generic(4))
                .build()
        };
        hands.push(put(&mut g, &top, A, L));
        lands.push(seed(&mut g, CardType::Land, A));
        hands.push(put(
            &mut g,
            &sample(CardType::Creature)
                .mana_cost(ManaCost::from_generic(7))
                .build(),
            A,
            L,
        ));
        lands.push(seed(&mut g, CardType::Land, A));
        let src = ability(&mut g, c);
        resolve(&mut g, &mut Pick::default());
        for s in lands {
            at(&g, s, X);
        }
        for &s in &hands {
            at(&g, s, H);
        }
        assert_eq!(g.players[0].library.len(), usize::from(!exhausted));
        assert_eq!(g.players[0].life, 20 - hands.len() as i32);
        let events = g
            .turn_store
            .turn_history
            .event_records
            .iter()
            .filter_map(|r| r.event.downcast::<DamageEvent>())
            .filter(|e| e.source == src && e.target == DamageTarget::Player(A))
            .map(|e| e.amount)
            .collect::<Vec<_>>();
        assert_eq!(events, vec![hands.len() as u32]);
    }
}
fn eureka(c: &Case) {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    let mut dm = yes();
    let mut hits = vec![];
    let mut misses = vec![];
    match c.id {
        21650 => hits.push(put(
            &mut g,
            &real("walking-ballista", "Walking Ballista"),
            A,
            H,
        )),
        21651 => {
            dm.first_pass = true;
            for p in [A, C] {
                hits.push(put(&mut g, &sample(CardType::Creature).build(), p, H));
            }
        }
        _ => {
            watch(&mut g, Trigger::spell_cast(None, PlayerFilter::You));
            for t in [
                CardType::Artifact,
                CardType::Creature,
                CardType::Enchantment,
                CardType::Land,
                CardType::Planeswalker,
            ] {
                hits.push(put(&mut g, &sample(t).build(), A, H));
            }
            for t in [CardType::Instant, CardType::Sorcery] {
                misses.push(put(&mut g, &sample(t).build(), A, H));
            }
        }
    }
    spell(&mut g, &c.def, vec![]);
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    for &s in &hits {
        at(&g, s, F);
    }
    for s in misses {
        at(&g, s, H);
    }
    if c.id == 21650 {
        assert_eq!(
            g.counter_count(at(&g, hits[0], F), CounterType::PlusOnePlusOne),
            0
        );
    }
    if c.id == 21651 {
        assert!(!dm.first_pass);
    }
    if c.id == 21652 {
        assert!(drain(&mut g).entries.is_empty());
        assert_eq!(g.players[0].lands_played_this_turn, 0);
    }
}
fn fury(c: &Case) {
    for alternative in [false, true] {
        let mut g = game();
        let w = watch(
            &mut g,
            if c.id == 30160 {
                Trigger::player_shuffles_library(PlayerFilter::You, false, false)
            } else {
                Trigger::spell_cast(None, PlayerFilter::You)
            },
        );
        let mut dm = yes();
        let mut offered = vec![];
        let mut oversize = None;
        if c.id == 30153 {
            offered.push(put(&mut g, &real("grizzly-bears", "Grizzly Bears"), A, L));
            offered.push(put(&mut g, &real("counterspell", "Counterspell"), A, L));
            seed(&mut g, CardType::Land, A);
            seed(&mut g, CardType::Land, A);
        } else {
            for cost in [4, 5, 6] {
                let s = put(
                    &mut g,
                    &sample(CardType::Creature)
                        .mana_cost(ManaCost::from_generic(cost))
                        .build(),
                    A,
                    L,
                );
                if cost == 6 {
                    oversize = Some(s)
                } else {
                    offered.push(s)
                }
            }
            seed(&mut g, CardType::Land, A);
        }
        let origin = spell(&mut g, &c.def, vec![]);
        let source = key(&g, origin);
        if c.id == 30153 && alternative {
            dm.target = Some(origin);
        }
        let pass = c.id == 30160 || c.id == 30158 && alternative;
        dm.yes = !pass;
        let rng = g.random_seed();
        resolve(&mut g, &mut dm);
        assert_ne!(rng, g.random_seed());
        assert!(g.players[0].library.is_empty());
        at(&g, source, G);
        if let Some(s) = oversize {
            at(&g, s, X);
        }
        if pass {
            assert!(g.stack.is_empty());
            assert_eq!(g.exile.len(), 4);
            if c.id == 30160 {
                let q = drain(&mut g);
                assert_eq!(q.entries.iter().filter(|e| e.source == w).count(), 1);
            } else {
                g.player_mut(A).unwrap().mana_pool.colorless = 6;
                assert!(!ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::CastSpell{spell_id,..} if g.exile.contains(spell_id))));
            }
        } else {
            assert_eq!(g.stack.len(), 2);
            for &s in &offered {
                at(&g, s, S);
            }
            if c.id == 30153 {
                let bear = at(&g, offered[0], S);
                let counter = at(&g, offered[1], S);
                assert_eq!(g.stack.last().unwrap().object_id, counter);
                assert_eq!(
                    g.stack.last().unwrap().targets,
                    vec![Target::Object(if alternative { origin } else { bear })]
                );
                resolve(&mut g, &mut dm);
                assert_eq!(g.stack.len(), usize::from(alternative));
            } else if c.id == 30154 {
                let mut q = drain(&mut g);
                assert_eq!(q.entries.len(), 2);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert!(g.stack.iter().skip(2).all(|e| e.object_id == w));
                for _ in 0..2 {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.players[0].life, 22);
                assert_eq!(g.stack.len(), 2);
            }
        }
        if !matches!(c.id, 30153 | 30158) {
            break;
        }
    }
}
fn chaos(c: &Case) {
    use CardType::*;
    let types = match c.id {
        10970 => vec![Artifact, Creature, Enchantment, Land, Planeswalker],
        10972 => vec![Enchantment],
        10973 => vec![Instant, Sorcery],
        _ => vec![Creature],
    };
    for t in types {
        let mut g = game();
        let w = watch(
            &mut g,
            Trigger::player_shuffles_library(PlayerFilter::Specific(B), false, false),
        );
        let token = g.create_token_object_from_definition(&sample(Creature).build(), B, F);
        let d = if c.id == 10972 {
            real("pacifism", "Pacifism")
        } else {
            sample(t).build()
        };
        let hit = put(&mut g, &d, B, L);
        spell(&mut g, &c.def, vec![Target::Object(token)]);
        let mut dm = yes();
        resolve(&mut g, &mut dm);
        assert!(dm.public.contains(&hit));
        let dst = if matches!(c.id, 10972 | 10973) { L } else { F };
        at(&g, hit, dst);
        assert!(!g.battlefield.contains(&token));
        assert_eq!(
            drain(&mut g)
                .entries
                .iter()
                .filter(|e| e.source == w)
                .count(),
            1
        );
    }
}
fn starrix(c: &Case) {
    for valid in [false, true] {
        let mut g = game();
        g.turn.active_player = B;
        g.player_mut(A).unwrap().lands_played_this_turn = 1;
        let anchor = if valid {
            Some(g.create_object_from_definition(&sample(CardType::Land).hexproof().build(), B, F))
        } else {
            None
        };
        let aura = put(&mut g, &real("wild-growth", "Wild Growth"), A, L);
        let land = seed(&mut g, CardType::Land, A);
        let non = seed(&mut g, CardType::Instant, A);
        let src = ability(&mut g, c);
        for _ in 0..if c.id == 4379 { 4 } else { 2 } {
            g.mark_mutated(src);
        }
        assert!(g.stack.last().unwrap().targets.is_empty());
        resolve(&mut g, &mut yes());
        at(&g, non, X);
        at(&g, land, F);
        assert_eq!(g.players[0].lands_played_this_turn, 1);
        if let Some(x) = anchor {
            let a = at(&g, aura, F);
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        } else {
            at(&g, aura, X);
        }
        assert!(g.players[0].library.is_empty());
    }
}
fn ulti(c: &Case) {
    let mut g = game();
    let ward = real("soul-warden", "Soul Warden");
    let a = put(&mut g, &ward, A, L);
    let b = put(&mut g, &ward, A, L);
    let rest = (0..3)
        .map(|_| seed(&mut g, CardType::Instant, A))
        .collect::<Vec<_>>();
    let src = spell(&mut g, &c.def, vec![]);
    let s = key(&g, src);
    let n = match c.id {
        26234 => 1,
        26238 => 0,
        _ => 2,
    };
    let mut dm = Pick {
        yes: n > 0,
        only: true,
        allowed: vec![a, b].into_iter().take(n).collect(),
        ..Default::default()
    };
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    at(&g, s, X);
    assert!(dm.public.is_empty());
    assert_eq!(g.battlefield.len(), n);
    assert_eq!(g.players[0].hand.len(), 5 - n);
    for r in rest {
        at(&g, r, H);
    }
    if n == 2 {
        assert_eq!(drain(&mut g).entries.len(), 2);
    }
}
fn gift(c: &Case) {
    use CardType::*;
    for mode in 0..if c.id == 26795 { 4 } else { 2 } {
        let mut g = game();
        let mut dm = yes();
        dm.only = true;
        if c.id == 42972 {
            let d = real("grizzly-bears", "Grizzly Bears");
            g.create_object_from_definition(&d, B, F);
            let hit = put(&mut g, &d, A, L);
            for _ in 0..6 {
                seed(&mut g, Instant, A);
            }
            dm.yes = mode == 1;
            if mode == 1 {
                dm.allowed.push(hit)
            }
            spell(&mut g, &c.def, vec![]);
            resolve(&mut g, &mut dm);
            assert!(dm.public.iter().all(|&s| s == hit));
            at(&g, hit, if mode == 1 { F } else { L });
            continue;
        }
        let left = match c.id {
            4172 => put(
                &mut g,
                &sample(Creature)
                    .card_types(vec![Artifact, Creature])
                    .build(),
                A,
                L,
            ),
            26794 => put(&mut g, &real("dryad-arbor", "Dryad Arbor"), A, L),
            _ => seed(&mut g, Creature, A),
        };
        let right = seed(
            &mut g,
            if mode == 0 && c.id != 26795 {
                Creature
            } else if c.id == 4172 {
                Artifact
            } else {
                Land
            },
            A,
        );
        for _ in 0..if c.id == 4172 { 8 } else { 2 } {
            seed(&mut g, Instant, A);
        }
        if c.id != 26795 || mode & 1 == 1 {
            dm.allowed.push(left);
        }
        if c.id != 26795 || mode & 2 == 2 {
            dm.allowed.push(right);
        }
        dm.yes = !dm.allowed.is_empty();
        if c.id == 4172 {
            ability(&mut g, c);
        } else {
            spell(&mut g, &c.def, vec![]);
        }
        resolve(&mut g, &mut dm);
        assert_eq!(g.players[0].hand.len(), dm.allowed.len());
        for s in dm.allowed {
            at(&g, s, H);
        }
    }
}
fn creative(c: &Case) {
    use CardType::*;
    for variant in 0..if c.id == 32857 { 3 } else { 1 } {
        let mut g = game();
        let watch = watch(
            &mut g,
            Trigger::player_shuffles_library(PlayerFilter::Specific(B), false, false),
        );
        let mut targets = vec![];
        let mut hits = vec![];
        if c.id == 32856 {
            g.create_object_from_definition(&real("rest-in-peace", "Rest in Peace"), A, F);
        }
        let num = if matches!(c.id, 32853 | 32856) { 2 } else { 1 };
        let stop = seed(&mut g, Land, B);
        for i in 0..num {
            let mut victim = sample(Creature);
            let protected = c.id == 32854 || c.id == 32856 && i == 0;
            if protected {
                victim = victim.indestructible();
            }
            let x = g.create_object_from_definition(&victim.build(), B, F);
            targets.push(Target::Object(x));
            if !protected && c.id != 32855 {
                let d = if c.id == 32853 {
                    real("soul-warden", "Soul Warden")
                } else {
                    sample(Creature)
                        .card_types(match variant {
                            0 => vec![Creature],
                            1 => vec![Artifact],
                            _ => vec![Artifact, Creature],
                        })
                        .build()
                };
                hits.push(put(&mut g, &d, B, L));
            }
        }
        let first = seed(&mut g, Instant, B);
        let src = spell(&mut g, &c.def, targets);
        g.object_mut(src).unwrap().x_value = Some(num);
        g.stack.last_mut().unwrap().x_value = Some(num);
        let mut dm = yes();
        resolve(&mut g, &mut dm);
        let q = drain(&mut g);
        assert_eq!(
            q.entries.iter().filter(|e| e.source == watch).count(),
            usize::from(c.id != 32854)
        );
        assert_eq!(dm.public.contains(&first), c.id != 32854);
        assert_eq!(dm.public.contains(&stop), c.id == 32855);
        for s in hits {
            let x = at(&g, s, F);
            assert!(dm.public.contains(&s));
            if c.id == 32853 {
                assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), 1);
            }
        }
        if c.id == 32855 {
            assert!(g.exile.is_empty());
        }
        if c.id == 32856 {
            assert!(g.players[1].graveyard.is_empty());
            assert_eq!(g.players[1].library.len(), 2);
        }
    }
}
fn glimpse(c: &Case) {
    let mut g = game();
    let ward = real("soul-warden", "Soul Warden");
    if c.id == 27238 {
        for _ in 0..2 {
            g.create_token_object_from_definition(&sample(CardType::Artifact).build(), A, F);
            put(&mut g, &ward, A, L);
        }
    } else {
        for _ in 0..2 {
            g.create_object_from_definition(&ward, A, F);
        }
    }
    spell(&mut g, &c.def, vec![]);
    let mut dm = yes();
    resolve(&mut g, &mut dm);
    assert!(g.stack.is_empty());
    assert_eq!(g.battlefield.len(), 2);
    for &x in &g.battlefield {
        assert_eq!(g.current_name(x).unwrap(), "Soul Warden");
    }
    let mut q = drain(&mut g);
    assert_eq!(q.entries.len(), 2);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 2);
}
fn evoke(c: &Case) {
    for banned in [false, true] {
        let mut g = game();
        g.turn.phase = Phase::Beginning;
        g.turn.step = Some(Step::Upkeep);
        let d = if banned {
            real("mandate-of-peace", "Mandate of Peace")
        } else {
            real("grizzly-bears", "Grizzly Bears")
        };
        let s = put(&mut g, &d, A, H);
        g.create_object_from_definition(&c.def, B, F);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        resolve(&mut g, &mut Pick::default());
        if banned {
            at(&g, s, H);
            assert!(g.stack.is_empty());
        } else {
            at(&g, s, S);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, &mut yes());
            at(&g, s, F);
        }
    }
}
fn top(c: &Case) {
    for mode in 0..2 {
        let mut g = game();
        let p = if c.id == 58207 { B } else { A };
        g.turn.active_player = p;
        let mut dm = Pick::default();
        if c.id == 30061 {
            let left = seed(
                &mut g,
                if mode == 0 {
                    CardType::Creature
                } else {
                    CardType::Land
                },
                A,
            );
            let right = seed(&mut g, CardType::Instant, B);
            spell(&mut g, &c.def, vec![]);
            resolve(&mut g, &mut dm);
            for (who, s) in [(A, left), (B, right)] {
                assert_eq!(g.player(who).unwrap().library.last(), Some(&at(&g, s, L)));
                assert!(dm.public.contains(&s));
            }
        } else if c.id == 52537 {
            let s = seed(
                &mut g,
                if mode == 0 {
                    CardType::Creature
                } else {
                    CardType::Land
                },
                A,
            );
            spell(&mut g, &c.faces[1], vec![]);
            resolve(&mut g, &mut dm);
            at(&g, s, H);
            assert!(!dm.public.contains(&s));
        } else if c.id == 58207 {
            let s = put(&mut g, &real("grizzly-bears", "Grizzly Bears"), B, L);
            let x = g.create_object_from_definition(&c.def, A, F);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            resolve(&mut g, &mut dm);
            at(&g, s, G);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            assert_eq!(g.current_name(x).unwrap(), "Grizzly Bears");
            assert!(g.current_is_creature(x));
            assert!(
                !g.current_card_types(x)
                    .unwrap()
                    .contains(&CardType::Enchantment)
            );
            break;
        } else {
            let s = seed(&mut g, CardType::Creature, A);
            dm.decisions = vec![false, mode == 1];
            ability(&mut g, c);
            resolve(&mut g, &mut dm);
            at(&g, s, if mode == 1 { G } else { L });
            assert!(!dm.public.contains(&s));
        }
    }
}
fn etali(c: &Case) {
    let mut g = game();
    let mut cards = vec![];
    for p in [A, B] {
        if p == A || c.id == 21480 {
            cards.push(put(&mut g, &real("grizzly-bears", "Grizzly Bears"), p, L));
        }
        if p == B || c.id == 21480 {
            cards.push(seed(&mut g, CardType::Land, p));
        }
    }
    let src = ability(&mut g, c);
    resolve(&mut g, &mut Pick::default());
    if c.id == 21487 {
        let mut dm = yes();
        for p in [A, B] {
            seed(&mut g, CardType::Land, p);
        }
        let first = c
            .def
            .abilities
            .iter()
            .find_map(|a| {
                if let AbilityKind::Triggered(t) = &a.kind {
                    Some(t.effects.clone())
                } else {
                    None
                }
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(src, A, first));
        resolve(&mut g, &mut dm);
    }
    assert!(g.stack.is_empty());
    g.next_turn();
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g.player_mut(A).unwrap().mana_pool.green = 4;
    let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
    for s in cards {
        let x = at(&g, s, X);
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        );
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "belzenlok" => belzenlok(c),
        "eureka" => eureka(c),
        "fury" => fury(c),
        "chaos" => chaos(c),
        "starrix" => starrix(c),
        "ulti" => ulti(c),
        "gift" => gift(c),
        "creative" => creative(c),
        "glimpse" => glimpse(c),
        "evoke" => evoke(c),
        "top" => top(c),
        "etali" => etali(c),
        _ => unreachable!(),
    }
}

//! Distinguish private inspections from public reveals and check the state
//! at the moment an opponent is asked to make a guess.
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Subtype, Target, TriggerEvent, TriggerQueue,
    apply_attacker_declarations, check_triggers,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
        TextInputContext, ViewCardsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    ids::StableId,
};
#[derive(Default)]
struct Choice {
    name: &'static str,
    named: Vec<PlayerId>,
    seen: Vec<(PlayerId, StableId, bool)>,
    yes: bool,
    guess: Option<bool>,
    guessed: bool,
    prefer: Option<ObjectId>,
    skip_grave: bool,
    optional_hidden: bool,
    grave: bool,
    ts: Vec<Target>,
    chosen: Vec<ObjectId>,
    why: Vec<String>,
}
impl Choice {
    fn public(&self, k: StableId) -> bool {
        self.seen.iter().any(|(_, id, p)| *id == k && *p)
    }
    fn opponent(&self, g: &GameState) {
        if let Some(id) = self.prefer {
            assert!(
                self.chosen.contains(&id),
                "select card before opponent guesses"
            );
            assert!(!self.public(key(g, id)));
            assert!(!g.physical_card_viewable_by(id, B));
        }
        if !self.name.is_empty() {
            assert_eq!(self.named, [A]);
        }
    }
}
impl DecisionMaker for Choice {
    fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
        self.named.push(c.player);
        let name = if c.player == B { "Island" } else { self.name };
        assert!(c.allows_card_name(g, name));
        name.to_string()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.why.push(c.description.clone());
        assert!(self.why.len() < 32);
        if c.player == B
            && let Some(b) = self.guess
        {
            self.opponent(g);
            self.guessed = true;
            return b;
        }
        // Decline the first may (reveal) and accept the subsequent may
        // (move to graveyard), including generic prompts.
        if self.grave && (self.why.len() > 1 || c.description.to_lowercase().contains("graveyard"))
        {
            return c.can_accept;
        }
        self.yes && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(i) = c.player_choices.iter().position(|p| *p == B) {
            return vec![i];
        }
        if c.player == B
            && let Some(b) = self.guess
        {
            self.opponent(g);
            self.guessed = true;
            let option = c.options.iter().find(|o| {
                let t = o.description.to_ascii_lowercase();
                o.legal
                    && if b {
                        t.starts_with("yes")
                            || t.starts_with("it's ")
                            || t == "greater"
                            || t == "true"
                    } else {
                        t.starts_with("no")
                            || t.starts_with("it isn't ")
                            || t == "false"
                            || t == "less than or equal"
                    }
            });
            return vec![
                option
                    .unwrap_or_else(|| panic!("unrecognized guess choices {:?}", c.options))
                    .index,
            ];
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case("land"))
        {
            return vec![o.index];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.ts {
            assert!(c.requirements.iter().any(|r| r.legal_targets.contains(t)));
        }
        self.ts.clone()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if let Some(x) = self.prefer {
            ids.sort_by_key(|&id| id != x);
        }
        if self.skip_grave {
            ids.retain(|&id| g.object(id).unwrap().zone != GY);
        }
        if self.optional_hidden {
            ids.retain(|&id| g.object(id).unwrap().zone == GY);
        }
        ids.truncate(if self.yes {
            c.max.unwrap_or(ids.len())
        } else {
            c.min
        });
        self.chosen.extend_from_slice(&ids);
        ids
    }
    fn view_cards(&mut self, g: &GameState, p: PlayerId, cards: &[ObjectId], c: &ViewCardsContext) {
        for &id in cards {
            if let Some(o) = g.object(id) {
                self.seen.push((p, o.stable_id, c.public));
            }
        }
    }
}
fn key(g: &GameState, id: ObjectId) -> StableId {
    g.object(id).unwrap().stable_id
}
fn zone(g: &GameState, k: StableId) -> Zone {
    g.object(g.find_object_by_stable_id(k).unwrap())
        .unwrap()
        .zone
}
fn place(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&real(name), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, n: usize) {
    let d = real("Forest");
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Library);
    }
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn resolve(g: &mut GameState, dm: &mut Choice) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn drain(g: &mut GameState, dm: &mut Choice) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn stage(g: &mut GameState, c: &Case, ts: Vec<Target>) {
    let s = g.create_object_from_definition(&c.def, A, Stack);
    g.push_to_stack(StackEntry::new(s, A).with_targets(ts));
}
fn ability(g: &mut GameState, c: &Case, activated: bool, ts: Vec<Target>) -> ObjectId {
    let s = g.create_object_from_definition(&c.def, A, BF);
    let (i, p) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if activated => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if !activated => Some((i, t.effects.clone())),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
    s
}
fn enter(g: &mut GameState, c: &Case, dm: &mut Choice) -> ObjectId {
    stage(g, c, vec![]);
    let k = key(g, g.stack.last().unwrap().object_id);
    resolve(g, dm);
    let x = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ','\''],"-"),"faces":[n]}))
        .remove(0)
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn hit(g: &GameState, x: ObjectId, n: u32) -> TriggerQueue {
    let e = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            x,
            DamageTarget::Player(B),
            n,
            true,
            EventCause::combat_damage(x),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn trap(c: &Case) {
    let mut g = game();
    let mut dm = Choice {
        name: "Opt",
        yes: true,
        ..Default::default()
    };
    let s = enter(&mut g, c, &mut dm);
    assert_eq!(dm.named, [A]);
    assert!(g.stack.is_empty());
    if c.id == 7852 {
        assert_eq!(g.chosen_named_option(s), Some("Opt"));
        drain(&mut g, &mut dm);
        assert!(g.stack.is_empty(), "naming does not use the stack");
        return;
    }
    // Isolate sacrifice and countering from the independent problem where
    // even an unrelated draw generates a stack entry.
    let mut ids = vec![place(&mut g, "Opt", B, Library)];
    if c.id == 7851 {
        ids.push(place(&mut g, "Island", B, Library));
    }
    ids.push(place(&mut g, "Opt", B, Library));
    let ks = ids.iter().map(|&id| key(&g, id)).collect::<Vec<_>>();
    let draw = g.new_object_id();
    let n = if c.id == 7851 { 3 } else { 2 };
    g.push_to_stack(StackEntry::ability(draw, B, vec![Effect::draw(n)]));
    resolve(&mut g, &mut dm);
    assert_eq!(hand(&g, B), n as usize);
    assert_eq!(g.player(B).unwrap().life, 20);
    assert!(g.stack.is_empty());
    if c.id == 7851 {
        // Automatic draw reveals are emitted by the draw pipeline rather
        // than necessarily opening a view-cards prompt.
        let shown: Vec<_> = g
            .turn_store
            .turn_history
            .event_records
            .iter()
            .filter_map(|r| r.event.downcast::<ironsmith::events::CardRevealedEvent>())
            .filter(|e| e.player == B)
            .map(|e| e.card)
            .collect();
        for (k, old) in ks.into_iter().zip(ids) {
            let now = g.find_object_by_stable_id(k).unwrap();
            assert!(
                dm.public(k) || shown.contains(&old) || shown.contains(&now),
                "missing public draw reveal for {old:?}"
            );
        }
    }
    drain(&mut g, &mut dm);
    assert_eq!(g.stack.len(), 2);
    match c.id {
        7848 => {
            g.move_object_by_effect(s, GY).unwrap();
        }
        7849 => {
            for _ in 0..2 {
                let to = g.stack.last().unwrap().target_id();
                let id = place(&mut g, "Stifle", A, Stack);
                g.push_to_stack(StackEntry::new(id, A).with_targets(vec![O(to)]));
                resolve(&mut g, &mut dm);
            }
            assert!(g.stack.is_empty());
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.player(B).unwrap().life, 20);
            return;
        }
        _ => {}
    }
    for _ in 0..2 {
        resolve(&mut g, &mut dm);
        assert_eq!(
            g.player(B).unwrap().life,
            if c.id == 7848 { 20 } else { 10 }
        );
        assert!(!g.battlefield.contains(&s));
    }
}
fn guess(c: &Case) {
    if c.id == 13186 {
        let mut g = game();
        let mut dm = Choice {
            name: "Forest",
            ..Default::default()
        };
        let s = g.create_object_from_definition(&c.def, A, BF);
        let ks = [A, B].map(|p| {
            place(&mut g, "Mountain", p, Library);
            let x = place(&mut g, "Forest", p, Library);
            key(&g, x)
        });
        let mut q = attack(&mut g, &[s]);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        resolve(&mut g, &mut dm);
        assert_eq!(dm.named, [A, B]);
        assert_eq!(zone(&g, ks[0]), Hand);
        assert_eq!(
            g.find_object_by_stable_id(ks[1]).unwrap(),
            g.player(B).unwrap().library[0]
        );
        assert!(ks.iter().all(|&k| dm.public(k)));
        return;
    }
    for correct in [true, false] {
        for yes in [false, true] {
            let mut g = game();
            let mut dm = Choice {
                yes,
                ..Default::default()
            };
            if matches!(c.id, 38602..=38605) {
                fill(&mut g, A, 2);
                let x = place(&mut g, "Opt", A, Hand);
                let k = key(&g, x);
                dm.name = "Opt";
                dm.guess = Some(correct);
                ability(&mut g, c, true, vec![P(B)]);
                resolve(&mut g, &mut dm);
                assert!(dm.guessed);
                assert_eq!(dm.public(k), yes);
                assert_eq!(hand(&g, A), 1 + usize::from(yes && !correct));
            } else if matches!(c.id, 28039..=28041) {
                let s = g.create_object_from_definition(&c.def, A, BF);
                let k = (c.id != 28039).then(|| {
                    let x = place(&mut g, "Forest", A, Library);
                    key(&g, x)
                });
                let mut q = attack(&mut g, &[s]);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                dm.guess = Some(correct);
                resolve(&mut g, &mut dm);
                assert!(dm.guessed);
                if let Some(k) = k {
                    assert!(dm.public(k));
                    assert_eq!(hand(&g, A), usize::from(!correct));
                    assert_eq!(g.combat.as_ref().unwrap().attackers.is_empty(), correct);
                } else {
                    assert!(g.player(A).unwrap().attempted_draw_from_empty_library);
                }
            } else {
                let doctor = c.id == 67444;
                let s = g.create_object_from_definition(&c.def, A, BF);
                let name = if c.id == 41235 {
                    "Forest"
                } else {
                    "Grizzly Bears"
                };
                let x = place(&mut g, name, A, Hand);
                let k = key(&g, x);
                place(&mut g, "Island", A, Hand);
                dm.prefer = Some(x);
                dm.guess = Some(correct == doctor);
                let mut q = if doctor {
                    attack(&mut g, &[s])
                } else {
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::CombatDamage);
                    hit(&g, s, 1)
                };
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, &mut dm);
                assert!(dm.guessed);
                let cast = yes && !correct && c.id != 41235;
                assert_eq!(zone(&g, k), if cast { Stack } else { Hand });
                assert_eq!(g.stack.len(), usize::from(cast));
                if !cast {
                    assert!(!dm.public(k));
                    assert!(!g.physical_card_viewable_by(x, B));
                }
                if doctor {
                    assert_eq!(g.battlefield.len(), if cast { 1 } else { 2 });
                }
            }
        }
    }
}
fn castable(g: &mut GameState, p: PlayerId, x: ObjectId) -> bool {
    g.turn.priority_player = Some(p);
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
}
fn naming(c: &Case) {
    let mut g = game();
    let mut dm = Choice {
        name: "Opt",
        yes: true,
        ts: vec![P(B)],
        ..Default::default()
    };
    match c.id {
        2550 | 2551 | 60814 => {
            let third = PlayerId(2);
            let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
            h.turn.phase = Phase::FirstMain;
            h.turn.active_player = A;
            h.turn.priority_player = Some(A);
            let visible = place(&mut h, "Island", B, Hand);
            let v = key(&h, visible);
            let s = enter(&mut h, c, &mut dm);
            assert!(
                dm.seen
                    .iter()
                    .any(|&(p, k, pub_)| p == A && k == v && !pub_)
            );
            assert_eq!(h.chosen_named_option(s), Some("Opt"));
            if c.id == 2550 {
                for p in [B, third] {
                    let id = place(&mut h, "Opt", p, Hand);
                    h.player_mut(p).unwrap().mana_pool.blue = 1;
                    assert!(!castable(&mut h, p, id));
                    h.player_mut(p).unwrap().mana_pool.colorless = 2;
                    assert!(castable(&mut h, p, id));
                }
            }
        }
        11135 => {
            dm.name = "Mountain";
            let x = g.create_object_from_definition(&c.def, A, BF);
            let mut q = attack(&mut g, &[x]);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert!(dm.named.is_empty());
            resolve(&mut g, &mut dm);
            assert_eq!(dm.named, [A]);
        }
        67955..=67957 => {
            for z in [Hand, Hand, GY, Library] {
                place(&mut g, "Opt", B, z);
            }
            dm.optional_hidden = c.id == 67957;
            stage(&mut g, c, vec![P(B)]);
            assert!(dm.named.is_empty());
            resolve(&mut g, &mut dm);
            assert_eq!(dm.named, [A]);
            assert_eq!(g.player(B).unwrap().life, 14);
            assert_eq!(
                g.turn_store
                    .turn_history
                    .event_records
                    .iter()
                    .filter(|r| r.event.downcast::<DamageEvent>().is_some())
                    .count(),
                1
            );
            assert!(g.player(B).unwrap().graveyard.is_empty());
            assert_eq!(hand(&g, B), if c.id == 67957 { 2 } else { 0 });
            assert_eq!(g.exile.len(), if c.id == 67957 { 1 } else { 4 });
        }
        _ => {
            let skip = matches!(c.id, 2227 | 67484);
            let unseen = matches!(c.id, 2226 | 67421 | 67483);
            let saga = matches!(c.id, 67418..=67422);
            let brain = matches!(c.id, 67483..=67485);
            dm.skip_grave = skip;
            dm.name = if unseen { "Opt" } else { "Forest" };
            if skip {
                place(&mut g, dm.name, B, GY);
            }
            let permanent = (c.id == 67420).then(|| place(&mut g, dm.name, B, BF));
            for _ in 0..if skip { 2 } else { 6 } {
                place(&mut g, dm.name, B, Library);
            }
            if saga {
                let s = g.create_object_from_definition(&c.faces[0], A, BF);
                g.add_counters(s, ironsmith::CounterType::Lore, 1).unwrap();
                g.take_pending_trigger_events();
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, s, 1, &mut q)
                    .unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            } else if brain {
                let s = g.create_object_from_definition(&c.def, A, BF);
                super::myriad::fund(&mut g, "2");
                let act = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                    .unwrap();
                super::myriad::act(&mut g, A, act, &mut dm).unwrap();
            } else {
                stage(&mut g, c, vec![P(B)]);
            }
            assert!(dm.named.is_empty());
            assert_eq!(g.stack.last().unwrap().targets, vec![P(B)]);
            resolve(&mut g, &mut dm);
            assert_eq!(dm.named, [A]);
            assert_eq!(
                g.exile
                    .iter()
                    .filter(|&&id| g.object(id).unwrap().name == dm.name)
                    .count(),
                if skip { 2 } else { 4 }
            );
            assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(skip));
            if let Some(x) = permanent {
                assert!(g.battlefield.contains(&x));
            }
        }
    }
}
fn tutor(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let mut dm = Choice {
            yes: true,
            ..Default::default()
        };
        if matches!(c.id, 31209 | 31210) {
            let k = place(&mut g, "Ornithopter", A, Library);
            let stable = key(&g, k);
            let s = enter(&mut g, c, &mut dm);
            drain(&mut g, &mut dm);
            resolve(&mut g, &mut dm);
            let x = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.exile.contains(&x));
            if flag {
                if c.id == 31209 {
                    g.move_object_by_effect(s, GY).unwrap();
                } else {
                    let src = g.new_object_id();
                    g.push_to_stack(StackEntry::ability(
                        src,
                        B,
                        vec![Effect::gain_control_with_duration(
                            ironsmith::ChooseSpec::SpecificObject(s),
                            ironsmith::Until::Forever,
                        )],
                    ));
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.current_controller(s), Some(B));
                }
            }
            assert!(g.physical_card_viewable_by(x, A));
            assert!(!g.physical_card_viewable_by(x, B));
            assert!(castable(&mut g, A, x));
            g.turn.active_player = B;
            assert!(!castable(&mut g, B, x));
            continue;
        }
        let bargain = matches!(c.id, 16472..=16474);
        let empty = bargain && !flag;
        let demon = c.id == 16479 && !flag;
        if c.id == 16479 && flag {
            for n in ["Opt", "Forest", "Grizzly Bears", "Sol Ring"] {
                place(&mut g, n, A, GY);
            }
        }
        let x = place(
            &mut g,
            if demon {
                "Demon of Catastrophes"
            } else {
                "Opt"
            },
            A,
            Library,
        );
        let k = key(&g, x);
        dm.prefer = Some(x);
        fill(
            &mut g,
            A,
            if bargain {
                if empty { 12 } else { 13 }
            } else {
                2
            },
        );
        stage(&mut g, c, vec![]);
        resolve(&mut g, &mut dm);
        if bargain {
            assert_eq!(g.exile.len(), 13);
        }
        assert_eq!(hand(&g, A), usize::from(!empty));
        if !empty {
            assert_eq!(zone(&g, k), Hand);
            assert_eq!(dm.public(k), demon);
            assert!(!g.physical_card_viewable_by(g.find_object_by_stable_id(k).unwrap(), B));
        }
        if c.id == 28835 {
            assert_eq!(g.player(A).unwrap().life, 17);
        }
    }
}
fn optional(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut dm = Choice {
            yes,
            ..Default::default()
        };
        if matches!(c.id, 6486 | 9205) {
            let x = place(&mut g, "Opt", B, Hand);
            let k = key(&g, x);
            place(&mut g, "Island", B, Hand);
            if c.id == 6486 {
                let s = enter(&mut g, c, &mut dm);
                let mut q = hit(&g, s, 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            } else {
                dm.name = "Opt";
                dm.ts = vec![P(B)];
                ability(&mut g, c, false, vec![]);
                creature(&mut g, "Payment", 1, 1);
            }
            resolve(&mut g, &mut dm);
            assert!(dm.named.is_empty());
            assert!(!dm.public(k));
            drain(&mut g, &mut dm);
            assert_eq!(g.stack.len(), usize::from(yes));
            if yes {
                assert!(dm.named.is_empty());
                assert!(!dm.public(k));
                resolve(&mut g, &mut dm);
                assert!(dm.public(k));
                assert_eq!(zone(&g, k), if c.id == 6486 { Exile } else { GY });
            }
            assert_eq!(hand(&g, B), if yes { 1 } else { 2 });
            continue;
        }
        if matches!(c.id, 45309 | 45310) {
            let x = creature(&mut g, "Target", 4, 8);
            dm.ts = vec![O(x)];
            dm.yes = true;
            let h = place(&mut g, "Dark Ritual", A, Hand);
            let k = key(&g, h);
            enter(&mut g, c, &mut dm);
            drain(&mut g, &mut dm);
            assert!(!dm.public(k));
            if !yes {
                g.move_object_by_effect(x, Exile).unwrap();
            }
            resolve(&mut g, &mut dm);
            assert_eq!(dm.public(k), yes);
            if yes {
                assert_eq!(g.current_power(x), Some(3));
            }
            continue;
        }
        let name = match c.id {
            26053 => "Grizzly Bears",
            58917 => "Ornithopter",
            _ => "Forest",
        };
        let x = place(&mut g, name, A, Library);
        let k = key(&g, x);
        let s = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 26053 {
            g.set_chosen_subtype(s, Subtype::Bear);
        }
        if c.id == 56137 {
            let art = place(&mut g, "Ornithopter", A, Stack);
            g.push_to_stack(StackEntry::new(art, A));
            resolve(&mut g, &mut dm);
            drain(&mut g, &mut dm);
        } else {
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        }
        dm.grave = !yes;
        resolve(&mut g, &mut dm);
        assert_eq!(dm.public(k), yes, "prompts {:?}", dm.why);
        let dest = if yes || c.id == 24060 {
            Hand
        } else if c.id == 58917 {
            Library
        } else {
            GY
        };
        assert_eq!(zone(&g, k), dest, "prompts {:?}", dm.why);
        if c.id == 24060 {
            assert_eq!(g.battlefield.len(), 1 + usize::from(yes));
        }
    }
}
fn reveal(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut dm = Choice {
            yes,
            ..Default::default()
        };
        match c.id {
            9583 => {
                if yes {
                    place(&mut g, "Opt", A, GY);
                }
                let x = place(&mut g, "Opt", A, Library);
                let k = key(&g, x);
                ability(&mut g, c, true, vec![]);
                resolve(&mut g, &mut dm);
                assert!(dm.public(k));
                assert_eq!(zone(&g, k), if yes { GY } else { Hand });
                assert_eq!(
                    g.turn_store.turn_history.cards_drawn_by_player(A) as usize,
                    usize::from(!yes)
                );
            }
            13692 => {
                fill(&mut g, A, 8);
                let keys: Vec<_> = g
                    .player(A)
                    .unwrap()
                    .library
                    .iter()
                    .rev()
                    .take(3)
                    .map(|&id| key(&g, id))
                    .collect();
                stage(&mut g, c, vec![P(B)]);
                resolve(&mut g, &mut dm);
                for k in keys {
                    assert!(dm.public(k));
                    assert_eq!(zone(&g, k), if yes { Hand } else { GY });
                }
                assert_eq!(hand(&g, A), if yes { 3 } else { 5 });
                assert_eq!(
                    g.turn_store.turn_history.cards_drawn_by_player(A),
                    if yes { 0 } else { 5 }
                );
            }
            21251 => {
                let body = creature(&mut g, "Body", 4, 8);
                let x = place(
                    &mut g,
                    if yes { "Grizzly Bears" } else { "Opt" },
                    A,
                    Library,
                );
                let k = key(&g, x);
                fill(&mut g, A, 2);
                stage(&mut g, c, vec![O(body)]);
                assert!(!dm.public(k));
                resolve(&mut g, &mut dm);
                assert!(dm.public(k));
                let delta = if yes { 2 } else { 1 };
                assert_eq!(
                    (g.current_power(body), g.current_toughness(body)),
                    (Some(4 + delta), Some(8 - delta))
                );
                assert_eq!(g.player(A).unwrap().library.len(), 3);
            }
            26954 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                fill(&mut g, A, 2);
                let keys: Vec<_> = g
                    .player(A)
                    .unwrap()
                    .library
                    .iter()
                    .map(|&id| key(&g, id))
                    .collect();
                let mut q = hit(&g, x, 7);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                resolve(&mut g, &mut dm);
                assert!(keys.iter().all(|&k| dm.public(k)));
                assert_eq!(g.player(A).unwrap().library.len(), 2);
                assert!(!g.player(A).unwrap().attempted_draw_from_empty_library);
            }
            62874 => {
                fill(&mut g, A, 6);
                let x = if yes {
                    g.create_object_from_definition(&c.def, A, Library)
                } else {
                    place(&mut g, "Opt", A, Library)
                };
                let k = key(&g, x);
                stage(&mut g, c, vec![P(B)]);
                resolve(&mut g, &mut dm);
                assert!(dm.public(k));
                assert_eq!(g.player(B).unwrap().life, if yes { 13 } else { 20 });
            }
            19461 => {
                dm.yes = true;
                let mut keys = vec![];
                for n in ["Ornithopter", "Grizzly Bears", "Llanowar Elves"]
                    .into_iter()
                    .take(if yes { 3 } else { 2 })
                {
                    let x = place(&mut g, n, A, Library);
                    keys.push(key(&g, x));
                }
                let x = g.create_object_from_definition(&c.def, A, Stack);
                g.object_mut(x).unwrap().x_value = Some(2);
                g.push_to_stack(StackEntry::new(x, A).with_x(2));
                resolve(&mut g, &mut dm);
                assert!(keys.iter().all(|&k| dm.public(k)));
                assert_eq!(g.player(A).unwrap().library.len(), 2);
                assert_eq!(g.battlefield.len(), usize::from(yes));
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "trap" => trap(c),
        "guess" => guess(c),
        "name" => naming(c),
        "tutor" => tutor(c),
        "optional" => optional(c),
        "reveal" => reveal(c),
        _ => unreachable!(),
    }
}

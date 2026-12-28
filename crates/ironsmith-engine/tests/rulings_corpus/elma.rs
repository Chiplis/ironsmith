//! Direct probes of the printed abilities from Desert Were-Worm through Disallow.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library, Stack};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect,
    LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype, Target, TriggerEvent,
    TriggerQueue, Until, apply_attacker_declarations, check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, PartitionContext, SelectObjectsContext,
        TargetsContext,
    },
    events::{DamageEvent, DamageTarget, EventCause},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Plan {
    targets: Vec<Target>,
    ids: Vec<ObjectId>,
    no: bool,
    check_turn_order: bool,
    numbers: Vec<PlayerId>,
    looks: Vec<usize>,
    offered: Vec<ObjectId>,
}
impl DecisionMaker for Plan {
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if let Some(i) = c
            .soulbond_partners
            .iter()
            .position(|x| self.ids.contains(x))
        {
            return vec![i];
        }
        First.decide_options(g, c)
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        c.items.iter().map(|o| o.0).collect()
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.targets.is_empty() {
            return First.decide_targets(g, c);
        }
        for t in &self.targets {
            assert!(
                c.requirements.iter().any(|r| r.legal_targets.contains(t)),
                "missing {t:?} in {:?}",
                c.requirements
            );
        }
        self.targets.clone()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        self.offered.extend(legal.iter().copied());
        let wanted: Vec<_> = self
            .ids
            .iter()
            .copied()
            .filter(|x| legal.contains(x))
            .collect();
        if !wanted.is_empty() {
            return wanted;
        }
        legal
            .into_iter()
            .take(if self.no { c.min } else { c.min.max(1) })
            .collect()
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.numbers.push(c.player);
        if c.max == 7 {
            assert!(g.exile.iter().all(|&id| !g.is_face_down(id)));
            assert_eq!(g.exile.len(), 10);
            if c.player == B && self.check_turn_order {
                assert_eq!(hand(g, A), 3);
            }
            return if c.player == A { 3 } else { 2 };
        }
        c.max
    }
    fn decide_partition(&mut self, _: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        self.looks.push(c.cards.len());
        vec![]
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn gather(g: &mut GameState, dm: &mut Plan, n: usize) {
    let q = pending(g);
    put(g, dm, q, n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn hit(g: &GameState, x: ObjectId) -> TriggerQueue {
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
    let mut q = TriggerQueue::new();
    q.entries.extend(check_triggers(g, &e));
    q
}
fn part(g: &mut GameState, p: PlayerId, step: Step) -> TriggerQueue {
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.phase = if step == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(step);
    if step == Step::Upkeep {
        g.mark_upkeep_began(p);
    }
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn setup(c: &Case) -> (GameState, Plan) {
    let mut g = game();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    (g, Plan::default())
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Stack);
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts));
    x
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let a = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(a, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    for _ in 0..n {
        add(g, "Forest", p, Library);
    }
}
fn kill(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, GY).unwrap();
}
fn attach(g: &mut GameState, x: ObjectId, t: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(t)));
    g.refresh_continuous_state().unwrap();
}
fn ability(g: &mut GameState, x: ObjectId, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, p)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn dmg(g: &mut GameState, x: ObjectId, p: PlayerId, t: ChooseSpec, n: i32) {
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, &mut Plan::default());
}
fn changes(c: &Case) {
    for alt in [false, true] {
        let (mut g, mut dm) = setup(c);
        match c.id {
            16693 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                let y = creature(&mut g, "Attacker", if alt { 12 } else { 11 }, 4);
                let q = attack(&mut g, &[y]);
                put(&mut g, &mut dm, q, usize::from(alt));
                assert!(g.is_tapped(y));
                if alt {
                    assert_eq!(g.stack[0].object_id, x);
                    resolve(&mut g, &mut dm);
                    assert!(!g.is_tapped(y));
                } else {
                    g.add_counters(y, PLUS, 1);
                    gather(&mut g, &mut dm, 0);
                }
            }
            16728 | 16729 => {
                creature(&mut g, "Decoy", 1, 2);
                let mut bolt = None;
                let x = if alt {
                    let z = spell(&mut g, &named("Lightning Bolt"), A, vec![P(B)]);
                    bolt = Some(z);
                    z
                } else {
                    creature(&mut g, "Source", 2, 2)
                };
                dm.ids = vec![x];
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                assert!(dm.offered.contains(&x));
                if bolt.is_some() {
                    resolve(&mut g, &mut dm);
                } else {
                    dmg(&mut g, x, A, ChooseSpec::SpecificPlayer(B), 3);
                }
                assert!(matches!(g.player(B).unwrap().life, 14 | 20));
            }
            16732 | 16733 => {
                library(&mut g, A, 2);
                let x = creature(&mut g, "Victim", 1, if alt { 3 } else { 1 });
                spell(&mut g, &c.def, A, vec![O(x)]);
                resolve(&mut g, &mut dm);
                if alt {
                    change(
                        &mut g,
                        x,
                        Modification::AddCardTypes(vec![CardType::Artifact]),
                    );
                    change(
                        &mut g,
                        x,
                        Modification::RemoveCardTypes(vec![CardType::Creature]),
                    );
                    assert!(!g.object_has_card_type(x, CardType::Creature));
                    kill(&mut g, x);
                } else {
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                }
                assert!(!g.battlefield.contains(&x));
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 2);
            }
            16734 => {
                let x = creature(&mut g, "Cost", 5, 6);
                if alt {
                    add(&mut g, "Grizzly Bears", A, GY);
                }
                let s = g.create_object_from_definition(&c.def, A, Hand);
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    Some(&[0]),
                );
                assert!(!req.iter().any(|r| r.legal_targets.contains(&O(x))));
                assert_eq!(
                    req.iter().map(|r| r.legal_targets.len()).sum::<usize>(),
                    usize::from(alt)
                );
            }
            16767 | 16768 => {
                let x = creature(&mut g, "First", if alt { -1 } else { 2 }, 3);
                let y = creature(&mut g, "Second", if alt { 5 } else { 2 }, 3);
                let z = creature(&mut g, "Third", 4, 4);
                dm.ids = vec![x, y];
                spell(&mut g, &c.def, A, vec![]);
                resolve(&mut g, &mut dm);
                assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
                assert!(!g.battlefield.contains(&z));
            }
            16779 => {
                let x = creature(&mut g, "Raider", 2, 3);
                let s = g.create_object_from_definition(&c.def, A, BF);
                attach(&mut g, s, x);
                if alt {
                    add(&mut g, "Forest", B, BF);
                }
                let q = hit(&g, x);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(alt));
            }
            16811 => {
                let x = add(&mut g, "Grizzly Bears", B, BF);
                let mut d = named("Forest");
                d.card.name = "Grizzly Bears".into();
                let y = g.create_object_from_definition(&d, A, BF);
                dm.targets = vec![O(x)];
                let s = enter(&mut g, &c.def, A);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 2);
                assert!(!g.battlefield.contains(&y));
                kill(&mut g, s);
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert!(g.exile.is_empty());
            }
            16823 => {
                let x = g.create_object_from_definition(&c.def, A, Exile);
                g.add_counters(x, CounterType::Time, 3);
                let y = add(&mut g, "Ancient Tomb", A, BF);
                let (_, ev) = g
                    .remove_counters(x, CounterType::Time, 1, Some(y), Some(A))
                    .unwrap();
                let mut q = TriggerQueue::new();
                q.entries.extend(check_triggers(&g, &ev));
                put(&mut g, &mut dm, q, 1);
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                resolve(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&y));
            }
            16840 => {
                let x = g.create_object_from_definition(&c.def, A, BF);
                let y = add(&mut g, "Forest", B, BF);
                for n in if alt { vec![6] } else { vec![3, 3] } {
                    dmg(&mut g, x, A, ChooseSpec::SpecificPlayer(B), n);
                    gather(&mut g, &mut dm, usize::from(alt));
                }
                if alt {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(g.battlefield.contains(&y), !alt);
            }
            _ => unreachable!(),
        }
    }
}
fn middle(c: &Case) {
    let (mut g, mut dm) = setup(c);
    match c.id {
        16878 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let d = CardDefinitionBuilder::new(CardId::new(), "Watcher")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .with_trigger(
                    ironsmith::triggers::Trigger::this_attacks(),
                    vec![Effect::gain_life(1)],
                )
                .build();
            let y = g.create_object_from_definition(&d, A, GY);
            let key = g.object(y).unwrap().stable_id;
            g.remove_summoning_sickness(x);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            let mut q = TriggerQueue::new();
            let mut cs = CombatState::default();
            ironsmith::game_loop::apply_attacker_declarations_with_dm(
                &mut g,
                &mut cs,
                &mut q,
                &[AttackerDeclaration {
                    creature: x,
                    target: AttackTarget::Player(B),
                }],
                &mut dm,
            )
            .unwrap();
            g.combat = Some(cs);
            assert!(g.object_exerted_this_turn(x));
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            put(&mut g, &mut dm, q, 1);
            resolve(&mut g, &mut dm);
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
            gather(&mut g, &mut dm, 0);
        }
        16898 => {
            g.turn.turn_number = 1;
            library(&mut g, A, 10);
            for _ in 0..2 {
                let x = g.create_object_from_definition(&c.def, A, Hand);
                let effects = c
                    .def
                    .abilities
                    .iter()
                    .find_map(|a| match &a.kind {
                        AbilityKind::Static(st) => st.pregame_action_effects(),
                        _ => None,
                    })
                    .unwrap()
                    .to_vec();
                g.reveal_opening_hand_card(x);
                g.push_to_stack(StackEntry::ability(x, A, effects));
                resolve(&mut g, &mut dm);
            }
            let q = part(&mut g, A, Step::Upkeep);
            put(&mut g, &mut dm, q, 2);
            resolve(&mut g, &mut dm);
            let n = g.exile.len();
            assert!((3..=4).contains(&n));
            resolve(&mut g, &mut dm);
            assert!((3..=4).contains(&(g.exile.len() - n)));
        }
        16902 => {
            let x = add(&mut g, "Kronch Wrangler", A, BF);
            dm.ids = vec![x];
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.counter_count(g.battlefield[0], PLUS), 2);
            gather(&mut g, &mut dm, 0);
        }
        16941 | 17015 => {
            let y = add(&mut g, "Grizzly Bears", A, Library);
            let key = g.object(y).unwrap().stable_id;
            let x = g.create_object_from_definition(&c.def, A, Hand);
            if c.id == 16941 {
                creature(&mut g, "Payment", 1, 1);
                fund(&mut g, "1b");
            } else {
                fund(&mut g, "1bbg");
            }
            let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==x&&(c.id==16941||matches!(casting_method.origin_method(),ironsmith::CastingMethod::Alternative(_))))).unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            dm.no = true;
            resolve(&mut g, &mut dm);
            assert!(
                g.player(A)
                    .unwrap()
                    .hand
                    .contains(&g.find_object_by_stable_id(key).unwrap())
            );
        }
        16946 => {
            let y = add(&mut g, "Grizzly Bears", A, GY);
            let key = g.object(y).unwrap().stable_id;
            let s = enter(&mut g, &c.def, A);
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&z));
            for zone in [Hand, Exile] {
                let mut h = g.clone();
                let moved = h.move_object_by_effect(z, zone).unwrap();
                gather(&mut h, &mut dm, 0);
                kill(&mut h, s);
                gather(&mut h, &mut dm, 1);
                resolve(&mut h, &mut dm);
                assert_eq!(h.object(moved).unwrap().zone, zone);
            }
        }
        16957 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            g.remove_summoning_sickness(x);
            let y = add(&mut g, "Lightning Bolt", A, Hand);
            let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
            assert!(
                !actions
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==y))
            );
            let a=actions.into_iter().find(|a|matches!(a,LegalAction::ActivateManaAbility{source,..}|LegalAction::ActivateAbility{source,..} if *source==x)).unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(hand(&g, A), 0);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
        }
        16960 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            assert!(g.current_has_subtype(x, Subtype::Book));
            library(&mut g, A, 1);
            fund(&mut g, "5");
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            resolve(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        16961 => {
            let old = creature(&mut g, "Existing", 1, 2);
            let x = add(&mut g, "Grizzly Bears", B, BF);
            let aura = add(&mut g, "Pacifism", B, BF);
            attach(&mut g, aura, x);
            g.tap(x);
            g.tap(aura);
            let mut keys = vec![];
            for n in ["Grizzly Bears", "Pacifism"] {
                let i = add(&mut g, n, B, Library);
                keys.push(g.object(i).unwrap().stable_id);
            }
            spell(&mut g, &c.def, A, vec![P(B)]);
            resolve(&mut g, &mut dm);
            let ids = keys
                .into_iter()
                .map(|k| g.find_object_by_stable_id(k).unwrap())
                .collect::<Vec<_>>();
            for &i in &ids {
                assert_eq!(g.current_controller(i), Some(A));
                assert!(g.battlefield.contains(&i));
            }
            assert!(
                matches!(g.object(ids[1]).unwrap().attached_to,Some(AttachmentTarget::Object(t)) if t==old||t==x)
            );
        }
        16980 | 16983 => {
            g.create_object_from_definition(&c.def, A, BF);
            for (p, t) in [(A, B), (B, A)] {
                let x = add(&mut g, "Vampire Nighthawk", p, BF);
                let life = g.player(p).unwrap().life;
                let opp = g.player(t).unwrap().life;
                dmg(&mut g, x, p, ChooseSpec::SpecificPlayer(t), 2);
                assert_eq!(g.player(t).unwrap().life, opp - 4);
                assert_eq!(g.player(p).unwrap().life, life + 4);
            }
        }
        17000 | 17001 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let y = add(&mut g, "Virulent Sliver", A, BF);
            let z = add(&mut g, "Virulent Sliver", B, BF);
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Bear]));
            for t in [x, y, z] {
                let mut h = g.clone();
                let bolt = add(&mut h, "Lightning Bolt", B, Hand);
                h.player_mut(B)
                    .unwrap()
                    .mana_pool
                    .add(ironsmith::ManaSymbol::Red, 1);
                h.turn.priority_player = Some(B);
                let a = ironsmith::compute_legal_actions(&h, B)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==bolt))
                    .unwrap();
                dm.targets = vec![O(t)];
                act(&mut h, B, a, &mut dm).unwrap();
                let mut q = pending(&mut h);
                put_triggers_on_stack_with_dm(&mut h, &mut q, &mut dm).unwrap();
                assert_eq!(h.stack.len(), 1 + usize::from(t == y));
            }
        }
        17023 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            kill(&mut g, x);
            gather(&mut g, &mut dm, 1);
            dm.no = true;
            resolve(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 0);
        }
        17047 => {
            let card = add(&mut g, "Hands of Binding", B, GY);
            let y = add(&mut g, "Grizzly Bears", A, BF);
            let victim = add(&mut g, "Grizzly Bears", B, BF);
            enter(&mut g, &c.def, A);
            dm.targets = vec![O(card)];
            gather(&mut g, &mut dm, 1);
            dm.targets = vec![O(victim)];
            dm.ids = vec![y];
            resolve(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, &mut dm);
            assert!(g.is_tapped(victim));
            assert_eq!(g.get_imprinted_cards(y).len(), 1);
            assert!(g.exile.contains(&g.get_imprinted_cards(y)[0]));
        }
        17055 => {
            let x = creature(&mut g, "Beneficiary", 1, 3);
            let y = add(&mut g, "Grizzly Bears", B, BF);
            enter(&mut g, &c.def, A);
            dm.targets = vec![O(x)];
            gather(&mut g, &mut dm, 1);
            assert_eq!(g.stack[0].targets, vec![O(x)]);
            resolve(&mut g, &mut dm);
            assert_eq!(g.counter_count(x, PLUS), 2);
            dm.targets = vec![O(y)];
            gather(&mut g, &mut dm, 1);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            resolve(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&y));
        }
        _ => unreachable!(),
    }
}
fn zones(c: &Case) {
    let (mut g, mut dm) = setup(c);
    match c.id {
        17056..=17058 => {
            let y = add(&mut g, "Grizzly Bears", B, BF);
            let x = if c.id == 17058 {
                let a = add(&mut g, "Pacifism", A, BF);
                attach(&mut g, a, y);
                a
            } else {
                add(&mut g, "Forest", A, BF);
                add(&mut g, "Craw Wurm", A, BF)
            };
            let k = g.object(x).unwrap().stable_id;
            let j = g.object(y).unwrap().stable_id;
            spell(&mut g, &c.def, A, vec![]);
            resolve(&mut g, &mut dm);
            assert!(g.battlefield.is_empty());
            g.next_turn();
            g.next_turn();
            let ex = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&ex));
            let q = part(&mut g, A, Step::Upkeep);
            put(&mut g, &mut dm, q, 1);
            dm.ids = vec![ex];
            resolve(&mut g, &mut dm);
            if c.id == 17058 {
                assert!(g.exile.contains(&ex));
                assert!(!dm.offered.contains(&ex));
            } else {
                let back = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.battlefield, vec![back]);
                assert!(!ironsmith::can_attack(g.object(back).unwrap(), &g));
                g.next_turn();
                let q = part(&mut g, B, Step::Upkeep);
                put(&mut g, &mut dm, q, 1);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(j).unwrap())
                );
                assert_eq!(g.exile.len(), 1);
            }
        }
        17062 => {
            for (land, accept) in [(true, false), (false, true), (true, true)] {
                let (mut g, mut dm) = setup(c);
                let x = g.create_object_from_definition(&c.def, A, BF);
                add(
                    &mut g,
                    if land { "Forest" } else { "Grizzly Bears" },
                    B,
                    Library,
                );
                dm.no = !accept;
                ability(&mut g, x, vec![P(B)]);
                resolve(&mut g, &mut dm);
                assert_eq!(g.exile.len(), 1);
                assert_eq!(hand(&g, A), usize::from(accept && land));
                assert_eq!(g.battlefield.contains(&x), !(accept && land));
                assert!(g.stack.is_empty());
            }
        }
        17078..=17080 => {
            dm.check_turn_order = c.id == 17079;
            for p in [A, B] {
                library(&mut g, p, 22);
                add(&mut g, "Island", p, Hand);
                add(&mut g, "Swamp", p, GY);
            }
            let x = spell(&mut g, &c.def, A, vec![]);
            let k = g.object(x).unwrap().stable_id;
            resolve(&mut g, &mut dm);
            assert_eq!(
                g.player(A).unwrap().graveyard,
                vec![g.find_object_by_stable_id(k).unwrap()]
            );
            assert_eq!(g.exile.len(), 10);
            if c.id != 17078 {
                assert_eq!(dm.numbers, vec![A, B]);
                assert_eq!((hand(&g, A), hand(&g, B)), (3, 2));
            }
        }
        17082 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let y = add(&mut g, "Sisters of Stone Death", B, GY);
            for (price, ts) in [("1ub", vec![O(y)]), ("2b", vec![])] {
                fund(&mut g, price);
                dm.targets = ts;
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
                    .unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                resolve(&mut g, &mut dm);
                assert_eq!(g.current_name(x).as_deref(), Some("Sisters of Stone Death"));
                assert_eq!(g.exile.len(), 1, "activation {price}");
                assert_eq!(g.battlefield.len(), 1);
            }
        }
        17092 => {
            for leave in [false, true] {
                let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
                let z = PlayerId(2);
                g.turn.active_player = A;
                g.turn.priority_player = Some(A);
                g.turn.turn_number = 2;
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                library(&mut g, A, 4);
                g.create_object_from_definition(&c.def, A, BF);
                let ds = [B, z].map(|p| {
                    let x = creature(&mut g, "Attacker", 2, 2);
                    g.remove_summoning_sickness(x);
                    AttackerDeclaration {
                        creature: x,
                        target: AttackTarget::Player(p),
                    }
                });
                let mut q = TriggerQueue::new();
                let mut state = CombatState::default();
                apply_attacker_declarations(&mut g, &mut state, &mut q, &ds).unwrap();
                g.combat = Some(state);
                put(&mut g, &mut dm, q, 1);
                if leave {
                    assert!(g.leave_game(z).unwrap());
                }
                dm.looks.clear();
                resolve(&mut g, &mut dm);
                assert_eq!(dm.looks, vec![if leave { 1 } else { 2 }]);
            }
        }
        17094 => {
            for _ in 0..2 {
                add(&mut g, "Grizzly Bears", B, BF);
                add(&mut g, "Forest", B, BF);
            }
            spell(&mut g, &c.def, A, vec![P(B)]);
            resolve(&mut g, &mut dm);
            assert_eq!(tokens(&g), 1);
            let mut names = g
                .player(B)
                .unwrap()
                .graveyard
                .iter()
                .map(|&x| g.current_name(x).unwrap())
                .collect::<Vec<_>>();
            names.sort();
            assert_eq!(names, vec!["Forest", "Grizzly Bears"]);
        }
        _ => unreachable!(),
    }
}
fn last(c: &Case) {
    let (mut g, mut dm) = setup(c);
    match c.id {
        17123 => {
            for p in [A, B] {
                let (mut g, mut dm) = setup(c);
                g.turn.active_player = p;
                g.turn.priority_player = Some(p);
                let x = g.create_object_from_definition(&c.def, A, BF);
                let y = add(&mut g, "Ripjaw Raptor", B, BF);
                library(&mut g, B, 1);
                dmg(&mut g, x, A, ChooseSpec::SpecificObject(y), 2);
                gather(&mut g, &mut dm, 2);
                assert_eq!(g.stack[0].controller, p);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, B), usize::from(p == A));
                assert_eq!(g.battlefield.contains(&y), p == A);
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, B), 1);
                assert!(!g.battlefield.contains(&y));
            }
        }
        17144 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            change(&mut g, x, Modification::SetSubtypes(vec![Subtype::Bear]));
            assert!(g.object_has_ability(x, &StaticAbility::flying()));
            g.turn.active_player = B;
            g.refresh_continuous_state().unwrap();
            assert!(!g.object_has_ability(x, &StaticAbility::flying()));
        }
        17147 => {
            let x = g.create_object_from_definition(&c.faces[1], A, BF);
            let k = g.object(x).unwrap().stable_id;
            let t = add(&mut g, "Forest", B, BF);
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, x, 3, &mut q)
                .unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            q.entries.retain(|e| {
                e.source == x
                    && e.ability
                        .trigger
                        .saga_chapters()
                        .is_some_and(|ns| ns.contains(&3))
            });
            dm.targets = vec![O(t)];
            put(&mut g, &mut dm, q, 1);
            kill(&mut g, t);
            resolve(&mut g, &mut dm);
            assert!(g.battlefield.contains(&x));
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
        17153 | 17155 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let y = add(&mut g, "Llanowar Elves", A, BF);
            g.refresh_continuous_state().unwrap();
            for t in [x, y] {
                play(&mut g, Effect::tap(ChooseSpec::SpecificObject(t)));
                assert!(g.is_tapped(t));
                gather(&mut g, &mut dm, 1);
                if c.id == 17155 && t == y {
                    kill(&mut g, x);
                }
                resolve(&mut g, &mut dm);
                assert!(!g.is_tapped(t));
                assert_eq!(g.counter_count(t, PLUS), 1);
            }
        }
        17161 | 17164 | 17165 => {
            for leave in [false, true] {
                let (mut g, mut dm) = setup(c);
                let s = g.create_object_from_definition(&c.faces[1], A, BF);
                let y = add(&mut g, "Vampire Nighthawk", A, BF);
                let cost = add(&mut g, "Bonesplitter", A, BF);
                let t = add(&mut g, "Craw Wurm", B, BF);
                attach(&mut g, s, y);
                let q = attack(&mut g, &[y]);
                put(&mut g, &mut dm, q, 1);
                assert!(g.stack[0].targets.is_empty());
                dm.ids = vec![cost];
                resolve(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&cost));
                dm.targets = vec![O(t)];
                gather(&mut g, &mut dm, 1);
                assert_eq!(g.stack[0].targets, vec![O(t)]);
                g.add_counters(y, PLUS, 1);
                assert_eq!(g.calculated_power(y), Some(6));
                if leave {
                    kill(&mut g, y);
                }
                resolve(&mut g, &mut dm);
                if c.id != 17165 {
                    assert_eq!(g.damage_on(t), 6);
                }
                if c.id == 17161 {
                    assert_eq!(g.player(A).unwrap().life, 26);
                }
            }
        }
        17187 => {
            for human in [false, true] {
                let (mut g, mut dm) = setup(c);
                let x = add(
                    &mut g,
                    if human {
                        "Elite Vanguard"
                    } else {
                        "Grizzly Bears"
                    },
                    A,
                    BF,
                );
                let k = g.object(x).unwrap().stable_id;
                let y = enter(&mut g, &named("Banisher Priest"), B);
                dm.targets = vec![O(x)];
                gather(&mut g, &mut dm, 1);
                resolve(&mut g, &mut dm);
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
                dm.targets.clear();
                spell(&mut g, &c.def, A, vec![O(y)]);
                resolve(&mut g, &mut dm);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
                assert_eq!(g.player(A).unwrap().life, if human { 20 } else { 18 });
            }
        }
        17206 => {
            let y = add(&mut g, "Walking Corpse", A, BF);
            let x = enter(&mut g, &c.def, A);
            dm.ids = vec![y];
            gather(&mut g, &mut dm, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(g.soulbond_partner(x), Some(y));
        }
        17253 => {
            let x = g.create_object_from_definition(&c.def, A, BF);
            let q = hit(&g, x);
            put(&mut g, &mut dm, q, 1);
            resolve(&mut g, &mut dm);
            assert_eq!(tokens(&g), 1);
            let t = *g.battlefield.iter().find(|&&id| id != x).unwrap();
            assert_eq!(g.current_name(t).as_deref(), Some("Tarmogoyf"));
            add(&mut g, "Forest", A, GY);
            add(&mut g, "Grizzly Bears", B, GY);
            assert_eq!(g.calculated_power(t), Some(2));
            assert_eq!(g.calculated_toughness(t), Some(3));
        }
        17254 => {
            let x = g.create_object_from_definition(&c.def, A, Hand);
            fund(&mut g, "1uu");
            let can = |g: &GameState| {
                ironsmith::compute_legal_actions(g, A)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
            };
            let y = enter(&mut g, &named("Azorius Guildgate"), A);
            assert!(g.is_tapped(y));
            let z = enter(&mut g, &named("Arcbound Worker"), A);
            assert_eq!(g.counter_count(z, PLUS), 1);
            gather(&mut g, &mut dm, 0);
            assert!(!can(&g));
            enter(&mut g, &named("Elvish Visionary"), A);
            gather(&mut g, &mut dm, 1);
            assert!(can(&g));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.id {
        ..=16840 => changes(c),
        16841..=17055 => middle(c),
        17056..=17094 => zones(c),
        _ => last(c),
    }
}

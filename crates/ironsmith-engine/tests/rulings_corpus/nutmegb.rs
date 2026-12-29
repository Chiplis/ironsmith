//! Primal Prayers through Protean Raider.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AttackTarget as At, AttackerDeclaration, CardType as T, CombatState,
    DecisionMaker, ManaCost, SelectObjectsContext, StackEntry, StaticAbility as S, Step, Subtype,
    Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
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
fn filler(g: &mut GameState, p: PlayerId, t: T, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Filler")
        .card_types(vec![t])
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn body(sub: Subtype, n: i32, mv: u32) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Guest")
        .card_types(vec![T::Creature])
        .subtypes(vec![sub])
        .mana_cost(ManaCost::from_generic(mv))
        .power_toughness(PowerToughness::fixed(n, n))
}
use Target::{Object as O, Player as Pl};
use Zone::{Battlefield as F, Exile as X, Graveyard as G, Hand as H, Library as L, Stack as Z};
use ironsmith::{Effect, EffectContext, EffectExecutor, LegalAction};
#[derive(Default)]
struct Decide {
    exclude_elf: bool,
    spell_face: Option<&'static str>,
    no: bool,
    prefer: Vec<ObjectId>,
    public: Vec<ObjectId>,
    choices: Vec<PlayerId>,
    limits: Vec<Option<usize>>,
    allowed: Vec<ObjectId>,
    record: Vec<(PlayerId, usize, usize, usize)>,
}
impl DecisionMaker for Decide {
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        c.min.max(c.max.min(1))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.choices.push(c.player);
        if c.description == "Choose which spell to cast"
            && let Some(face) = self.spell_face
        {
            let choice = c.options.iter().find(|o| o.legal && o.description == face)
                .expect("missing eligible split half");
            return vec![choice.index];
        }
        if c.description == "Choose what to copy as this permanent enters" {
            if self.exclude_elf {
                assert!(
                    !c.options.iter().any(|o| o.legal
                        && o.object_id.is_some_and(|id| g
                            .current_name(id)
                            .is_some_and(|name| name == "Llanowar Elves"))),
                    "simultaneously entering Elf offered for copying"
                );
            }
            for id in &self.prefer {
                if let Some(o) = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.object_id == Some(*id))
                {
                    return vec![o.index];
                }
            }
        }
        for o in &c.options {
            if o.legal
                && (o.description == "Confirm payment"
                    || o.description.to_lowercase() == if self.no { "snitch" } else { "silence" })
            {
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if self.spell_face == Some("Fire") {
            assert_eq!(c.targets.len(), 1);
            assert_eq!(c.targets[0].target, Pl(B));
            return vec![(Pl(B), c.total)];
        }
        Vec::new()
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        ctx: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if ctx.public {
            self.public.extend(ids);
        }
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let r = &c.requirements[0];
        self.limits.push(r.max_targets);
        for &i in &self.prefer {
            if r.legal_targets.contains(&O(i)) {
                return vec![O(i)];
            }
        }
        if r.legal_targets.contains(&Pl(B)) {
            return vec![Pl(B)];
        }
        First.decide_targets(g, c)
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.record.push((
            c.player,
            g.players[0].hand.len() + g.players[1].hand.len(),
            g.battlefield.len(),
            g.players[0].life as usize,
        ));
        let mut v = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        if !self.allowed.is_empty() {
            v.retain(|id| self.allowed.contains(id));
        }
        v.sort_by_key(|x| {
            self.prefer
                .iter()
                .position(|i| i == x)
                .unwrap_or(usize::MAX)
        });
        v.truncate(if self.no {
            c.min
        } else {
            c.max.unwrap_or(v.len())
        });
        v
    }
}
fn pop(g: &mut GameState, dm: &mut Decide) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn yes(g: &mut GameState) {
    pop(g, &mut Decide::default());
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>, n: u32) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Z);
    if n > 0 {
        g.object_mut(x).unwrap().x_value = Some(n);
    }
    g.push_to_stack(StackEntry::new(x, p).with_targets(ts).with_x(n));
    x
}
fn activate(g: &mut GameState, x: ObjectId, dm: &mut Decide) {
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .unwrap();
    super::myriad::act(g, A, action, dm).unwrap();
}
fn plain(t: T, n: u32) -> CardDefinition {
    let mut d = CardDefinitionBuilder::new(CardId::new(), "Test")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == T::Creature {
        d = d.power_toughness(PowerToughness::fixed(3, 3));
    }
    if matches!(t, T::Instant | T::Sorcery) {
        d = d.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    d.build()
}
fn cast(g: &mut GameState, x: ObjectId, dm: &mut Decide) {
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    super::myriad::act(g, A, a, dm).unwrap();
}
fn cards(g: &mut GameState, n: usize) {
    for _ in 0..n {
        filler(g, A, T::Land, L);
    }
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn offers(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
        .collect()
}
fn after(g: &mut GameState, x: ObjectId) -> usize {
    let q = drain(g);
    stack(g, q, x)
}
fn enter(g: &mut GameState, d: &CardDefinition, dm: &mut Decide) -> ObjectId {
    let t = spell(g, d, A, vec![], 0);
    let k = g.object(t).unwrap().stable_id;
    pop(g, dm);
    g.find_object_by_stable_id(k).unwrap()
}
fn draw(g: &mut GameState, n: i32) {
    let src = g.new_object_id();
    let result = ironsmith::effects::DrawCardsEffect::you(n)
        .execute(g, &mut EffectContext::new(src, A, &mut Decide::default()))
        .unwrap();
    for e in result.events {
        g.queue_trigger_event(e.provenance(), e);
    }
}
fn start(g: &mut GameState, x: ObjectId) -> usize {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x)
}
fn modes(g: &mut GameState, c: &Case, ms: Vec<usize>) {
    let e = g.stack.last().unwrap();
    if !e.targets.is_empty() {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            c.def.spell_effect.as_ref().unwrap(),
            A,
            Some(e.object_id),
            Some(&ms),
        );
        let assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
        g.stack.last_mut().unwrap().target_assignments = assignments;
    }
    g.stack.last_mut().unwrap().chosen_modes = Some(ms);
}
fn initial(c: &Case) {
    let mut g = game();
    let mut dm = Decide::default();
    match c.id {
        50108 | 50110 => {
            place(&mut g, &c.def, A);
            g.add_player_counters_with_source(A, CounterType::Energy, 1, None, None)
                .unwrap();
            let d = if c.id == 50108 {
                named("Walking Ballista", "walking-ballista")
            } else {
                named("Skaab Ruinator", "skaab-ruinator")
            };
            let t = put(&mut g, &d, H);
            g.turn.active_player = B;
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            if c.id == 50110 {
                assert!(offers(&g, t).is_empty());
                for _ in 0..3 {
                    put(&mut g, &plain(T::Creature, 1), G);
                }
            }
            let actions = offers(&g, t);
            assert_eq!(actions.len(), 1);
            super::myriad::act(&mut g, A, actions[0].clone(), &mut dm).unwrap();
            assert_eq!(g.players[0].counter_count(CounterType::Energy), 0);
            if c.id == 50108 {
                assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            } else {
                assert_eq!(g.exile.len(), 3);
                assert_eq!(g.players[0].mana_pool.total(), 0);
            }
        }
        50121 => {
            place(&mut g, &c.def, A);
            for p in [A, B] {
                let x = fighter(&mut g, p, Subtype::Human);
                g.push_to_stack(StackEntry::ability(
                    x,
                    p,
                    vec![
                        Effect::put_counters_on_source(P, 1),
                        Effect::create_tokens(body(Subtype::Human, 1, 1).build(), 1),
                    ],
                ));
                yes(&mut g);
                assert_eq!(g.counter_count(x, P), 2);
                assert_eq!(g.battlefield.iter().filter(|&&i|g.current_controller(i)==Some(p)&&g.current_is_creature(i)).count(),3);
            }
        }
        50134 => {
            for alt in [false, true] {
                let mut h = game();
                if alt {
                    creature(&mut h, "Larger", 4, 6);
                }
                let x = enter(&mut h, &c.def, &mut dm);
                let n = if alt { 4 } else { 0 };
                assert_eq!(h.counter_count(x, P), n);
                creature(&mut h, "New", 7, 7);
                assert_eq!(h.counter_count(x, P), n);
            }
        }
        50139 => {
            let y = named_a(&mut g, "Grizzly Bears", "grizzly-bears");
            spell(
                &mut g,
                &named("Mystic Reflection", "mystic-reflection"),
                A,
                vec![O(y)],
                0,
            );
            yes(&mut g);
            let x = put(&mut g, &c.def, H);
            let k = g.object(x).unwrap().stable_id;
            let result = g
                .move_object_with_etb_processing_with_dm(x, F, &mut Decide::default())
                .unwrap();
            assert!(!result.pending);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.current_name(id).unwrap(), "Grizzly Bears");
        }
        50146 => {
            let x = place(&mut g, &c.def, A);
            cards(&mut g, 8);
            let mut control = g.clone();
            put(&mut control, &plain(T::Artifact, 2), L);
            put(&mut control, &plain(T::Artifact, 8), L);
            control.move_object_by_effect(x, G).unwrap();
            assert_eq!(after(&mut control, x), 1);
            yes(&mut control);
            assert_eq!(
                control.stack.len(),
                2,
                "two ordinary artifacts with total mana value 10"
            );
            let halves = subject(&json!({"route":"fire-ice","faces":["Fire","Ice"]}));
            for half in &halves {
                g.register_linked_face_definition(half);
            }
            let split = put(&mut g, &halves[0], L);
            assert_eq!(g.object(split).unwrap().linked_face_mana_value(), Some(4));
            put(&mut g, &plain(T::Artifact, 8), L);
            let land = place(&mut g, &plain(T::Land, 0), A);
            for face in ["Fire", "Ice"] {
                let mut h = g.clone();
                h.move_object_by_effect(x, G).unwrap();
                assert_eq!(after(&mut h, x), 1);
                let mut dm = Decide {
                    spell_face: Some(face),
                    prefer: if face == "Ice" { vec![land] } else { vec![] },
                    ..Default::default()
                };
                pop(&mut h, &mut dm);
                assert_eq!(h.stack.len(), 2, "casting {face} with an eight-mana spell");
                assert!(h.stack.iter().any(|e| h.current_name(e.object_id).as_deref() == Some(face)));
                let sum: u32 = h.stack.iter().map(|e| {
                    h.object(e.object_id).unwrap().mana_cost_owned().unwrap().mana_value()
                }).sum();
                assert_eq!(sum, 10);
            }
        }
        50149 => {
            for n in ["One", "Two"] {
                let mut d = named("Soul Warden", "soul-warden");
                d.card.name = n.into();
                d.card.supertypes.push(ironsmith::Supertype::Legendary);
                put(&mut g, &d, G);
            }
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            assert_eq!(drain(&mut g).entries.len(), 2);
        }
        50153 => {
            place(&mut g, &c.def, A);
            place(&mut g, &c.def, A);
            cards(&mut g, 2);
            put(&mut g, &plain(T::Creature, 1), L);
            draw(&mut g, 1);
            let mut q = drain(&mut g);
            assert_eq!(q.entries.len(), 2);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            yes(&mut g);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 3);
            assert!(drain(&mut g).entries.is_empty());
        }
        50154 => {
            let a = filler(&mut g, A, T::Artifact, F);
            let b = filler(&mut g, A, T::Artifact, F);
            let x = put(&mut g, &c.def, Z);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(x).unwrap().optional_costs_paid = paid;
            let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(x),
                None,
            );
            let valid =
                |z| ironsmith::game_loop::build_target_assignments(&r, &[O(a), O(z)], 0).is_ok();
            assert!(valid(b));
            assert!(!valid(a));
        }
        50168 => {
            let x = place(&mut g, &c.def, A);
            g.add_counters(x, P, 9).unwrap();
            set(&mut g, x, 4);
            assert!(!g.object_has_ability(x, &S::trample()));
            g.add_counters(x, P, 1).unwrap();
            assert!(g.object_has_ability(x, &S::trample()));
        }
        50170 | 50179 | 50185 | 50188 => {
            let x = place(&mut g, &c.def, A);
            let observer = named_a(&mut g, "Secret Plans", "secret-plans");
            let d = match c.id {
                50185 => named("Forest", "forest"),
                50188 => named("Mulldrifter", "mulldrifter"),
                _ => plain(T::Creature, 1),
            };
            let y = if c.id == 50179 {
                g.create_token_object_from_definition(&d, A, F)
            } else {
                place(&mut g, &d, A)
            };
            assert!(g.set_face_down(y));
            g.set_manifested(y);
            let k = g.object(y).unwrap().stable_id;
            activate(&mut g, x, &mut dm);
            assert!(!g.battlefield.contains(&y));
            assert_eq!(after(&mut g, observer), 0);
            yes(&mut g);
            if c.id == 50179 {
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(g.find_object_by_stable_id(k).is_none());
            } else {
                let id = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&id));
                if c.id == 50185 {
                    let land = LegalAction::PlayLand { land_id: id };
                    assert!(
                        ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .contains(&land)
                    );
                    let other = filler(&mut g, A, T::Land, H);
                    super::myriad::act(
                        &mut g,
                        A,
                        LegalAction::PlayLand { land_id: other },
                        &mut dm,
                    )
                    .unwrap();
                    assert!(
                        !ironsmith::compute_legal_actions(&g, A)
                            .unwrap()
                            .contains(&land)
                    );
                } else {
                    assert!(offers(&g, id).is_empty());
                    fund(&mut g, if c.id == 50188 { "2u" } else { "1" });
                    cast(&mut g, id, &mut dm);
                    assert_eq!(g.players[0].mana_pool.total(), 0);
                }
            }
        }
        50191 | 50192 => {
            let x = place(&mut g, &c.def, A);
            let y = if c.id == 50191 {
                fighter(&mut g, B, Subtype::Human)
            } else {
                let t = vanilla(&mut g);
                change(&mut g, t, Modification::ChangeController(B));
                t
            };
            let k = g.object(y).unwrap().stable_id;
            let id = g.move_object_by_effect(y, G).unwrap();
            assert_eq!(after(&mut g, x), 1);
            if c.id == 50191 {
                g.move_object_by_effect(id, X).unwrap();
            }
            for no in [true, false] {
                let mut h = g.clone();
                pop(
                    &mut h,
                    &mut Decide {
                        no,
                        ..Default::default()
                    },
                );
                let z = h.find_object_by_stable_id(k).unwrap();
                assert_eq!(h.players[1].life, if no { 20 } else { 17 });
                assert_eq!(h.battlefield.contains(&z), no && c.id == 50192);
            }
        }
        _ => unreachable!(),
    }
}
fn prism(c: &Case) {
    let mut g = game();
    let mut dm = Decide::default();
    match c.id {
        50207 | 50208 => {
            let x = place(&mut g, &c.def, A);
            let t = put(&mut g, &plain(T::Artifact, 7), L);
            let roll = |g: &mut GameState| {
                let out = ironsmith::effects::execute_effect(
                    g,
                    &Effect::roll_die(6, ironsmith::PlayerFilter::You),
                    &mut EffectContext::new(x, A, &mut Decide::default()),
                )
                .unwrap();
                for e in out.events {
                    g.queue_trigger_event(e.provenance(), e);
                }
            };
            roll(&mut g);
            if c.id == 50207 {
                roll(&mut g);
                assert_eq!(after(&mut g, x), 2);
                dm.no = true;
                pop(&mut g, &mut dm);
                assert!(dm.public.is_empty());
                dm.no = false;
            } else {
                assert_eq!(after(&mut g, x), 1);
            }
            pop(&mut g, &mut dm);
            assert!(dm.public.contains(&t));
            assert!(g.exile.is_empty());
            roll(&mut g);
            assert_eq!(after(&mut g, x), 0);
        }
        50218 => {
            let y = vanilla(&mut g);
            let x = enter(&mut g, &c.def, &mut dm);
            dm.prefer.push(y);
            let mut q = drain(&mut g);
            assert!(q.entries.iter().any(|e| e.source == x));
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(dm.limits, vec![Some(1)]);
            named_a(&mut g, "Prodigal Sorcerer", "prodigal-sorcerer");
            yes(&mut g);
            assert_eq!(g.current_power(y), Some(5));
        }
        50225 => {
            let a = filler(&mut g, A, T::Artifact, F);
            spell(&mut g, &c.def, A, vec![Pl(B), O(a)], 0);
            modes(&mut g, c, vec![0, 3]);
            g.move_object_by_effect(a, X).unwrap();
            yes(&mut g);
            assert_eq!(g.players[1].life, 18);
        }
        50262 => {
            for _ in 0..2 {
                place(&mut g, &c.def, A);
            }
            for i in 0..4 {
                let land_id = put(&mut g, &named("Forest", "forest"), H);
                let a = LegalAction::PlayLand { land_id };
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .contains(&a),
                    i < 3
                );
                if i < 3 {
                    super::myriad::act(&mut g, A, a, &mut dm).unwrap();
                }
            }
        }
        50263 => {
            for _ in 0..3 {
                put(&mut g, &named("Forest", "forest"), L);
            }
            let x = enter(&mut g, &c.def, &mut dm);
            assert_eq!(after(&mut g, x), 1);
            named_a(&mut g, "Prodigal Sorcerer", "prodigal-sorcerer");
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
        }
        50283 => {
            let old = vanilla(&mut g);
            let s = place(&mut g, &c.def, B);
            attach(&mut g, s, old);
            let new = enter(&mut g, &plain(T::Creature, 2), &mut dm);
            assert_eq!(after(&mut g, s), 1);
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(old))
            );
            yes(&mut g);
            assert_eq!(
                g.object(s).unwrap().attached_to,
                Some(AttachmentTarget::Object(new))
            );
        }
        50285 => {
            for no in [false, true] {
                let mut h = table(3);
                let mut d = Decide {
                    no,
                    ..Default::default()
                };
                spell(&mut h, &c.def, A, vec![], 0);
                assert!(d.choices.is_empty());
                pop(&mut h, &mut d);
                for p in [B, C] {
                    assert!(d.choices.contains(&p));
                    assert_eq!(h.player(p).unwrap().life, if no { 32 } else { 36 });
                }
            }
        }
        50288 => {
            for tapped in [true, false] {
                let x = place(&mut g, &c.def, A);
                if tapped {
                    g.tap(x);
                }
                let r = CounterType::Named("ribbon".into());
                for n in [2, 3] {
                    g.push_to_stack(StackEntry::ability(x, A, vec![Effect::gain_life(n)]));
                    yes(&mut g);
                    assert_eq!(after(&mut g, x), 1);
                    yes(&mut g);
                    assert_eq!(g.counter_count(x, r.clone()), if n == 2 { 2 } else { 0 });
                }
                assert!(!g.is_tapped(x));
                g.move_object_by_effect(x, G).unwrap();
            }
        }
        _ => unreachable!(),
    }
}
fn grant(g: &mut GameState, x: ObjectId, z: Zone) {
    use ironsmith::grant_registry::{GrantSource, PlayFromConstraints};
    let src = g.new_object_id();
    g.effect_store.grant_registry.grant_play_from_to_card(
        x,
        z,
        A,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: g.turn.turn_number,
        },
    );
}
fn profane(c: &Case) {
    let mut g = game();
    let mut dm = Decide::default();
    match c.id {
        50311 => {
            let t = vanilla(&mut g);
            fund(&mut g, "2bb");
            let x = spell(&mut g, &c.def, A, vec![Pl(B), O(t)], 2);
            modes(&mut g, c, vec![0, 2]);
            let cost = g.object(x).unwrap().mana_cost_owned().unwrap();
            assert_eq!(cost.mana_value_with_x(2), 4);
            yes(&mut g);
            assert_eq!(g.current_power(t), Some(1));
            assert_eq!(g.players[1].life, 18);
        }
        50314 => {
            let x = place(&mut g, &c.def, A);
            let t = g.create_token_object_from_definition(&plain(T::Creature, 2), B, F);
            g.move_object_by_effect(t, G).unwrap();
            assert_eq!(after(&mut g, x), 0);
            let t = fighter(&mut g, B, Subtype::Elf);
            g.move_object_by_effect(t, G).unwrap();
            assert_eq!(after(&mut g, x), 1);
            yes(&mut g);
            assert_eq!(g.players[0].life, 21);
        }
        50315 | 50318 => {
            for d in &c.faces {
                g.register_linked_face_definition(d);
            }
            let x = place(&mut g, &c.def, A);
            for i in 0..3 {
                let y = if c.id == 50318 && i == 2 {
                    g.create_token_object_from_definition(&plain(T::Creature, 2), B, F)
                } else {
                    fighter(&mut g, B, Subtype::Elf)
                };
                // A hand-built StackEntry omits the activation's linked
                // exile owner, so it cannot establish this pair's memory.
                fund(&mut g, "3wb");
                dm.prefer = vec![y];
                activate(&mut g, x, &mut dm);
                assert_eq!(g.stack.last().unwrap().targets, [O(y)]);
                yes(&mut g);
                assert!(!g.battlefield.contains(&y));
                ironsmith::apply_state_based_actions(&mut g).unwrap();
            }
            if c.id == 50318 {
                assert_eq!(g.exile.len(), 2);
                assert_eq!(g.current_name(x).unwrap(), "Profane Procession");
            } else {
                assert_eq!(g.current_name(x).unwrap(), "Tomb of the Dusk Rose");
                let y = put(&mut g, &plain(T::Creature, 1), X);
                g.add_exiled_with_source_link(x, y);
                dm.prefer.push(y);
                fund(&mut g, "2wb");
                activate(&mut g, x, &mut dm);
                pop(&mut g, &mut dm);
                assert!(g.exile.contains(&y));
                assert_eq!(g.battlefield.len(), 2);
            }
        }
        50322 => {
            cards(&mut g, 3);
            spell(&mut g, &c.def, A, vec![], 0);
            pop(&mut g, &mut dm);
            assert_eq!(g.players[0].hand.len(), 1);
            assert!(dm.public.is_empty());
        }
        50345 | 50346 => {
            let x = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            dm.prefer.push(t);
            cards(&mut g, 2);
            let eq = named_a(&mut g, "Loxodon Warhammer", "loxodon-warhammer");
            fund(&mut g, "1");
            activate(&mut g, eq, &mut dm);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            after(&mut g, x);
            assert_eq!(g.stack.len(), 2);
            if c.id == 50346 {
                let id = g.stack[0].target_id();
                let d = CardDefinitionBuilder::new(CardId::new(), "Counter")
                    .card_types(vec![T::Instant])
                    .with_spell_effect(vec![Effect::counter_activated_or_triggered_ability()])
                    .build();
                spell(&mut g, &d, A, vec![O(id)], 0);
                yes(&mut g);
                assert_eq!(g.stack.len(), 1);
            }
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.object(eq).unwrap().attached_to, None);
            if c.id == 50345 {
                yes(&mut g);
                assert_eq!(
                    g.object(eq).unwrap().attached_to,
                    Some(AttachmentTarget::Object(t))
                );
                fund(&mut g, "1");
                assert!(
                    !ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==eq))
                );
            }
        }
        50377 | 50379 => {
            let x = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            cards(&mut g, 4);
            draw(&mut g, if c.id == 50377 { 1 } else { 2 });
            assert_eq!(start(&mut g, x), usize::from(c.id == 50379));
            draw(&mut g, 1);
            if c.id == 50379 {
                yes(&mut g);
            }
            assert_eq!(g.counter_count(y, P), if c.id == 50379 { 2 } else { 0 });
        }
        50381 => {
            let x = put(&mut g, &c.def, G);
            grant(&mut g, x, G);
            fund(&mut g, "4bb");
            for _ in 0..6 {
                filler(&mut g, A, T::Land, G);
            }
            let insufficient = offers(&g, x);
            filler(&mut g, A, T::Land, G);
            assert!(!offers(&g, x).is_empty());
            assert!(
                insufficient.is_empty(),
                "Proft offered with only six other cards"
            );
        }
        50390 => {
            for chosen in [true, false] {
                let mut h = game();
                let x = place(&mut h, &c.def, A);
                if chosen {
                    h.set_chosen_creature_type(x, Subtype::Elf);
                }
                let y = put(&mut h, &body(Subtype::Elf, 2, 1).build(), H);
                fund(&mut h, "1");
                h.turn.active_player = B;
                activate(&mut h, x, &mut dm);
                yes(&mut h);
                assert_eq!(!offers(&h, y).is_empty(), chosen);
            }
        }
        _ => unreachable!(),
    }
}
fn promise(c: &Case) {
    let mut g = game();
    let mut dm = Decide::default();
    match c.id {
        50422 => {
            let s = place(&mut g, &c.def, A);
            for _ in 0..2 {
                let y = vanilla(&mut g);
                g.mark_damage(y, 3);
            }
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert_eq!(stack(&mut g, q, s), 2);
            yes(&mut g);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 4);
            assert!(
                g.battlefield
                    .iter()
                    .all(|&id| g.object(id).unwrap().kind == ironsmith::ObjectKind::Token)
            );
        }
        50423..=50425 => {
            g = table(3);
            let y = vanilla(&mut g);
            let b = fighter(&mut g, B, Subtype::Elf);
            spell(&mut g, &c.def, A, vec![], 0);
            dm.no = true;
            pop(&mut g, &mut dm);
            let vow = CounterType::Named("vow".into());
            for id in [y, b] {
                assert_eq!(g.counter_count(id, vow.clone()), 1);
            }
            let x = if c.id == 50423 {
                change(&mut g, y, Modification::ChangeController(B));
                g.remove_summoning_sickness(y);
                y
            } else {
                b
            };
            g.turn.active_player = B;
            ready(&mut g);
            let can = |g: &GameState, x, p| {
                ironsmith::rules::combat::can_attack_target(
                    g.object(x).unwrap(),
                    p,
                    &At::Player(p),
                    g,
                )
            };
            assert!(!can(&g, x, A));
            assert!(can(&g, x, C));
            if c.id != 50423 {
                g.remove_counters(x, vow.clone(), 1, None, None).unwrap();
                let z = fighter(&mut g, B, Subtype::Elf);
                if c.id == 50424 {
                    g.add_counters(z, vow, 1).unwrap();
                }
                ready(&mut g);
                assert!(can(&g, x, A));
                assert!(can(&g, z, A));
            }
        }
        50426 => {
            spell(&mut g, &c.def, A, vec![], 0);
            modes(&mut g, c, vec![1]);
            for _ in 0..3 {
                filler(&mut g, A, T::Land, H);
            }
            yes(&mut g);
            let x = g.battlefield[0];
            filler(&mut g, A, T::Land, H);
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_toughness(x), Some(3));
        }
        50433 => {
            let x = place(&mut g, &c.def, A);
            let good = put(&mut g, &body(Subtype::Spirit, 2, 7).build(), G);
            let bad = put(&mut g, &body(Subtype::Spirit, 2, 8).build(), G);
            let self_id = g.move_object_by_effect(x, G).unwrap();
            let mut q = drain(&mut g);
            dm.prefer = vec![self_id, bad, good];
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert!(g.players[0].graveyard.contains(&bad));
            assert!(g.players[0].graveyard.contains(&self_id));
        }
        50438 => {
            place(&mut g, &c.def, B);
            let x = vanilla(&mut g);
            let y = vanilla(&mut g);
            ready(&mut g);
            fund(&mut g, "4");
            assert_eq!(g.players[0].mana_pool.total(), 4);
            go(&mut g, &[x, y]);
            assert_eq!(g.players[0].mana_pool.total(), 0);
            assert!(g.is_tapped(x) && g.is_tapped(y));
        }
        50460 => {
            place(&mut g, &c.def, A);
            let x = put(&mut g, &named("Hopeful Eidolon", "hopeful-eidolon"), H);
            fund(&mut g, "3ww");
            assert!(offers(&g, x).len() >= 2);
            g.turn.active_player = B;
            let v = offers(&g, x);
            assert_eq!(v.len(), 1);
            assert!(matches!(
                v[0],
                LegalAction::CastSpell {
                    casting_method: ironsmith::CastingMethod::Normal,
                    ..
                }
            ));
        }
        _ => unreachable!(),
    }
}
fn last(c: &Case) {
    let mut g = game();
    let mut dm = Decide::default();
    match c.id {
        50465..=50467 => {
            let a = filler(&mut g, A, T::Land, G);
            filler(&mut g, A, T::Artifact, G);
            filler(&mut g, A, T::Enchantment, G);
            if c.id == 50467 {
                let mut d = named("Forest", "forest");
                d.card.supertypes.push(ironsmith::Supertype::Snow);
                put(&mut g, &d, G);
            } else {
                put(&mut g, &plain(T::Creature, 2), G);
            }
            cards(&mut g, 4);
            let y = vanilla(&mut g);
            enter(&mut g, &c.def, &mut dm);
            let mut q = drain(&mut g);
            dm.prefer.push(y);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            let n = if c.id == 50467 { 1 } else { 2 };
            assert_eq!(g.stack[0].chosen_modes.as_ref().unwrap().len(), n);
            if c.id == 50465 {
                g.move_object_by_effect(y, X).unwrap();
            } else {
                g.move_object_by_effect(a, X).unwrap();
            }
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), usize::from(c.id == 50466));
            if c.id == 50466 {
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(!g.battlefield.contains(&y));
            }
        }
        50468 => {
            let s = place(&mut g, &c.def, A);
            let x = put(&mut g, &plain(T::Sorcery, 1), X);
            grant(&mut g, x, X);
            fund(&mut g, "1");
            cast(&mut g, x, &mut dm);
            after(&mut g, s);
            assert_eq!(g.stack.len(), 2);
            yes(&mut g);
            assert!(
                g.battlefield
                    .iter()
                    .any(|&i| g.current_has_subtype(i, Subtype::Treasure))
            );
        }
        50470 => {
            spell(&mut g, &c.def, A, vec![], 1);
            yes(&mut g);
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(g.players.iter().all(|p| !p.is_in_game()));
        }
        50476 => {
            let x = spell(&mut g, &c.def, A, vec![], 0);
            let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
            paid.pay_times(0, 1);
            g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
            g.stack.last_mut().unwrap().optional_costs_paid = paid;
            yes(&mut g);
            let s = g.battlefield[0];
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            let mut total = 0;
            let both = g.battlefield.clone();
            for &y in &both {
                g.remove_summoning_sickness(y);
                total += g.current_power(y).unwrap() as usize;
            }
            go(&mut g, &both);
            let cs = g.combat.clone().unwrap();
            let ev = ironsmith::execute_combat_damage_step(&mut g, &cs, true);
            let mut q = drain(&mut g);
            ironsmith::game_loop::queue_combat_damage_triggers(&mut g, &ev, &mut q);
            assert_eq!(q.entries.len(), 2);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            yes(&mut g);
            yes(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.current_has_subtype(i, Subtype::Treasure) && g.is_tapped(i))
                    .count(),
                total
            );
        }
        50489 => {
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "4brg");
            cast(&mut g, x, &mut dm);
            assert_eq!(g.players[0].mana_pool.total(), 1);
            assert_eq!(g.stack.len(), 2);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 6);
        }
        50498 => {
            for valid in [false, true] {
                let mut h = game();
                let x = place(&mut h, &c.def, A);
                for n in if valid {
                    vec![0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 2]
                } else {
                    vec![4, 4]
                } {
                    put(&mut h, &plain(T::Creature, n), L);
                }
                h.move_object_by_effect(x, G).unwrap();
                assert_eq!(after(&mut h, x), 1);
                yes(&mut h);
                assert_eq!(h.battlefield.len(), if valid { 11 } else { 1 });
            }
        }
        50506 | 50508 | 50509 => {
            let d = named("Grizzly Bears", "grizzly-bears");
            let x = if c.id == 50508 {
                g.create_token_object_from_definition(&d, A, F)
            } else {
                place(&mut g, &d, A)
            };
            g.remove_summoning_sickness(x);
            go(&mut g, &[x]);
            assert!(g.creature_attacked_this_turn(x));
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.combat = None;
            dm.prefer.push(x);
            let z = if c.id == 50506 {
                let t = put(&mut g, &c.def, L);
                let k = g.object(t).unwrap().stable_id;
                let other = put(&mut g, &named("Llanowar Elves", "llanowar-elves"), L);
                dm.exclude_elf = true;
                dm.prefer.insert(0, other);
                spell(
                    &mut g,
                    &named("Genesis Ultimatum", "genesis-ultimatum"),
                    A,
                    vec![],
                    0,
                );
                pop(&mut g, &mut dm);
                assert_eq!(g.battlefield.len(), 3);
                g.find_object_by_stable_id(k).unwrap()
            } else {
                let t = enter(&mut g, &c.def, &mut dm);
                if c.id == 50509 {
                    g.move_object_by_effect(x, G).unwrap();
                    dm.prefer = vec![t];
                    enter(&mut g, &c.def, &mut dm)
                } else {
                    t
                }
            };
            assert_eq!(g.current_name(z).unwrap(), "Grizzly Bears");
            assert_ne!(g.object(z).unwrap().kind, ironsmith::ObjectKind::Token);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "initial" => initial(c),
        "prism" => prism(c),
        "profane" => profane(c),
        "promise" => promise(c),
        "last" => last(c),
        _ => unreachable!(),
    }
}

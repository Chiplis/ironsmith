//! Pyxis of Pandemonium through Rain of Thorns.
use super::myriad::fund;
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CardType as T, CombatState,
    DecisionMaker, ManaCost, SelectObjectsContext, StackEntry, Step, Subtype, Target, TriggerQueue,
    Until,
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
    specific: Option<ObjectId>,
    pay_life: bool,
    red: bool,
    modes: Vec<usize>,
    last: bool,
    reverse: bool,
    options: Vec<String>,
    seen: Vec<(PlayerId, usize, usize)>,
    targets: Vec<Target>,

    no: bool,
    prefer: Vec<ObjectId>,
    public: Vec<ObjectId>,
    choices: Vec<PlayerId>,
    limits: Vec<Option<usize>>,
    allowed: Vec<ObjectId>,
    record: Vec<(PlayerId, usize, usize, usize)>,
}
impl DecisionMaker for Decide {
    fn decide_distribute(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if let Some(t) = self.targets.first()
            && c.targets.iter().any(|v| &v.target == t)
        {
            return vec![(t.clone(), c.total)];
        }
        First.decide_distribute(g, c)
    }

    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        let mut v = c.items.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        if self.reverse {
            assert_eq!(c.player, A);
            v.reverse();
        }
        v
    }

    fn decide_colors(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::Color> {
        vec![
            if self.red {
                ironsmith::Color::Red
            } else {
                ironsmith::Color::Green
            };
            c.count as usize
        ]
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Grizzly Bears".into()
    }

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
        if let Some(x) = self.specific
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(x))
        {
            return vec![o.index];
        }
        if self.pay_life
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains("life"))
        {
            return vec![o.index];
        }
        if !self.modes.is_empty() && c.description.to_lowercase().contains("mode") {
            return self.modes.clone();
        }
        if self.last
            && c.options.len() > 1
            && !c.options.iter().any(|o| o.description == "Confirm payment")
        {
            return vec![c.options.iter().filter(|o| o.legal).last().unwrap().index];
        }

        self.options.extend(
            c.options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.clone()),
        );
        for o in &c.options {
            if o.legal
                && (o.description == "Warrior"
                    || o.description == if self.red { "Red" } else { "Green" })
            {
                return vec![o.index];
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
        self.seen.push((
            c.player,
            g.players[0].hand.len(),
            g.players[0].graveyard.len(),
        ));
        assert!(self.seen.len() < 4);
        if !self.targets.is_empty() {
            return self.targets.clone();
        }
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
fn ability(g: &mut GameState, x: ObjectId, trig: bool, ts: Vec<Target>) {
    let (i, prog) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| match a.kind {
            AbilityKind::Activated(a) if !trig => Some((i, a.effects)),
            AbilityKind::Triggered(t) if trig => Some((i, t.effects)),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(x, A, prog)
            .with_ability_index(i)
            .with_targets(ts),
    );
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
use ironsmith::{
    combat_state::declare_blockers, decision::BlockerDeclaration,
    game_loop::apply_blocker_declarations,
};
fn block(g: &mut GameState, ds: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut combat = g.combat.take().unwrap();
    let ds = ds
        .iter()
        .map(|&(b, x)| BlockerDeclaration {
            blocker: b,
            blocking: x,
        })
        .collect::<Vec<_>>();
    let mut q = TriggerQueue::new();
    apply_blocker_declarations(g, &mut combat, &mut q, &ds, B).unwrap();
    g.combat = Some(combat);
    q
}
fn damage(g: &mut GameState) {
    g.turn.step = Some(Step::CombatDamage);
    let state = g.combat.clone().unwrap();
    ironsmith::execute_combat_damage_step(g, &state, false);
}

fn legal(g: &GameState, ds: &[(ObjectId, ObjectId)]) -> bool {
    let mut h = g.clone();
    h.turn.step = Some(Step::DeclareBlockers);
    let mut co = h.combat.take().unwrap();
    h.combat = Some(co.clone());
    declare_blockers(&h, &mut co, ds.to_vec()).is_ok()
}
fn upkeep(g: &mut GameState, x: ObjectId) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    assert!(stack(g, q, x) > 0);
}
fn step(g: &mut GameState, st: Step) -> TriggerQueue {
    g.turn.phase = if st == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(st);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
fn runq(g: &mut GameState, mut q: TriggerQueue, d: &mut Decide) {
    put_triggers_on_stack_with_dm(g, &mut q, d).unwrap();
}
use ironsmith::{
    ManaSymbol as M,
    special_actions::{SpecialAction as Action, TurnFaceUpMethod as Method, can_perform, perform},
};
fn mana(g: &mut GameState, x: ObjectId, last: bool) {
    let mut all = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ActivateManaAbility {
                source,
                ability_index,
            } if source == x => Some(ability_index),
            _ => None,
        });
    let idx = if last { all.last() } else { all.next() }.unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(
        g,
        A,
        x,
        idx,
        &mut Decide {
            red: last,
            ..Default::default()
        },
    )
    .unwrap();
}
fn action(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn last(g: &mut GameState, x: ObjectId, d: &mut Decide) {
    let a = action(g, x).pop().unwrap();
    super::myriad::act(g, A, a, d).unwrap();
}
fn combat(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let cs = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &cs, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn quartz(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51046 | 51047 => {
            let s = place(&mut g, &c.def, A);
            for p in [A, B] {
                filler(&mut g, p, T::Land, L);
            }
            activate(&mut g, s, &mut d);
            yes(&mut g);
            assert_eq!(g.exile.len(), 2);
            for &id in g.exile.iter() {
                assert!(g.is_face_down(id));
                for p in [A, B] {
                    assert!(!g.can_player_look_at_face_down_exiled_card(id, p));
                }
            }
            if c.id == 51046 {
                let t = g.move_object_by_effect(s, H).unwrap();
                let x = g.move_object_by_effect(t, F).unwrap();
                fund(&mut g, "7");
                last(&mut g, x, &mut d);
                yes(&mut g);
                assert_eq!(g.exile.len(), 2);
                assert!(g.battlefield.is_empty());
            }
        }
        51055 | 51056 => {
            let s = put(&mut g, &c.def, F);
            change(&mut g, s, Modification::AddSubtypes(vec![Subtype::Faerie]));
            let a = put(&mut g, &body(Subtype::Faerie, 1, 1).build(), F);
            let b = put(&mut g, &body(Subtype::Faerie, 1, 1).build(), F);
            put(&mut g, &plain(T::Creature, 1), L);
            cards(&mut g, 2);
            for i in [a, b, s] {
                g.set_summoning_sick(i);
            }
            activate(&mut g, s, &mut d);
            for i in [a, b, s] {
                assert!(g.is_tapped(i));
            }
            d.no = c.id == 51055;
            pop(&mut g, &mut d);
            assert_eq!(g.exile.len(), if d.no { 3 } else { 2 });
            assert_eq!(g.stack.len(), usize::from(!d.no));
        }
        51065 => {
            let s = place(&mut g, &c.def, A);
            let x = named_a(&mut g, "Den Protector", "den-protector");
            assert!(g.set_face_down(x));
            fund(&mut g, "g");
            let a = Action::TurnFaceUp {
                permanent_id: x,
                method: Method::MegamorphAbility,
            };
            assert!(!g.is_tapped(s));
            mana(&mut g, s, false);
            perform(a, &mut g, A, &mut d).unwrap();
            assert!(!g.is_face_down(x));
            assert_eq!(g.counter_count(x, P), 1);
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
        51126 | 51128 => {
            let t = vanilla(&mut g);
            if c.id == 51126 {
                use ironsmith::{PlayerFilter, triggers::Trigger};
                let w = put(
                    &mut g,
                    &CardDefinitionBuilder::new(CardId::new(), "Shuffle")
                        .card_types(vec![T::Enchantment])
                        .with_trigger(
                            Trigger::player_shuffles_library(
                                PlayerFilter::Specific(A),
                                false,
                                false,
                            ),
                            vec![Effect::gain_life(1)],
                        )
                        .build(),
                    F,
                );
                cards(&mut g, 3);
                let y = filler(&mut g, A, T::Land, G);
                spell(&mut g, &c.def, A, vec![O(t), Pl(A), O(y)], 0);
                modes(&mut g, c, vec![2, 3]);
                g.move_object_by_effect(y, X).unwrap();
                yes(&mut g);
                assert_eq!(after(&mut g, w), 1);
            } else {
                let y = vanilla(&mut g);
                spell(&mut g, &c.def, A, vec![O(y), O(t)], 0);
                modes(&mut g, c, vec![0, 2]);
                g.move_object_by_effect(y, X).unwrap();
                yes(&mut g);
            }
            assert_eq!(g.counter_count(t, P), 2);
        }
        51139 => {
            let s = place(&mut g, &c.def, A);
            let faces = subject(
                &json!({"route":"valki-god-of-lies-tibalt-cosmic-impostor","faces":["Valki, God of Lies","Tibalt, Cosmic Impostor"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            put(&mut g, &faces[0], L);
            let t = put(&mut g, &plain(T::Sorcery, 3), H);
            fund(&mut g, "3");
            cast(&mut g, t, &mut d);
            after(&mut g, s);
            assert_eq!(g.stack.len(), 2);
            yes(&mut g);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(
                g.current_name(g.stack[1].object_id).unwrap(),
                "Valki, God of Lies"
            );
            assert!(!d.options.iter().any(|s| s.contains("Tibalt")));
        }
        51166 | 51167 => {
            let s = place(&mut g, &c.def, A);
            let t = if c.id == 51166 {
                named_a(&mut g, "Colossal Dreadmaw", "colossal-dreadmaw")
            } else {
                s
            };
            go(&mut g, &[t]);
            let q = combat(&mut g);
            assert_eq!(stack(&mut g, q, s), 1);
            yes(&mut g);
            let id = *g.battlefield.last().unwrap();
            assert_ne!(id, t);
            assert_eq!(g.current_power(id), Some(6));
            assert_eq!(g.players[1].life, 14);
        }
        51168 => {
            let s = place(&mut g, &c.def, A);
            let y = named_a(&mut g, "Plains", "plains");
            ability(&mut g, s, false, vec![O(y)]);
            yes(&mut g);
            let mut h = g.clone();
            mana(&mut h, y, false);
            assert_eq!(h.players[0].mana_pool.colorless, 1);
            named_a(&mut g, "Joiner Adept", "joiner-adept");
            mana(&mut g, y, true);
            assert_eq!(g.players[0].mana_pool.red, 1);
        }
        51171 => {
            let x = vanilla(&mut g);
            let host = named("Kodama's Might", "kodama-s-might");
            let t = put(&mut g, &host, H);
            put(&mut g, &host, L);
            let z = put(&mut g, &named("Glacial Ray", "glacial-ray"), H);
            d.targets = vec![O(x), Pl(B)];
            fund(&mut g, "1gr");
            cast(&mut g, t, &mut d);
            assert_eq!(g.stack[0].spliced_cards.len(), 1);
            let y = g.stack[0].object_id;
            spell(&mut g, &c.def, B, vec![O(y)], 0);
            yes(&mut g);
            assert_eq!(g.exile.len(), 2);
            assert!(g.players[0].hand.contains(&z));
        }
        51194 => {
            let s = place(&mut g, &c.faces[0], A);
            let y = fighter(&mut g, B, Subtype::Elf);
            go(&mut g, &[s]);
            block(&mut g, &[(y, s)]);
            g.tap(y);
            let q = combat(&mut g);
            assert_eq!(stack(&mut g, q, s), 1);
            assert!(!g.battlefield.contains(&s));
            assert!(g.battlefield.contains(&y));
            yes(&mut g);
            g.turn.active_player = B;
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Untap);
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(g.is_tapped(y));
        }
        _ => unreachable!(),
    }
}
fn quest(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    let k = CounterType::Quest;
    match c.id {
        51230 | 51231 => {
            let guard = if c.id == 51231 {
                Some(place(&mut g, &named("Glacial Chasm", "glacial-chasm"), B))
            } else {
                None
            };
            spell(&mut g, &c.def, A, vec![Pl(B)], 0);
            yes(&mut g);
            let n = if let Some(x) = guard {
                g.move_object_by_effect(x, G).unwrap();
                20
            } else {
                17
            };
            assert_eq!(g.players[1].life, n);
            for pay in [true, false] {
                let mut h = g.clone();
                if pay {
                    h.turn.priority_player = Some(B);
                    h.players[1].mana_pool.add(M::Blue, 1);
                    perform(
                        Action::PayDelayedTrigger {
                            delayed_trigger_index: 0,
                        },
                        &mut h,
                        B,
                        &mut d,
                    )
                    .unwrap();
                    assert!(h.stack.is_empty());
                    assert_eq!(h.players[1].mana_pool.total(), 0);
                }
                h.turn.turn_number += 2;
                let q = step(&mut h, Step::Upkeep);
                runq(&mut h, q, &mut d);
                if !h.stack.is_empty() {
                    yes(&mut h);
                }
                assert_eq!(h.players[1].life, if pay { n } else { n - 3 });
            }
        }
        51236 | 51237 => {
            let s = place(&mut g, &c.def, A);
            g.add_counters(s, k, 4).unwrap();
            activate(&mut g, s, &mut d);
            yes(&mut g);
            if c.id == 51236 {
                spell(
                    &mut g,
                    &named("Mending Hands", "mending-hands"),
                    B,
                    vec![Pl(B)],
                    0,
                );
                yes(&mut g);
                spell(&mut g, &named("Blaze", "blaze"), A, vec![Pl(B)], 5);
                let mut v = vec![];
                for last in [true, false] {
                    let mut h = g.clone();
                    let mut dm = Decide {
                        last,
                        ..Default::default()
                    };
                    pop(&mut h, &mut dm);
                    assert!(dm.choices.contains(&B));
                    v.push(h.players[1].life);
                }
                v.sort();
                assert_eq!(v, [14, 18]);
            } else {
                let y = named_a(&mut g, "Prodigal Sorcerer", "prodigal-sorcerer");
                ability(&mut g, y, false, vec![Pl(B)]);
                for changed in [false, true] {
                    let mut h = g.clone();
                    if changed {
                        change(&mut h, y, Modification::ChangeController(B));
                    }
                    h.move_object_by_effect(y, G).unwrap();
                    yes(&mut h);
                    assert_eq!(h.players[1].life, if changed { 19 } else { 18 });
                }
            }
        }
        51245 => {
            let s = place(&mut g, &c.def, A);
            let y = enter(&mut g, &named("Diregraf Ghoul", "diregraf-ghoul"), &mut d);
            assert!(g.is_tapped(y));
            assert_eq!(after(&mut g, s), 0);
            let z = vanilla(&mut g);
            let mut q = go(&mut g, &[z]);
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(stack(&mut g, q, s), 1);
        }
        51247 | 51248 => {
            let s = place(&mut g, &c.def, A);
            if c.id == 51247 {
                g.add_counters(s, k, 3).unwrap();
                for p in [A, B] {
                    g.turn.active_player = p;
                    for st in [Step::Upkeep, Step::End] {
                        let q = step(&mut g, st);
                        assert_eq!(
                            q.entries.iter().filter(|e| e.source == s).count(),
                            usize::from(st == Step::End || p == A)
                        );
                    }
                }
            } else {
                named_a(&mut g, "Future Sight", "future-sight");
                put(&mut g, &plain(T::Creature, 1), L);
                upkeep(&mut g, s);
                yes(&mut g);
                assert_eq!(g.counter_count(s, k), 1);
            }
        }
        51250 | 51252 => {
            let s = place(&mut g, &c.def, A);
            let x = vanilla(&mut g);
            let y = fighter(&mut g, B, Subtype::Elf);
            go(&mut g, &[x]);
            block(&mut g, &[(y, x)]);
            let mut q = combat(&mut g);
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(!g.battlefield.contains(&x));
            assert_eq!(stack(&mut g, q, s), 1);
            assert_eq!(g.counter_count(s, k.clone()), 0);
            yes(&mut g);
            assert_eq!(g.counter_count(s, k), 1);
        }
        51253 => {
            let s = place(&mut g, &c.def, A);
            for p in [A, B] {
                let t = fighter(&mut g, p, Subtype::Human);
                change(
                    &mut g,
                    t,
                    Modification::ChangeController(if p == A { B } else { A }),
                );
                g.move_object_by_effect(t, G).unwrap();
                assert_eq!(after(&mut g, s), 1);
                yes(&mut g);
            }
            assert_eq!(g.counter_count(s, k), 2);
        }
        51261 => {
            let s = place(&mut g, &c.def, A);
            go(&mut g, &[s]);
            let q = combat(&mut g);
            runq(&mut g, q, &mut d);
            assert!(g.stack.is_empty());
            assert_eq!(g.players[1].life, 16);
        }
        _ => unreachable!(),
    }
}
fn quick(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51279 => {
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "5rr");
            fighter(&mut g, B, Subtype::Elf);
            assert!(offers(&g, x).is_empty());
            vanilla(&mut g);
            assert!(!offers(&g, x).is_empty());
        }
        51286 | 51287 => {
            cards(&mut g, 2);
            for _ in 0..if c.id == 51286 { 2 } else { 1 } {
                spell(&mut g, &c.def, A, vec![], 0);
                yes(&mut g);
            }
            let x = put(&mut g, &plain(T::Sorcery, 1), H);
            let y = put(&mut g, &plain(T::Sorcery, 1), H);
            fund(&mut g, "2");
            if c.id == 51286 {
                g.turn.active_player = B;
            }
            cast(&mut g, x, &mut d);
            yes(&mut g);
            g.turn.active_player = B;
            assert!(offers(&g, y).is_empty());
        }
        51291 => {
            let y = vanilla(&mut g);
            let s = enter(&mut g, &c.def, &mut d);
            assert_eq!(after(&mut g, s), 1);
            g.move_object_by_effect(y, G).unwrap();
            yes(&mut g);
            assert!(!g.battlefield.contains(&s));
        }
        51292 => {
            let s = place(&mut g, &c.def, A);
            put(&mut g, &named("Walking Ballista", "walking-ballista"), H);
            fund(&mut g, "4");
            activate(&mut g, s, &mut d);
            yes(&mut g);
            let x = *g.battlefield.last().unwrap();
            assert_ne!(x, s);
            assert_eq!(g.counter_count(x, P), 0);
        }
        51295 => {
            let s = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            attach(&mut g, s, y);
            cards(&mut g, 1);
            activate(&mut g, y, &mut d);
            assert_eq!(g.stack[0].object_id, y);
            yes(&mut g);
            assert!(
                g.turn_store
                    .turn_history
                    .source_dealt_damage_to_player_this_turn(y, None, B)
            );
            assert_eq!(g.players[0].hand.len(), 1);
        }
        51297 | 51301 => {
            let s = place(&mut g, &c.def, A);
            let z = fighter(&mut g, B, Subtype::Human);
            let y = if c.id == 51297 {
                named_a(&mut g, "Wall of Deceit", "wall-of-deceit")
            } else {
                let t = place(&mut g, &named("Leonin Bola", "leonin-bola"), B);
                attach(&mut g, t, z);
                z
            };
            ability(&mut g, s, false, vec![O(y)]);
            yes(&mut g);
            fund(&mut g, "3");
            last(&mut g, s, &mut d);
            if c.id == 51297 {
                yes(&mut g);
                assert!(g.is_face_down(s));
                assert!(
                    can_perform(
                        &Action::TurnFaceUp {
                            permanent_id: s,
                            method: Method::TurnFaceUpAbility
                        },
                        &g,
                        A,
                        &mut d
                    )
                    .is_err()
                );
            } else {
                let eq = *g.battlefield.last().unwrap();
                assert_eq!(g.object(eq).unwrap().attached_to, None);
                assert_eq!(g.current_controller(eq), Some(B));
            }
        }
        51305 => {
            let s = place(&mut g, &c.def, A);
            let x = named_a(&mut g, "Forest", "forest");
            upkeep(&mut g, s);
            yes(&mut g);
            assert!(g.current_has_subtype(x, Subtype::Island));
            change(
                &mut g,
                x,
                Modification::SetSubtypes(vec![Subtype::Mountain]),
            );
            upkeep(&mut g, s);
            yes(&mut g);
            assert!(g.current_has_subtype(x, Subtype::Island));
        }
        51314 => {
            let y = named_a(&mut g, "Psychosis Crawler", "psychosis-crawler");
            d.prefer.push(y);
            d.specific = Some(y);
            filler(&mut g, A, T::Land, H);
            let s = enter(&mut g, &c.def, &mut d);
            filler(&mut g, A, T::Land, H);
            assert_eq!(g.current_name(s).unwrap(), "Psychosis Crawler");
            assert_eq!(g.current_power(y), Some(2));
            assert_eq!(g.current_power(s), Some(7));
        }
        _ => unreachable!(),
    }
}
fn copy(g: &mut GameState, x: ObjectId) -> ObjectId {
    ironsmith::effects::CreateTokenCopyEffect::one(ironsmith::ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap()
        .first_output_object()
        .unwrap()
}
fn quiet(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51325 => {
            let s = place(&mut g, &c.def, A);
            let t = fighter(&mut g, B, Subtype::Human);
            let x = put(&mut g, &plain(T::Instant, 0), H);
            cast(&mut g, x, &mut d);
            after(&mut g, s);
            assert_eq!(g.stack.len(), 2);
            fund(&mut g, "1");
            yes(&mut g);
            assert!(g.is_tapped(t));
            assert_eq!(g.players[0].mana_pool.total(), 0);
        }
        51326 | 51327 => {
            let x = filler(&mut g, A, T::Artifact, F);
            let y = filler(&mut g, A, T::Artifact, F);
            let s = place(&mut g, &c.def, A);
            attach(&mut g, s, x);
            upkeep(&mut g, s);
            assert_eq!(g.stack[0].chosen_modes, Some(vec![0]));
            if c.id == 51326 {
                attach(&mut g, s, y);
            } else {
                g.move_object_by_effect(s, G).unwrap();
            }
            yes(&mut g);
            assert_eq!(g.battlefield.contains(&x), c.id == 51326);
            assert_eq!(g.battlefield.contains(&y), c.id == 51327);
        }
        51372 => {
            let s = place(&mut g, &c.def, A);
            put(&mut g, &plain(T::Artifact, 1), G);
            let q = step(&mut g, Step::End);
            assert_eq!(stack(&mut g, q, s), 1);
            yes(&mut g);
            let good = g.exile[0];
            let bad = fighter(&mut g, A, Subtype::Spirit);
            let k = g.object(bad).unwrap().stable_id;
            named_a(&mut g, "Rest in Peace", "rest-in-peace");
            g.refresh_continuous_state().unwrap();
            fund(&mut g, "1rw");
            d.allowed = vec![bad];
            activate(&mut g, s, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(good)]);
            let lost = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&lost));
            g.untap(s);
            fund(&mut g, "1rw");
            d.allowed.clear();
            d.prefer.push(lost);
            activate(&mut g, s, &mut d);
            assert_eq!(g.stack.last().unwrap().targets, vec![O(good)]);
        }
        51381 => {
            let s = place(&mut g, &c.def, A);
            named_a(&mut g, "Forest", "forest");
            let t = vanilla(&mut g);
            d.prefer.push(t);
            activate(&mut g, s, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            g.tap(t);
            yes(&mut g);
            assert!(!g.is_tapped(t));
        }
        51407 => {
            let s = place(&mut g, &c.def, A);
            let n = g.current_power(s).unwrap();
            let t = named_a(&mut g, "Pacifism", "pacifism");
            attach(&mut g, t, s);
            assert_eq!(g.current_power(s), Some(n + 2));
            g.move_object_by_effect(t, G).unwrap();
            assert_eq!(g.current_power(s), Some(n));
        }
        51412 => {
            let t = put(&mut g, &plain(T::Creature, 1), H);
            fund(&mut g, "1");
            cast(&mut g, t, &mut d);
            yes(&mut g);
            place(&mut g, &c.def, A);
            let x = put(&mut g, &plain(T::Creature, 2), H);
            assert!(offers(&g, x).is_empty());
            fund(&mut g, "2");
            g.turn.active_player = B;
            assert!(offers(&g, x).is_empty());
        }
        51416 => {
            let s = place(&mut g, &c.def, A);
            let t = copy(&mut g, s);
            let q = drain(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == t).count(), 1);
            assert!(!q.entries.iter().any(|e| e.source == s));
        }
        _ => unreachable!(),
    }
}
fn rage(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51430 => {
            for before in [true, false] {
                let mut h = game();
                let s = place(&mut h, &c.def, A);
                h.set_chosen_creature_type(s, Subtype::Goblin);
                let x = vanilla(&mut h);
                if before {
                    h.grant_citys_blessing(A);
                }
                go(&mut h, &[x]);
                assert_eq!(h.is_tapped(x), !before);
                if before {
                    h.move_object_by_effect(s, G).unwrap();
                } else {
                    h.grant_citys_blessing(A);
                }
                assert_eq!(
                    h.object_has_ability(x, &ironsmith::StaticAbility::vigilance()),
                    !before
                );
                assert_eq!(h.is_tapped(x), !before);
            }
        }
        51452 => {
            place(&mut g, &c.def, A);
            spell(&mut g, &named("Shock", "shock"), A, vec![Pl(A)], 0);
            yes(&mut g);
            assert_eq!(g.players[0].life, 20);
            let h = &g.turn_store.turn_history;
            assert_eq!(h.total_life_lost_for_players(&[A]), 2);
            assert_eq!(h.total_life_gained_for_players(&[A]), 2);
        }
        51456 => {
            let s = place(&mut g, &c.def, A);
            let t = copy(&mut g, s);
            let q = drain(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == t).count(), 1);
            assert!(!q.entries.iter().any(|e| e.source == s));
        }
        51517 => {
            let mut def = c.def.clone();
            def.card.supertypes = vec![].into();
            let x = put(&mut g, &def, H);
            fund(&mut g, "1r");
            let a = offers(&g, x)
                .into_iter()
                .find(|a| {
                    matches!(
                        a,
                        LegalAction::CastSpell {
                            casting_method: ironsmith::CastingMethod::Alternative(_),
                            ..
                        }
                    )
                })
                .unwrap();
            super::myriad::act(&mut g, A, a, &mut d).unwrap();
            yes(&mut g);
            let t = g.battlefield[0];
            let y = copy(&mut g, t);
            assert!(g.object_has_ability(t, &ironsmith::StaticAbility::haste()));
            assert!(!g.object_has_ability(y, &ironsmith::StaticAbility::haste()));
            let q = step(&mut g, Step::End);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            assert!(g.battlefield.contains(&y) && !g.battlefield.contains(&t));
        }
        51527 => {
            for (name, route, cost) in [
                ("Gitaxian Probe", "gitaxian-probe", ""),
                ("Gitaxian Probe", "gitaxian-probe", "u"),
                ("Gut Shot", "gut-shot", "r"),
            ] {
                let mut h = game();
                let s = place(&mut h, &c.def, A);
                let x = put(&mut h, &named(name, route), H);
                fund(&mut h, cost);
                d = Decide::default();
                d.pay_life = cost.is_empty();
                cards(&mut h, 2);
                cast(&mut h, x, &mut d);
                assert!(
                    !h.stack.is_empty(),
                    "cast did not complete for {name} using {cost}: {:?}",
                    d.options
                );
                after(&mut h, s);
                assert_eq!(h.stack.len(), 2);
                assert_eq!(h.stack[1].object_id, s);
                yes(&mut h);
                assert_eq!(h.players[1].life, 19);
            }
        }
        51562 | 51564 => {
            let (n, r) = if c.id == 51562 {
                ("Llanowar Elves", "llanowar-elves")
            } else {
                ("Kinnan, Bonder Prodigy", "kinnan-bonder-prodigy")
            };
            let x = named_a(&mut g, n, r);
            let y = named_a(&mut g, "Lotus Cobra", "lotus-cobra");
            let p = g.current_power(x).unwrap();
            place(&mut g, &c.def, A);
            assert_eq!(g.current_power(x), Some(p + 2));
            assert_eq!(g.current_power(y), Some(2));
        }
        51563 => {
            let s = place(&mut g, &c.def, A);
            let x = vanilla(&mut g);
            d.prefer.push(x);
            let t = put(&mut g, &plain(T::Sorcery, 7), H);
            fund(&mut g, "7");
            cast(&mut g, t, &mut d);
            after(&mut g, s);
            assert_eq!(g.stack[1].targets, vec![O(x)]);
            yes(&mut g);
            assert_eq!(g.current_power(x), Some(10));
            assert!(g.object_has_ability(x, &ironsmith::StaticAbility::trample()));
        }
        _ => unreachable!(),
    }
}
fn raid(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51587 | 51588 => {
            let s = place(&mut g, &c.def, A);
            let x = vanilla(&mut g);
            fighter(&mut g, B, Subtype::Elf);
            let q = go(&mut g, &[x]);
            assert_eq!(stack(&mut g, q, s), 1);
            yes(&mut g);
            let y = fighter(&mut g, B, Subtype::Elf);
            assert!(!legal(&g, &[(y, x)]));
            if c.id == 51588 {
                let t = vanilla(&mut g);
                g.combat
                    .as_mut()
                    .unwrap()
                    .attackers
                    .push(ironsmith::AttackerInfo {
                        creature: t,
                        target: At::Player(B),
                    });
                assert!(legal(&g, &[(y, t)]));
            }
        }
        51622 => {
            g = table(3);
            let x = fighter(&mut g, B, Subtype::Elf);
            let y = fighter(&mut g, C, Subtype::Goblin);
            let u = fighter(&mut g, B, Subtype::Human);
            let v = fighter(&mut g, C, Subtype::Human);
            d.prefer = vec![x, y];
            spell(&mut g, &c.faces[1], A, vec![], 0);
            pop(&mut g, &mut d);
            assert_eq!(g.current_controller(u), Some(B));
            assert_eq!(g.current_controller(v), Some(C));
            assert_eq!(d.record.iter().map(|r| r.0).collect::<Vec<_>>(), vec![B, C]);
            for id in [x, y] {
                assert_eq!(g.current_controller(id), Some(A));
            }
            assert!(g.stack.is_empty());
        }
        51633 => {
            let s = place(&mut g, &c.def, A);
            let t = creature(&mut g, "Raider", 2, 2);
            g.remove_summoning_sickness(t);
            let z = place(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Siege")
                    .card_types(vec![T::Battle])
                    .subtypes(vec![Subtype::Siege])
                    .defense(5)
                    .build(),
                A,
            );
            assert!(g.set_battle_protector(z, B));
            let q = attack(&mut g, &[(t, At::Battle(z))]);
            stack(&mut g, q, s);
            if !g.stack.is_empty() {
                yes(&mut g);
            }
            assert_eq!(g.players[1].life, 20);
            assert_eq!(g.damage_on(z), 0);
        }
        51638..=51640 => {
            let s = place(&mut g, &c.def, A);
            fighter(&mut g, A, Subtype::Orc);
            let x = named_a(&mut g, "Savannah Lions", "savannah-lions");
            let a = named_a(&mut g, "Plains", "plains");
            let b = named_a(&mut g, "Plains", "plains");
            activate(&mut g, s, &mut d);
            assert!(!g.is_tapped(x));
            if c.id == 51639 {
                change(
                    &mut g,
                    s,
                    Modification::RewriteText(
                        ironsmith_core::TextChange::color(
                            ironsmith::Color::White,
                            ironsmith::Color::Blue,
                        )
                        .unwrap(),
                    ),
                );
            }
            for count in if c.id == 51638 { vec![0, 1] } else { vec![2] } {
                let mut h = g.clone();
                let mut dm = Decide {
                    allowed: vec![x, a, b][..count + 1].to_vec(),
                    ..Default::default()
                };
                pop(&mut h, &mut dm);
                assert!(h.is_tapped(x));
                assert_eq!(
                    [a, b]
                        .iter()
                        .filter(|&&i| h.battlefield.contains(&i))
                        .count(),
                    count
                );
            }
        }
        51641 | 51642 => {
            let n = if c.id == 51641 { 1 } else { 2 };
            for _ in 0..n {
                place(&mut g, &c.def, A);
                for _ in 0..2 {
                    named_a(&mut g, "Llanowar Elves", "llanowar-elves");
                }
            }
            named_a(&mut g, "Doubling Season", "doubling-season");
            let x = put(&mut g, &named("Rancor", "rancor"), H);
            fund(&mut g, "g");
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack.len(), 1 + n);
            for _ in 0..n {
                yes(&mut g);
                yes(&mut g);
            }
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.object(i).unwrap().kind == ironsmith::ObjectKind::Token)
                    .count(),
                n
            );
        }
        51653 => {
            let s = place(&mut g, &c.def, A);
            let y = enter(&mut g, &plain(T::Creature, 2), &mut d);
            assert_eq!(after(&mut g, s), 1);
            set(&mut g, y, 5);
            yes(&mut g);
            assert_eq!(g.counter_count(y, P), 5);
        }
        51659 => {
            for ms in [vec![0], vec![1, 2], vec![0, 1, 2]] {
                let mut h = game();
                let ids = [T::Artifact, T::Enchantment, T::Land].map(|t| filler(&mut h, A, t, F));
                let x = put(&mut h, &c.def, H);
                fund(&mut h, "4gg");
                rain(&mut h, x, &ms);
                yes(&mut h);
                for (i, t) in ids.iter().enumerate() {
                    assert_eq!(h.battlefield.contains(t), !ms.contains(&i));
                }
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "quartz" => quartz(c),
        "quest" => quest(c),
        "quick" => quick(c),
        "quiet" => quiet(c),
        "rage" => rage(c),
        "raid" => raid(c),
        _ => unreachable!(),
    }
}
fn rain(g: &mut GameState, id: ObjectId, modes: &[usize]) {
    use ironsmith::{
        PriorityLoopState, PriorityResponse,
        decision::{GameProgress, SelectFirstDecisionMaker},
        decisions::context::DecisionContext,
        game_loop::{apply_decision_context_with_dm, apply_priority_response_with_dm},
    };
    let a = offers(g, id).pop().unwrap();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(a),
        dm,
    )
    .unwrap();
    let mut prompted = false;
    for _ in 0..32 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("cast paused")
        };
        progress = if let DecisionContext::Modes(m) = &ctx {
            assert!(!prompted);
            prompted = true;
            assert_eq!(m.spec.min_modes, 1);
            assert!(!m.spec.allow_repeated_modes);
            assert!(m.spec.modes[0].legal);
            assert!(m.spec.modes[1].legal);
            apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::Modes(modes.to_vec()),
                dm,
            )
            .unwrap()
        } else {
            apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, dm).unwrap()
        };
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    assert_eq!(g.stack.len(), 1);
    if !modes.is_empty() {
        assert!(prompted);
        assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(modes));
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}

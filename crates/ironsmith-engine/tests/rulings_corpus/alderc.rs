use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker, Effect,
    LegalAction, StackEntry, Step, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{
        BooleanContext, NumberContext, OrderContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext, TextInputContext,
    },
    game_loop::{
        apply_blocker_declarations, execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    all: bool,
    reverse: bool,
    word: Option<&'static str>,
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
    number: Option<u32>,
}
impl DecisionMaker for Pick {
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.word.unwrap_or("Bear").to_owned()
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        let mut ids = c.items.iter().map(|v| v.0).collect::<Vec<_>>();
        if self.reverse {
            ids.reverse();
        }
        ids
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        if c.description.contains("prevention shield")
            && let Some(y) = self.choice
            && let Some(n) = g.current_name(y)
        {
            return if c.description.ends_with(&n) {
                c.max
            } else {
                c.min
            };
        }
        self.number
            .map_or_else(|| First.decide_number(g, c), |n| n.clamp(c.min, c.max))
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if self.all && c.max.unwrap_or(2) > 1 {
            return c
                .candidates
                .iter()
                .filter(|v| v.legal)
                .map(|v| v.id)
                .collect();
        }
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone()
            && c.requirements.len() == 1
            && c.requirements[0].legal_targets.contains(&t)
        {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(word) = self.word
            && let Some(v) = c
                .options
                .iter()
                .find(|v| v.legal && v.description.to_lowercase().contains(&word.to_lowercase()))
        {
            return vec![v.index];
        }
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description.contains("return")
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}
fn boost(g: &mut GameState, x: ObjectId) {
    play(g, &d("Giant Growth"), &[x], Pick::default());
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
const BEAR: &str = "Runeclaw Bear";
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Combat
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, 1, t.map(Target::Object));
}
fn action(g: &GameState, x: ObjectId, n: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)?
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)?
        .0;
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i))
}
fn activate(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    let a = action(g, x, n).expect("expected activation");
    let mut dm = Pick {
        target: t.map(Target::Object),
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.refresh_continuous_state().unwrap();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    let attacks: Vec<_> = ids
        .iter()
        .map(|&x| AttackerDeclaration {
            creature: x,
            target: AttackTarget::Player(B),
        })
        .collect();
    ironsmith::apply_attacker_declarations(g, &mut combat, &mut q, &attacks).unwrap();
    g.combat = Some(combat);
    q
}
fn pt(g: &mut GameState, x: ObjectId, a: i32, b: i32) {
    g.refresh_continuous_state().unwrap();
    assert_eq!(
        (g.current_power(x), g.current_toughness(x)),
        (Some(a), Some(b))
    );
}
fn out(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn bear(g: &mut GameState) -> ObjectId {
    add(g, BEAR, A)
}
fn give(g: &mut GameState, n: &str, z: Zone) -> ObjectId {
    g.create_object_from_definition(&d(n), A, z)
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn entry(g: &mut GameState, c: &Case, t: Option<ObjectId>) -> ObjectId {
    let x = play(g, &c.def, &[], Pick::default());
    let q = pending(g);
    stack(g, q, x, 1, t.map(Target::Object));
    x
}
fn combat(g: &mut GameState, x: ObjectId, t: Option<ObjectId>) {
    step(g, x, Step::BeginCombat, t)
}
fn attackers(g: &mut GameState, x: ObjectId, ids: &[ObjectId]) {
    for &id in ids {
        g.remove_summoning_sickness(id);
        g.untap(id);
    }
    let q = attack(g, ids);
    stack(g, q, x, 1, None);
}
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
const M: CounterType = CounterType::MinusOneMinusOne;
fn begin(g: &mut GameState, x: ObjectId) {
    g.remove_summoning_sickness(x);
    attack(g, &[x]);
}
fn hit(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let ev = execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn ability(g: &GameState, x: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let obj = g.object(x).unwrap();
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
}
use ironsmith::ObjectKind;
const GY: Zone = Zone::Graveyard;
const LIB: Zone = Zone::Library;
fn pick(x: ObjectId) -> Pick {
    Pick {
        choice: Some(x),
        target: Some(Target::Object(x)),
        ..Default::default()
    }
}
fn word(n: &'static str) -> Pick {
    Pick {
        word: Some(n),
        ..Default::default()
    }
}
fn simple(g: &mut GameState, d: &CardDefinition, ts: &[ObjectId]) -> ObjectId {
    play(g, d, ts, Pick::default())
}
fn can(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==x)
        })
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&d("Island"), p, z);
    }
}
fn put(g: &mut GameState, x: ObjectId, n: usize) {
    let q = pending(g);
    stack(g, q, x, n, None);
}
fn choice(g: &mut GameState, c: &Case, mode: usize, ts: &[ObjectId], dm: Pick) {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    e.chosen_modes = Some(vec![mode]);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(s),
        e.chosen_modes.as_deref(),
    );
    e.target_assignments =
        ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    g.push_to_stack(e);
    resolve(g, dm);
}
use ironsmith::{CastingMethod, ColorSet, StaticAbility};
fn start(g: &mut GameState, x: ObjectId, trig: bool, i: usize, ts: &[ObjectId]) {
    let mut e = ability(g, x, trig, i);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    g.push_to_stack(e);
}
fn attach(g: &mut GameState, x: ObjectId, y: ObjectId) {
    assert!(g.attach_object_to_target(x, AttachmentTarget::Object(y)));
    g.refresh_continuous_state().unwrap();
}
fn upkeep(g: &mut GameState, x: ObjectId, n: usize) {
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Upkeep);
    g.mark_upkeep_began(A);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, n, None);
}
fn energy(g: &GameState) -> u32 {
    g.player(A).unwrap().counter_count(CounterType::Energy)
}
fn attackers_ready(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    for &x in ids {
        g.remove_summoning_sickness(x);
    }
    attack(g, ids)
}
use ironsmith::{OptionalCostsPaid, UnifiedObjectSnapshot};
fn activation_targets(g: &GameState, x: ObjectId, i: usize) -> Vec<Target> {
    let abilities = g.current_abilities(x).unwrap();
    let k = abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(k) => Some(k),
            _ => None,
        })
        .nth(i)
        .unwrap();
    ironsmith::game_loop::compute_legal_targets(g, &k.choices[0], A, Some(x))
}
fn sources(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    for typ in [
        Some(CardType::Plane),
        Some(CardType::Dungeon),
        Some(CardType::Phenomenon),
        None,
    ] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Colorless source")
            .card_types(typ.into_iter().collect())
            .build();
        let y = g.create_object_from_definition(&d, A, Zone::Command);
        if typ.is_none() {
            g.object_mut(y).unwrap().kind = ObjectKind::Emblem;
        }
        let before = g.player(A).unwrap().life;
        g.push_to_stack(StackEntry::ability(y, A, vec![Effect::gain_life(1)]));
        let id = g.stack[0].target_id();
        assert!(
            activation_targets(&g, x, 0).contains(&Target::Object(id)),
            "{typ:?}"
        );
        start(&mut g, x, false, 0, &[id]);
        pop(&mut g);
        assert_eq!(g.stack.len(), 2);
        pop(&mut g);
        pop(&mut g);
        assert_eq!(g.player(A).unwrap().life, before + 2);
    }
    g.set_monarch(Some(A)).unwrap();
    g.turn.phase = Phase::Ending;
    g.turn.step = Some(Step::End);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(&mut g, &mut q);
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    assert_eq!(g.stack.len(), 1);
    assert!(!activation_targets(&g, x, 0).contains(&Target::Object(g.stack[0].target_id())));
}
fn prevention(c: &Case) {
    struct Shield(ObjectId);
    impl DecisionMaker for Shield {
        fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
            vec![Target::Object(self.0)]
        }
        fn decide_distribute(
            &mut self,
            _: &GameState,
            c: &ironsmith::decisions::context::DistributeContext,
        ) -> Vec<(Target, u32)> {
            assert_eq!(c.total, 5);
            vec![(Target::Object(self.0), 5)]
        }
    }
    for prevent_touch in [false, true] {
        let mut g = game();
        let x = creature(&mut g, "Attacker", 1, 14);
        let points = if c.id == 421 { 1 } else { 5 };
        let y = add(
            &mut g,
            if points == 1 {
                "Typhoid Rats"
            } else {
                "Colossal Dreadmaw"
            },
            B,
        );
        let z = add(
            &mut g,
            if points == 1 {
                "Llanowar Elves"
            } else {
                "Craw Wurm"
            },
            B,
        );
        if points == 5 {
            change(
                &mut g,
                y,
                Modification::AddAbility(StaticAbility::deathtouch()),
            );
            for t in [y, z] {
                change(
                    &mut g,
                    t,
                    Modification::SetPowerToughness {
                        power: 5.into(),
                        toughness: 6.into(),
                        sublayer: ironsmith::continuous::PtSublayer::Setting,
                    },
                );
            }
        }
        begin(&mut g, x);
        block(&mut g, &[(y, x), (z, x)]);
        if c.id == 421 {
            add(&mut g, "Savannah Lions", A);
            struct Reward(ObjectId);
            impl DecisionMaker for Reward {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    c.requirements
                        .iter()
                        .map(|r| {
                            if r.legal_targets.contains(&Target::Player(B)) {
                                Target::Player(B)
                            } else {
                                Target::Object(self.0)
                            }
                        })
                        .collect()
                }
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "1w");
            g.turn.priority_player = Some(A);
            let action = menu(&g, A, s).remove(0);
            act(&mut g, A, action, &mut Reward(x)).unwrap();
            let targets = &g.stack.last().unwrap().targets;
            assert_eq!(targets.len(), 2);
            assert!(targets.contains(&Target::Object(x)) && targets.contains(&Target::Player(B)));
            pop(&mut g);
        } else {
            let s = simple(&mut g, &c.def, &[]);
            let mut q = pending(&mut g);
            q.entries.retain(|v| v.source == s);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Shield(x)).unwrap();
            pop(&mut g);
        }
        if c.id == 2295 {
            struct Replace(bool, bool);
            impl DecisionMaker for Replace {
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &SelectOptionsContext,
                ) -> Vec<usize> {
                    let opts = c.options.iter().filter(|o| o.legal).collect::<Vec<_>>();
                    if opts.len() == 2 {
                        assert_eq!(c.player, A);
                        self.1 = true;
                        return vec![opts[usize::from(self.0)].index];
                    }
                    First.decide_options(g, c)
                }
            }
            add(&mut g, "Dictate of the Twin Gods", B);
            let mut amounts = vec![];
            for reverse in [false, true] {
                let mut h = g.clone();
                let s = h.create_object_from_definition(&d("Lightning Bolt"), B, Zone::Stack);
                h.push_to_stack(StackEntry::new(s, B).with_targets(vec![Target::Object(x)]));
                let mut dm = Replace(reverse, false);
                resolve_stack_entry_with(&mut h, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert!(dm.1);
                amounts.push(h.damage_on(x));
            }
            amounts.sort();
            assert_eq!(amounts, vec![0, 1]);
            continue;
        }
        g.turn.step = Some(Step::CombatDamage);
        let cs = g.combat.clone().unwrap();
        let mut dm = pick(if prevent_touch { y } else { z });
        dm.reverse = !prevent_touch;
        ironsmith::game_loop::execute_combat_damage_step_with_dm(&mut g, &cs, false, &mut dm);
        assert_eq!(g.damage_on(x), points);
        sba(&mut g);
        assert_eq!(
            g.battlefield.contains(&x),
            prevent_touch,
            "prevent damage from deathtouch blocker={prevent_touch}"
        );
    }
}
fn menu(g: &GameState, p: PlayerId, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .collect()
}
fn plain(g: &mut GameState, x: ObjectId) {
    let a = menu(g, A, x).remove(0);
    act(g, A, a, &mut First).unwrap();
}
fn warp(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        let stalker = matches!(c.id, 1667 | 1668);
        let v = if stalker {
            None
        } else {
            Some(permanent(&mut g, c))
        };
        if c.id != 1771 || flag {
            let d = if stalker {
                c.def.clone()
            } else {
                d("All-Fates Stalker")
            };
            let s = g.create_object_from_definition(&d, A, Zone::Hand);
            let key = g.object(s).unwrap().stable_id;
            fund(&mut g, "1w");
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            assert!(!can(&g, s));
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            plain(&mut g, s);
            assert_eq!(g.stack.len(), 1);
            if c.id == 1668 {
                pop(&mut g);
                let x = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&x));
                let mut q = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                while !g.stack.is_empty() {
                    pop(&mut g);
                }
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1);
                if flag {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                pop(&mut g);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    if flag { GY } else { Zone::Exile }
                );
            } else {
                let id = g.stack[0].object_id;
                simple(&mut g, &d_counter(), &[id]);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    GY
                );
            }
        }
        if let Some(v) = v {
            let q = attackers_ready(&mut g, &[v]);
            let expected = flag || c.id == 1770;
            stack(&mut g, q, v, usize::from(expected), None);
            if expected {
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, 10);
            }
        }
    }
}
fn d_counter() -> CardDefinition {
    d("Counterspell")
}
fn early(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            1648 | 1650 => {
                let cards = ["Savannah Lions", "Opt", "Murder", "Shock", "Giant Growth"]
                    .map(|n| give(&mut g, n, GY));
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let mut e = StackEntry::new(s, A);
                let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(s),
                    None,
                );
                if flag || c.id == 1650 {
                    e.targets = cards.iter().copied().map(Target::Object).collect();
                }
                e.target_assignments =
                    ironsmith::game_loop::build_target_assignments(&r, &e.targets, 0).unwrap();
                g.push_to_stack(e);
                if c.id == 1650 && flag {
                    change(&mut g, cards[1], Modification::SetColors(ColorSet::RED));
                    assert_eq!(g.current_colors(cards[1]), Some(ColorSet::RED));
                }
                pop(&mut g);
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    if c.id == 1650 && flag {
                        4
                    } else if flag || c.id == 1650 {
                        5
                    } else {
                        0
                    }
                );
            }
            1655 => {
                let x = permanent(&mut g, c);
                let y = bear(&mut g);
                let z = bear(&mut g);
                for a in [y, z] {
                    change(&mut g, a, Modification::AddAbility(StaticAbility::toxic(1)));
                }
                attackers_ready(&mut g, &[y, z]);
                let q = hit(&mut g, false);
                stack(&mut g, q, x, 1, Some(Target::Player(B)));
                assert_eq!(g.player(B).unwrap().counter_count(CounterType::Poison), 2);
                pop(&mut g);
                assert_eq!(g.player(B).unwrap().life, 14);
            }
            1672 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Hill Giant", B);
                give(&mut g, "Fireball", GY);
                give(&mut g, if flag { "Shock" } else { "Forest" }, GY);
                start(&mut g, x, true, 1, &[y]);
                pop(&mut g);
                pt(&mut g, y, if flag { 2 } else { 1 }, 3);
            }
            1709 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, BEAR, B);
                g.remove_summoning_sickness(y);
                if flag {
                    g.turn.active_player = B;
                    g.turn.phase = Phase::Combat;
                    g.turn.step = Some(Step::DeclareAttackers);
                    assert!(super::myriad::attacks(&g, &[]));
                    g.combat = Some(CombatState::default());
                }
                start(&mut g, x, false, 0, &[y]);
                pop(&mut g);
                if flag {
                    assert!(g.combat.as_ref().unwrap().attackers.is_empty());
                }
                ironsmith::turn::execute_cleanup_step(&mut g);
                g.turn.turn_number += 1;
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                assert!(super::myriad::attacks(&g, &[]));
                start(&mut g, x, false, 0, &[y]);
                pop(&mut g);
                assert!(!super::myriad::attacks(&g, &[]));
                assert!(super::myriad::attacks(&g, &[(y, A)]));
            }
            1714 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Hada Freeblade", A);
                let z = give(&mut g, "Hada Freeblade", GY);
                let rival = add(&mut g, "Hada Freeblade", B);
                let legal = activation_targets(&g, x, 2);
                assert!(legal.contains(&Target::Object(y)));
                for other in [z, rival] {
                    assert!(!legal.contains(&Target::Object(other)));
                }
            }
            1722 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "Ajani's Sunstriker", B);
                begin(&mut g, x);
                block(&mut g, &[(y, x)]);
                hit(&mut g, false);
                assert_eq!(g.player(B).unwrap().life, 22);
                assert_eq!(g.damage_on(x), 2);
            }
            1760 => {
                let x = add(&mut g, "Hill Giant", B);
                let y = add(&mut g, BEAR, B);
                if flag {
                    for k in [StaticAbility::double_strike(), StaticAbility::trample()] {
                        change(&mut g, x, Modification::AddAbility(k));
                    }
                }
                simple(&mut g, &c.def, &[x]);
                assert_eq!(g.damage_on(y), 3);
                assert_eq!(g.damage_on(x), 2);
                assert_eq!(g.player(B).unwrap().life, 20);
            }
            1769 => {
                for _ in 0..2 {
                    give(&mut g, "Sol Ring", LIB);
                }
                entry(&mut g, c, None);
                resolve(
                    &mut g,
                    Pick {
                        decline: flag,
                        all: flag,
                        ..Default::default()
                    },
                );
                assert_eq!(
                    g.player(A).unwrap().graveyard.len(),
                    if flag { 2 } else { 1 }
                );
            }
            1810 | 1813 => {
                let s = permanent(&mut g, c);
                let low = give(&mut g, BEAR, LIB);
                give(&mut g, "Forest", LIB);
                give(&mut g, BEAR, LIB);
                step(&mut g, s, Step::End, None);
                resolve(&mut g, word(if flag { "land" } else { "creature" }));
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert!(g.player(A).unwrap().library.contains(&low));
                let h = g.player(A).unwrap().hand[0];
                assert!(g.current_has_card_type(
                    h,
                    if flag {
                        CardType::Land
                    } else {
                        CardType::Creature
                    }
                ));
            }
            1814 => {
                let x = permanent(&mut g, c);
                let y = add(&mut g, "White Knight", A);
                let z = add(&mut g, "Savannah Lions", B);
                // Only the full turn runner keeps the first-step strike snapshot.
                use ironsmith::decisions::{AttackerDeclaration, BlockerDeclaration};
                struct Combat(ObjectId, ObjectId, ObjectId);
                impl DecisionMaker for Combat {
                    fn decide_attackers(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::AttackersContext,
                    ) -> Vec<AttackerDeclaration> {
                        [self.0, self.1]
                            .map(|creature| AttackerDeclaration {
                                creature,
                                target: AttackTarget::Player(B),
                            })
                            .to_vec()
                    }
                    fn decide_blockers(
                        &mut self,
                        _: &GameState,
                        _: &ironsmith::decisions::context::BlockersContext,
                    ) -> Vec<BlockerDeclaration> {
                        vec![BlockerDeclaration {
                            blocker: self.2,
                            blocking: self.1,
                        }]
                    }
                }
                fill(&mut g, A, LIB, 3);
                g.remove_summoning_sickness(x);
                g.remove_summoning_sickness(y);
                ironsmith::game_loop::execute_turn_with(
                    &mut g,
                    &mut CombatState::default(),
                    &mut TriggerQueue::new(),
                    &mut Combat(x, y, z),
                )
                .unwrap()
                .expect_complete();
                assert!(!g.battlefield.contains(&z));
                assert_eq!(g.player(B).unwrap().life, 16);
            }
            1880 => {
                let faces = subject(
                    &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                );
                for face in &faces {
                    g.register_linked_face_definition(face);
                }
                let y = g.create_object_from_definition(&faces[0], A, BF);
                if flag {
                    assert!(g.transform_permanent(y).unwrap());
                }
                let x = play(&mut g, &c.def, &[], pick(y));
                assert_eq!(g.current_name(x), g.current_name(y));
                assert_eq!(stats(&g, x), stats(&g, y));
                assert!(!g.transform_permanent(x).unwrap());
            }
            1883 | 1884 | 1886 | 1887 => {
                permanent(&mut g, c);
                let x = give(
                    &mut g,
                    match c.id {
                        1883 => "Argivian Phalanx",
                        1884 => BEAR,
                        1886 => "Willbender",
                        _ => "Ivy Elemental",
                    },
                    Zone::Hand,
                );
                if c.id == 1883 {
                    for _ in 0..5 {
                        bear(&mut g);
                    }
                    assert!(!can(&g, x));
                    let y = give(&mut g, BEAR, Zone::Hand);
                    assert!(can(&g, y));
                } else {
                    assert!(menu(&g, A, x).iter().all(|a| !matches!(
                        a,
                        LegalAction::CastSpell {
                            casting_method: CastingMethod::FaceDown,
                            ..
                        }
                    )));
                    plain(&mut g, x);
                    let y = g.stack[0].object_id;
                    let mv =
                        UnifiedObjectSnapshot::from_object(g.object(y).unwrap(), &g).mana_value();
                    assert_eq!(mv, if c.id == 1887 { 1 } else { 2 });
                    assert!(!g.is_face_down(y));
                    if c.id == 1887 {
                        pop(&mut g);
                        assert_eq!(g.counter_count(g.battlefield[1], P), 0);
                    }
                }
            }
            _ => unreachable!(),
        }
    }
}
fn token_ids(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn middle(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            1712 => {
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let s = permanent(&mut g, c);
                let x = add(&mut g, "Hanweir Garrison", A);
                let mut ids = vec![x];
                if flag {
                    ids.push(s);
                }
                let q = attackers_ready(&mut g, &ids);
                assert_eq!(
                    q.entries.iter().filter(|v| v.source == s).count(),
                    usize::from(flag)
                );
                stack(&mut g, q, x, 1, None);
                pop(&mut g);
                assert_eq!(token_ids(&g).len(), 2);
                put(&mut g, s, 0);
            }
            1843 | 1844 => {
                let s = permanent(&mut g, c);
                g.untap(s);
                let y = g.create_object_from_definition(
                    &d("Think Twice"),
                    if c.id == 1843 { B } else { A },
                    GY,
                );
                if c.id == 1844 {
                    add(&mut g, "Kess, Dissident Mage", A);
                }
                let a = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==s))
                    .unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                fund(&mut g, "u");
                if c.id == 1843 {
                    assert!(!can(&g, y));
                    let own = give(&mut g, "Think Twice", GY);
                    assert!(can(&g, own));
                } else {
                    let a = menu(&g, A, y)
                        .into_iter()
                        .find(|a| {
                            matches!(
                                a,
                                LegalAction::CastSpell {
                                    casting_method,..} if matches!(casting_method.origin_method(),CastingMethod::Normal|CastingMethod::PlayFrom{..})
                            )
                        })
                        .expect("normal cost permitted by Kess");
                    act(&mut g, A, a, &mut First).unwrap();
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
                }
            }
            1856 | 1857 | 1858 | 1860 | 2234 => {
                let s = permanent(&mut g, c);
                let pw = add(&mut g, "Jace Beleren", B);
                let alt = c.id != 2234;
                let attacker = if alt {
                    s
                } else {
                    let a = add(&mut g, "Isamaru, Hound of Konda", A);
                    attach(&mut g, s, a);
                    a
                };
                let y = if c.id == 1858 {
                    "Nekrataal"
                } else {
                    "Royal Assassin"
                };
                let dead = if alt {
                    let t = add(&mut g, y, A);
                    g.add_counters(t, P, 4).unwrap();
                    Some(g.move_object_by_effect(t, GY).unwrap())
                } else {
                    None
                };
                let q = attackers_ready(&mut g, &[attacker]);
                stack(&mut g, q, s, 1, dead.map(Target::Object));
                resolve(&mut g, if flag { word("Jace") } else { Pick::default() });
                let ts = token_ids(&g);
                assert_eq!(ts.len(), if alt { 1 } else { 2 });
                let q = pending(&mut g);
                for t in ts {
                    assert!(g.is_tapped(t));
                    let a = g
                        .combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .find(|v| v.creature == t)
                        .unwrap();
                    if flag && matches!(c.id, 1860 | 2234) {
                        assert_eq!(a.target, AttackTarget::Planeswalker(pw));
                    }
                    if alt {
                        assert_eq!(g.current_name(t).as_deref(), Some(y));
                        assert_eq!(g.counter_count(t, P), 0);
                        assert_eq!(
                            q.entries.iter().filter(|v| v.source == t).count(),
                            usize::from(c.id == 1858)
                        );
                    }
                }
            }
            1888 | 1889 | 1892 | 1897 => {
                let s = permanent(&mut g, c);
                if c.id == 1892 {
                    let a = add(&mut g, "Ajani's Sunstriker", A);
                    let b = add(&mut g, "Ajani's Sunstriker", A);
                    attackers_ready(&mut g, &[a, b]);
                    let q = hit(&mut g, false);
                    stack(&mut g, q, s, 2, None);
                } else {
                    let y = bear(&mut g);
                    let base = g.current_power(s).unwrap();
                    let p = if c.id == 1888 { 20 } else { 19 } + i32::from(flag);
                    g.add_counters(s, P, (p - base) as u32).unwrap();
                    give(&mut g, BEAR, LIB);
                    give(&mut g, BEAR, LIB);
                    simple(&mut g, &d("Revitalize"), &[]);
                    put(&mut g, s, 1);
                    if c.id == 1888 {
                        out(&mut g, s);
                    }
                    pop(&mut g);
                    assert_eq!(g.battlefield.contains(&y), flag);
                    assert!(g.stack.is_empty());
                }
            }
            1904 => {
                let x = permanent(&mut g, c);
                give(&mut g, if flag { "Sol Ring" } else { "Opt" }, LIB);
                simple(&mut g, &d("Ornithopter"), &[]);
                put(&mut g, x, 1);
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), usize::from(flag));
            }
            1924 | 1925 => {
                let x = permanent(&mut g, c);
                fill(&mut g, A, LIB, 3);
                if c.id == 1924 {
                    fill(&mut g, A, Zone::Hand, 2);
                }
                attackers(&mut g, x, &[x]);
                resolve(
                    &mut g,
                    Pick {
                        decline: !flag,
                        ..Default::default()
                    },
                );
                assert_eq!(
                    g.player(A).unwrap().hand.len(),
                    if flag {
                        1
                    } else if c.id == 1924 {
                        2
                    } else {
                        0
                    }
                );
                assert_eq!(g.player(A).unwrap().library.len(), if flag { 2 } else { 3 });
            }
            1935 => {
                let s = permanent(&mut g, c);
                if flag {
                    add(&mut g, "Anointed Procession", A);
                }
                g.add_counters(s, P, 3).unwrap();
                g.move_object_by_effect(s, GY).unwrap();
                put(&mut g, s, 1);
                pop(&mut g);
                let ids = token_ids(&g);
                assert_eq!(ids.len(), 1 + usize::from(flag));
                for id in ids {
                    assert_eq!(g.counter_count(id, P), 3);
                    pt(&mut g, id, 3, 3);
                }
            }
            1972 | 1975 | 1976 => {
                if c.id == 1976 {
                    let f = give(&mut g, "Forest", Zone::Hand);
                    act(&mut g, A, LegalAction::PlayLand { land_id: f }, &mut First).unwrap();
                }
                let land = give(&mut g, "Darksteel Citadel", LIB);
                let k = g.object(land).unwrap().stable_id;
                for n in [
                    "Juggernaut",
                    "Hill Giant",
                    "Spined Wurm",
                    "Craw Wurm",
                    "Air Elemental",
                    "Serra Angel",
                    "Sengir Vampire",
                ] {
                    give(&mut g, n, LIB);
                }
                play(
                    &mut g,
                    &c.def,
                    &[],
                    if flag {
                        pick(land)
                    } else {
                        Pick {
                            decline: true,
                            ..Default::default()
                        }
                    },
                );
                let l = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(
                    g.object(l).unwrap().zone,
                    if flag { BF } else { Zone::Exile }
                );
                if c.id == 1975 {
                    assert!(!can(&g, l));
                }
                if c.id == 1972 {
                    let names = ["Hill Giant", "Juggernaut", "Spined Wurm"];
                    for (i, n) in names.iter().enumerate() {
                        let id = g
                            .objects_in_zone(Zone::Exile)
                            .into_iter()
                            .find(|&x| g.current_name(x).as_deref() == Some(*n))
                            .unwrap();
                        assert_eq!(can(&g, id), i != 2);
                        if i != 2 {
                            plain(&mut g, id);
                            pop(&mut g);
                        }
                    }
                }
            }
            2034 => {
                let s = permanent(&mut g, c);
                let p = stats(&g, s);
                let a = add(&mut g, "Air Elemental", B);
                let b = add(&mut g, "Sengir Vampire", B);
                begin(&mut g, s);
                let q = block(&mut g, &[(a, s), (b, s)]);
                stack(&mut g, q, s, 1, None);
                pop(&mut g);
                pt(&mut g, s, p.0 + 3, p.1 + 3);
            }
            2054 => {
                let doctor = add(&mut g, "The Ninth Doctor", A);
                g.set_as_commander(doctor, A);
                let amy = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let key = g.object(amy).unwrap().stable_id;
                g.set_as_commander(amy, A);
                let rory = give(&mut g, "Rory Williams", LIB);
                let rkey = g.object(rory).unwrap().stable_id;
                g.push_to_stack(StackEntry::new(amy, A));
                pop(&mut g);
                let source = g.find_object_by_stable_id(key).unwrap();
                let q = pending(&mut g);
                stack(&mut g, q, source, 1, Some(Target::Player(A)));
                resolve(&mut g, pick(rory));
                let h = g.find_object_by_stable_id(rkey).unwrap();
                assert_eq!(g.object(h).unwrap().zone, Zone::Hand);
                assert!(!g.is_commander(h));
                assert!(g.is_commander(source) && g.is_commander(doctor));
            }
            2081 => {
                let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
                let key = g.object(x).unwrap().stable_id;
                let mut paid = OptionalCostsPaid::from_costs(&c.def.optional_costs);
                paid.pay_times(1, 1);
                g.object_mut(x).unwrap().optional_costs_paid = paid.clone();
                g.push_to_stack(StackEntry::new(x, A).with_optional_costs_paid(paid));
                pop(&mut g);
                let y = g.find_object_by_stable_id(key).unwrap();
                put(&mut g, y, 1);
                assert_eq!(g.stack[0].targets, vec![Target::Object(y)]);
                if flag {
                    g.tap(y);
                }
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, if flag { 20 } else { 18 });
            }
            2088 => {
                let x = permanent(&mut g, c);
                let y = bear(&mut g);
                add(&mut g, "Air Elemental", A);
                if flag {
                    add(&mut g, "Sengir Vampire", A);
                }
                g.turn.phase = Phase::Beginning;
                g.turn.step = Some(Step::Upkeep);
                g.mark_upkeep_began(A);
                let mut q = TriggerQueue::new();
                generate_and_queue_step_triggers(&mut g, &mut q);
                stack(&mut g, q, x, 1, Some(Target::Object(y)));
                pop(&mut g);
                let n = if flag { 7 } else { 3 };
                pt(&mut g, y, n, n);
            }
            2096 => {
                let s = permanent(&mut g, c);
                let y = bear(&mut g);
                g.tap(y);
                let q = attackers_ready(&mut g, &[s]);
                stack(&mut g, q, s, 1, Some(Target::Object(y)));
                pop(&mut g);
                assert_eq!(g.counter_count(y, P), 1);
            }
            _ => unreachable!(),
        }
    }
}
fn late(c: &Case) {
    for flag in [false, true] {
        let mut g = game();
        match c.id {
            2015 => {
                let y = give(&mut g, "Ivy Elemental", LIB);
                let k = g.object(y).unwrap().stable_id;
                let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, "1r");
                plain(&mut g, s);
                pop(&mut g);
                let mut q = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                pop(&mut g);
                assert_eq!(g.stack.len(), 1);
                assert_eq!(g.stack[0].object_id, g.find_object_by_stable_id(k).unwrap());
                assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
                assert_eq!(energy(&g), 1);
            }
            2134 | 2135 => {
                let x = bear(&mut g);
                if flag {
                    g.create_object_from_definition(&c.def, A, GY);
                }
                fill(&mut g, A, LIB, 2);
                simple(&mut g, &c.def, &[x]);
                pt(&mut g, x, 3 + i32::from(flag), 2);
                assert_eq!(g.player(A).unwrap().hand.len(), 1);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1 + usize::from(flag));
            }
            2138 => {
                if flag {
                    add(&mut g, "Illness in the Ranks", A);
                }
                let s = entry(&mut g, c, None);
                pop(&mut g);
                sba(&mut g);
                let y = token_ids(&g)[0];
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(y))
                );
                let n = 2 - i32::from(flag);
                pt(&mut g, y, n, n);
            }
            2140 => {
                let s = permanent(&mut g, c);
                let y = add(&mut g, "Devoted Retainer", A);
                attackers(&mut g, s, &[y]);
                fund(&mut g, "1");
                resolve(
                    &mut g,
                    Pick {
                        decline: !flag,
                        ..Default::default()
                    },
                );
                assert!(g.object(s).unwrap().attached_to.is_none());
                put(&mut g, s, usize::from(flag));
                if flag {
                    pop(&mut g);
                    assert_eq!(
                        g.object(s).unwrap().attached_to,
                        Some(AttachmentTarget::Object(y))
                    );
                }
            }
            2151 => {
                let x = add(&mut g, "Llanowar Elves", B);
                let y = bear(&mut g);
                let s = simple(&mut g, &c.def, &[x]);
                let q = pending(&mut g);
                sba(&mut g);
                sba(&mut g);
                assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&x));
                stack(&mut g, q, s, 1, Some(Target::Object(y)));
                pop(&mut g);
                assert_eq!(g.counter_count(y, P), 1);
            }
            2178 => {
                let x = permanent(&mut g, c);
                g.refresh_continuous_state().unwrap();
                g.mark_damage(x, 2);
                if flag {
                    g.phase_out(x);
                    g.refresh_continuous_state().unwrap();
                }
                ironsmith::turn::execute_cleanup_step(&mut g);
                assert_eq!(g.damage_on(x), if flag { 0 } else { 2 });
            }
            2189 | 2337 => {
                let s = permanent(&mut g, c);
                let p = if flag && c.id == 2337 { B } else { A };
                for i in 0..2 {
                    g.turn.active_player = p;
                    g.turn.priority_player = Some(p);
                    let x = g.create_object_from_definition(&d("Savannah Lions"), p, Zone::Hand);
                    g.player_mut(p)
                        .unwrap()
                        .mana_pool
                        .add(ironsmith::ManaSymbol::White, 1);
                    let a = menu(&g, p, x).remove(0);
                    act(&mut g, p, a, &mut First).unwrap();
                    let expected = i == 0 || c.id == 2337;
                    assert_eq!(g.stack.len(), 1 + usize::from(expected));
                    if expected {
                        assert_eq!(g.stack.last().unwrap().object_id, s);
                        pop(&mut g);
                    }
                    pop(&mut g);
                }
                assert_eq!(
                    g.player(A).unwrap().life,
                    if c.id == 2189 { 21 } else { 22 }
                );
            }
            2193 => {
                let ds = subject(
                    &json!({"route":"akoum-warrior-akoum-teeth","faces":["Akoum Warrior","Akoum Teeth"]}),
                );
                for f in &ds {
                    g.register_linked_face_definition(f);
                }
                let x = g.create_object_from_definition(&ds[0], A, GY);
                if flag {
                    permanent(&mut g, c);
                }
                fund(&mut g, "5r");
                let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
                let play = if actions.contains(&LegalAction::PlayLand { land_id: x }) {
                    LegalAction::PlayLand { land_id: x }
                } else {
                    LegalAction::PlayLandBackFace { land_id: x }
                };
                assert_eq!(actions.contains(&play), flag);
                assert!(menu(&g, A, x).is_empty());
                if flag {
                    act(&mut g, A, play, &mut First).unwrap();
                    assert!(
                        g.battlefield
                            .iter()
                            .any(|&x| g.current_name(x).as_deref() == Some("Akoum Teeth"))
                    );
                }
            }
            2257 => {
                for n in ["Opt", "Forest", "Divination", "Sol Ring"] {
                    give(&mut g, n, GY);
                }
                let x = permanent(&mut g, c);
                let b = add(&mut g, "Ornithopter", B);
                let y = add(&mut g, BEAR, B);
                begin(&mut g, x);
                block(&mut g, &[(b, x)]);
                let q = hit(&mut g, false);
                sba(&mut g);
                assert!(!g.battlefield.contains(&b));
                stack(&mut g, q, x, 1, None);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
            }
            2265 => {
                use ironsmith::{
                    TriggerEvent, check_triggers,
                    events::{DamageEvent, DamageTarget, EventCause},
                };
                let x = permanent(&mut g, c);
                let src = bear(&mut g);
                let observer = add(&mut g, "Ajani's Pridemate", A);
                let ev = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        src,
                        DamageTarget::Player(if flag { A } else { B }),
                        3,
                        true,
                        EventCause::combat_damage(src),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                q.entries.extend(check_triggers(&g, &ev));
                stack(&mut g, q, x, 1, None);
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, if flag { 26 } else { 23 });
                put(&mut g, observer, 1);
            }
            2270 => {
                let zombie = "Walking Corpse";
                let x = add(&mut g, zombie, B);
                let key = g.object(x).unwrap().stable_id;
                let z = give(&mut g, zombie, GY);
                let h = give(&mut g, zombie, Zone::Hand);
                entry(&mut g, c, None);
                pop(&mut g);
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                assert_eq!(g.object(z).unwrap().zone, GY);
                assert_eq!(g.object(h).unwrap().zone, Zone::Hand);
            }
            2354 => {
                let s = permanent(&mut g, c);
                let x = add(&mut g, "Wall of Wood", A);
                if flag {
                    g.tap(x);
                }
                step(&mut g, s, Step::End, None);
                pop(&mut g);
                assert!(g.is_tapped(x));
                assert_eq!(g.player(A).unwrap().life, if flag { 20 } else { 19 });
            }
            2386 => {
                let s = permanent(&mut g, c);
                let x = bear(&mut g);
                let y = add(&mut g, BEAR, B);
                let mut q = attackers_ready(&mut g, &[x]);
                q.entries.retain(|e| e.source == s);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut pick(y)).unwrap();
                while !g.stack.is_empty() {
                    pop(&mut g);
                }
                assert!(g.is_tapped(y));
                assert_eq!(g.turn.step, Some(Step::DeclareAttackers));
                let mut cs = g.combat.clone().unwrap();
                assert!(
                    ironsmith::combat_state::declare_blockers(&g, &mut cs, vec![(y, x)]).is_err()
                );
            }
            2390 => {
                let s = permanent(&mut g, c);
                let y = add(&mut g, "Forest", A);
                simple(&mut g, &d("Vengeant Earth"), &[y]);
                assert!(g.current_is_creature(y));
                put(&mut g, s, 0);
                simple(&mut g, &d(BEAR), &[]);
                put(&mut g, s, 1);
                pop(&mut g);
                assert_eq!(g.player(A).unwrap().life, 22);
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sources" => sources(c),
        "prevention" => prevention(c),
        "early" => early(c),
        "warp" => warp(c),
        "middle" => middle(c),
        "late" => late(c),
        _ => unreachable!(),
    }
}

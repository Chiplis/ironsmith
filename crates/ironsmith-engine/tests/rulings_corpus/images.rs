//! Copy exceptions, combat comparisons and spells copied on the stack.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState, DecisionMaker,
    EffectContext, EffectExecutor, LegalAction, ObjectKind, OptionalCostsPaid, StackEntry, Step,
    Subtype, Target, TriggerQueue,
    combat_state::declare_blockers,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::CopySpellEffect,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, queue_block_declaration_events, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1
            && c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        {
            return vec![Target::Object(self.0)];
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Don't copy")
            {
                return vec![o.index];
            }
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        if c.min <= 1 && c.candidates.iter().any(|o| o.legal && o.id == self.0) {
            return vec![self.0];
        }
        First.decide_objects(g, c)
    }
}
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}

fn resolve(g: &mut GameState, x: ObjectId) {
    resolve_stack_entry_with(g, &mut Pick(x, true))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(x).unwrap(),
        g.calculated_toughness(x).unwrap(),
    )
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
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
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn attackers(g: &mut GameState, xs: &[ObjectId]) {
    let mut cs = CombatState::default();
    for &x in xs {
        cs.attackers.push(AttackerInfo {
            creature: x,
            target: AttackTarget::Player(B),
        });
    }
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareBlockers);
    g.combat = Some(cs);
    refresh(g);
}
fn blocks(g: &mut GameState, pairs: &[(ObjectId, ObjectId)]) -> TriggerQueue {
    refresh(g);
    let mut cs = g.combat.take().unwrap();
    declare_blockers(g, &mut cs, pairs.to_vec()).unwrap();
    g.combat = Some(cs.clone());
    let mut q = TriggerQueue::new();
    queue_block_declaration_events(g, &cs, &mut q, pairs, None);
    q
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: &[ObjectId], modes: Option<Vec<usize>>) {
    let x = put(g, d, Zone::Stack);
    let mut e = StackEntry::new(x, A);
    e.chosen_modes = modes;
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if e.chosen_modes.is_some() {
        let r = requirements(
            g,
            d.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            e.chosen_modes.as_deref(),
        );
        e.target_assignments =
            build_target_assignments(&r, &e.targets, 0).expect("distinct mode slots");
    }
    g.push_to_stack(e);
    resolve(g, x);
}
fn saw(c: &Case) {
    let mut g = game();
    let mut victim = put(&mut g, &card("Hill Giant"), BF);
    let mut expected = (2, 2);
    match c.id {
        56423 => {
            g.tap(victim);
            g.add_counters(victim, PLUS, 2).unwrap();
            expected = (3, 3);
        }
        56425 => {
            spell(&mut g, &card("Sprout"), &[], None);
            victim = tokens(&g)[0];
            expected = (1, 1);
        }
        56426 => {
            victim = enter(&mut g, &card("Clone"), victim, true);
            assert_eq!(pt(&g, victim), (3, 3));
        }
        56427 => {
            let mut h = g.clone();
            let tough = put(&mut h, &card("Darksteel Myr"), BF);
            spell(&mut h, &c.def, &[tough], None);
            assert!(h.battlefield.contains(&tough));
            assert!(tokens(&h).is_empty());
            put(&mut g, &card("Rest in Peace"), BF);
            refresh(&mut g);
        }
        56428 => {
            creature(&mut g, "Third", 2, 2);
            victim = put(&mut g, &card("Scion of the Wild"), BF);
            assert_eq!(pt(&g, victim), (3, 3));
        }
        _ => unreachable!(),
    }
    let key = g.object(victim).unwrap().stable_id;
    spell(&mut g, &c.def, &[victim], None);
    if c.id == 56427 {
        assert_eq!(
            g.object(g.find_object_by_stable_id(key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        );
        assert!(tokens(&g).is_empty());
    } else {
        assert!(!g.battlefield.contains(&victim));
        if c.id == 56428 {
            creature(&mut g, "Later", 2, 2);
            refresh(&mut g);
        }
        let copies: Vec<_> = tokens(&g).into_iter().filter(|&x| x != victim).collect();
        assert_eq!(copies.len(), 2);
        for x in copies {
            assert_eq!(pt(&g, x), expected);
            assert!(!g.is_tapped(x));
            assert_eq!(g.counter_count(x, PLUS), 0);
            if c.id == 56425 {
                assert!(g.current_has_subtype(x, Subtype::Saproling))
            } else {
                assert_eq!(
                    g.current_name(x).as_deref(),
                    Some(if c.id == 56428 {
                        "Scion of the Wild"
                    } else {
                        "Hill Giant"
                    })
                );
            }
        }
    }
}
fn artistry(c: &Case) {
    let mut g = game();
    let a = put(
        &mut g,
        &card(if c.id == 55631 {
            "Noxious Gearhulk"
        } else {
            "Ornithopter"
        }),
        BF,
    );
    let y = put(
        &mut g,
        &card(if c.id == 55636 {
            "Glaze Fiend"
        } else {
            "Hill Giant"
        }),
        BF,
    );
    let z = match c.id {
        55635 => enter(&mut g, &card("Clone"), y, true),
        55637 => a,
        _ => y,
    };
    let _ = pending(&mut g);
    spell(&mut g, &c.def, &[a, z], Some(vec![0, 1]));
    assert!(g.stack.is_empty());
    let [t, u]: [ObjectId; 2] = tokens(&g).try_into().unwrap();
    for (tok, donor) in [(t, a), (u, z)] {
        assert_eq!(g.current_name(tok), g.current_name(donor));
        assert!(g.current_has_card_type(tok, CardType::Artifact));
        assert!(g.current_is_creature(tok));
        assert_eq!(pt(&g, tok), pt(&g, donor));
    }
    match c.id {
        55631 => {
            let mut q = pending(&mut g);
            q.entries.retain(|e| e.source == t);
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(u, true)).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(u)]);
            resolve(&mut g, u);
            assert!(!g.battlefield.contains(&u));
        }
        55635 => assert_eq!(g.current_name(u).as_deref(), Some("Hill Giant")),
        55636 => {
            let q = pending(&mut g);
            assert_eq!(q.entries.iter().filter(|e| e.source == z).count(), 2);
            let unexpected = q
                .entries
                .iter()
                .filter(|e| e.source == u)
                .map(|e| {
                    e.triggering_event
                        .downcast::<ironsmith::events::ZoneChangeEvent>()
                        .map(|event| (event.objects.clone(), event.result_objects.clone()))
                })
                .collect::<Vec<_>>();
            assert!(
                unexpected.is_empty(),
                "second token {u:?} triggered for {unexpected:?}, first token was {t:?}"
            );
        }
        55637 => assert_ne!(t, u),
        55638 => {
            assert!(!g.current_has_card_type(y, CardType::Artifact));
            let v = enter(&mut g, &card("Clone"), u, true);
            assert!(g.current_has_card_type(v, CardType::Artifact));
            assert_eq!(g.current_name(v), g.current_name(y));
        }
        _ => unreachable!(),
    }
}
fn stealer(c: &Case) {
    for blocking in [false, true] {
        if blocking && c.id != 58189 {
            continue;
        }
        let mut g = game();
        let x = g.create_object_from_definition(&c.def, if blocking { B } else { A }, BF);
        let other = if c.id == 58189 {
            "Devoted Retainer"
        } else if c.id == 58188 {
            "Llanowar Elves"
        } else {
            "Hill Giant"
        };
        let y = g.create_object_from_definition(&card(other), if blocking { A } else { B }, BF);
        let mut pairs = if blocking { vec![(x, y)] } else { vec![(y, x)] };
        if c.id == 58192 {
            let z = g.create_object_from_definition(&card("Runeclaw Bear"), B, BF);
            pairs.push((z, x));
        }
        if c.id == 58188 {
            spell(&mut g, &card("Vengeant Earth"), &[x], None);
            assert_eq!(pt(&g, x), (4, 4));
            g.mark_damage(x, 2);
        }
        attackers(&mut g, &[if blocking { y } else { x }]);
        let mut q = blocks(&mut g, &pairs);
        assert_eq!(
            q.entries.iter().filter(|e| e.source == x).count(),
            pairs.len()
        );
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        match c.id {
            58188 => {
                let key = g.object(x).unwrap().stable_id;
                resolve(&mut g, x);
                assert_eq!(pt(&g, x), (1, 1));
                assert_eq!(g.damage_on(x), 2);
                apply_state_based_actions_with(&mut g, &mut First).unwrap();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Graveyard
                );
            }
            58189 => {
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, y);
                resolve(&mut g, y);
                assert_eq!(pt(&g, y), (2, 2));
                assert_eq!(pt(&g, x), if blocking { (1, 1) } else { (2, 2) });
            }
            58190 => {
                resolve(&mut g, x);
                assert_eq!(pt(&g, x), (3, 3));
                spell(&mut g, &card("Giant Growth"), &[y], None);
                assert_eq!(pt(&g, y), (6, 6));
                assert_eq!(pt(&g, x), (3, 3));
            }
            58191 => {
                spell(&mut g, &card("Giant Growth"), &[y], None);
                resolve(&mut g, x);
                assert_eq!(pt(&g, x), (6, 6));
            }
            58192 => {
                resolve(&mut g, x);
                let p = pt(&g, x);
                resolve(&mut g, x);
                let mut sizes = [p, pt(&g, x)];
                sizes.sort();
                assert_eq!(sizes, [(2, 2), (3, 3)]);
            }
            _ => unreachable!(),
        }
    }
}
fn duplicate(g: &mut GameState, s: ObjectId) -> ObjectId {
    let mut ctx = EffectContext::new_default(g.new_object_id(), A);
    CopySpellEffect::single(ChooseSpec::SpecificObject(s))
        .execute(g, &mut ctx)
        .unwrap();
    assert_eq!(g.stack.len(), 2);
    let id = g.stack[1].object_id;
    assert_ne!(id, s);
    assert_eq!(g.object(id).unwrap().kind, ObjectKind::SpellCopy);
    id
}
fn disappear(c: &Case) {
    let mut g = game();
    let s = put(&mut g, &card("Divination"), Zone::Stack);
    g.push_to_stack(StackEntry::new(s, A));
    let id = duplicate(&mut g, s);
    let key = g.object(id).unwrap().stable_id;
    spell(&mut g, &c.def, &[id], (c.id == 8901).then_some(vec![0]));
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, s);
    let z = if c.id == 12527 {
        Zone::Library
    } else {
        Zone::Hand
    };
    let after = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(after).unwrap().zone, z);
    apply_state_based_actions_with(&mut g, &mut First).unwrap();
    assert!(g.find_object_by_stable_id(key).is_none());
    assert_eq!(g.stack[0].object_id, s);
}
fn actual(g: &mut GameState, d: &CardDefinition, t: ObjectId, cost: &str, alt: bool) {
    let s = put(g, d, Zone::Hand);
    fund(g, cost);
    let action=compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..}if *spell_id==s&&matches!(casting_method,CastingMethod::Alternative(_))==alt)).unwrap();
    act(g, A, action, &mut Pick(t, true)).unwrap();
}
fn original(c: &Case) {
    let mut g = game();
    let x = creature(&mut g, "Target", 2, 2);
    let helper = creature(&mut g, "Helper", 1, 1);
    if c.id == 64501 {
        g.tap(x);
    }
    g.create_object_from_definition(&card("Forest"), B, Zone::Library);
    actual(
        &mut g,
        &c.def,
        x,
        match c.id {
            4987 => "1b",
            42120 => "g",
            64501 => "w",
            _ => unreachable!(),
        },
        c.id == 4987,
    );
    let s = g.stack[0].object_id;
    assert_eq!(g.stack[0].targets, vec![Target::Object(x)]);
    duplicate(&mut g, s);
    resolve(&mut g, x);
    match c.id {
        4987 => {
            assert_eq!(g.player(B).unwrap().hand.len(), 1);
            assert!(!g.battlefield.contains(&x));
        }
        42120 => {
            assert_eq!(pt(&g, x), (4, 4));
            resolve(&mut g, x);
            assert_eq!(pt(&g, x), (8, 8));
        }
        64501 => {
            assert!(g.is_tapped(helper));
            assert_eq!(g.counter_count(helper, PLUS), 1);
            assert!(!g.battlefield.contains(&x));
        }
        _ => unreachable!(),
    }
}
fn caster(c: &Case, paid: Option<bool>) {
    let mut g = game();
    let x = creature(&mut g, "Target", 12, 12);
    let d = card(if paid.is_some() {
        "Burst Lightning"
    } else {
        "Sprout"
    });
    let mut source = None;
    if matches!(c.id, 18790 | 18793) {
        let a = put(&mut g, &c.def, BF);
        assert!(g.attach_object_to_target(a, AttachmentTarget::Object(x)));
        refresh(&mut g);
        source = Some(x);
    }
    if c.id == 50994 {
        let a = put(&mut g, &c.def, BF);
        g.add_counters(a, CounterType::Quest, 2).unwrap();
        refresh(&mut g);
        actual(&mut g, &d, x, "g", false);
        assert_eq!(g.stack.len(), 2);
        resolve(&mut g, x);
    } else {
        let s = put(&mut g, &d, Zone::Stack);
        let mut orig = StackEntry::new(s, A);
        if let Some(kick) = paid {
            let mut receipt = OptionalCostsPaid::from_costs(&d.optional_costs);
            if kick {
                receipt.pay_times(0, 1);
            }
            g.object_mut(s).unwrap().optional_costs_paid = receipt.clone();
            orig = orig.with_optional_costs_paid(receipt);
            orig.targets = vec![Target::Object(x)];
        }
        g.push_to_stack(orig);
        match c.id {
            18790 | 18793 | 34706 | 38255 => {
                let src = source.unwrap_or_else(|| put(&mut g, &c.def, BF));
                let mut e = ability(&g, src, false, usize::from(c.id == 38255));
                if c.id == 38255 {
                    e = e.with_x(1);
                }
                e.targets = vec![Target::Object(s)];
                g.push_to_stack(e);
                resolve(&mut g, x);
            }
            18816 | 40030 => {
                actual(
                    &mut g,
                    &c.def,
                    s,
                    if c.id == 18816 { "1rr" } else { "1uu" },
                    false,
                );
                resolve(&mut g, s);
                let mut q = pending(&mut g);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(s, true)).unwrap();
                resolve(&mut g, x);
            }
            52835 => {
                let y = put(&mut g, &c.def, Zone::Stack);
                g.object_mut(y).unwrap().apply_definition_face(&c.faces[1]);
                let mut e =
                    StackEntry::new(y, A).with_casting_method(CastingMethod::SplitOtherHalf);
                e.targets = vec![Target::Object(s)];
                g.push_to_stack(e);
                resolve(&mut g, x);
            }
            _ => spell(&mut g, &c.def, &[s], (c.id == 53609).then_some(vec![0])),
        }
    }
    assert_eq!(g.stack.len(), 2);
    let copy = &g.stack[1];
    assert_eq!(
        g.object(copy.object_id).unwrap().kind,
        ObjectKind::SpellCopy
    );
    if let Some(kick) = paid {
        assert_eq!(copy.optional_costs_paid.times_paid(0), u32::from(kick));
        assert_eq!(copy.targets, vec![Target::Object(x)]);
        resolve(&mut g, x);
        assert_eq!(g.damage_on(x), if kick { 4 } else { 2 });
    } else {
        assert!(copy.targets.is_empty());
        resolve(&mut g, x);
        assert_eq!(tokens(&g).len(), 1);
        assert!(g.current_has_subtype(tokens(&g)[0], Subtype::Saproling));
    }
    assert_eq!(g.stack.len(), 1);
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "artistry" => artistry(c),
        "saw" => saw(c),
        "stealer" => stealer(c),
        "receipt" => {
            for k in [false, true] {
                caster(c, Some(k));
            }
        }
        "untargeted" => caster(c, None),
        "original" => original(c),
        "disappear" => disappear(c),
        _ => unreachable!(),
    }
}

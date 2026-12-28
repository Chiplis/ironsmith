//! Start at resolution and check the complete effect before priority returns.
//! The lower stack object must never resolve during these choices.
use super::*;
use CounterType::PlusOnePlusOne as Plus;
use Zone::Battlefield as BF;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    ChooseSpec, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Subtype, Target, TriggerQueue,
    decisions::context::{
        BooleanContext, OrderContext, PriorityContext, SelectObjectsContext, SelectOptionsContext,
    },
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    object::AttachmentTarget,
    triggers::Trigger,
};

#[derive(Default)]
struct Choices {
    no: bool,
    all: bool,
    prefer: Vec<ObjectId>,
    option: Option<&'static str>,
    chosen: bool,
}
impl DecisionMaker for Choices {
    fn decide_priority(&mut self, _: &GameState, _: &PriorityContext) -> LegalAction {
        panic!("priority offered during resolution")
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        c.items.iter().map(|x| x.0).collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v: Vec<_> = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect();
        v.sort_by_key(|x| {
            self.prefer
                .iter()
                .position(|t| t == x)
                .unwrap_or(usize::MAX)
        });
        if self.prefer.iter().any(|x| v.contains(x)) {
            self.chosen = true;
        }
        let limit = if self.no {
            c.min
        } else if self.all {
            c.max.unwrap_or(v.len())
        } else {
            c.min.max(1)
        };
        v.truncate(limit);
        v
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(s) = self.option {
            if let Some(x) = c
                .options
                .iter()
                .find(|x| x.legal && x.description.eq_ignore_ascii_case(s))
            {
                self.chosen = true;
                return vec![x.index];
            }
        }
        c.options
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.index)
            .take(if self.no { c.min } else { c.min.max(1) })
            .collect()
    }
}
fn ability(g: &GameState, id: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(id)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(x) if trigger => Some((i, x.effects)),
            AbilityKind::Activated(x) if !trigger => Some((i, x.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    StackEntry::ability(id, A, p).with_ability_index(i)
}
fn finish(g: &mut GameState, dm: &mut Choices) {
    let entry = g.stack.pop().expect("resolving instruction");
    let marker = StackEntry::ability(g.new_object_id(), B, vec![Effect::gain_life(1)]);
    g.push_to_stack(marker);
    let below = g.stack[0].target_id();
    g.push_to_stack(entry);
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack.pop().unwrap().target_id(), below);
    assert!(
        g.stack.is_empty(),
        "an instruction or triggered ability escaped the resolution"
    );
}
fn run_entry(g: &mut GameState, e: StackEntry, dm: &mut Choices) {
    g.push_to_stack(e);
    finish(g, dm);
}
fn play(g: &mut GameState, e: StackEntry) {
    run_entry(g, e, &mut Choices::default());
}
fn put(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn cast(g: &mut GameState, c: &Case) -> StackEntry {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    StackEntry::new(s, A)
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build()
}
fn named(route: &str, name: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
fn count(g: &GameState, p: PlayerId, z: Zone) -> usize {
    let pl = g.player(p).unwrap();
    match z {
        Zone::Hand => pl.hand.len(),
        Zone::Graveyard => pl.graveyard.len(),
        Zone::Library => pl.library.len(),
        _ => unreachable!(),
    }
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&body(), p, z);
    }
}
fn pending(g: &mut GameState, id: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.iter().filter(|e| e.source == id).count()
}
fn bounce(c: &Case) {
    for late in [false, true] {
        let mut g = game();
        let s = put(&mut g, c);
        let n = match c.id {
            19092 => 3,
            63077 => 2,
            _ => 1,
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Protected")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::shroud()))
            .build();
        let other = g.create_object_from_definition(&d, B, BF);
        if matches!(c.id, 1957 | 34230) {
            // Two legal choices force an explicit decision even when the engine auto-selects singletons.
            g.create_object_from_definition(&d, A, BF);
        }
        let e = ability(&g, s, true, 0);
        g.push_to_stack(e);
        let mut v = vec![];
        for _ in 0..n {
            v.push(g.create_object_from_definition(&d, A, BF));
        }
        if late {
            let old = v.pop().unwrap();
            g.move_object_by_effect(old, Zone::Exile).unwrap();
            v.push(g.create_object_from_definition(&d, A, BF));
        }
        let mut dm = Choices {
            prefer: v.clone(),
            ..Default::default()
        };
        finish(&mut g, &mut dm);
        assert!(dm.chosen);
        assert!(g.battlefield.contains(&s) && g.battlefield.contains(&other));
        assert_eq!(
            count(
                &g,
                A,
                if c.id == 45923 {
                    Zone::Library
                } else {
                    Zone::Hand
                }
            ),
            n
        );
        for x in v {
            assert!(!g.battlefield.contains(&x));
        }
    }
}
fn draw(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Draw observer")
        .card_types(vec![Enchantment])
        .with_trigger(Trigger::you_draw_card(), vec![Effect::gain_life(1)])
        .build();
    let watch = g.create_object_from_definition(&d, A, BF);
    let (draw, discard, top): (usize, usize, usize) = match c.id {
        1996 => (1, 0, 1),
        8200 | 34834 | 54398 => (3, 0, 2),
        12649 => (2, 0, 1),
        5681 | 40371 | 4683 => (2, 3, 0),
        10532 => (3, 2, 0),
        16735 => (2, 1, 0),
        29861 | 55942 => (1, 1, 0),
        66311 => (3, 1, 0),
        10145 => (1, 0, 0),
        30301 => (4, 3, 0),
        _ => (2, 2, 0),
    };
    if c.id == 10532 {
        fill(&mut g, A, Zone::Graveyard, 7);
    }
    let start = if matches!(c.id, 4683 | 57423) { 0 } else { 3 };
    fill(&mut g, A, Zone::Hand, start);
    let mut d = body();
    if matches!(c.id, 4683 | 57423) {
        d.card.card_types = vec![Land];
    }
    for _ in 0..5 {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
    let spell = matches!(
        c.id,
        8200 | 16735 | 22521 | 25058 | 30301 | 34682 | 66311 | 57423
    );
    let e = if c.id == 4683 || c.id == 57423 {
        put(&mut g, c);
        if c.id == 4683 {
            let id = g.create_object_from_definition(
                &named("bazaar-trademage", "Bazaar Trademage"),
                A,
                BF,
            );
            ability(&g, id, true, 0)
        } else {
            let s = g.create_object_from_definition(
                &named("faithless-looting", "Faithless Looting"),
                A,
                Zone::Stack,
            );
            StackEntry::new(s, A)
        }
    } else if spell {
        let mut e = cast(&mut g, c);
        if c.id == 34682 {
            e = e.with_chosen_modes(Some(vec![2]));
        }
        e
    } else {
        let s = put(&mut g, c);
        match c.id {
            29861 => {
                let x = creature(&mut g, "Reader", 2, 2);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                ability(&g, x, false, 0)
            }
            10529 => ability(&g, s, false, 0).with_targets(vec![Target::Player(A)]),
            10145 | 34834 => ability(&g, s, false, 1),
            12649 => {
                let e = ability(&g, s, false, 0);
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                e
            }
            1996 | 40371 => ability(&g, s, false, 0),
            _ => ability(&g, s, true, 0),
        }
    };
    let prior = count(&g, A, Zone::Graveyard);
    play(&mut g, e);
    let out = discard.min(start + draw);
    assert_eq!(count(&g, A, Zone::Hand), start + draw - out - top);
    assert_eq!(count(&g, A, Zone::Library), 5 - draw + top);
    assert_eq!(
        count(&g, A, Zone::Graveyard),
        prior + out + usize::from(spell)
    );
    assert_eq!(
        g.player(A).unwrap().life,
        match c.id {
            10145 => 16,
            30301 => 24,
            _ => 20,
        }
    );
    assert_eq!(
        pending(&mut g, watch),
        draw,
        "draw triggers wait for the complete effect"
    );
}
fn equipped(c: &Case) {
    let price = match c.id {
        18378 => "2b",
        19119 | 20149 => "2",
        26666 => "3u",
        72034 => "4w",
        _ => "",
    };
    for decline in [false, true] {
        let mut g = game();
        let s = put(&mut g, c);
        let old = creature(&mut g, "Existing", 2, 2);
        let gear = if c.id == 44407 {
            let d = CardDefinitionBuilder::new(CardId::new(), "Gear")
                .card_types(vec![Artifact])
                .subtypes(vec![Subtype::Equipment])
                .build();
            g.create_object_from_definition(&d, A, BF)
        } else {
            s
        };
        let e = ability(&g, s, c.id != 44407, 0);
        g.push_to_stack(e);
        super::myriad::fund(&mut g, price);
        let before = g.battlefield.len();
        let mut dm = Choices {
            no: decline,
            prefer: vec![gear],
            ..Default::default()
        };
        finish(&mut g, &mut dm);
        let made = !decline || price.is_empty();
        let attached = made && !(decline && matches!(c.id, 44407 | 13304));
        assert_eq!(
            g.battlefield.len(),
            before + usize::from(made) + usize::from(c.id == 23508)
        );
        let host = g.object(gear).unwrap().attached_to;
        assert_eq!(host.is_some(), attached);
        if let Some(AttachmentTarget::Object(t)) = host {
            assert_ne!(t, old);
            assert_ne!(s, t);
            assert!(g.current_card_types(t).unwrap().contains(&Creature));
            assert!(g.battlefield.contains(&t));
        }
    }
}
fn typed(sub: Subtype) -> CardDefinition {
    let mut d = body();
    d.card.subtypes = vec![sub];
    d
}
fn tribe(c: &Case) {
    for (word, sub) in [("Elf", Subtype::Elf), ("Goblin", Subtype::Goblin)] {
        let mut g = game();
        let mut dm = Choices {
            option: Some(word),
            ..Default::default()
        };
        let trigger = matches!(c.id, 49505 | 57518);
        let e = if trigger {
            let s = put(&mut g, c);
            ability(&g, s, true, 0)
        } else {
            cast(&mut g, c)
        };
        g.push_to_stack(e);
        let zone = if c.id == 7272 { Zone::Graveyard } else { BF };
        let p = if c.id == 49278 { B } else { A };
        let xs = [Subtype::Elf, Subtype::Elf, Subtype::Goblin]
            .map(|k| g.create_object_from_definition(&typed(k), p, zone));
        fill(&mut g, A, Zone::Library, 5);
        finish(&mut g, &mut dm);
        assert!(dm.chosen);
        let n = if sub == Subtype::Elf { 2 } else { 1 };
        if matches!(c.id, 29916 | 49505) {
            assert_eq!(count(&g, A, Zone::Hand), n);
            continue;
        }
        if c.id == 7272 {
            assert_eq!(g.battlefield.len(), n);
            assert_eq!(count(&g, A, Zone::Graveyard), 4 - n);
            continue;
        }
        if matches!(c.id, 41882 | 36833 | 68760) {
            let s = *g.battlefield.last().unwrap();
            if c.id != 36833 {
                assert!(g.current_has_subtype(s, sub));
            }
            if c.id == 68760 {
                continue;
            }
            let _ = pending(&mut g, s);
            for kind in [Subtype::Goblin, Subtype::Elf] {
                let x = g.create_object_from_definition(&typed(kind), A, Zone::Hand);
                let y = g
                    .move_object_with_etb_processing(x, BF)
                    .unwrap()
                    .original
                    .into_result()
                    .unwrap()
                    .new_id;
                if c.id == 41882 {
                    assert_eq!(g.counter_count(y, Plus), u32::from(kind == sub));
                } else {
                    assert_eq!(pending(&mut g, s), usize::from(kind == sub));
                }
            }
            continue;
        }
        for t in xs {
            let chosen = g.current_has_subtype(t, sub);
            if c.id == 57518 {
                let b = creature(&mut g, "Source", 1, 1);
                let kill =
                    StackEntry::ability(b, A, vec![Effect::destroy(ChooseSpec::SpecificObject(t))]);
                play(&mut g, kill);
                assert_eq!(g.battlefield.contains(&t), chosen);
                continue;
            }
            let bonus = match c.id {
                14080 if !chosen => -3,
                14080 => 0,
                _ if !chosen => 0,
                11388 | 2077 | 46191 => 2,
                49278 => -1,
                _ => 1,
            };
            assert_eq!(g.current_power(t), Some(3 + bonus));
        }
    }
}
fn grave(c: &Case) {
    for changed in [false, true] {
        let mut g = game();
        let mut dm = Choices {
            all: true,
            ..Default::default()
        };
        let trigger = matches!(c.id, 41137 | 41200 | 60996);
        let s = g.create_object_from_definition(&c.def, A, if trigger { BF } else { Zone::Stack });
        let mut e = if trigger {
            ability(&g, s, true, 0)
        } else {
            StackEntry::new(s, A)
        };
        let mut d = body();
        d.card.subtypes = vec![match c.id {
            16307 => Subtype::Angel,
            23104 => Subtype::Dragon,
            53593 => Subtype::Elf,
            _ => Subtype::Human,
        }];
        if c.id == 60996 {
            d.card.card_types = vec![Land];
        }
        let mut a = body();
        a.card.card_types = vec![Artifact];
        let opponent = c.id == 12446;
        let target = g.create_object_from_definition(
            &d,
            if opponent { B } else { A },
            if opponent { BF } else { Zone::Graveyard },
        );
        let key = g.object(target).unwrap().stable_id;
        let mut item = None;
        if matches!(c.id, 41137 | 41200) {
            let v = g.create_object_from_definition(
                &a,
                if c.id == 41137 { B } else { A },
                if c.id == 41137 { BF } else { Zone::Graveyard },
            );
            item = Some(g.object(v).unwrap().stable_id);
            e = e.with_targets(vec![Target::Object(v)]);
        } else if matches!(c.id, 16307 | 23104 | 53593 | 42442 | 12446) {
            e = e.with_targets(vec![Target::Object(target)]);
        }
        g.push_to_stack(e);
        if changed {
            g.move_object_by_effect(target, Zone::Exile).unwrap();
        }
        dm.prefer.push(target);
        finish(&mut g, &mut dm);
        let now = g.find_object_by_stable_id(key).unwrap();
        if let Some(k) = item {
            let result = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.object(result).unwrap().zone,
                match (changed, c.id) {
                    (false, 41137) => Zone::Exile,
                    (false, _) => Zone::Hand,
                    (true, 41137) => BF,
                    _ => Zone::Graveyard,
                }
            );
            assert!(g.exile.contains(&now));
            continue;
        }
        if changed {
            assert!(g.exile.contains(&now));
            continue;
        }
        assert!(g.battlefield.contains(&now));
        assert_eq!(g.current_controller(now).unwrap(), A);
        match c.id {
            16307 | 23104 => assert_eq!(g.counter_count(now, Plus), 2),
            42442 => assert_eq!(g.counter_count(now, Plus), 1),
            60996 => assert!(g.is_tapped(now)),
            53593 => assert_eq!(g.battlefield.len(), 3),
            12446 => assert_ne!(target, now),
            _ => unreachable!(),
        }
    }
}
fn choose_grave(c: &Case) {
    let mut g = game();
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    if c.id == 52478 {
        g.object_mut(s).unwrap().x_value = Some(2);
        e = e.with_x(2);
    }
    if c.id == 10273 {
        g.object_mut(s)
            .unwrap()
            .mana_spent_to_cast
            .add(ManaSymbol::Black, 3);
    }
    g.push_to_stack(e);
    let d = body();
    let removed = g.create_object_from_definition(&d, A, Zone::Graveyard);
    g.move_object_by_effect(removed, Zone::Exile).unwrap();
    let mut picks = vec![];
    for (i, sub) in [
        Subtype::Pirate,
        Subtype::Vampire,
        Subtype::Dinosaur,
        Subtype::Merfolk,
    ]
    .into_iter()
    .enumerate()
    {
        let mut d = CardDefinitionBuilder::new(CardId::new(), format!("Witness {i}"))
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .mana_cost(ManaCost::from_generic((i + 1) as u32))
            .subtypes(vec![sub])
            .build();
        if c.id == 53738 {
            d.card.card_types = vec![[Creature, Artifact, Land, Enchantment][i]];
        }
        if c.id == 10273 && i > 0 {
            d.card.card_types = vec![Land];
        }
        let x = g.create_object_from_definition(
            &d,
            A,
            if c.id == 10273 {
                Zone::Library
            } else {
                Zone::Graveyard
            },
        );
        picks.push(x);
    }
    let mut dm = Choices {
        prefer: picks,
        all: matches!(c.id, 19542 | 53738),
        ..Default::default()
    };
    finish(&mut g, &mut dm);
    let (board, hand, grave) = match c.id {
        7122 => (1, 1, 3),
        10273 => (1, 0, 4),
        19542 => (4, 0, 1),
        28782 => (0, 4, 1),
        29083 => (3, 0, 2),
        52478 => (0, 2, 2),
        53738 => (4, 0, 0),
        _ => unreachable!(),
    };
    assert_eq!(
        (
            g.battlefield.len(),
            count(&g, A, Zone::Hand),
            count(&g, A, Zone::Graveyard)
        ),
        (board, hand, grave)
    );
    if c.id == 10273 {
        assert_eq!(g.counter_count(g.battlefield[0], Plus), 1);
    }
    if c.id == 53738 {
        assert_eq!(g.player(A).unwrap().life, 8);
    }
}
fn optional(c: &Case) {
    for yes in [false, true] {
        let mut g = game();
        let mut q = TriggerQueue::new();
        let s = if c.id == 75069 {
            let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let s = g.move_object_by_effect(hand, BF).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            s
        } else {
            put(&mut g, c)
        };
        if c.id == 3613 {
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(ironsmith::Step::DeclareAttackers);
            g.mark_combat_phase_started();
            g.remove_summoning_sickness(s);
            let mut combat = ironsmith::CombatState::default();
            ironsmith::game_loop::apply_attacker_declarations_with_dm(
                &mut g,
                &mut combat,
                &mut q,
                &[ironsmith::AttackerDeclaration {
                    creature: s,
                    target: ironsmith::AttackTarget::Player(B),
                }],
                &mut Choices::default(),
            )
            .unwrap();
            g.combat = Some(combat);
        }
        let mut d = body();
        if c.id == 34446 {
            d.card.card_types = vec![Artifact];
        }
        fill(&mut g, A, Zone::Library, 6);
        let mut e = ability(&g, s, !matches!(c.id, 73915 | 62816), 0);
        if c.id == 25459 {
            e = e.with_targets(vec![Target::Player(B)]);
            super::myriad::fund(&mut g, "2");
        }
        if matches!(c.id, 3613 | 75069) {
            assert_eq!(q.entries.len(), 1);
            ironsmith::game_loop::put_triggers_on_stack_with_dm(
                &mut g,
                &mut q,
                &mut Choices::default(),
            )
            .unwrap();
        } else {
            g.push_to_stack(e);
        }
        let v = g.create_object_from_definition(&d, A, BF);
        let power = g.current_power(s);
        let mut dm = Choices {
            prefer: vec![v],
            no: !yes,
            ..Default::default()
        };
        finish(&mut g, &mut dm);
        let chose = usize::from(yes);
        match c.id {
            3613 => {
                assert_eq!(g.player(A).unwrap().life, if yes { 18 } else { 20 });
                assert_eq!(
                    g.current_has_static_ability_id(
                        s,
                        ironsmith::static_abilities::StaticAbilityId::Flying
                    ),
                    yes
                );
            }
            8332 | 17183 => {
                assert_eq!(g.battlefield.contains(&v), !yes);
                assert_eq!(
                    g.current_power(s),
                    Some(power.unwrap() + if yes { 2 } else { 0 })
                );
            }
            25459 => assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 20 }),
            28755 => {
                assert_eq!(g.battlefield.contains(&v), !yes);
                assert_eq!(count(&g, A, Zone::Hand), chose * 3);
                assert_eq!(g.player(A).unwrap().life, if yes { 16 } else { 20 });
            }
            34446 => {
                assert_eq!(g.battlefield.contains(&v), !yes);
                assert_eq!(g.counter_count(s, Plus), 2 * chose as u32);
                assert_eq!(g.player(B).unwrap().life, if yes { 18 } else { 20 });
            }
            62816 => {
                assert_eq!(g.battlefield.len(), 2);
                assert!(!g.battlefield.contains(&v));
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&x| g.current_has_subtype(x, Subtype::Homunculus))
                );
            }
            72846 => {
                assert_eq!(g.player(B).unwrap().life, if yes { 16 } else { 20 });
                assert_eq!(g.battlefield.contains(&s), !yes);
            }
            73915 => {
                assert_eq!(g.battlefield.contains(&v), !yes);
                assert_eq!(count(&g, A, Zone::Hand), chose);
                assert_eq!(g.player(A).unwrap().life, if yes { 21 } else { 20 });
            }
            75069 => {
                assert_eq!(g.damage_on(v), 2 * chose as u32);
                assert_eq!(count(&g, A, Zone::Hand), chose);
            }
            _ => unreachable!(),
        }
    }
}
fn sweep(c: &Case) {
    for with_extra in [false, true] {
        let mut g = game();
        let triggered = matches!(c.id, 18649 | 49691 | 9697);
        let s =
            g.create_object_from_definition(&c.def, A, if triggered { BF } else { Zone::Stack });
        let a = creature(&mut g, "A", 1, 2);
        let b = creature(&mut g, "B", 1, 3);
        let mut d = body();
        d.card.power_toughness = Some(PowerToughness::fixed(5, 5));
        let x = g.create_object_from_definition(&d, B, BF);
        let mut e = if triggered {
            ability(&g, s, true, 0)
        } else {
            StackEntry::new(s, A)
        };
        if matches!(c.id, 9697 | 75183) {
            let mut ts = vec![Target::Object(a), Target::Object(x)];
            if c.id == 75183 {
                ts.push(Target::Object(b));
            }
            e = e.with_targets(ts);
        }
        g.push_to_stack(e);
        if c.id == 58283 {
            fill(&mut g, A, Zone::Library, 2);
            fill(&mut g, B, Zone::Library, 2);
        }
        let late = if with_extra {
            Some(creature(&mut g, "Late", 4, 5))
        } else {
            None
        };
        for t in [a, b, x] {
            g.tap(t);
        }
        let before = g.battlefield.len();
        let mut dm = Choices {
            prefer: vec![b],
            ..Default::default()
        };
        finish(&mut g, &mut dm);
        match c.id {
            18649 | 49691 => {
                assert!(g.battlefield.contains(&a) && !g.battlefield.contains(&b));
                assert!(g.battlefield.contains(&x));
            }
            9697 | 75183 => {
                assert_eq!(g.battlefield.len(), before - 1);
                if let Some(t) = late {
                    assert!(g.battlefield.contains(&t));
                }
            }
            10440 => {
                assert_eq!(g.battlefield.len(), before - 1);
                assert!(g.battlefield.contains(&x));
                assert_ne!(g.battlefield.contains(&a), g.battlefield.contains(&b));
            }
            38027 | 67302 => {
                assert_eq!(g.battlefield.len(), 1);
                if c.id == 67302 {
                    let winner = g.battlefield[0];
                    assert!(!g.is_tapped(winner));
                    assert_eq!(g.current_controller(winner).unwrap(), A);
                }
            }
            58283 => {
                assert!(g.battlefield.is_empty());
                assert_eq!(count(&g, A, Zone::Hand), usize::from(with_extra));
                assert_eq!(count(&g, B, Zone::Hand), 1);
            }
            68647 => {
                assert!(g.battlefield.is_empty());
                assert_eq!(count(&g, A, Zone::Hand), 1);
                assert_eq!(count(&g, B, Zone::Hand), 0);
            }
            _ => unreachable!(),
        }
    }
}
fn exile(c: &Case) {
    for removed in [false, true] {
        let mut g = game();
        let trigger = c.id == 59350;
        let s = g.create_object_from_definition(&c.def, A, if trigger { BF } else { Zone::Stack });
        let e = if trigger {
            ability(&g, s, true, 0)
        } else {
            StackEntry::new(s, A)
        };
        g.push_to_stack(e.with_targets(vec![Target::Player(B)]));
        let mut d = body();
        d.card.card_types = vec![Land];
        g.create_object_from_definition(&d, B, Zone::Hand);
        d.card.card_types = vec![Instant];
        let x = g.create_object_from_definition(&d, B, Zone::Hand);
        if removed {
            g.move_object_by_effect(x, Zone::Library).unwrap();
        }
        finish(
            &mut g,
            &mut Choices {
                prefer: vec![x],
                ..Default::default()
            },
        );
        assert_eq!(g.exile.len(), usize::from(!removed));
        assert_eq!(count(&g, B, Zone::Hand), 1);
        assert_eq!(g.player(A).unwrap().life, if trigger { 20 } else { 19 });
    }
}
fn pair(c: &Case) {
    for n in [0, 2] {
        let mut g = game();
        let trigger = matches!(c.id, 3526 | 61951 | 44477 | 64084 | 23467);
        let activated = c.id == 3828;
        let d = if c.id == 16572 {
            c.faces.last().unwrap()
        } else {
            &c.def
        };
        let s = g.create_object_from_definition(
            d,
            A,
            if trigger || activated {
                BF
            } else {
                Zone::Stack
            },
        );
        let mut e = if trigger || activated {
            ability(&g, s, trigger, 0)
        } else {
            StackEntry::new(s, A)
        };
        let t = creature(&mut g, "Witness", 2, 3);
        if c.id == 12804 {
            e = e.with_targets(vec![Target::Object(t)]);
        }
        if c.id == 3828 {
            e = e.with_targets(vec![Target::Player(B)]);
            fill(&mut g, B, Zone::Library, 5);
            fill(&mut g, B, Zone::Graveyard, n);
        }
        if c.id == 51819 {
            g.object_mut(s).unwrap().mana_spent_to_cast.add(
                if n > 0 {
                    ManaSymbol::White
                } else {
                    ManaSymbol::Colorless
                },
                3,
            );
        }
        g.push_to_stack(e);
        fill(&mut g, A, Zone::Library, 5);
        let mut land = body();
        land.card.card_types = vec![Land];
        land.card.subtypes = vec![Subtype::Forest];
        if c.id == 23467 {
            fill(&mut g, B, Zone::Library, 2);
            fill(&mut g, B, Zone::Hand, 1 + n);
        }
        if c.id == 61951 && n == 0 {
            g.move_object_by_effect(t, Zone::Exile).unwrap();
        }
        for _ in 0..n {
            match c.id {
                12804 => {
                    let mut clue = body();
                    clue.card.card_types = vec![Artifact];
                    clue.card.subtypes = vec![Subtype::Clue];
                    g.create_object_from_definition(&clue, A, BF);
                }
                44477 => {
                    g.create_object_from_definition(&land, A, Zone::Hand);
                }
                64084 => {
                    g.create_object_from_definition(&land, A, BF);
                }
                _ => {
                    let v = creature(&mut g, "Second", 2, 2);
                    if c.id == 3526 {
                        g.add_counters(v, Plus, 2).unwrap();
                    }
                }
            }
        }
        if c.id == 23467 {
            let event = ironsmith::generate_step_trigger_events;
            g.turn.active_player = B;
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(ironsmith::Step::End);
            let entry = g
                .stack
                .pop()
                .unwrap()
                .with_triggering_event(event(&g).unwrap());
            g.push_to_stack(entry);
        }
        let mut dm = Choices {
            all: true,
            ..Default::default()
        };
        finish(&mut g, &mut dm);
        match c.id {
            3526 => assert_eq!(count(&g, A, Zone::Hand), n),
            3828 => {
                assert_eq!(g.exile.len(), n + 4);
                assert!(g.player(B).unwrap().graveyard.is_empty());
            }
            12804 => assert_eq!(g.current_power(t), Some(3 + n as i32)),
            16572 | 51819 => {
                assert_eq!(g.battlefield.len(), n + 3);
                assert_eq!(
                    g.player(A).unwrap().life,
                    if c.id == 51819 && n == 0 {
                        20
                    } else {
                        23 + n as i32
                    }
                );
            }
            16930 => {
                assert_eq!(g.battlefield.len(), 2 * (n + 1));
                assert!(g.is_tapped(t));
            }
            23467 => {
                assert_eq!(count(&g, B, Zone::Hand), n + 2);
                assert_eq!(g.player(B).unwrap().life, if n == 2 { 18 } else { 20 });
            }
            44477 => {
                assert_eq!(count(&g, A, Zone::Hand), n);
                assert_eq!(g.counter_count(s, Plus), n as u32);
                assert_eq!(count(&g, A, Zone::Library), 5 - n);
            }
            61951 => {
                assert_eq!(count(&g, A, Zone::Hand), usize::from(n != 0));
                assert_eq!(count(&g, A, Zone::Library), 4);
            }
            64084 => assert_eq!(g.battlefield.len(), if n > 0 { 3 } else { 2 }),
            _ => unreachable!(),
        }
    }
}
fn linked(c: &Case) {
    let mut g = game();
    let mut dm = Choices {
        all: true,
        ..Default::default()
    };
    match c.id {
        39029 => {
            let s = put(&mut g, c);
            let v = g.create_object_from_definition(&body(), B, BF);
            let key = g.object(v).unwrap().stable_id;
            let e = ability(&g, s, false, 2).with_targets(vec![Target::Object(v)]);
            run_entry(&mut g, e, &mut dm);
            let back = g.find_object_by_stable_id(key).unwrap();
            assert_ne!(v, back);
            assert!(g.battlefield.contains(&back));
            assert_eq!(g.current_controller(back).unwrap(), A);
        }
        29311 => {
            let s = put(&mut g, c);
            for p in [A, B] {
                fill(&mut g, p, Zone::Library, 3);
            }
            let e = ability(&g, s, true, 0).with_targets(vec![Target::Player(B)]);
            play(&mut g, e);
            assert_eq!(g.battlefield.len(), 3);
            for p in [A, B] {
                assert_eq!(count(&g, p, Zone::Graveyard), 2);
            }
            for &x in g.battlefield.iter().filter(|&&x| x != s) {
                assert_eq!(g.damage_on(x), 3);
            }
        }
        52615 => {
            let e = cast(&mut g, c);
            let mut d = body();
            d.card.card_types = vec![Artifact];
            g.create_object_from_definition(&d, A, Zone::Library);
            play(&mut g, e);
            assert_eq!(count(&g, A, Zone::Hand), 0);
            assert_eq!(count(&g, A, Zone::Graveyard), 2);
            assert_eq!(g.player(B).unwrap().life, 18);
        }
        17341 => {
            let mut d = body();
            d.card.card_types = vec![Artifact];
            let v = g.create_object_from_definition(&d, B, BF);
            g.add_counters(v, CounterType::Charge, 3).unwrap();
            let e = cast(&mut g, c).with_targets(vec![Target::Object(v)]);
            g.push_to_stack(e);
            let receiver = g.create_object_from_definition(&d, A, BF);
            dm.prefer = vec![receiver];
            finish(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&v));
            assert_eq!(
                g.counter_count(receiver, Plus) + g.counter_count(receiver, CounterType::Charge),
                3
            );
        }
        22187 | 76809 => {
            for (name, odd) in [("Odd", true), ("Even", false)] {
                let mut h = game();
                let e = cast(&mut h, c);
                h.push_to_stack(e);
                let mut objects = vec![];
                for n in 1..=4 {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Parity")
                        .card_types(vec![Creature])
                        .power_toughness(PowerToughness::fixed(n, 2))
                        .mana_cost(ManaCost::from_generic(n as u32))
                        .build();
                    objects.push(h.create_object_from_definition(&d, A, BF));
                }
                let mut dm = Choices {
                    option: Some(name),
                    no: true,
                    ..Default::default()
                };
                finish(&mut h, &mut dm);
                assert!(dm.chosen);
                for (i, t) in objects.iter().enumerate() {
                    assert_eq!(h.battlefield.contains(t), (i % 2 == 0) != odd);
                }
                if c.id == 22187 {
                    assert_eq!(h.exile.len(), 2);
                } else {
                    assert_eq!(count(&h, A, Zone::Hand), 2);
                }
            }
        }
        20990 => {
            let e = cast(&mut g, c).with_targets(vec![Target::Player(B)]);
            g.push_to_stack(e);
            let v = g.create_object_from_definition(&body(), B, BF);
            let mut state = ironsmith::CombatState::default();
            state.attackers.push(ironsmith::AttackerInfo {
                creature: v,
                target: ironsmith::AttackTarget::Player(A),
            });
            g.combat = Some(state);
            g.turn.active_player = B;
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(ironsmith::Step::DeclareAttackers);
            let spare = g.create_object_from_definition(&body(), B, BF);
            finish(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&v));
            assert!(g.battlefield.contains(&spare));
            assert_eq!(g.battlefield.len(), 5);
        }
        15365 => {
            let e = cast(&mut g, c);
            g.push_to_stack(e);
            fill(&mut g, B, BF, 1);
            fill(&mut g, B, Zone::Hand, 1);
            fill(&mut g, A, Zone::Graveyard, 1);
            fill(&mut g, A, Zone::Library, 1);
            finish(&mut g, &mut dm);
            assert_eq!(count(&g, B, Zone::Graveyard), 2);
            assert_eq!(count(&g, A, Zone::Hand), 2);
            assert!(g.battlefield.is_empty());
        }
        _ => unreachable!(),
    }
}

pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "bounce" => bounce(c),
        "draw" => draw(c),
        "equipped" => equipped(c),
        "tribe" => tribe(c),
        "grave" => grave(c),
        "choose_grave" => choose_grave(c),
        "optional" => optional(c),
        "sweep" => sweep(c),
        "exile" => exile(c),
        "pair" => pair(c),
        "linked" => linked(c),
        _ => unreachable!(),
    }
}

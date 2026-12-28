//! Actual colors, immutable commander identity and mana production are distinct.
//! Color menus are recorded during entry or resolution, before testing results.
use super::*;
use Target::Object as Obj;
use Zone::Battlefield as BF;
use ironsmith::{
    Ability, AbilityKind,
    CardType::{Artifact, Creature},
    ChooseSpec, Color, ColorSet as Cs, DecisionMaker, ManaCost, ManaSymbol, StackEntry,
    StaticAbility, Subtype, Supertype, Target, TriggerEvent, TriggerQueue, Until,
    ability::{ActivatedAbilityRuntimeExt, ProtectionFrom},
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, ColorsContext, SelectObjectsContext, SelectOptionsContext,
    },
    events::SpellCastEvent,
    game_loop::{compute_legal_targets, put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
};
const W: Cs = Cs::WHITE;
const U: Cs = Cs::BLUE;
const R: Cs = Cs::RED;
const G: Cs = Cs::GREEN;
const K: Cs = Cs::BLACK;
const N: Cs = Cs::COLORLESS;
fn all() -> Cs {
    Color::ALL.into_iter().collect()
}
struct Paint {
    colors: Cs,
    menus: Vec<Cs>,
}
impl Paint {
    fn new(colors: Cs) -> Self {
        Self {
            colors,
            menus: vec![],
        }
    }
}
impl DecisionMaker for Paint {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.min.max(1))
            .map(|x| x.id)
            .collect()
    }
    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        let menu = c
            .available_colors
            .clone()
            .unwrap_or_else(|| Color::ALL.to_vec());
        self.menus.push(menu.iter().copied().collect());
        menu.into_iter()
            .filter(|x| self.colors.contains(*x))
            .take(c.count as usize)
            .collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let mut picked = vec![];
        let mut menu = N;
        for o in c.options.iter().filter(|o| o.legal) {
            let col = match o.description.to_lowercase().as_str() {
                "red" | "{r}" => Color::Red,
                "green" | "{g}" => Color::Green,
                "white" | "{w}" => Color::White,
                "blue" | "{u}" => Color::Blue,
                "black" | "{b}" => Color::Black,
                _ => continue,
            };
            menu = menu.union([col].into_iter().collect());
            if self.colors.contains(col) {
                picked.push(o.index);
            }
        }
        if menu.is_empty() {
            return First.decide_options(g, c);
        }
        assert!(
            c.options
                .iter()
                .all(|x| !x.legal || !x.description.to_lowercase().contains("colorless"))
        );
        self.menus.push(menu);
        picked.truncate(c.max);
        assert!(picked.len() >= c.min);
        picked
    }
}
fn real(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn body(cs: Cs) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test creature")
        .card_types(vec![Creature])
        .color_indicator(cs)
        .power_toughness(PowerToughness::fixed(3, 5))
        .build()
}
fn unit(g: &mut GameState, p: PlayerId, v: Cs) -> ObjectId {
    g.create_object_from_definition(&body(v), p, BF)
}
fn resolve(g: &mut GameState, colors: Cs) -> Paint {
    let mut dm = Paint::new(colors);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    dm
}
fn ability(g: &mut GameState, s: ObjectId, triggered: bool, i: usize, ts: Vec<Target>) {
    let (idx, p) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(j, a)| match a.kind {
            AbilityKind::Triggered(a) if triggered => Some((j, a.effects)),
            AbilityKind::Activated(a) if !triggered => Some((j, a.effects)),
            _ => None,
        })
        .nth(i)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, p)
            .with_ability_index(idx)
            .with_targets(ts),
    );
}
fn spell(g: &mut GameState, d: &CardDefinition, ts: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(ts));
    id
}
fn enter(g: &mut GameState, d: &CardDefinition, colors: Cs) -> (ObjectId, Paint) {
    let s = spell(g, d, vec![]);
    let key = g.object(s).unwrap().stable_id;
    let dm = resolve(g, colors);
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    (id, dm)
}
fn set(g: &mut GameState, x: ObjectId, cs: Cs) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            id,
            A,
            EffectTarget::Specific(x),
            Modification::SetColors(cs),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_colors(x), Some(cs));
}
fn expire(g: &mut GameState) {
    g.effect_store.continuous_effects.cleanup_end_of_turn();
    g.refresh_continuous_state().unwrap();
}
fn servant(c: &Case) {
    let mut g = game();
    let painter = c.id == 47749 || c.id == 47750 || c.id == 47753 || c.id == 47754;
    let (s, dm) = enter(&mut g, &c.def, U);
    if painter {
        assert_eq!(dm.menus, vec![all()]);
        assert_eq!(g.current_colors(s), Some(U));
    }
    let mut witness = None;
    for z in [
        Zone::Hand,
        Zone::Graveyard,
        Zone::Library,
        Zone::Exile,
        Zone::Command,
        Zone::Stack,
        BF,
    ] {
        for v in [N, G.union(W)] {
            let x = g.create_object_from_definition(&body(v), B, z);
            if z == Zone::Stack {
                g.push_to_stack(StackEntry::new(x, B));
            }
            let expected = if painter {
                v.union(U)
            } else if c.id == 44106 || z == BF {
                N
            } else {
                v
            };
            assert_eq!(g.current_colors(x), Some(expected), "{z:?}");
            if z == BF {
                witness = Some(x);
                if c.id == 68039 {
                    assert!(!g.current_has_card_type(x, Artifact));
                }
            }
        }
    }
    let x = witness.unwrap();
    set(&mut g, x, K);
    let ex = g.move_object_by_effect(x, Zone::Exile).unwrap();
    assert_eq!(
        g.current_colors(ex),
        Some(if painter {
            G.union(W).union(U)
        } else if c.id == 44106 {
            N
        } else {
            G.union(W)
        })
    );
    if c.id == 47749 {
        let obs = g.create_object_from_definition(&real("Gravelgill Duo"), A, BF);
        let spell = spell(&mut g, &body(N), vec![]);
        let ev = TriggerEvent::new_with_provenance(
            SpellCastEvent::from_completed_cast(spell, A, Zone::Hand, &g),
            Default::default(),
        );
        assert_eq!(
            ironsmith::check_triggers(&g, &ev)
                .iter()
                .filter(|t| t.source == obs)
                .count(),
            1
        );
    }
}
fn paint(c: &Case) {
    let mut g = game();
    let mut d = body(G.union(R));
    d.card.card_types.push(Artifact);
    if c.id == 39134 {
        d.card.card_types = vec![Creature];
    }
    if c.id == 32841 {
        d.card.color_indicator = None;
    }
    if c.id == 50265 {
        d = real("Wilt-Leaf Liege");
    }
    if c.id == 56957 {
        d.card.mana_cost = Some(ManaCost::from_symbols(vec![
            ManaSymbol::Green,
            ManaSymbol::Red,
        ]));
    }
    let x = g.create_object_from_definition(&d, A, BF);
    let spare = unit(&mut g, A, G.union(W));
    if c.id == 56957 {
        g.set_as_commander(x, A);
    }
    let before = g.get_commander_color_identity(A);
    let initial = g.current_colors(x).unwrap();
    let self_only = matches!(
        c.id,
        2217 | 9326 | 36198 | 43388 | 43389 | 56812 | 56813 | 58848 | 58849 | 61806
    );
    let multi = matches!(
        c.id,
        18462 | 50268 | 51285 | 56958 | 56959 | 58848 | 58849 | 64638
    );
    let wanted = if multi { U.union(K) } else { U };
    let mut target = x;
    match c.id {
        22659 | 32740 | 51284 | 51285 => {
            g.create_object_from_definition(&body(N), A, Zone::Library);
            spell(
                &mut g,
                &c.def,
                if c.id == 22659 { vec![] } else { vec![Obj(x)] },
            );
        }
        _ => {
            let s = g.create_object_from_definition(&c.def, A, BF);
            if self_only {
                target = s;
            }
            if matches!(c.id, 18461 | 18462 | 28426) {
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                g.refresh_continuous_state().unwrap();
            }
            if c.id == 28426 {
                assert_eq!(g.current_colors(x), Some(K));
                g.move_object_by_effect(s, Zone::Graveyard).unwrap();
                assert_eq!(g.current_colors(x), Some(initial));
                return;
            }
            let i = usize::from(matches!(c.id, 9326 | 56957..=56959 | 61806));
            let ts = if self_only || matches!(c.id, 18461 | 18462) {
                vec![]
            } else {
                vec![Obj(x)]
            };
            ability(
                &mut g,
                s,
                matches!(c.id, 50264..=50268 | 56969 | 58848 | 58849),
                i,
                ts,
            );
        }
    }
    let dm = resolve(&mut g, wanted);
    let expected = match c.id {
        2217 => N,
        22659 | 39134 => initial,
        32740 => R,
        32840..=32842 => initial.union(U),
        56812 | 56813 => all(),
        _ => wanted,
    };
    assert_eq!(g.current_colors(target), Some(expected));
    if matches!(c.id,9326|18461|18462|36198|43388|43389|50264..=50268|51284|51285|56957..=56959|58848|58849|61806|64638)
    {
        assert_eq!(dm.menus, vec![all()]);
    }
    if matches!(c.id, 18461 | 18462 | 58848 | 58849) {
        expire(&mut g);
        assert_eq!(g.current_colors(target), Some(expected));
    }
    if matches!(c.id, 2217 | 28267 | 39134 | 50267 | 51284 | 56813) {
        assert_eq!(g.current_has_card_type(target, Artifact), c.id != 2217);
    }
    if c.id == 50265 {
        assert_eq!(g.current_power(spare), Some(5));
    }
    if matches!(c.id, 32840 | 56812) {
        set(&mut g, target, K);
    }
    if c.id == 56957 {
        assert_eq!(before, G.union(R));
        assert_eq!(g.get_commander_color_identity(A), before);
    }
}
fn stack_color(c: &Case) {
    let mut g = game();
    let id = spell(&mut g, &body(R), vec![]);
    let key = g.object(id).unwrap().stable_id;
    if c.id == 43520 {
        spell(&mut g, &c.def, vec![Obj(id)]);
    } else {
        let s = g.create_object_from_definition(&c.def, A, BF);
        ability(&mut g, s, false, 0, vec![Obj(id)]);
    }
    resolve(&mut g, U);
    let expected = if c.id == 6909 { U } else { N };
    assert_eq!(g.current_colors(id), Some(expected));
    resolve(&mut g, U);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&x));
    assert_eq!(g.current_colors(x), Some(expected));
    expire(&mut g);
    assert_eq!(g.current_colors(x), Some(if c.id == 6909 { R } else { N }));
}
fn grave(c: &Case) {
    let mut g = game();
    let initial = if matches!(c.id, 21673 | 44737 | 54177) {
        N
    } else {
        R.union(G)
    };
    let mut d = body(initial);
    d.card.subtypes = vec![Subtype::Elf];
    let zone = if matches!(c.id, 44737 | 44738) {
        BF
    } else {
        Zone::Graveyard
    };
    let x = g.create_object_from_definition(&d, A, zone);
    let key = g.object(x).unwrap().stable_id;
    if c.id == 10597 {
        let s = g.create_object_from_definition(&c.def, A, BF);
        ability(&mut g, s, false, 0, vec![Obj(x)]);
    } else {
        spell(
            &mut g,
            &c.def,
            if zone == BF { vec![] } else { vec![Obj(x)] },
        );
    }
    resolve(&mut g, U);
    let y = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&y));
    assert_eq!(
        g.current_colors(y),
        Some(if c.id == 10597 { K } else { initial.union(K) })
    );
    assert!(g.current_has_subtype(y, Subtype::Elf));
    assert!(g.current_has_subtype(
        y,
        if c.id == 10597 {
            Subtype::Nightmare
        } else {
            Subtype::Zombie
        }
    ));
    if c.id == 54176 {
        set(&mut g, y, U);
    }
}
fn legal(g: &GameState, s: ObjectId, x: ObjectId) -> bool {
    compute_legal_targets(g, &ChooseSpec::target_permanent(), B, Some(s)).contains(&Obj(x))
}
fn protect(c: &Case) {
    let mut g = game();
    let blue = unit(&mut g, B, U);
    let red = unit(&mut g, B, R);
    let mut d = body(W);
    d.card.subtypes = vec![Subtype::Ally];
    let mut x = g.create_object_from_definition(&d, A, BF);
    let y = unit(&mut g, A, W);
    if c.id == 22513 {
        g.player_mut(A).unwrap().life = 5;
    }
    if matches!(c.id, 9916 | 35703 | 55837 | 55838) {
        let s = g.create_object_from_definition(&c.def, A, BF);
        if c.id == 9916 {
            x = s;
        }
        let sam = matches!(c.id, 55837 | 55838);
        ability(
            &mut g,
            s,
            c.id == 35703,
            0,
            if sam { vec![Obj(y)] } else { vec![] },
        );
        if sam {
            set(&mut g, y, U);
        }
    } else {
        g.create_object_from_definition(&body(N), A, Zone::Library);
        spell(
            &mut g,
            &c.def,
            if c.id == 8324 { vec![] } else { vec![Obj(x)] },
        );
    }
    assert!(legal(&g, blue, x));
    let dm = resolve(&mut g, U);
    if matches!(c.id, 55837 | 55838) {
        set(&mut g, y, R);
    } else {
        assert_eq!(dm.menus, vec![all()]);
    }
    assert!(!legal(&g, blue, x));
    assert!(legal(&g, red, x));
    if matches!(c.id, 22513 | 8324) {
        assert!(!legal(&g, blue, y));
    }
}
fn target(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let check = if c.id == 31932 { R } else { U };
        let x = unit(
            &mut g,
            B,
            if c.id == 31842 {
                R
            } else if yes {
                G
            } else {
                check
            },
        );
        let y = unit(&mut g, B, U.union(W));
        match c.id {
            31842 => {
                let s = g.create_object_from_definition(&c.def, A, BF);
                ability(&mut g, s, true, 0, vec![Obj(x)]);
            }
            31932 | 50966 => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(id, A)
                        .with_chosen_modes(Some(vec![1]))
                        .with_targets(vec![Obj(x)]),
                );
            }
            _ => {
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.object_mut(id).unwrap().x_value = Some(3);
                g.push_to_stack(StackEntry::new(id, A).with_x(3));
            }
        }
        set(
            &mut g,
            x,
            if c.id == 31842 {
                if yes { G } else { K }
            } else if yes {
                check
            } else {
                G
            },
        );
        let dm = resolve(&mut g, U);
        if c.id >= 63597 {
            assert_eq!(dm.menus, vec![all()]);
            assert_eq!(g.damage_on(y), 3);
            assert_eq!(g.damage_on(x), if yes { 3 } else { 0 });
        } else {
            assert_eq!(g.battlefield.contains(&x), !yes);
        }
    }
}
fn tap(g: &mut GameState, id: ObjectId, which: usize, want: Cs) {
    g.untap(id);
    let idx = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(a) if a.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(which)
        .unwrap();
    perform_activate_mana_ability(g, A, id, idx, &mut Paint::new(want)).unwrap();
    assert!(g.is_tapped(id));
    let p = &g.players[0].mana_pool;
    assert_eq!(p.total(), u32::from(!want.is_empty()));
    assert_eq!(
        (p.red, p.blue),
        (u64::from(want == R), u64::from(want == U))
    );
}
fn identity(c: &Case) {
    for want in [R, U] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        for sym in [ManaSymbol::Red, ManaSymbol::Blue] {
            let mut d = body(N);
            d.card.color_indicator = None;
            d.card.supertypes = vec![Supertype::Legendary];
            d.card.mana_cost = Some(ManaCost::from_symbols(vec![if c.id == 74184 {
                ManaSymbol::Colorless
            } else {
                sym
            }]));
            let h = g.create_object_from_definition(&d, A, Zone::Command);
            g.set_as_commander(h, A);
            if c.id == 74184 {
                break;
            }
            if c.id == 74182 {
                let x = g
                    .move_object_by_effect(
                        h,
                        if sym == ManaSymbol::Red {
                            Zone::Hand
                        } else {
                            BF
                        },
                    )
                    .unwrap();
                if sym == ManaSymbol::Blue {
                    set(&mut g, x, G);
                }
            }
        }
        assert_eq!(
            g.get_commander_color_identity(A),
            if c.id == 74184 { N } else { U.union(R) }
        );
        if matches!(c.id, 74182 | 74184) {
            super::myriad::fund(&mut g, "3");
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(
                    |a| matches!(a,ironsmith::LegalAction::ActivateAbility{source,..}if *source==s),
                )
                .unwrap();
            super::myriad::act(&mut g, A, action, &mut First).unwrap();
            assert_eq!(g.players[0].life, if c.id == 74184 { 20 } else { 18 });
        } else {
            if c.id == 46934 {
                super::myriad::fund(&mut g, "1");
            }
            tap(&mut g, s, usize::from(c.id == 46934), want);
        }
    }
}
fn pool(c: &Case) {
    for want in [N, U, R] {
        let mut g = game();
        let s = g.create_object_from_definition(&c.def, A, BF);
        let mut d = body(if want == N { N } else { R.union(U) });
        d.card.supertypes = vec![Supertype::Legendary];
        g.create_object_from_definition(&d, A, if c.id == 13406 { Zone::Graveyard } else { BF });
        if c.id == 47913 {
            let id = spell(&mut g, &body(want), vec![]);
            let ev = TriggerEvent::new_with_provenance(
                SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
                Default::default(),
            );
            assert!(
                ironsmith::check_triggers(&g, &ev)
                    .iter()
                    .all(|t| t.source != s)
            );
            tap(&mut g, s, 0, N);
        } else {
            tap(&mut g, s, 0, want);
        }
    }
}
fn count(c: &Case) {
    let mut g = game();
    if c.id == 26515 {
        for z in [
            Zone::Exile,
            Zone::Hand,
            Zone::Library,
            Zone::Graveyard,
            Zone::Stack,
        ] {
            let x = g.create_object_from_definition(&c.def, A, z);
            assert_eq!(g.current_colors(x), Some(N));
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Protected")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(3, 6))
            .with_ability(Ability::static_ability(StaticAbility::protection(
                ProtectionFrom::Color(R),
            )))
            .build();
        let target = g.create_object_from_definition(&d, B, BF);
        spell(&mut g, &c.def, vec![Obj(target)]);
        resolve(&mut g, U);
        assert_eq!(g.damage_on(target), 3);
        return;
    }
    let s = g.create_object_from_definition(&c.def, A, BF);
    match c.id {
        11360 | 60988 => {
            for _ in 0..6 {
                g.create_object_from_definition(&body(N), A, Zone::Library);
            }
            unit(&mut g, A, N);
            ability(&mut g, s, false, usize::from(c.id == 11360), vec![]);
            unit(&mut g, A, all());
            unit(&mut g, A, R.union(K));
            resolve(&mut g, U);
            assert_eq!(g.players[0].hand.len(), 5);
        }
        18306 => {
            let mut d = body(G.union(R));
            d.card.subtypes = vec![Subtype::Goblin, Subtype::Warrior];
            let (x, _) = enter(&mut g, &d, N);
            assert_eq!(g.current_colors(x), Some(K));
            assert_eq!(g.current_power(x), Some(4));
            for sub in [Subtype::Goblin, Subtype::Warrior, Subtype::Zombie] {
                assert!(g.current_has_subtype(x, sub));
            }
        }
        26067 | 26068 => {
            let x = unit(&mut g, B, U);
            let y = unit(&mut g, A, N);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_power(x), Some(3));
            assert_eq!(g.current_power(y), Some(3));
            g.set_chosen_color(s, Color::Blue);
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.current_toughness(x), Some(6));
            g.mark_damage(x, 5);
            ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                .unwrap();
            assert!(g.battlefield.contains(&x));
            g.move_object_by_effect(s, Zone::Exile).unwrap();
            g.refresh_continuous_state().unwrap();
            ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                .unwrap();
            assert!(!g.battlefield.contains(&x));
        }
        40854 => {
            let defs = subject(
                &json!({"route":"loyal-cathar","faces":["Loyal Cathar","Unhallowed Cathar"]}),
            );
            let pair = W.union(K);
            let before = g.devotion_to_colors(A, pair);
            let x = g.create_object_from_definition(&defs[0], A, BF);
            assert_eq!(g.devotion_to_colors(A, pair), before + 2);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            g.create_object_from_definition(&defs[1], A, BF);
            assert_eq!(g.devotion_to_colors(A, pair), before);
        }
        51861 => {
            let id = spell(&mut g, &body(N), vec![]);
            let ev = TriggerEvent::new_with_provenance(
                SpellCastEvent::from_completed_cast(id, A, Zone::Hand, &g),
                Default::default(),
            );
            let mut q = TriggerQueue::new();
            q.entries.extend(ironsmith::check_triggers(&g, &ev));
            assert_eq!(q.entries.len(), 1);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            resolve(&mut g, U);
            assert_eq!(g.counter_count(s, CounterType::PlusOnePlusOne), 0);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "servant" => servant(c),
        "replace" => paint(c),
        "protect" => protect(c),
        "grave" => grave(c),
        "spell" => stack_color(c),
        "target" => target(c),
        "identity" => identity(c),
        "pool" => pool(c),
        "count" => count(c),
        "enter" => {
            let mut g = game();
            let v = if matches!(c.id, 57080 | 65000) {
                R.union(U)
            } else {
                U
            };
            let (x, dm) = enter(&mut g, &c.def, v);
            assert_eq!(dm.menus.first(), Some(&all()));
            if v == U {
                assert_eq!(g.chosen_color(x), Some(Color::Blue));
            } else {
                assert_eq!(g.chosen_colors(x), Some(v));
            }
        }
        _ => unreachable!(),
    }
}

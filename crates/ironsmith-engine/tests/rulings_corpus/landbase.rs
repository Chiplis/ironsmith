//! Land type, mana production and ability-cost cases.
use super::myriad::fund;
use super::*;
use Subtype::{Forest, Gate, Island, Mountain, Plains, Swamp};
use ironsmith::{
    AbilityKind,
    CardType::*,
    ColorSet, DecisionMaker, LegalAction, ManaSymbol, StackEntry, Step, Subtype, Supertype, Target,
    TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectOptionsContext, TextInputContext},
    game_loop::{
        extract_target_requirements_from_program_with_modes as requirements,
        resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    special_actions::{SpecialAction, perform, perform_activate_mana_ability},
};
const BF: Zone = Zone::Battlefield;
const BASIC: [Subtype; 5] = [Plains, Island, Swamp, Mountain, Forest];
fn named(n: &str) -> CardDefinition {
    super::subject(&json!({"route":n.to_lowercase().replace(',',"").replace([' ',char::from(39)],"-"),"faces":[n]})).remove(0)
}
fn solve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn spell(g: &mut GameState, c: &Case, targets: Vec<Target>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, A).with_targets(targets));
}
fn stage(g: &mut GameState, id: ObjectId, trigger: bool, n: usize, targets: Vec<Target>) {
    let (i, p) = g
        .object(id)
        .unwrap()
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects.clone())),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    g.push_to_stack(
        StackEntry::ability(id, A, p)
            .with_ability_index(i)
            .with_targets(targets),
    );
}
fn site(name: &str, types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![Land])
        .subtypes(types.to_vec())
        .build()
}
fn land(g: &mut GameState, who: PlayerId, types: &[Subtype]) -> ObjectId {
    g.create_object_from_definition(&site("Test site", types), who, Zone::Battlefield)
}
fn color(t: Subtype) -> ManaSymbol {
    match t {
        Plains => ManaSymbol::White,
        Island => ManaSymbol::Blue,
        Swamp => ManaSymbol::Black,
        Mountain => ManaSymbol::Red,
        Forest => ManaSymbol::Green,
        _ => unreachable!(),
    }
}
fn outputs(g: &GameState, id: ObjectId, want: &[ManaSymbol]) {
    let mut got = vec![];
    for (i, a) in g.current_abilities(id).unwrap().iter().enumerate() {
        if let AbilityKind::Activated(action) = &a.kind {
            if action.is_runtime_mana_ability(g, id, A) {
                let mut copy = g.clone();
                copy.remove_summoning_sickness(id);
                copy.untap(id);
                perform_activate_mana_ability(&mut copy, A, id, i, &mut First).unwrap();
                let pool = &copy.player(A).unwrap().mana_pool;
                assert_eq!(pool.total(), 1);
                let sym = BASIC
                    .map(color)
                    .into_iter()
                    .chain([ManaSymbol::Colorless])
                    .find(|&s| pool.amount(s) == 1)
                    .unwrap();
                got.push(sym);
            }
        }
    }
    got.sort();
    got.dedup();
    let mut expected = want.to_vec();
    expected.sort();
    expected.dedup();
    assert_eq!(got, expected);
}
fn manaless(g: &mut GameState, basic: bool) -> ObjectId {
    let mut sups = vec![Supertype::Snow, Supertype::Legendary];
    if basic {
        sups.push(Supertype::Basic);
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Ancient passage")
        .card_types(vec![Artifact, Land])
        .supertypes(sups)
        .subtypes(vec![Gate])
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield)
}
fn attach(g: &mut GameState, id: ObjectId, host: ObjectId) {
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
    g.refresh_continuous_state().unwrap();
}
fn check_identity(g: &GameState, l: ObjectId, basic: bool) {
    assert_eq!(g.current_name(l).as_deref(), Some("Ancient passage"));
    assert_eq!(g.current_has_supertype(l, Supertype::Basic), basic);
    assert!(
        g.current_has_supertype(l, Supertype::Legendary)
            && g.current_has_supertype(l, Supertype::Snow)
    );
    assert!(g.current_has_card_type(l, Artifact) && g.current_has_card_type(l, Land));
}
struct Pick(bool, Option<ObjectId>);
impl DecisionMaker for Pick {
    fn decide_boolean(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        c.can_accept
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if let Some(x) = self.1 {
            if c.candidates.iter().any(|a| a.id == x && a.legal) {
                return vec![x];
            }
        }
        First.decide_objects(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(id) = self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
            {
                return vec![o.index];
            }
        }
        if let Some(x) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.eq_ignore_ascii_case("Island"))
        {
            for t in BASIC {
                assert!(
                    c.options
                        .iter()
                        .any(|o| o.legal && o.description.eq_ignore_ascii_case(&t.to_string()))
                );
            }
            assert!(
                !c.options
                    .iter()
                    .any(|o| o.legal && o.description.eq_ignore_ascii_case("Gate"))
            );
            self.0 = true;
            vec![x.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn place(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut impl DecisionMaker) -> ObjectId {
    let x = place(g, d, A, Zone::Hand);
    let k = g.object(x).unwrap().stable_id;
    perform(SpecialAction::PlayLand { card_id: x }, g, A, dm).unwrap();
    let id = g.find_object_by_stable_id(k).unwrap();
    assert!(g.battlefield.contains(&id));
    id
}
fn mana(g: &GameState, id: ObjectId) -> Vec<usize> {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(x) if x.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .collect()
}
fn tap(g: &mut GameState, id: ObjectId, i: usize) {
    g.untap(id);
    g.remove_summoning_sickness(id);
    perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
    assert!(g.is_tapped(id));
}
fn cast(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = place(g, d, A, Zone::Stack);
    let key = g.object(id).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(id, A));
    solve(g);
    g.find_object_by_stable_id(key).unwrap()
}
fn isle(c: &Case) {
    let mut g = game();
    let w = place(&mut g, &named("Sporemound"), A, BF);
    let priest = place(&mut g, &named("Soul Warden"), A, BF);
    if c.id == 3433 {
        place(&mut g, &named("Blood Moon"), A, BF);
    }
    let id = if c.id == 3434 {
        let mut h = game();
        let x = place(&mut h, &c.def, B, BF);
        assert!(h.current_has_card_type(x, Creature));
        let card = place(&mut h, &named("Phyrexian Metamorph"), A, Zone::Stack);
        let key = h.object(card).unwrap().stable_id;
        h.push_to_stack(StackEntry::new(card, A));
        resolve_stack_entry_with(&mut h, &mut Pick(false, Some(x)))
            .unwrap()
            .expect_complete();
        h.refresh_continuous_state().unwrap();
        let copy = h.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            h.current_name(copy).as_deref(),
            Some("Arixmethes, Slumbering Isle")
        );
        g = h;
        copy
    } else {
        cast(&mut g, &c.def)
    };
    assert_eq!(g.counter_count(id, CounterType::Slumber), 5);
    assert!(g.is_tapped(id));
    assert!(g.current_has_card_type(id, Land));
    assert!(!g.current_has_card_type(id, Creature));
    match c.id {
        3433 => {
            assert!(g.current_has_subtype(id, Mountain));
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert!(q.entries.iter().any(|t| t.source == w));
            assert!(!q.entries.iter().any(|t| t.source == priest));
        }
        3434 => {
            assert!(!g.current_has_card_type(id, Artifact));
            g.remove_counters(id, CounterType::Slumber, 5, None, None)
                .unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_card_type(id, Artifact) && g.current_has_card_type(id, Creature));
        }
        3436 => {
            g.untap(id);
            g.remove_counters(id, CounterType::Slumber, 5, None, None)
                .unwrap();
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_card_type(id, Creature));
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::DeclareAttackers);
            assert!(!super::myriad::attacks(&g, &[(id, B)]));
            g.remove_summoning_sickness(id);
            assert!(super::myriad::attacks(&g, &[(id, B)]));
        }
        3437 => {
            assert_eq!(
                g.current_colors(id),
                Some(ColorSet::BLUE.union(ColorSet::GREEN))
            );
            assert!(g.current_has_supertype(id, Supertype::Legendary));
            assert_eq!(
                ironsmith::UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), &g)
                    .mana_value(),
                4
            );
        }
        _ => unreachable!(),
    }
}
fn portal(c: &Case) {
    let mut g = game();
    if matches!(c.id, 68042 | 71055) {
        let l = place(&mut g, &c.def, A, BF);
        if c.id == 68042 {
            assert!(mana(&g, l).is_empty());
            assert!(g.current_has_subtype(l, Gate));
        } else {
            let i = mana(&g, l)[0];
            let _ = perform_activate_mana_ability(&mut g, A, l, i, &mut First);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
    }
    if c.id == 71055 {
        let l = play(&mut g, &c.def, &mut First);
        let i = mana(&g, l)[0];
        tap(&mut g, l, i);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        return;
    }
    let mut dm = Pick(false, None);
    let mut id = play(&mut g, &c.def, &mut dm);
    assert!(dm.0);
    if c.id == 68043 {
        g.player_mut(A).unwrap().lands_played_this_turn = 0;
        dm.0 = false;
        dm.1 = Some(id);
        id = play(&mut g, &named("Vesuva"), &mut dm);
        assert_eq!(g.current_name(id).as_deref(), Some("Thran Portal"));
        assert!(dm.0, "copy chooses its own type");
    }
    if c.id == 68044 {
        g.player_mut(A).unwrap().lands_played_this_turn = 0;
        play(&mut g, &c.def, &mut dm);
    }
    assert!(g.current_has_subtype(id, Island) && g.current_has_subtype(id, Gate));
    assert!(!g.current_has_supertype(id, Supertype::Basic));
    if c.id == 68041 {
        place(&mut g, &named("Joiner Adept"), A, BF);
    }
    let abilities = mana(&g, id);
    assert_eq!(abilities.len(), if c.id == 68041 { 2 } else { 1 });
    for i in abilities {
        let mut h = g.clone();
        tap(&mut h, id, i);
        assert_eq!(h.player(A).unwrap().life, 19);
        assert_eq!(h.player(A).unwrap().mana_pool.total(), 1);
        if c.id != 68041 {
            assert_eq!(h.player(A).unwrap().mana_pool.blue, 1);
        }
        assert!(perform_activate_mana_ability(&mut h, A, id, i, &mut First).is_err());
    }
}
fn tron(c: &Case) {
    let mut g = game();
    if c.id == 71829 {
        let x = place(&mut g, &c.def, A, Zone::Hand);
        let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
        assert!(actions.contains(&LegalAction::PlayLand { land_id: x }));
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        );
        return;
    }
    let src = place(&mut g, &c.def, A, BF);
    let id = if c.id == 46762 {
        let l = land(&mut g, A, &[]);
        stage(&mut g, src, true, 0, vec![Target::Object(l)]);
        solve(&mut g);
        l
    } else {
        src
    };
    assert!(g.current_has_subtype(id, Subtype::Urzas));
    let all = matches!(c.id, 46762 | 49352);
    if all {
        for s in [
            Subtype::Cave,
            Subtype::Desert,
            Gate,
            Subtype::Lair,
            Subtype::Locus,
            Subtype::Mine,
            Subtype::PowerPlant,
            Subtype::Sphere,
            Subtype::Tower,
        ] {
            assert!(g.current_has_subtype(id, s), "{s:?}");
        }
        for s in BASIC {
            assert_eq!(g.current_has_subtype(id, s), c.id == 46762);
        }
    }
    for (name, two, three, out) in [
        ("Urza's Tower", "Urza's Mine", "Urza's Power Plant", 3),
        ("Urza's Mine", "Urza's Tower", "Urza's Power Plant", 2),
        ("Urza's Power Plant", "Urza's Mine", "Urza's Tower", 2),
    ] {
        let mut h = g.clone();
        let x = place(&mut h, &named(name), A, BF);
        place(&mut h, &named(two), A, BF);
        let i = mana(&h, x)[0];
        let mut b = h.clone();
        tap(&mut b, x, i);
        assert_eq!(
            b.player(A).unwrap().mana_pool.total(),
            if all { out } else { 1 }
        );
        place(&mut h, &named(three), A, BF);
        tap(&mut h, x, i);
        assert_eq!(h.player(A).unwrap().mana_pool.total(), out);
    }
}
fn moon(c: &Case) {
    struct Name(&'static str);
    impl DecisionMaker for Name {
        fn decide_text(&mut self, g: &GameState, x: &TextInputContext) -> String {
            assert!(x.allows_card_name(g, self.0));
            self.0.into()
        }
    }
    for applied in [false, true] {
        let mut g = game();
        let n = match c.id {
            1790 => "Darksteel Citadel",
            1791 => "Temple of Mystery",
            _ => "Bojuka Bog",
        };
        if applied {
            let src = place(&mut g, &c.def, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(src, B));
            resolve_stack_entry_with(&mut g, &mut Name(n))
                .unwrap()
                .expect_complete();
        }
        let x = play(&mut g, &named(n), &mut First);
        match c.id {
            1790 => {
                assert!(g.current_has_card_type(x, Artifact));
                assert_eq!(
                    g.object_has_ability(x, &ironsmith::StaticAbility::indestructible()),
                    !applied
                );
            }
            1791 => assert_eq!(g.is_tapped(x), !applied),
            _ => {
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                assert_eq!(q.entries.iter().any(|e| e.source == x), !applied);
            }
        }
    }
}
fn strip(c: &Case) {
    let mut g = game();
    let src = place(&mut g, &c.def, A, BF);
    match c.id {
        39145 | 70902 => {
            for basic in [false, true] {
                let mut h = g.clone();
                let x = manaless(&mut h, basic);
                assert!(h.current_has_subtype(x, Gate));
                if c.id == 39145 {
                    attach(&mut h, src, x);
                } else {
                    stage(&mut h, src, true, 0, vec![Target::Object(x)]);
                    solve(&mut h);
                }
                check_identity(&h, x, basic);
                assert!(!h.current_has_subtype(x, Gate));
                assert!(!mana(&h, x).is_empty());
            }
        }
        44128 => {
            let x = place(&mut g, &named("Forest"), A, BF);
            stage(&mut g, src, false, 0, vec![Target::Object(x)]);
            solve(&mut g);
            assert!(g.current_has_card_type(x, Land) && g.current_has_card_type(x, Artifact));
            assert!(
                g.current_has_subtype(x, Forest) && g.current_has_supertype(x, Supertype::Basic)
            );
        }
        3305 | 3306 => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Site")
                .card_types(vec![Land])
                .supertypes(vec![Supertype::Basic, Supertype::Legendary])
                .subtypes(vec![Plains])
                .build();
            let x = place(&mut g, &d, A, BF);
            let y = place(&mut g, &named("Badlands"), A, BF);
            stage(&mut g, src, false, 1, vec![Target::Object(x)]);
            let p = g
                .current_abilities(src)
                .unwrap()
                .into_iter()
                .filter_map(|a| match a.kind {
                    AbilityKind::Activated(t) => Some(t.effects),
                    _ => None,
                })
                .nth(1)
                .unwrap();
            let r = requirements(&g, &p, A, Some(src), None);
            assert!(r[0].legal_targets.contains(&Target::Object(x)));
            assert!(!r[0].legal_targets.contains(&Target::Object(y)));
            solve(&mut g);
            assert!(g.current_has_supertype(x, Supertype::Snow));
            assert!(g.current_has_supertype(x, Supertype::Legendary));
            stage(&mut g, src, false, 0, vec![Target::Object(x)]);
            solve(&mut g);
            assert!(!g.current_has_supertype(x, Supertype::Snow));
            assert!(g.current_has_supertype(x, Supertype::Basic));
        }
        3412 => {
            let a = land(&mut g, A, &[Plains]);
            let b = land(&mut g, A, &[Island]);
            g.tap(b);
            stage(
                &mut g,
                src,
                false,
                0,
                vec![Target::Object(a), Target::Object(b)],
            );
            let e = g.stack.last().unwrap();
            assert!(
                !ironsmith::game_loop::validate_stack_entry_targets(&g, e)
                    .unwrap()
                    .2
            );
            solve(&mut g);
            assert!(!g.is_tapped(a) && !g.is_tapped(b));
        }
        _ => unreachable!(),
    }
}
fn types(c: &Case) {
    let mut g = game();
    match c.id {
        13195 => {
            place(&mut g, &c.def, A, BF);
            let x = play(&mut g, &named("Mountain"), &mut First);
            g.refresh_continuous_state().unwrap();
            assert!(g.current_has_subtype(x, Plains));
            assert!(!g.current_has_subtype(x, Mountain));
            outputs(&g, x, &[ManaSymbol::White]);
        }
        20817 => {
            let x = land(&mut g, A, &[Gate]);
            let other = land(&mut g, B, &[]);
            place(&mut g, &site("Draw", &[]), A, Zone::Library);
            cast(&mut g, &c.def);
            for s in BASIC {
                assert!(g.current_has_subtype(x, s));
                assert!(!g.current_has_subtype(other, s));
            }
            assert!(g.current_has_subtype(x, Gate));
            outputs(&g, x, &BASIC.map(color));
        }
        38734 => {
            let l = land(&mut g, A, &[Forest]);
            let d = CardDefinitionBuilder::new(CardId::new(), "Fungus")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Saproling])
                .power_toughness(PowerToughness::fixed(1, 1))
                .build();
            let t = place(&mut g, &d, B, BF);
            place(&mut g, &c.def, A, BF);
            for x in [l, t] {
                assert!(g.current_has_card_type(x, Creature) && g.current_has_card_type(x, Land));
                assert!(
                    g.current_has_subtype(x, Forest)
                        && g.current_has_subtype(x, Subtype::Saproling)
                );
            }
        }
        40651 => {
            land(&mut g, B, &[Mountain, Island]);
            let x = place(&mut g, &c.def, A, BF);
            outputs(&g, x, &[ManaSymbol::Red, ManaSymbol::Blue]);
        }
        64509 => {
            let x = land(&mut g, A, &[Plains]);
            let y = land(&mut g, B, &[Island]);
            let src = place(&mut g, &c.def, A, BF);
            assert!(g.current_has_subtype(x, Plains) && g.current_has_subtype(x, Swamp));
            assert!(!g.current_has_subtype(y, Swamp));
            assert_eq!(g.current_power(src), Some(1));
            outputs(&g, x, &[ManaSymbol::White, ManaSymbol::Black]);
        }
        72698 => {
            let src = place(&mut g, &c.def, A, BF);
            stage(&mut g, src, true, 0, vec![]);
            solve(&mut g);
            let x = *g.battlefield.iter().find(|&&i| i != src).unwrap();
            assert!(g.current_has_card_type(x, Land) && g.current_has_subtype(x, Forest));
            assert!(!g.current_has_supertype(x, Supertype::Basic));
            outputs(&g, x, &[ManaSymbol::Green]);
        }
        27354 | 27355 | 49360 => {
            let x = land(&mut g, A, &[Forest, Swamp]);
            let y = land(&mut g, A, &[Subtype::Locus]);
            cast(&mut g, &c.def);
            assert_eq!(g.battlefield.contains(&x), c.id != 49360);
            assert_eq!(g.battlefield.contains(&y), c.id == 49360);
            if c.id == 49360 {
                if c.id == 43992 {
                    assert_eq!(g.battlefield.len(), 2);
                } else {
                    assert_eq!(g.player(A).unwrap().hand.len(), 1);
                }
            }
        }
        40624 => {
            let x = land(&mut g, B, &[]);
            let y = land(&mut g, A, &[]);
            spell(&mut g, c, vec![Target::Player(B)]);
            solve(&mut g);
            assert!(g.is_tapped(x) && !g.is_tapped(y));
        }
        _ => unreachable!(),
    }
}
fn produce(c: &Case) {
    for changed in [false, true] {
        let mut g = game();
        let other = matches!(c.id, 21927 | 23318);
        let d = if c.id == 62331 {
            named(if changed { "Island" } else { "Wastes" })
        } else if c.id == 62330 {
            CardDefinitionBuilder::new(CardId::new(), "Neutral")
                .card_types(vec![Land])
                .supertypes(vec![Supertype::Basic])
                .build()
        } else {
            site("Source", if other { &[Island] } else { &[Gate] })
        };
        let _ = place(&mut g, &d, if other { B } else { A }, BF);
        let src = place(&mut g, &c.def, A, BF);
        if changed && c.id != 62331 {
            place(
                &mut g,
                &named(if other {
                    "Contamination"
                } else {
                    "Urborg, Tomb of Yawgmoth"
                }),
                A,
                BF,
            );
        }
        g.refresh_continuous_state().unwrap();
        g.remove_summoning_sickness(src);
        g.untap(src);
        let i = *mana(&g, src).last().unwrap();
        let result = perform_activate_mana_ability(&mut g, A, src, i, &mut First);
        let pool = &g.player(A).unwrap().mana_pool;
        if other || changed {
            result.unwrap();
            assert_eq!(pool.total(), 1);
            assert_eq!(
                pool.amount(if c.id == 62331 || !changed {
                    ManaSymbol::Blue
                } else {
                    ManaSymbol::Black
                }),
                1
            );
        } else {
            assert_eq!(pool.total(), 0);
        }
    }
}
fn bonus_tap(g: &mut GameState, id: ObjectId, i: usize) {
    tap(g, id, i);
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    ironsmith::game_loop::put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    assert!(
        g.stack.is_empty(),
        "triggered mana abilities must resolve immediately"
    );
}
fn bonus(c: &Case) {
    let mut g = game();
    if c.def.card.is_sorcery() || c.def.card.is_instant() {
        cast(&mut g, &c.def);
    } else {
        place(&mut g, &c.def, A, BF);
    }
    if c.id == 40609 {
        let x = place(&mut g, &named("Simic Growth Chamber"), A, BF);
        let i = mana(&g, x)[0];
        bonus_tap(&mut g, x, i);
        let p = &g.player(A).unwrap().mana_pool;
        assert_eq!(p.total(), 3);
        assert_eq!(p.green + p.blue, 3);
        assert!(p.green > 0 && p.blue > 0);
        return;
    }
    let sub = match c.id {
        26066 => Mountain,
        31059 => Island,
        _ => Swamp,
    };
    let x = land(&mut g, A, &[sub, Forest]);
    let choices = mana(&g, x);
    assert_eq!(choices.len(), 2);
    for i in choices {
        let mut h = g.clone();
        bonus_tap(&mut h, x, i);
        let p = &h.player(A).unwrap().mana_pool;
        assert_eq!(p.total(), 2);
        assert!(p.amount(color(sub)) >= 1);
    }
    let y = place(&mut g, &site(&sub.to_string(), &[Forest]), A, BF);
    let i = mana(&g, y)[0];
    bonus_tap(&mut g, y, i);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
}
fn price(c: &Case) {
    for yes in [true, false] {
        let mut g = game();
        let src = place(
            &mut g,
            &c.def,
            A,
            match c.id {
                34999 | 35000 | 43890 => Zone::Graveyard,
                60386 => Zone::Hand,
                _ => BF,
            },
        );
        match c.id {
            34999 | 35000 => {
                land(&mut g, A, &[Forest, Swamp]);
                if yes {
                    land(&mut g, A, &[Forest, Swamp]);
                }
            }
            43890 => {
                land(&mut g, A, &[]);
                place(
                    &mut g,
                    &site("Second", &[]),
                    A,
                    if yes { BF } else { Zone::Graveyard },
                );
                fund(&mut g, "1g");
            }
            39389 => {
                let d = if yes {
                    site("Delta", &[Island, Swamp])
                } else {
                    named("Darkslick Shores")
                };
                place(&mut g, &d, A, BF);
                fund(&mut g, "ub");
            }
            51382 | 60386 => {
                let d = if yes {
                    site("Wooded tract", &[Forest, Mountain])
                } else {
                    named("Copperline Gorge")
                };
                place(&mut g, &d, A, if c.id == 60386 { Zone::Hand } else { BF });
            }
            _ => unreachable!(),
        }
        let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
        let n = actions
            .iter()
            .filter(|a| {
                matches!(a,LegalAction::ActivateAbility{source,..} if *source==src)
                    || matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==src)
            })
            .count();
        assert_eq!(n > 0, yes);
        if yes && c.id == 39389 {
            assert_eq!(n, 2);
        }
    }
}
fn find(c: &Case) {
    let mut g = game();
    let d = if c.id == 43992 {
        c.def.clone()
    } else {
        site("Dual", &[Swamp, Forest])
    };
    let x = place(&mut g, &d, A, Zone::Library);
    let skip = place(&mut g, &site("Forest", &[Gate]), A, Zone::Library);
    assert!(!g.current_has_supertype(x, Supertype::Basic));
    if c.id == 43992 {
        assert!(g.current_has_subtype(x, Forest));
        let mut h = g.clone();
        let _ = cast(&mut h, &named("Rampant Growth"));
        assert!(h.player(A).unwrap().library.contains(&x));
    }
    let src = if c.id == 43992 {
        place(&mut g, &named("Wood Elves"), A, BF)
    } else {
        place(&mut g, &c.def, A, BF)
    };
    if c.id == 62095 {
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(src).unwrap().optional_costs_paid = paid;
    }
    stage(&mut g, src, c.id != 38969, 0, vec![]);
    solve(&mut g);
    assert!(!g.player(A).unwrap().library.contains(&x));
    assert!(g.player(A).unwrap().library.contains(&skip));
    if c.id == 43992 {
        assert_eq!(g.battlefield.len(), 2);
    } else {
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
    }
}
fn colors(c: &Case) {
    let mut g = game();
    match c.id {
        42927 => {
            let src = place(&mut g, &c.def, A, BF);
            place(&mut g, &named("Plains"), A, BF);
            place(&mut g, &named("Savannah Lions"), A, BF);
            place(&mut g, &named("Forest"), A, Zone::Graveyard);
            fund(&mut g, "w");
            let can = |g: &GameState| {
                ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index:1} if *source==src))
            };
            assert!(!can(&g));
            place(&mut g, &named("Savannah Lions"), A, BF);
            assert!(can(&g));
        }
        10448 => {
            let x = place(&mut g, &named("Badlands"), B, BF);
            let red = place(&mut g, &named("Goblin Guide"), B, BF);
            let src = place(&mut g, &c.def, A, Zone::Stack);
            let r = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(src), None);
            assert!(r[0].legal_targets.contains(&Target::Object(red)));
            assert!(!r[0].legal_targets.contains(&Target::Object(x)));
        }
        52270 => {
            let x = place(&mut g, &named("Badlands"), A, BF);
            let red = place(&mut g, &named("Boros Reckoner"), A, BF);
            cast(&mut g, &c.def);
            assert!(g.battlefield.contains(&x));
            assert!(!g.battlefield.contains(&red));
        }
        2220 => {
            let d = named("Grizzly Bears");
            for _ in 0..4 {
                place(&mut g, &d, A, Zone::Library);
            }
            place(&mut g, &named("Forest"), A, Zone::Library);
            cast(&mut g, &c.def);
            assert_eq!(
                g.object(g.player(A).unwrap().hand[0]).unwrap().name,
                "Forest"
            );
        }
        30017 | 41336 => {
            for right in [false, true] {
                let mut h = game();
                place(&mut h, &named("Grizzly Bears"), A, Zone::Graveyard);
                let n = match (c.id, right) {
                    (30017, true) => "Llanowar Elves",
                    (30017, false) => "Forest",
                    (_, true) => "Dark Ritual",
                    _ => "Swamp",
                };
                let card = place(&mut h, &named(n), A, Zone::Library);
                if c.id == 30017 {
                    let src = place(&mut h, &c.def, A, Zone::Stack);
                    stage(&mut h, src, true, 0, vec![]);
                    solve(&mut h);
                    assert_eq!(h.battlefield.len(), usize::from(right));
                } else {
                    cast(&mut h, &c.def);
                    assert_eq!(h.player(A).unwrap().hand.len(), usize::from(right));
                }
                assert_eq!(h.player(A).unwrap().library.contains(&card), !right);
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "isle" => isle(c),
        "portal" => portal(c),
        "tron" => tron(c),
        "moon" => moon(c),
        "strip" => strip(c),
        "types" => types(c),
        "produce" => produce(c),
        "bonus" => bonus(c),
        "price" => price(c),
        "find" => find(c),
        "color" => colors(c),
        _ => unreachable!(),
    }
}

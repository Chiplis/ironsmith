//! Test actual cast menus by name, player, zone, phase, type and prior actions.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget,
    CardType::*,
    CastingMethod as Method, ChooseSpec, Color, CombatState, DecisionMaker, Effect, EffectContext,
    LegalAction as Action, ManaCost, ManaSymbol as M, ObjectFilter, PlayerFilter, StackEntry, Step,
    Subtype, Target, TotalCost, TriggerQueue, compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{SelectOptionsContext, TargetsContext, TextInputContext},
    declare_attackers,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant::Grantable,
    object::AttachmentTarget,
    triggers::Trigger,
};
const BF: Zone = Zone::Battlefield;
const HAND: Zone = Zone::Hand;
const C: PlayerId = PlayerId(2);
fn named(route: &str, name: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn three() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 4;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn probe(t: CardType, n: u32) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), format!("{t:?}"))
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(n));
    if t == Creature {
        b = b.power_toughness(PowerToughness::fixed(3, 4));
    }
    if matches!(t, Instant | Sorcery) {
        b = b.with_spell_effect(vec![Effect::gain_life(1)]);
    }
    b.build()
}
fn add(g: &mut GameState, d: &CardDefinition, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, p, z)
}
fn field(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    add(g, d, p, BF)
}
fn hand(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    add(g, d, A, HAND)
}
fn card_of(g: &mut GameState, t: CardType) -> ObjectId {
    hand(g, &probe(t, 0))
}
fn fresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
fn actions(g: &GameState, p: PlayerId) -> Vec<Action> {
    compute_legal_actions(g, p).unwrap()
}
fn offers(g: &GameState, p: PlayerId, id: ObjectId) -> Vec<Method> {
    actions(g, p)
        .into_iter()
        .filter_map(|a| match a {
            Action::CastSpell {
                spell_id,
                casting_method,
                ..
            } if spell_id == id => Some(casting_method),
            _ => None,
        })
        .collect()
}
fn can(g: &GameState, id: ObjectId) -> bool {
    !offers(g, A, id).is_empty()
}
fn land(g: &GameState, x: ObjectId) -> bool {
    actions(g, A).contains(&Action::PlayLand { land_id: x })
}
fn activate(g: &GameState, p: PlayerId, x: ObjectId) -> Option<Action> {
    actions(g, p)
        .into_iter()
        .find(|a| matches!(a,Action::ActivateAbility{source,..} if *source==x))
}
fn mana(g: &GameState, x: ObjectId) -> bool {
    actions(g, A)
        .iter()
        .any(|a| matches!(a,Action::ActivateManaAbility{source,..} if *source==x))
}
fn cast(g: &mut GameState, id: ObjectId) -> ObjectId {
    let a = actions(g, A)
        .into_iter()
        .find(|a| matches!(a,Action::CastSpell{spell_id,..} if *spell_id==id))
        .expect("cast offer");
    let key = g.object(id).unwrap().stable_id;
    act(g, A, a, &mut First).unwrap();
    queue(g);
    let x = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(x).unwrap().zone, Zone::Stack);
    x
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn queue(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, t: Vec<Target>) -> ObjectId {
    let id = add(g, d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, p).with_targets(t));
    id
}
fn ability(g: &mut GameState, d: &CardDefinition, p: PlayerId, t: Vec<Target>) {
    let x = field(g, d, p);
    if d.card.name == "Hope of Ghirapur" {
        let mut cs = CombatState::default();
        cs.attackers.push(ironsmith::AttackerInfo {
            creature: x,
            target: AttackTarget::Player(A),
        });
        let events = ironsmith::game_loop::execute_combat_damage_step(g, &cs, false);
        assert!(
            events
                .iter()
                .any(|e| e.source == x && e.target == ironsmith::DamageEventTarget::Player(A))
        );
        assert!(g.source_dealt_combat_damage_to_player_this_turn(x));
        // Preserve the life baseline for the instant cast in response.
        g.player_mut(A).unwrap().life = 20;
    }
    let fx = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(a) => Some(a.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    g.push_to_stack(StackEntry::ability(x, p, fx).with_targets(t));
}
fn move_to_field(g: &mut GameState, id: ObjectId) -> bool {
    let key = g.object(id).unwrap().stable_id;
    let x = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        x,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::SpecificObject(id),
            BF,
            false,
        )],
    ));
    resolve(g);
    g.find_object_by_stable_id(key)
        .is_some_and(|x| g.battlefield.contains(&x))
}
fn equipment(g: &mut GameState) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Activator")
        .card_types(vec![Artifact])
        .with_activated(
            TotalCost::mana(ManaCost::from_generic(1)),
            vec![Effect::gain_life(1)],
        )
        .build();
    field(g, &d, A)
}
struct Name(&'static str);
impl DecisionMaker for Name {
    fn decide_number(&mut self, g: &GameState, c: &ironsmith::decisions::context::NumberContext) -> u32 {
        self.0.parse().unwrap_or_else(|_| First.decide_number(g, c))
    }
    fn decide_text(&mut self, _: &GameState, _: &TextInputContext) -> String {
        self.0.into()
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        c.options
            .iter()
            .filter(|o| o.legal)
            .find(|o| {
                o.description
                    .to_lowercase()
                    .contains(&self.0.to_lowercase())
            })
            .or_else(|| c.options.iter().find(|o| o.legal))
            .map(|o| vec![o.index])
            .unwrap_or_default()
    }
}
fn ban(g: &mut GameState, c: &Case, name: &'static str) {
    if matches!(c.id, 329 | 12828 | 12829 | 22479 | 22483) {
        let d = if matches!(c.id, 22479 | 22483) {
            &c.faces[1]
        } else {
            &c.def
        };
        if c.id == 12828 || c.id == 12829 {
            add(g, &probe(Land, 0), B, Zone::Library);
        }
        let id = add(g, d, B, Zone::Stack);
        let mut e = StackEntry::new(id, B);
        if c.id == 329 {
            e = e.with_chosen_modes(Some(vec![0]));
        }
        g.push_to_stack(e);
        resolve_stack_entry_with(g, &mut Name(name))
            .unwrap()
            .expect_complete();
    } else {
        let src = field(g, &c.def, B);
        g.set_chosen_named_option(src, name.to_string());
    }
    fresh(g)
}
fn split_defs(g: &mut GameState, index: usize) -> (CardDefinition, [&'static str; 2]) {
    let (route, names) = match index {
        1 => (
            "kolvori-god-of-kinship-the-ringhart-crest",
            ["Kolvori, God of Kinship", "The Ringhart Crest"],
        ),
        2 => ("bonecrusher-giant-stomp", ["Bonecrusher Giant", "Stomp"]),
        3 => (
            "blex-vexing-pest-search-for-blex",
            ["Blex, Vexing Pest", "Search for Blex"],
        ),
        _ => ("breaking-entering", ["Breaking", "Entering"]),
    };
    let defs = subject(&json!({"route":route,"faces":names}));
    for d in &defs {
        g.register_linked_face_definition(d);
    }
    (defs[0].clone(), names)
}
fn council(c: &Case) {
    let mut g = game();
    let src = field(&mut g, &c.def, A);
    if c.id == 13522 {
        let (d, names) = split_defs(&mut g, 0);
        let x = hand(&mut g, &d);
        fund(&mut g, "2ubbr");
        let fuse = |g: &GameState| {
            offers(g, A, x)
                .iter()
                .any(|m| matches!(m.origin_method(), Method::Fuse))
        };
        assert!(!fuse(&g));
        g.set_chosen_named_option(src, names[0].into());
        fresh(&mut g);
        assert!(fuse(&g));
        return;
    }
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Council test")
        .card_types(vec![Sorcery])
        .mana_cost(ManaCost::from_symbols(vec![
            M::Generic(if c.id == 13523 { 6 } else { 1 }),
            M::Blue,
            M::Blue,
        ]))
        .with_spell_effect(vec![Effect::gain_life(1)]);
    if c.id == 13521 {
        b = b.kicker(TotalCost::mana(ManaCost::from_generic(2)));
    }
    if c.id == 13523 {
        b = b.overload(ManaCost::from_symbols(vec![M::Generic(2), M::Blue]));
    }
    let x = hand(&mut g, &b.build());
    fund(&mut g, if c.id == 13523 { "u" } else { "uu" });
    assert!(!can(&g, x));
    g.set_chosen_named_option(src, "Council test".into());
    fresh(&mut g);
    assert!(can(&g, x));
    if c.id == 13524 {
        let mut t = g.clone();
        t.player_mut(A).unwrap().mana_pool.blue = 1;
        t.player_mut(A).unwrap().mana_pool.colorless = 3;
        assert!(!can(&t, x));
    }
    if c.id == 13521 {
        fund(&mut g, "1");
    }
    cast(&mut g, x);
    if c.id == 13521 {
        assert!(g.stack[0].optional_costs_paid.was_kicked());
    }
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
}
fn split(c: &Case) {
    let kinds: &[usize] = match c.id {
        329 => &[0, 1],
        45046 => &[1],
        3821 => &[2],
        12154 => &[3],
        _ => &[0],
    };
    for &kind in kinds {
        for ix in 0..2 {
            let mut g = game();
            let (d, names) = split_defs(&mut g, kind);
            let x = hand(&mut g, &d);
            fund(
                &mut g,
                match kind {
                    0 => "4ubbr",
                    1 => "2gg",
                    2 => "2r",
                    _ => "2bbg",
                },
            );
            let before = offers(&g, A, x);
            assert!(before.len() >= 2);
            let linked = matches!(c.id, 3820 | 3821 | 11489);
            if linked {
                let src = field(&mut g, &c.def, B);
                let ex = add(&mut g, &d, A, Zone::Exile);
                g.add_exiled_with_source_link(src, ex);
            } else if matches!(c.id, 12154 | 25544) {
                field(&mut g, &c.def, A);
            } else {
                ban(&mut g, c, names[ix]);
            }
            fresh(&mut g);
            let after = offers(&g, A, x);
            if linked && kind == 0 {
                assert!(after.is_empty());
                continue;
            }
            assert_eq!(after.len(), 1, "{after:?}");
            if kind == 0 {
                let right = matches!(
                    after[0].origin_method(),
                    Method::SplitOtherHalf | Method::SplitOtherHalfPlayFrom { .. }
                );
                assert_eq!(right, c.id != 25544 && ix == 0);
                assert!(!matches!(after[0].origin_method(), Method::Fuse));
            } else {
                cast(&mut g, x);
                assert_eq!(
                    g.object(g.stack[0].object_id).unwrap().name,
                    names[if matches!(kind, 2 | 3) { 1 } else { 1 - ix }]
                );
            }
        }
    }
}
fn enter(g: &mut GameState, c: &Case, p: PlayerId, name: &'static str) -> ObjectId {
    let id = spell(g, &c.def, p, vec![]);
    let key = g.object(id).unwrap().stable_id;
    resolve_stack_entry_with(g, &mut Name(name))
        .unwrap()
        .expect_complete();
    let x = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&x));
    fresh(g);
    x
}
fn names(c: &Case) {
    let mut g = three();
    let beast = named("grizzly-bears", "Grizzly Bears");
    let morph = matches!(c.id, 1579 | 73639);
    let d = if morph {
        named("grim-haruspex", "Grim Haruspex")
    } else {
        beast
    };
    let name = if morph {
        "Grim Haruspex"
    } else {
        "Grizzly Bears"
    };
    let land_card = named("forest", "Forest");
    hand(&mut g, &land_card);
    if c.id == 1577 {
        let src = enter(&mut g, c, B, name);
        assert!(g.chosen_named_option(src).is_none());
        let x = hand(&mut g, &d);
        fund(&mut g, "1g");
        assert!(can(&g, x));
        return;
    }
    let x = hand(&mut g, &d);
    let other = named("llanowar-elves", "Llanowar Elves");
    if c.id == 1578 {
        add(&mut g, &other, C, HAND);
    }
    fund(&mut g, if morph { "3bg" } else { "1gg" });
    assert!(can(&g, x));
    let already = matches!(c.id, 41460 | 45043);
    let old = already.then(|| {
        let id = spell(&mut g, &d, A, vec![]);
        g.object(id).unwrap().stable_id
    });
    let src = enter(&mut g, c, B, name);
    assert_eq!(g.chosen_named_option(src), Some(name));
    assert_eq!(g.stack.len(), usize::from(already));
    if let Some(key) = old {
        resolve(&mut g);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
    }
    let y = hand(&mut g, &other);
    assert!(can(&g, y));
    if morph {
        let opts = offers(&g, A, x);
        assert_eq!(opts.len(), 1);
        assert!(matches!(opts[0].origin_method(), Method::FaceDown));
        let top = add(&mut g, &d, A, Zone::Library);
        let key = g.object(top).unwrap().stable_id;
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::manifest_top_card_of_library(PlayerFilter::You)],
        ));
        resolve(&mut g);
        let id = g.find_object_by_stable_id(key).unwrap();
        assert!(g.battlefield.contains(&id) && g.is_face_down(id));
        return;
    }
    assert!(!can(&g, x));
    let mut t = g.clone();
    assert!(move_to_field(&mut t, x));
    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    fresh(&mut g);
    assert!(can(&g, x));
}
fn chosen(c: &Case) {
    let mut g = game();
    if matches!(c.id, 3246 | 3247) {
        let src = enter(&mut g, c, A, "Sorcery");
        assert!(g.stack.is_empty());
        assert_eq!(g.chosen_card_type(src), Some(Sorcery));
        let x = hand(&mut g, &named("morbid-curiosity", "Morbid Curiosity"));
        fund(&mut g, "1bb");
        assert!(!can(&g, x));
        g.set_chosen_card_type(src, Instant);
        fresh(&mut g);
        assert!(can(&g, x));
        return;
    }
    if matches!(c.id, 34327 | 34328) {
        let src = enter(&mut g, c, B, "Green");
        assert!(g.stack.is_empty());
        assert_eq!(g.chosen_color(src), Some(Color::Green));
        fund(&mut g, "gu");
        for t in [Creature, Instant, Artifact, Enchantment, Sorcery] {
            for color in [M::Green, M::Blue] {
                let mut d = probe(t, 1);
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![color]));
                let x = hand(&mut g, &d);
                assert_eq!(can(&g, x), color == M::Blue);
            }
        }
        return;
    }
    let src = if c.id == 55932 {
        // The number belongs to the as-enters ability pair. Writing the
        // generic named option never establishes that link.
        let src = enter(&mut g, c, B, "4");
        let choices = g.numeric_choice_memory(src);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices.values().next().unwrap().number, 4);
        src
    } else {
        field(&mut g, &c.def, B)
    };
    fresh(&mut g);
    let high = CardDefinitionBuilder::new(CardId::new(), "High")
        .card_types(vec![Sorcery])
        .mana_cost(ManaCost::from_generic(4))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .overload(ManaCost::from_generic(1))
        .build();
    let mut low = probe(Instant, 3);
    low.additional_cost = TotalCost::mana(ManaCost::from_generic(1));
    let x = hand(&mut g, &high);
    let y = hand(&mut g, &low);
    fund(&mut g, "4");
    assert!(!can(&g, x));
    assert!(can(&g, y));
    field(&mut g, &named("helm-of-awakening", "Helm of Awakening"), A);
    fresh(&mut g);
    assert!(!can(&g, x));
    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    fresh(&mut g);
    assert!(can(&g, x));
}
fn linked(c: &Case) {
    let mut g = three();
    let d = probe(Creature, 0);
    let x = hand(&mut g, &d);
    let src = field(&mut g, &c.def, B);
    fresh(&mut g);
    assert!(can(&g, x));
    let ex = add(&mut g, &d, C, Zone::Exile);
    g.add_exiled_with_source_link(src, ex);
    fresh(&mut g);
    assert!(!can(&g, x));
    if c.id == 27848 {
        let y = g.move_object_by_effect(src, Zone::Exile).unwrap();
        g.move_object_by_effect(y, BF).unwrap();
    } else {
        g.move_object_by_effect(ex, Zone::Graveyard).unwrap();
    }
    fresh(&mut g);
    assert!(can(&g, x));
}
struct Aim(bool);
impl DecisionMaker for Aim {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.description.contains("how to pay pip") {
            // Moonhold's hybrid pip is ordered red, white in the definition.
            return vec![usize::from(!self.0)];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
        assert!(c.requirements[0].legal_targets.contains(&Target::Player(A)));
        vec![Target::Player(A)]
    }
}
fn moon(c: &Case) {
    for (pays, red, white) in [
        ("2r", true, false),
        ("2w", false, true),
        ("1rw", true, true),
        ("rrr", true, false),
        ("www", false, true),
    ] {
        let mut g = game();
        let x = card_of(&mut g, Creature);
        let y = card_of(&mut g, Land);
        let old = spell(&mut g, &probe(Creature, 0), A, vec![]);
        let key = g.object(old).unwrap().stable_id;
        let moon = hand(&mut g, &c.def);
        fund(&mut g, pays);
        let a = actions(&g, A)
            .into_iter()
            .find(|a| matches!(a,Action::CastSpell{spell_id,..}if *spell_id==moon))
            .unwrap();
        act(&mut g, A, a, &mut Aim(red)).unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        assert_eq!(g.stack[1].targets, vec![Target::Player(A)]);
        if c.id == 43514 {
            let id = g.stack[1].object_id;
            let duplicate = named("twincast", "Twincast");
            spell(&mut g, &duplicate, A, vec![Target::Object(id)]);
            resolve(&mut g);
            assert_eq!(g.stack.len(), 3);
            resolve(&mut g);
            let mut t = g.clone();
            let source = t.new_object_id();
            t.push_to_stack(StackEntry::ability(
                source,
                A,
                vec![Effect::counter(ChooseSpec::SpecificObject(id))],
            ));
            resolve(&mut t);
            resolve(&mut t);
            fresh(&mut t);
            assert!(can(&t, x) && land(&t, y));
        }
        resolve(&mut g);
        resolve(&mut g);
        fresh(&mut g);
        assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(key).unwrap())
        );
        assert_eq!(can(&g, x), !white);
        assert_eq!(land(&g, y), !red);
        assert!(move_to_field(&mut g, x));
        assert!(move_to_field(&mut g, y));
    }
}
fn lands(c: &Case) {
    let mut g = game();
    let d = named("darksteel-citadel", "Darksteel Citadel");
    let x = hand(&mut g, &d);
    let y = card_of(&mut g, Land);
    if c.id == 39048 {
        for _ in 0..10 {
            field(&mut g, &probe(Land, 0), B);
        }
    }
    let basic = field(&mut g, &named("forest", "Forest"), A);
    assert!(land(&g, x) && land(&g, y));
    match c.id {
        12828 | 22483 | 26728 => ban(&mut g, c, "Darksteel Citadel"),
        27847 => {
            let src = field(&mut g, &c.def, B);
            let ex = add(&mut g, &d, A, Zone::Exile);
            g.add_exiled_with_source_link(src, ex);
        }
        48033 | 48034 => {
            ability(&mut g, &c.def, B, vec![Target::Player(A)]);
            resolve(&mut g);
        }
        60610 | 60611 | 70104 => {
            add(&mut g, &probe(Instant, 0), B, Zone::Library);
            spell(&mut g, &c.def, B, vec![Target::Player(A)]);
            resolve(&mut g);
        }
        _ => {
            field(&mut g, &c.def, A);
        }
    }
    fresh(&mut g);
    let allowed = matches!(c.id, 22483 | 26728 | 27847);
    assert_eq!(land(&g, x), allowed, "artifact land play");
    assert_eq!(land(&g, y), allowed || c.id == 12828, "regular land play");
    assert!(mana(&g, basic));
    let worms = matches!(c.id, 76008 | 76009);
    assert_eq!(
        move_to_field(&mut g, x),
        !worms,
        "effect attempted to put land on battlefield"
    );
    if worms {
        assert!(g.player(A).unwrap().hand.contains(&x));
        let src = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![
                Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
                Effect::gain_life(3),
            ],
        ));
        resolve(&mut g);
        assert_eq!(g.player(A).unwrap().life, 23);
        assert!(g.player(A).unwrap().hand.contains(&x));
    }
    if c.id == 26728 {
        let id = *g
            .battlefield
            .iter()
            .find(|id| g.object(**id).unwrap().name == "Darksteel Citadel")
            .unwrap();
        g.push_to_stack(StackEntry::ability(
            id,
            A,
            vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(B))],
        ));
        resolve(&mut g);
        assert_eq!(g.player(B).unwrap().life, 20);
    }
}
fn grant(g: &mut GameState, z: Zone, t: CardType) {
    let src = g.new_object_id();
    g.effect_store
        .grant_registry
        .grant_to_filter_until_end_of_turn(
            ObjectFilter::default().with_type(t),
            z,
            A,
            Grantable::play_from(),
            src,
            g.turn.turn_number,
        );
}
fn nonhand(c: &Case) {
    let zones: &[Zone] = match c.id {
        28224 | 28227 | 74722 | 74724 => &[Zone::Library, Zone::Graveyard],
        61066 => &[Zone::Graveyard, Zone::Exile],
        _ => &[Zone::Graveyard],
    };
    for &z in zones {
        let mut g = game();
        if z == Zone::Library {
            // Library permissions apply to the top card. Give each probe
            // its own library rather than checking three different tops.
            for ty in [Sorcery, Creature, Land] {
                let mut game = game();
                field(&mut game, &named("future-sight", "Future Sight"), A);
                let id = add(&mut game, &probe(ty, 0), A, z);
                fresh(&mut game);
                let offer = |g: &GameState| if ty == Land { land(g, id) } else { can(g, id) };
                assert!(offer(&game), "baseline Future Sight permission for {ty:?}");
                field(&mut game, &c.def, B);
                fresh(&mut game);
                assert_eq!(offer(&game), ty == Land);
                if matches!(c.id, 28224 | 74722) && ty == Sorcery {
                    let ex = game.move_object_by_effect(id, Zone::Exile).unwrap();
                    grant(&mut game, Zone::Exile, Sorcery);
                    cast(&mut game, ex);
                    assert_eq!(
                        game.cast_origin_snapshot(game.stack[0].object_id)
                            .unwrap()
                            .zone,
                        Zone::Exile
                    );
                }
            }
            continue;
        }
        let non = add(&mut g, &probe(Sorcery, 0), A, z);
        let body = add(&mut g, &probe(Creature, 0), A, z);
        let l = add(&mut g, &probe(Land, 0), A, z);
        for t in [Land, Sorcery, Creature] {
            grant(&mut g, z, t);
        }
        let unearth = add(
            &mut g,
            &named("fatestitcher", "Fatestitcher"),
            A,
            Zone::Graveyard,
        );
        fund(&mut g, "u");
        assert!(can(&g, non) && can(&g, body) && land(&g, l));
        assert!(activate(&g, A, unearth).is_some());
        field(&mut g, &c.def, B);
        fresh(&mut g);
        assert!(!can(&g, non));
        assert_eq!(can(&g, body), c.id == 61066);
        assert!(land(&g, l));
        assert_eq!(
            activate(&g, A, unearth).is_some(),
            !matches!(c.id, 3811 | 3812)
        );
        if c.id == 74724 {
            assert!(move_to_field(&mut g, l));
        }
        if matches!(c.id, 28224 | 37731 | 74722) {
            let ex = g.move_object_by_effect(non, Zone::Exile).unwrap();
            grant(&mut g, Zone::Exile, Sorcery);
            cast(&mut g, ex);
            assert_eq!(
                g.cast_origin_snapshot(g.stack[0].object_id).unwrap().zone,
                Zone::Exile
            );
        }
    }
}
fn entry(c: &Case) {
    if c.id == 28226 {
        for blocked in [true, false] {
            let mut g = game();
            if blocked {
                field(&mut g, &c.def, B);
            }
            let card = add(&mut g, &probe(Instant, 0), A, Zone::Library);
            let key = g.object(card).unwrap().stable_id;
            let src = g.new_object_id();
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![Effect::manifest_top_card_of_library(PlayerFilter::You)],
            ));
            resolve(&mut g);
            let now = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(now).unwrap().zone,
                if blocked { Zone::Library } else { BF }
            );
        }
        return;
    }
    for z in [Zone::Graveyard, Zone::Library] {
        if z == Zone::Library && matches!(c.id, 37732 | 61067) {
            continue;
        }
        for (d, yes) in [
            (
                named("sculpting-steel", "Sculpting Steel"),
                matches!(c.id, 28225 | 37732),
            ),
            (named("phyrexian-metamorph", "Phyrexian Metamorph"), false),
            (probe(Land, 0), c.id != 61067),
        ] {
            let mut g = game();
            let mut both = probe(Creature, 1);
            both.card.card_types.push(Artifact);
            field(&mut g, &both, A);
            let x = add(&mut g, &d, A, z);
            let mut t = g.clone();
            assert!(move_to_field(&mut t, x));
            field(&mut g, &c.def, B);
            fresh(&mut g);
            assert_eq!(move_to_field(&mut g, x), yes);
        }
        if c.id == 74723 {
            let mut g = game();
            let (d, _) = split_defs(&mut g, 3);
            field(&mut g, &c.def, B);
            let x = add(&mut g, &d, A, z);
            assert!(!move_to_field(&mut g, x));
        }
    }
}
fn creatures(c: &Case) {
    if c.id == 74239 {
        for t in [Creature, Artifact, Enchantment, Land] {
            let mut g = game();
            field(&mut g, &c.def, B);
            if t == Artifact {
                field(&mut g, &probe(t, 0), A);
            }
            let x = card_of(&mut g, t);
            let allowed = |g: &GameState| if t == Land { land(g, x) } else { can(g, x) };
            assert!(allowed(&g));
            field(&mut g, &probe(t, 0), A);
            fresh(&mut g);
            assert!(!allowed(&g));
            field(&mut g, &probe(t, 0), B);
            fresh(&mut g);
            assert!(allowed(&g));
        }
        return;
    }
    let mut g = game();
    field(&mut g, &c.def, A);
    fresh(&mut g);
    if matches!(c.id, 13308 | 13309) {
        let d = CardDefinitionBuilder::new(CardId::new(), "Twin")
            .card_types(vec![Creature])
            .power_toughness(PowerToughness::fixed(1, 1))
            .mana_cost(ManaCost::new())
            .flash()
            .build();
        let x = hand(&mut g, &d);
        let y = hand(&mut g, &d);
        cast(&mut g, x);
        assert!(can(&g, y));
        resolve(&mut g);
        fresh(&mut g);
        assert!(!can(&g, y));
        assert!(move_to_field(&mut g, y));
        return;
    }
    for extra in [None, Some(Artifact), Some(Enchantment)] {
        let mut d = probe(Creature, 0);
        if let Some(t) = extra {
            d.card.card_types.push(t);
        }
        let x = hand(&mut g, &d);
        assert!(!can(&g, x));
        assert!(move_to_field(&mut g, x));
    }
    let instant = card_of(&mut g, Instant);
    assert!(can(&g, instant));
    let src = g.new_object_id();
    let n = g.battlefield.len();
    g.push_to_stack(StackEntry::ability(
        src,
        A,
        vec![Effect::create_tokens(probe(Creature, 0), 1)],
    ));
    resolve(&mut g);
    assert_eq!(g.battlefield.len(), n + 1);
    g.turn.active_player = B;
    g.turn.priority_player = Some(B);
    let x = add(&mut g, &probe(Creature, 0), B, HAND);
    assert_eq!(!offers(&g, B, x).is_empty(), !matches!(c.id, 866 | 867));
}
fn silence(c: &Case) {
    let mut g = three();
    let revel = matches!(c.id, 24160..=24162);
    let render = matches!(c.id, 53099..=53101);
    let permission = c.id == 48505;
    let x = card_of(&mut g, Instant);
    let y = card_of(&mut g, Creature);
    let l = card_of(&mut g, Land);
    let skill = equipment(&mut g);
    let forest = field(&mut g, &named("forest", "Forest"), A);
    fund(&mut g, "1");
    let cycle = hand(&mut g, &named("street-wraith", "Street Wraith"));
    if c.id == 53101 {
        let id = hand(&mut g, &c.def);
        fund(&mut g, "wuu");
        assert!(!can(&g, id));
        spell(&mut g, &probe(Instant, 0), B, vec![]);
        assert!(can(&g, id));
        return;
    }
    let blink = named("grizzly-bears", "Grizzly Bears");
    let witness = hand(&mut g, &blink);
    fund(&mut g, "g");
    let old = spell(&mut g, &probe(Creature, 0), A, vec![]);
    let key = g.object(old).unwrap().stable_id;
    match c.id {
        12829 => {
            let _other = spell(&mut g, &blink, A, vec![]);
            ban(&mut g, c, "Grizzly Bears");
            resolve(&mut g);
            resolve(&mut g);
            fresh(&mut g);
            assert!(!can(&g, witness));
            assert!(
                g.battlefield
                    .iter()
                    .any(|o| g.object(*o).unwrap().name == "Grizzly Bears")
            );
            return;
        }
        31431 | 31433 | 51980 => {
            let t = if c.id == 51980 {
                vec![]
            } else {
                vec![Target::Player(A)]
            };
            ability(&mut g, &c.def, B, t);
        }
        53099 | 53100 | 48505 => {
            let id = spell(&mut g, &probe(Instant, 0), A, vec![]);
            spell(&mut g, &c.def, B, vec![Target::Object(id)]);
        }
        _ => {
            add(&mut g, &probe(Land, 0), B, Zone::Library);
            let t = if matches!(c.id, 10372 | 47196 | 47197) {
                vec![Target::Player(A)]
            } else {
                vec![]
            };
            spell(&mut g, if revel { &c.faces[1] } else { &c.def }, B, t);
        }
    }
    assert!(can(&g, x));
    let response = card_of(&mut g, Instant);
    cast(&mut g, response);
    resolve(&mut g);
    assert_eq!(g.player(A).unwrap().life, 21);
    resolve(&mut g);
    assert_eq!(g.stack.len(), 1);
    resolve(&mut g);
    fresh(&mut g);
    assert!(
        g.battlefield
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
    assert_eq!(can(&g, x), c.id == 10372);
    assert_eq!(can(&g, y), matches!(c.id, 31431 | 31433 | 48505 | 51980));
    assert!(land(&g, l));
    assert!(mana(&g, forest));
    assert!(activate(&g, A, skill).is_some());
    if revel {
        // Current text stops loyalty abilities only. Ordinary nonmana
        // activated abilities remain legal.
        let mut without = game();
        let walker = named("ajani-goldmane", "Ajani Goldmane");
        let w = field(&mut without, &walker, A);
        assert!(activate(&without, A, w).is_some());
        let w = field(&mut g, &walker, A);
        fresh(&mut g);
        assert!(activate(&g, A, w).is_none());
    }
    if matches!(c.id, 47197 | 53100 | 59121) {
        assert!(activate(&g, A, cycle).is_some());
    }
    if permission || render {
        let other = add(&mut g, &probe(Instant, 0), C, HAND);
        g.turn.priority_player = Some(C);
        assert_eq!(offers(&g, C, other).is_empty(), permission);
    }
}
fn turn(c: &Case) {
    let mut g = game();
    if c.id == 54557 || c.id == 54558 {
        fund(&mut g, "2r");
        let x = hand(&mut g, &c.def);
        let y = card_of(&mut g, Land);
        assert!(can(&g, x) && land(&g, y));
        let mut t = g.clone();
        act(&mut t, A, Action::PlayLand { land_id: y }, &mut First).unwrap();
        assert!(!can(&t, x));
        let key = g.object(x).unwrap().stable_id;
        cast(&mut g, x);
        resolve(&mut g);
        fresh(&mut g);
        assert!(!land(&g, y));
        let src = g.find_object_by_stable_id(key).unwrap();
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        fresh(&mut g);
        assert!(land(&g, y));
        return;
    }
    let x = hand(&mut g, &c.def);
    fund(&mut g, if c.id < 40000 { "uu" } else { "ww" });
    for n in 1..=4 {
        g.turn.turn_number = 12;
        g.turn_store.turns_taken.insert(A, n);
        assert_eq!(can(&g, x), n == 4);
    }
    g.turn_store.turns_taken.insert(A, 2);
    g.turn_store.turns_taken.insert(B, 2);
    g.turn.turn_number = 4;
    g.turn.active_player = B;
    assert!(!can(&g, x));
    field(&mut g, &named("vedalken-orrery", "Vedalken Orrery"), A);
    fresh(&mut g);
    cast(&mut g, x);
}
fn history(c: &Case) {
    let phy = matches!(c.id, 48854..=48856);
    for prior in [false, true] {
        let mut g = game();
        let first = card_of(&mut g, Instant);
        let already = prior.then(|| cast(&mut g, first));
        let src = field(&mut g, &c.def, A);
        fresh(&mut g);
        let id = already.unwrap_or_else(|| cast(&mut g, first));
        let marker = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            marker,
            B,
            vec![Effect::counter(ChooseSpec::SpecificObject(id))],
        ));
        resolve(&mut g);
        fresh(&mut g);
        let next = card_of(&mut g, Artifact);
        assert!(!can(&g, next));
        if phy {
            let fake = CardDefinitionBuilder::new(CardId::new(), "Phyrexian counterfeit")
                .card_types(vec![Creature])
                .subtypes(vec![Subtype::Goblin])
                .mana_cost(ManaCost::new())
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            let y = hand(&mut g, &fake);
            assert!(!can(&g, y));
            let mut real = probe(Creature, 0);
            real.card.subtypes.push(Subtype::Phyrexian);
            for _ in 0..2 {
                let z = hand(&mut g, &real);
                cast(&mut g, z);
                resolve(&mut g);
            }
        }
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        fresh(&mut g);
        assert!(can(&g, next));
    }
    if c.id == 48856 {
        let mut g = game();
        let x = hand(&mut g, &c.def);
        fund(&mut g, "2w");
        cast(&mut g, x);
        resolve(&mut g);
        fresh(&mut g);
        let y = card_of(&mut g, Instant);
        cast(&mut g, y);
    }
}
fn arbiter(c: &Case) {
    for owner in [A, B] {
        for late in [false, true] {
            let mut g = game();
            let src = (!late).then(|| field(&mut g, &c.def, owner));
            let x = creature(&mut g, "Attacker", 2, 3);
            g.remove_summoning_sickness(x);
            let probe_spell = card_of(&mut g, Instant);
            let skill = equipment(&mut g);
            fund(&mut g, "1");
            let l = card_of(&mut g, Land);
            let attack = |g: &mut GameState| {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::DeclareAttackers);
                fresh(g);
                declare_attackers(
                    g,
                    &mut CombatState::default(),
                    vec![(x, AttackTarget::Player(B))],
                )
                .is_ok()
            };
            let mut t = g.clone();
            assert!(attack(&mut t));
            if late {
                field(&mut t, &c.def, owner);
            }
            t.turn.phase = Phase::NextMain;
            t.turn.step = None;
            fresh(&mut t);
            assert_eq!(can(&t, probe_spell), owner == A);
            assert!(land(&t, l) && activate(&t, A, skill).is_some());
            cast(&mut g, probe_spell);
            resolve(&mut g);
            let src = src.unwrap_or_else(|| field(&mut g, &c.def, owner));
            let mut check = g.clone();
            assert_eq!(attack(&mut check), owner == A);
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            assert!(attack(&mut g));
        }
    }
}
fn abilities(c: &Case) {
    let mut g = game();
    match c.id {
        1167 => {
            for p in [A, B] {
                let mut g = game();
                g.turn.active_player = p;
                let src = field(&mut g, &c.def, A);
                for _ in 0..2 {
                    field(&mut g, &probe(Land, 0), A);
                    add(&mut g, &probe(Creature, 0), A, Zone::Library);
                }
                let a = activate(&g, A, src).unwrap();
                act(&mut g, A, a, &mut First).unwrap();
                resolve(&mut g);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
                assert!(activate(&g, A, src).is_none());
            }
        }
        5379 => {
            let skill = equipment(&mut g);
            fund(&mut g, "1");
            field(&mut g, &c.def, B);
            g.turn.phase = Phase::Combat;
            g.turn.step = Some(Step::BeginCombat);
            fresh(&mut g);
            let x = card_of(&mut g, Instant);
            assert!(!can(&g, x));
            let a = activate(&g, A, skill).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().life, 21);
        }
        12853 => {
            let src = field(&mut g, &c.def, A);
            let x = creature(&mut g, "First", 1, 1);
            let y = creature(&mut g, "Second", 1, 1);
            let response = add(&mut g, &probe(Instant, 0), B, HAND);
            let allowed = |g: &GameState| {
                let mut t = g.clone();
                t.turn.priority_player = Some(B);
                !offers(&t, B, response).is_empty()
            };
            assert!(allowed(&g));
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(x)));
            fresh(&mut g);
            assert!(!allowed(&g));
            let fx = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Activated(a) => Some(a.effects.clone()),
                    _ => None,
                })
                .unwrap();
            g.push_to_stack(StackEntry::ability(src, A, fx).with_targets(vec![Target::Object(y)]));
            assert!(!allowed(&g));
            resolve(&mut g);
            fresh(&mut g);
            assert!(!allowed(&g));
            assert_eq!(
                g.object(src).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
        }
        28262 | 44152 => {
            g.turn.active_player = B;
            let skill = equipment(&mut g);
            fund(&mut g, "1");
            assert!(activate(&g, A, skill).is_some());
            let cycle = hand(&mut g, &named("street-wraith", "Street Wraith"));
            let source = field(&mut g, &c.def, B);
            fresh(&mut g);
            assert!(activate(&g, A, skill).is_none());
            assert!(activate(&g, A, cycle).is_some());
            if c.id == 28262 {
                let d = CardDefinitionBuilder::new(CardId::new(), "Watcher")
                    .card_types(vec![Creature])
                    .power_toughness(PowerToughness::fixed(2, 2))
                    .flying()
                    .with_trigger(Trigger::you_draw_card(), vec![Effect::gain_life(1)])
                    .build();
                let x = field(&mut g, &d, A);
                add(&mut g, &probe(Land, 0), A, Zone::Library);
                g.push_to_stack(StackEntry::ability(
                    source,
                    A,
                    vec![Effect::target_draws(1, PlayerFilter::You)],
                ));
                resolve(&mut g);
                queue(&mut g);
                assert_eq!(g.stack.last().unwrap().object_id, x);
                assert!(g.current_has_static_ability_id(
                    x,
                    ironsmith::static_abilities::StaticAbilityId::Flying
                ));
            }
        }
        45910 | 45911 => {
            let x = hand(&mut g, &c.def);
            fund(&mut g, "4");
            assert!(activate(&g, A, x).is_none());
            let src = field(&mut g, &c.def, A);
            let non = card_of(&mut g, Instant);
            fresh(&mut g);
            assert!(!can(&g, non));
            let a = activate(&g, A, src).unwrap();
            act(&mut g, A, a, &mut First).unwrap();
            resolve(&mut g);
            fresh(&mut g);
            assert!(can(&g, non));
            assert!(activate(&g, A, src).is_none());
            g.effect_store.continuous_effects.cleanup_end_of_turn();
            fresh(&mut g);
            assert!(activate(&g, A, src).is_some());
        }
        _ => unreachable!(),
    }
}
fn lavinia(c: &Case) {
    let mut g = game();
    let src = field(&mut g, &c.def, B);
    if c.id == 38145 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Expensive")
            .card_types(vec![Sorcery])
            .mana_cost(ManaCost::from_generic(3))
            .flashback(ManaCost::new())
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build();
        let x = add(&mut g, &d, A, Zone::Graveyard);
        for n in 1..=3 {
            field(&mut g, &probe(Land, 0), A);
            fresh(&mut g);
            assert_eq!(can(&g, x), n == 3);
        }
        return;
    }
    if c.id == 38147 {
        for paid in [false, true] {
            let mut t = g.clone();
            let mut d = probe(Creature, 4);
            if paid {
                d.additional_cost = TotalCost::mana(ManaCost::from_generic(1));
            }
            add(&mut t, &d, A, Zone::Exile);
            fund(&mut t, "4");
            ironsmith::execute_effect(
                &mut t,
                &Effect::may_cast_matching_spell_without_paying_mana_cost(
                    PlayerFilter::You,
                    ObjectFilter::nonland(),
                    Zone::Exile,
                ),
                &mut EffectContext::new(src, A, &mut First),
            )
            .unwrap();
            queue(&mut t);
            assert_eq!(
                t.player(A).unwrap().mana_pool.total(),
                if paid { 3 } else { 4 }
            );
            assert_eq!(t.stack.len(), if paid { 1 } else { 2 });
        }
        return;
    }
    let watch = CardDefinitionBuilder::new(CardId::new(), "Watch")
        .card_types(vec![Enchantment])
        .with_trigger(
            Trigger::spell_cast(None, PlayerFilter::You),
            vec![Effect::gain_life(1)],
        )
        .build();
    field(&mut g, &watch, A);
    let x = card_of(&mut g, Creature);
    let key = g.object(x).unwrap().stable_id;
    cast(&mut g, x);
    assert_eq!(g.stack.len(), 3);
    assert_eq!(g.turn_store.turn_history.spells_cast_by_player(A), 1);
    resolve(&mut g);
    resolve(&mut g);
    assert!(g.stack.is_empty());
    assert_eq!(g.player(A).unwrap().life, 21);
    assert!(
        g.player(A)
            .unwrap()
            .graveyard
            .contains(&g.find_object_by_stable_id(key).unwrap())
    );
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "council" => council(c),
        "split" => split(c),
        "names" => names(c),
        "chosen" => chosen(c),
        "linked" => linked(c),
        "moon" => moon(c),
        "lands" => lands(c),
        "nonhand" => nonhand(c),
        "entry" => entry(c),
        "creatures" => creatures(c),
        "silence" => silence(c),
        "turn" => turn(c),
        "history" => history(c),
        "arbiter" => arbiter(c),
        "abilities" => abilities(c),
        "lavinia" => lavinia(c),
        _ => panic!("unknown exclusions scenario"),
    }
}

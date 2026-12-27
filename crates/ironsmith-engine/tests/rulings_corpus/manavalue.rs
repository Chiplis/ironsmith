//! Clause-level tests. Expectations come from independently counted printed
//! symbols in the selector. Exercise both a live effect and LKI snapshots.
use super::*;
use ironsmith::{ChooseSpec, EffectContext, StackEntry, UnifiedObjectSnapshot, Value};

fn check(g: &GameState, source: ObjectId, id: ObjectId, expected: u32) {
    let value = Value::ManaValueOf(Box::new(ChooseSpec::SpecificObject(id)));
    let live = ironsmith::effects::helpers::resolve_value(
        g,
        &value,
        &EffectContext::new_default(source, A),
    )
    .unwrap();
    let snapshot = UnifiedObjectSnapshot::from_object_id(g, id).unwrap();
    assert_eq!(
        live, expected as i32,
        "live {} in {:?}",
        snapshot.name, snapshot.zone
    );
    assert_eq!(
        snapshot.mana_value(),
        expected,
        "snapshot {} in {:?}",
        snapshot.name,
        snapshot.zone
    );
}

fn stacked(g: &mut GameState, def: &CardDefinition, x: Option<u32>) -> ObjectId {
    let id = g.create_object_from_definition(def, A, Zone::Stack);
    let mut e = StackEntry::new(id, A);
    e.x_value = x;
    g.push_to_stack(e);
    g.object_mut(id).unwrap().x_value = x;
    id
}

const CARD_ZONES: [Zone; 4] = [Zone::Library, Zone::Hand, Zone::Graveyard, Zone::Exile];

fn variable(c: &Case, instant: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Double X").mana_cost(
        ironsmith::ManaCost::from_pips(vec![
            vec![ironsmith::ManaSymbol::X],
            vec![ironsmith::ManaSymbol::X],
            vec![ironsmith::ManaSymbol::Blue],
        ]),
    );
    b = if instant {
        b.card_types(vec![CardType::Instant])
    } else {
        b.card_types(vec![CardType::Artifact, CardType::Creature])
            .subtypes(vec![ironsmith::types::Subtype::Elemental])
            .power_toughness(PowerToughness::fixed(1, 1))
    };
    let def = b.build();
    let id = stacked(&mut g, &def, Some(4));
    check(&g, src, id, 9);
    if !instant {
        // The permanent may still remember X for its own abilities.
        let permanent = g.create_object_from_definition(&def, A, Zone::Battlefield);
        g.object_mut(permanent).unwrap().x_value = Some(4);
        check(&g, src, permanent, 1);
    }
    for zone in CARD_ZONES {
        let card = g.create_object_from_definition(&def, A, zone);
        check(&g, src, card, 1);
    }
}

// These assertions concern the post-payment object. They do not verify
// whether the caster could pay the cost or the alternative-cost procedure.
fn payment(c: &Case, kind: &str, mv: u32, xs: u32) {
    let mut g = game();
    let spell = stacked(&mut g, &c.def, (xs > 0).then_some(3));
    let expected = mv + xs * 3;
    let spent = match kind {
        "free" => 0,
        "increase" => expected + 2,
        "phyrexian" | "reduced" => expected.checked_sub(1).unwrap(),
        _ => unreachable!(),
    };
    let object = g.object_mut(spell).unwrap();
    object.caster_mana_spent_to_cast = Some(spent);
    // Preserve the colored pips, paying one Phyrexian pip in life or
    // reducing the generic component by one as appropriate.
    let pool = &mut object.mana_spent_to_cast;
    let mut life = kind == "phyrexian";
    if kind != "free" {
        for pip in c.def.card.mana_cost.as_ref().unwrap().pips() {
            if life
                && pip
                    .iter()
                    .any(|p| matches!(p, ironsmith::ManaSymbol::Life(_)))
            {
                life = false;
                continue;
            }
            if let Some(symbol) = pip
                .iter()
                .find(|p| !matches!(p, ironsmith::ManaSymbol::Life(_)))
            {
                pool.add(*symbol, 1);
            }
        }
        assert!(!life);
        pool.colorless += u64::from(
            spent
                .checked_sub(pool.total())
                .expect("colored mana exceeds payment"),
        );
    }
    assert_eq!(pool.total(), spent);
    check(&g, spell, spell, expected);
    let grave = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    check(&g, spell, grave, mv);
}

fn linked(c: &Case, kind: &str, values: &[u32]) {
    let [front, back] = c.faces.as_slice() else {
        panic!("expected two catalog faces")
    };
    let [left, lx, right, rx] = *values else {
        panic!("expected fixed and variable cost per face")
    };
    let mut g = game();
    g.register_linked_face_definition(front);
    g.register_linked_face_definition(back);
    let split = matches!(kind, "split" | "fuse" | "room");
    for zone in CARD_ZONES {
        let id = g.create_object_from_definition(front, A, zone);
        check(&g, id, id, if split { left + right } else { left });
        if kind == "prepare" {
            assert!(g.current_has_card_type(id, CardType::Creature));
        }
        if matches!(kind, "prepare" | "adventure") {
            for ty in [CardType::Instant, CardType::Sorcery] {
                assert_eq!(
                    g.current_has_card_type(id, ty),
                    front.card.card_types.contains(&ty)
                );
            }
        }
    }
    if kind == "transform" {
        let id = g.create_object_from_definition(front, A, Zone::Battlefield);
        check(&g, id, id, left);
        g.object_mut(id).unwrap().apply_definition_face(back);
        assert!(g.object(id).unwrap().mana_cost.is_none());
        check(&g, id, id, left);
        return;
    }
    for (face, mv, xs) in [(front, left, lx), (back, right, rx)] {
        if !face.card.card_types.contains(&CardType::Land) {
            let spell = stacked(&mut g, face, (xs > 0).then_some(3));
            check(&g, spell, spell, mv + xs * 3);
        }
        if matches!(kind, "modal" | "room")
            && !face
                .card
                .card_types
                .iter()
                .any(|t| matches!(t, CardType::Instant | CardType::Sorcery))
        {
            let id = g.create_object_from_definition(face, A, Zone::Battlefield);
            check(&g, id, id, mv);
        }
    }
    if kind == "fuse" {
        let id = stacked(&mut g, front, None);
        g.object_mut(id)
            .unwrap()
            .apply_fused_split_spell_overlay(back);
        check(&g, id, id, left + right);
    }
    if kind == "room" {
        let id = g.create_object_from_definition(front, A, Zone::Battlefield);
        g.object_mut(id)
            .unwrap()
            .apply_fused_split_spell_overlay(back);
        g.mark_room_fully_unlocked(id);
        check(&g, id, id, left + right);
    }
}

pub(super) fn run(c: &Case) {
    let mut parts = c.scenario.split(':');
    let kind = parts.next().unwrap();
    let values = parts.map(|s| s.parse::<u32>().unwrap()).collect::<Vec<_>>();
    match kind {
        "x-zero" | "x-spell" => variable(c, false),
        "x-noncreature" => variable(c, true),
        "free" | "increase" | "phyrexian" | "reduced" => payment(c, kind, values[0], values[1]),
        "modal" | "transform" | "split" | "fuse" | "room" | "adventure" | "prepare" => {
            linked(c, kind, &values)
        }
        _ => panic!("unknown mana value scenario {kind}"),
    }
}

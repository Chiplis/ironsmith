//! Exercise the named continuous effect, then change the qualifying set.
use super::*;
use ironsmith::{
    AbilityKind, Color, DecisionMaker, ManaCost, ManaSymbol, StackEntry, StaticAbility, Subtype,
    Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::SelectOptionsContext,
    game_loop::{check_and_apply_sbas, resolve_stack_entry_with},
    object::AttachmentTarget,
    static_abilities::StaticAbilityId,
};
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let s = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(s, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn base(g: &GameState, id: ObjectId) -> (i32, i32) {
    let x = g.object(id).unwrap();
    (x.power().unwrap(), x.toughness().unwrap())
}
fn pt(g: &GameState, id: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.calculated_power(id), g.calculated_toughness(id)),
        (Some(p), Some(t)),
        "object {id:?}"
    );
}
fn body(types: &[Subtype]) -> CardDefinitionBuilder {
    CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .subtypes(types.to_vec())
        .power_toughness(PowerToughness::fixed(3, 8))
}
fn unit(g: &mut GameState, p: PlayerId, types: &[Subtype]) -> ObjectId {
    g.create_object_from_definition(&body(types).build(), p, Zone::Battlefield)
}
fn attach(g: &mut GameState, id: ObjectId, host: ObjectId) {
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
    g.refresh_continuous_state().unwrap();
}
fn drop_card(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn program(g: &GameState, src: ObjectId, active: bool, last: bool) -> StackEntry {
    let mut entries = g
        .current_abilities(src)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let p = match a.kind {
                AbilityKind::Activated(a) if active => a.effects,
                AbilityKind::Triggered(a) if !active => a.effects,
                _ => return None,
            };
            let obj = g.object(src).unwrap();
            Some(
                StackEntry::ability(src, A, p)
                    .with_ability_index(i)
                    .with_source_info(obj.stable_id, obj.name.to_string()),
            )
        });
    if last { entries.last() } else { entries.next() }.unwrap()
}
fn riot(c: &Case) {
    struct Haste;
    impl DecisionMaker for Haste {
        fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
            if let Some(x) = c
                .options
                .iter()
                .find(|a| a.legal && a.description.to_lowercase().contains("haste"))
            {
                return vec![x.index];
            }
            c.options
                .iter()
                .filter(|x| x.legal)
                .take(c.min)
                .map(|x| x.index)
                .collect()
        }
    }
    let mut g = game();
    let grant = matches!(c.name.as_str(), "Rhythm of the Wild" | "Uncivil Unrest")
        .then(|| g.create_object_from_definition(&c.def, A, Zone::Battlefield));
    let d = if grant.is_some() {
        body(&[]).build()
    } else {
        c.def.clone()
    };
    let x = g.create_object_from_definition(&d, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    resolve_stack_entry_with(&mut g, &mut Haste)
        .unwrap()
        .expect_complete();
    let id = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&id));
    assert_eq!(
        g.counter_count(id, CounterType::PlusOnePlusOne),
        if c.name == "Arcbound Slasher" { 4 } else { 0 }
    );
    assert!(g.object_has_ability(id, &StaticAbility::haste()));
    if let Some(lord) = grant {
        drop_card(&mut g, lord);
    }
    g.next_turn();
    g.set_current_controller(id, B).unwrap();
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_ability(id, &StaticAbility::haste()));
}
fn haste(g: &mut GameState, src: ObjectId) {
    let own = unit(g, A, &[]);
    let enemy = unit(g, B, &[]);
    for id in [src, own, enemy] {
        assert_eq!(
            g.object_has_ability(id, &StaticAbility::haste()),
            id != enemy
        );
    }
    drop_card(g, src);
    assert!(!g.object_has_ability(own, &StaticAbility::haste()));
}
fn lord(g: &mut GameState, id: ObjectId, c: &Case) {
    use Subtype::*;
    let name = c.name.as_str();
    if matches!(name, "Stoneforge Masterwork" | "Coat of Arms") {
        let host = unit(g, A, &[Elf, Warrior]);
        let both = name == "Coat of Arms";
        if !both {
            attach(g, id, host);
        }
        let other = unit(g, A, &[Elf, Warrior]);
        pt(g, host, 4, 9);
        let opp = unit(g, B, &[Elf]);
        let n = i32::from(both);
        pt(g, host, 4 + n, 9 + n);
        drop_card(g, opp);
        pt(g, host, 4, 9);
        g.mark_damage(host, 8);
        check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
        assert!(g.battlefield.contains(&host));
        drop_card(g, other);
        pt(g, host, 3, 8);
        check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
        assert!(!g.battlefield.contains(&host));
        return;
    }
    let (types, dp, dt, own, global) = match name {
        "Anaba Spirit Crafter" => (vec![Minotaur], 1, 0, true, true),
        "Biowaste Blob" => (vec![Ooze], 1, 1, true, false),
        "Death Baron" => (vec![Zombie, Skeleton], 1, 1, false, false),
        "Elvish Champion" => (vec![Elf], 1, 1, false, true),
        "Goblin King" => (vec![Goblin], 1, 1, false, true),
        "Lord of the Undead" => (vec![Zombie], 1, 1, false, true),
        "Muscle Sliver" | "Sinew Sliver" => (vec![Sliver], 1, 1, true, true),
        "Kirri, Talented Sprout" => (vec![Treefolk, Plant], 2, 0, false, false),
        "Timber Protector" => (vec![Treefolk], 1, 1, false, false),
        "Kavu Monarch" => (vec![Kavu], 0, 0, true, true),
        _ if name.starts_with("Blex,") => (vec![Pest, Spider, Snake], 1, 1, false, false),
        _ => unreachable!(),
    };
    let (p, t) = base(g, id);
    pt(g, id, p + dp * i32::from(own), t + dt * i32::from(own));
    let friend = unit(g, A, &types);
    let enemy = unit(g, B, &types);
    pt(g, friend, 3 + dp, 8 + dt);
    pt(
        g,
        enemy,
        3 + dp * i32::from(global),
        8 + dt * i32::from(global),
    );
    match name {
        "Death Baron" => {
            assert!(g.object_has_ability(friend, &StaticAbility::deathtouch()));
            assert!(!g.object_has_ability(id, &StaticAbility::deathtouch()));
            change(g, id, Modification::SetSubtypes(vec![Skeleton]));
            pt(g, id, p + 1, t + 1);
            assert!(g.object_has_ability(id, &StaticAbility::deathtouch()));
        }
        "Kavu Monarch" => {
            assert!(g.object_has_ability(id, &StaticAbility::trample()));
            assert!(g.object_has_ability(enemy, &StaticAbility::trample()));
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
        }
        "Timber Protector" => {
            change(g, id, Modification::AddCardTypes(vec![CardType::Land]));
            change(g, id, Modification::SetSubtypes(vec![Forest, Treefolk]));
            assert!(g.current_has_subtype(id, Forest));
            assert!(!g.object_has_ability(id, &StaticAbility::indestructible()));
            assert!(g.object_has_ability(friend, &StaticAbility::indestructible()));
        }
        _ => {}
    }
    change(g, friend, Modification::SetSubtypes(vec![Human]));
    pt(g, friend, 3, 8);
}
fn courier(g: &mut GameState, id: ObjectId, c: &Case) {
    let (ty, ability) = match c.name.as_str() {
        "Everglove Courier" => (Subtype::Elf, StaticAbility::trample()),
        "Flamestick Courier" => (Subtype::Goblin, StaticAbility::haste()),
        "Frightshroud Courier" => (Subtype::Zombie, StaticAbility::fear()),
        "Ghosthelm Courier" => (Subtype::Wizard, StaticAbility::shroud()),
        "Pearlspear Courier" => (Subtype::Soldier, StaticAbility::vigilance()),
        _ => unreachable!(),
    };
    let host = unit(g, A, &[ty]);
    g.tap(id);
    g.push_to_stack(program(g, id, true, false).with_targets(vec![Target::Object(host)]));
    let mut bad = g.clone();
    change(
        &mut bad,
        host,
        Modification::SetSubtypes(vec![Subtype::Human]),
    );
    resolve(&mut bad);
    pt(&bad, host, 3, 8);
    resolve(g);
    pt(g, host, 5, 10);
    change(g, host, Modification::SetSubtypes(vec![Subtype::Human]));
    pt(g, host, 5, 10);
    assert!(g.object_has_ability(host, &ability));
    g.untap(id);
    g.refresh_continuous_state().unwrap();
    pt(g, host, 3, 8);
    assert!(!g.object_has_ability(host, &ability));
}
fn changeling(c: &Case) {
    let mut g = game();
    let spell = matches!(c.name.as_str(), "Personify" | "Crib Swap");
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let id = if c.name == "Firdoch Core" {
        g.push_to_stack(program(&g, src, true, true));
        resolve(&mut g);
        src
    } else {
        let entry = if spell {
            let host = unit(&mut g, A, &[]);
            StackEntry::new(src, A).with_targets(vec![Target::Object(host)])
        } else {
            program(&g, src, c.name == "Maskwood Nexus", false)
        };
        g.push_to_stack(entry);
        resolve(&mut g);
        if c.name == "Maskwood Nexus" {
            drop_card(&mut g, src);
        }
        *g.battlefield
            .iter()
            .find(|&&x| g.current_has_static_ability_id(x, StaticAbilityId::Changeling))
            .unwrap()
    };
    assert!(g.current_is_creature(id));
    assert!(g.current_has_static_ability_id(id, StaticAbilityId::Changeling));
    assert!(g.current_has_subtype(id, Subtype::Elf) && g.current_has_subtype(id, Subtype::Goblin));
    let mut strip = g.clone();
    change(&mut strip, id, Modification::RemoveAllAbilities);
    assert!(!strip.current_has_static_ability_id(id, StaticAbilityId::Changeling));
    assert!(
        strip.current_has_subtype(id, Subtype::Elf)
            && strip.current_has_subtype(id, Subtype::Goblin)
    );
    change(&mut g, id, Modification::SetSubtypes(vec![Subtype::Goblin]));
    assert!(g.current_has_static_ability_id(id, StaticAbilityId::Changeling));
    assert_eq!(g.calculated_subtypes(id), vec![Subtype::Goblin]);
}
fn lands(g: &mut GameState, id: ObjectId, c: &Case) {
    use Subtype::*;
    let name = c.name.as_str();
    let aura = matches!(
        name,
        "Armored Ascension" | "Aspect of Wolf" | "Quag Sickness"
    );
    let host = if aura || name == "Earth Surge" {
        unit(g, A, &[])
    } else {
        id
    };
    if aura {
        attach(g, id, host);
    }
    let (p, t) = if name == "Dauntless Dourbark" {
        (1, 1)
    } else {
        base(g, host)
    };
    let land = |ty| {
        CardDefinitionBuilder::new(CardId::new(), "Outpost")
            .card_types(vec![CardType::Land])
            .subtypes(vec![ty])
            .build()
    };
    if name == "Earth Surge" {
        pt(g, host, p, t);
        change(g, host, Modification::AddCardTypes(vec![CardType::Land]));
        pt(g, host, p + 2, t + 2);
        change(
            g,
            host,
            Modification::SetCardTypes(vec![CardType::Creature]),
        );
        pt(g, host, p, t);
        return;
    }
    if name == "Wild Nacatl" {
        let d = land(Mountain);
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        pt(g, id, p + 1, t + 1);
        g.create_object_from_definition(&land(Plains), A, Zone::Battlefield);
        pt(g, id, p + 2, t + 2);
        return;
    }
    let ty = match name {
        "Armored Ascension" => Plains,
        "Quag Sickness" => Swamp,
        "Kumena's Speaker" => Island,
        _ => Forest,
    };
    let d = if name == "Dauntless Dourbark" {
        body(&[Treefolk, Forest])
            .card_types(vec![CardType::Creature, CardType::Land])
            .build()
    } else {
        land(ty)
    };
    g.create_object_from_definition(&d, B, Zone::Battlefield);
    pt(g, host, p, t);
    let mut ids = vec![];
    for i in 1..=if name == "Scurrid Colony" { 9 } else { 3 } {
        ids.push(g.create_object_from_definition(&d, A, Zone::Battlefield));
        let (x, y) = match name {
            "Armored Ascension" => (i, i),
            "Aspect of Wolf" => (i / 2, (i + 1) / 2),
            "Quag Sickness" => (-i, -i),
            "Dauntless Dourbark" => (i * 2, i * 2),
            "Scurrid Colony" if i < 8 => (0, 0),
            "Scurrid Colony" => (2, 2),
            "Kumena's Speaker" => (1, 1),
            "Loam Lion" => (1, 2),
            _ => unreachable!(),
        };
        pt(g, host, p + x, t + y);
    }
    if name == "Kumena's Speaker" {
        let a = unit(g, A, &[Merfolk]);
        pt(g, id, p + 1, t + 1);
        drop_card(g, a);
    }
    for x in ids {
        drop_card(g, x);
    }
    pt(g, host, p, t);
}
fn counts(g: &mut GameState, id: ObjectId, c: &Case) {
    use CardType::*;
    let n = c.name.as_str();
    let own = matches!(
        n,
        "Aysen Crusader" | "Shanna, Sisay's Legacy" | "Master of Etherium"
    );
    let opp = matches!(
        n,
        "Disturbing Conversion"
            | "Death's Approach"
            | "So Tiny"
            | "Sigil of the Nayan Gods"
            | "Ethereal Armor"
    );
    let host = if own {
        id
    } else {
        let x = unit(g, if opp { B } else { A }, &[]);
        attach(g, id, x);
        x
    };
    let (p, t, zone, types, subs, dx, dy) = match n {
        "Aysen Crusader" => (
            2,
            2,
            Zone::Battlefield,
            vec![Kindred, Enchantment],
            vec![Subtype::Warrior, Subtype::Soldier],
            1,
            1,
        ),
        "Shanna, Sisay's Legacy" => (1, 1, Zone::Battlefield, vec![Creature], vec![], 1, 1),
        "Master of Etherium" => (1, 1, Zone::Battlefield, vec![Artifact], vec![], 1, 1),
        "All That Glitters" | "Ethereal Armor" | "Nettlecyst" => (
            4,
            9,
            Zone::Battlefield,
            vec![Artifact, Enchantment],
            vec![],
            1,
            1,
        ),
        "Bearded Axe" => (
            4,
            9,
            Zone::Battlefield,
            vec![Artifact, Creature],
            vec![Subtype::Dwarf, Subtype::Vehicle],
            1,
            1,
        ),
        "Bravado" | "Sigil of the Nayan Gods" => {
            (3, 8, Zone::Battlefield, vec![Creature], vec![], 1, 1)
        }
        "Crown of Skemfar" => (
            3,
            8,
            Zone::Battlefield,
            vec![Creature],
            vec![Subtype::Elf],
            1,
            1,
        ),
        "Pennon Blade" => (4, 9, Zone::Battlefield, vec![Creature], vec![], 1, 1),
        "Empyrial Armor" => (3, 8, Zone::Hand, vec![Land], vec![], 1, 1),
        "Wreath of Geists" | "Bonehoard" => (3, 8, Zone::Graveyard, vec![Creature], vec![], 1, 1),
        "Death's Approach" => (3, 8, Zone::Graveyard, vec![Creature], vec![], -1, -1),
        "Runechanter's Pike" => (3, 8, Zone::Graveyard, vec![Instant], vec![], 1, 0),
        "Disturbing Conversion" | "Song of Stupefaction" | "Spontaneous Mutation" => {
            (3, 8, Zone::Graveyard, vec![Land], vec![], -1, 0)
        }
        "So Tiny" => (1, 8, Zone::Graveyard, vec![Land], vec![], 0, 0),
        _ => unreachable!(),
    };
    let d = body(&subs).card_types(types).build();
    let who = if opp && zone == Zone::Graveyard { B } else { A };
    let x = g.create_object_from_definition(&d, if who == A { B } else { A }, zone);
    pt(
        g,
        host,
        p + i32::from(n == "Bonehoard"),
        t + i32::from(n == "Bonehoard"),
    );
    drop_card(g, x);
    let mut ids = vec![];
    for i in 1..=if n == "So Tiny" { 7 } else { 2 } {
        ids.push(g.create_object_from_definition(&d, who, zone));
        pt(g, host, if i == 7 { -3 } else { p + i * dx }, t + i * dy);
    }
    for x in ids {
        drop_card(g, x);
    }
    pt(g, host, p, t);
}
fn colors(g: &mut GameState, id: ObjectId, c: &Case) {
    use Color::*;
    let n = c.name.as_str();
    let paint = |g: &mut GameState, x, cs: &[Color]| {
        change(g, x, Modification::SetColors(cs.iter().copied().collect()))
    };
    match n {
        "Ascendant Evincar" | "Crovax, Ascendant Hero" | "Juniper Order Advocate" | "Kaysa" => {
            let (p, t) = base(g, id);
            let extra = i32::from(n == "Kaysa");
            pt(g, id, p + extra, t + extra);
            if n == "Juniper Order Advocate" {
                paint(g, id, &[Green]);
                pt(g, id, p + 1, t + 1);
                g.tap(id);
                pt(g, id, p, t);
            } else {
                paint(g, id, &[]);
                let penalty = i32::from(n != "Kaysa");
                pt(g, id, p - penalty, t - penalty);
            }
        }
        "Konda's Banner" => {
            let types = [Subtype::Elf, Subtype::Warrior];
            let host = g.create_object_from_definition(
                &body(&types).supertypes(vec![Supertype::Legendary]).build(),
                A,
                Zone::Battlefield,
            );
            attach(g, id, host);
            assert!(g.current_colors(host).unwrap().is_empty());
            assert_eq!(
                g.calculated_power(host),
                Some(4),
                "colorless Elf Warrior shares only type"
            );
            pt(g, host, 4, 9);
            paint(g, host, &[Red, Blue]);
            pt(g, host, 5, 10);
            let friend = unit(g, B, &types);
            paint(g, friend, &[Red, Blue]);
            pt(g, friend, 5, 10);
            // SetSubtypes replaces only families present in its argument.
            // Remove both creature types before checking the color bonus alone.
            change(g, host, Modification::RemoveSubtypes(types.to_vec()));
            assert!(g.current_subtypes(host).unwrap().is_empty());
            assert_eq!(
                g.calculated_power(host),
                Some(4),
                "red-blue typeless creature shares only color"
            );
            pt(g, host, 4, 9);
        }
        "Civic Saber" | "Knight of New Alara" | "Conqueror's Flail" => {
            let host = unit(g, A, &[]);
            if n != "Knight of New Alara" {
                attach(g, id, host);
            }
            for k in 0..=5 {
                paint(g, host, &[Red, Blue, Green, White, Black][..k]);
                let x = if n == "Knight of New Alara" && k == 1 {
                    0
                } else {
                    k as i32
                };
                pt(g, host, 3 + x, 8 + if n == "Civic Saber" { 0 } else { x });
            }
            paint(g, host, &[]);
            pt(g, host, 3, 8);
        }
        "Common Cause" | "Angelic Voices" => {
            let x = unit(g, A, &[]);
            paint(g, x, &[Red, White]);
            let global = n == "Common Cause";
            let y = unit(g, if global { B } else { A }, &[]);
            paint(g, y, &[Blue, White]);
            let k = if global { 2 } else { 1 };
            pt(g, x, 3 + k, 8 + k);
            paint(g, y, &[Green]);
            pt(g, x, 3, 8);
            change(g, y, Modification::AddCardTypes(vec![CardType::Artifact]));
            pt(g, x, 3 + k, 8 + k);
        }
        _ => {
            let (p, t) = base(g, id);
            let col = match n {
                "Knight of Grace" => Black,
                "Knight of Malice" => White,
                "Toxic Iguanar" => Green,
                _ => Red,
            };
            let any = n.starts_with("Knight");
            let check = |g: &GameState, on: bool| {
                let ab = match n {
                    "Toxic Iguanar" => Some(StaticAbility::deathtouch()),
                    "Cliffrunner Behemoth" => Some(StaticAbility::haste()),
                    "Ember Weaver" => Some(StaticAbility::first_strike()),
                    _ => None,
                };
                if let Some(a) = ab {
                    assert_eq!(g.object_has_ability(id, &a), on);
                }
                if any || n == "Ember Weaver" {
                    pt(g, id, p + i32::from(on), t);
                }
            };
            let opp = unit(g, B, &[]);
            paint(g, opp, &[col]);
            check(g, any);
            let x = unit(g, A, &[]);
            paint(g, x, &[col, Blue]);
            check(g, true);
            let y = unit(g, A, &[]);
            paint(g, y, &[col]);
            check(g, true);
            drop_card(g, x);
            drop_card(g, y);
            drop_card(g, opp);
            check(g, false);
        }
    }
}
fn threshold(g: &mut GameState, id: ObjectId, c: &Case) {
    let (p, t) = base(g, id);
    let n = c.name.as_str();
    if n == "Expedition Champion" {
        let a = unit(g, A, &[Subtype::Warrior]);
        let b = unit(g, A, &[Subtype::Warrior]);
        pt(g, id, p + 2, t);
        drop_card(g, a);
        pt(g, id, p + 2, t);
        drop_card(g, b);
        pt(g, id, p, t);
        return;
    }
    if n == "Ichorplate Golem" {
        let host = unit(g, A, &[]);
        pt(g, host, 3, 8);
        for _ in 0..3 {
            g.add_counters(host, CounterType::Oil, 1).unwrap();
            pt(g, host, 4, 9);
        }
        g.remove_counters(host, CounterType::Oil, 3, None, None)
            .unwrap();
        pt(g, host, 3, 8);
        return;
    }
    let (who, required, x, y) = match n {
        "Jace's Phantasm" => (B, 10, 4, 4),
        "Soaring Thought-Thief" => (B, 8, 1, 0),
        "Magmatic Channeler" => (A, 4, 3, 1),
        "Snooping Newsie" => (A, 5, 1, 1),
        "Syndicate Infiltrator" => (A, 5, 2, 2),
        _ => unreachable!(),
    };
    let mut ids = vec![];
    for mv in 1..=required + 1 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Fuel")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(mv)]))
            .build();
        ids.push(g.create_object_from_definition(&d, who, Zone::Graveyard));
        let on = i32::from(mv >= required);
        pt(g, id, p + x * on, t + y * on);
    }
    for _ in 0..2 {
        drop_card(g, ids.pop().unwrap());
    }
    pt(g, id, p, t);
}
fn tokens(g: &mut GameState, id: ObjectId, c: &Case) {
    let d = body(&[Subtype::Zombie]).build();
    let x = g.create_token_object_from_definition(&d, A, Zone::Battlefield);
    let y = g.create_token_object_from_definition(&d, B, Zone::Battlefield);
    let z = unit(g, A, &[Subtype::Zombie]);
    let plain = g.create_token_object_from_definition(&body(&[]).build(), A, Zone::Battlefield);
    let n = c.name.as_str();
    if n == "Leyline of the Meek" {
        for h in [x, y, plain] {
            pt(g, h, 4, 9);
        }
        pt(g, z, 3, 8);
    } else if n == "Prava of the Steel Legion" {
        pt(g, x, 4, 12);
        pt(g, y, 3, 8);
        pt(g, z, 3, 8);
        g.mark_damage(x, 8);
        check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
        assert!(g.battlefield.contains(&x));
        drop_card(g, id);
        check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
        assert!(!g.battlefield.contains(&x));
    } else {
        let list = match n {
            "Gleaming Overseer" => vec![StaticAbility::hexproof(), StaticAbility::menace()],
            "Dreadhorde Twins" => vec![StaticAbility::trample()],
            "Eternal Skylord" => vec![StaticAbility::flying()],
            "Vizier of the Scorpion" => vec![StaticAbility::deathtouch()],
            _ => unreachable!(),
        };
        for ab in list {
            for h in [x, y, z, plain] {
                assert_eq!(g.object_has_ability(h, &ab), h == x);
            }
        }
    }
}
fn misc(g: &mut GameState, id: ObjectId, c: &Case) {
    let host = unit(g, A, &[]);
    let other = unit(g, A, &[]);
    match c.name.as_str() {
        "Nyx Infusion" => {
            attach(g, id, host);
            pt(g, host, 1, 6);
            change(
                g,
                host,
                Modification::AddCardTypes(vec![CardType::Enchantment]),
            );
            pt(g, host, 5, 10);
        }
        "Fencer's Magemark" => {
            attach(g, id, host);
            pt(g, host, 4, 9);
            pt(g, other, 3, 8);
            assert!(g.object_has_ability(host, &StaticAbility::first_strike()));
        }
        "Glory of Warfare" => {
            pt(g, host, 5, 8);
            g.next_turn();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.turn.active_player, B);
            pt(g, host, 3, 10);
        }
        "Sword of the Paruns" => {
            attach(g, id, host);
            pt(g, host, 3, 10);
            pt(g, other, 3, 10);
            g.tap(host);
            pt(g, host, 5, 8);
            pt(g, other, 3, 8);
            g.tap(other);
            pt(g, other, 5, 8);
        }
        "Stalwart Shield-Bearers" => {
            pt(g, host, 3, 8);
            change(g, host, Modification::AddAbility(StaticAbility::defender()));
            pt(g, host, 3, 10);
            change(g, host, Modification::RemoveAllAbilities);
            pt(g, host, 3, 8);
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    let key = c.scenario.as_str();
    if key == "riot" {
        riot(c);
        return;
    }
    if key == "changeling" {
        changeling(c);
        return;
    }
    let mut g = game();
    let id = if matches!(c.name.as_str(), "Keldon Strike Team" | "Kavu Monarch") {
        let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
        g.move_object_by_effect(x, Zone::Battlefield).unwrap()
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    };
    if c.name == "Kavu Monarch" {
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| e.source == id));
        let x = g.create_object_from_definition(&body(&[Subtype::Kavu]).build(), A, Zone::Hand);
        g.move_object_by_effect(x, Zone::Battlefield).unwrap();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == id).count(), 1);
    }
    match key {
        "lord" => lord(&mut g, id, c),
        "self" => haste(&mut g, id),
        "courier" => courier(&mut g, id, c),
        "lands" => lands(&mut g, id, c),
        "counts" => counts(&mut g, id, c),
        "colors" => colors(&mut g, id, c),
        "threshold" => threshold(&mut g, id, c),
        "tokens" => tokens(&mut g, id, c),
        "misc" => misc(&mut g, id, c),
        _ => unreachable!(),
    }
}

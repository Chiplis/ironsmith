//! Announce both faces through priority, including an independent free price.
use super::*;
use ironsmith::{
    CastingMethod, ChooseSpec, ColorSet, Effect, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    ObjectSnapshot, PriorityLoopState, PriorityResponse, StackEntry, TriggerQueue,
    decision::{GameProgress, SelectFirstDecisionMaker},
    effects::CreateTokenCopyEffect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry_with,
    },
    grant::Grantable,
    grant_registry::GrantSource,
};

struct Stats {
    generic: u8,
    colored: u8,
    symbol: ManaSymbol,
    color: ColorSet,
    p: i32,
    t: i32,
}
impl Stats {
    fn cost(&self) -> ManaCost {
        let mut cost = vec![ManaSymbol::Generic(self.generic)];
        cost.extend(vec![self.symbol; self.colored as usize]);
        ManaCost::from_symbols(cost)
    }
    fn pay(&self, g: &mut GameState) {
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        pool.colorless = self.generic.into();
        let amount = self.colored as u64;
        match self.symbol {
            ManaSymbol::Red => pool.red = amount,
            ManaSymbol::Blue => pool.blue = amount,
            ManaSymbol::White => pool.white = amount,
            ManaSymbol::Green => pool.green = amount,
            ManaSymbol::Black => pool.black = amount,
            _ => unreachable!(),
        }
    }
    fn check(&self, g: &GameState, id: ObjectId, c: &Case, zone: Zone) {
        let obj = g.object(id).unwrap();
        assert_eq!(obj.zone, zone);
        let chars = g.current_characteristics(id).unwrap();
        assert_eq!(chars.name.as_str(), c.name.as_str());
        if c.scenario.starts_with("compare:") {
            assert_eq!(&chars.subtypes[..], &c.def.card.subtypes[..]);
            assert_eq!(&chars.card_types[..], &c.def.card.card_types[..]);
            assert_eq!(
                g.current_abilities(id).unwrap().len(),
                c.def.abilities.len()
            );
        }
        assert!(
            chars.card_types.contains(&CardType::Creature)
                && chars.card_types.contains(&CardType::Artifact)
        );
        assert_eq!(
            (chars.power, chars.toughness),
            (Some(self.p), Some(self.t)),
            "P/T in {zone:?}"
        );
        assert_eq!(chars.colors, self.color, "color in {zone:?}");
        assert_eq!(
            chars.mana_cost.as_deref(),
            Some(&self.cost()),
            "cost in {zone:?}"
        );
        let snap = ObjectSnapshot::from_object_with_calculated_characteristics(obj, g);
        assert_eq!(snap.mana_value(), u32::from(self.generic + self.colored));
    }
}

fn actions(g: &GameState, id: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
        .collect()
}
fn prototype(a: &LegalAction) -> bool {
    let LegalAction::CastSpell {
        casting_method: m, ..
    } = a
    else {
        unreachable!()
    };
    match m {
        CastingMethod::AlternativePrice { prototype, .. } => prototype.is_some(),
        _ => matches!(
            m.origin_method(),
            CastingMethod::Alternative(_)
                | CastingMethod::PlayFrom {
                    use_alternative: Some(_),
                    ..
                }
        ),
    }
}
fn cast(g: &mut GameState, id: ObjectId, proto: bool) -> ObjectId {
    let choices = actions(g, id);
    let action = choices
        .iter()
        .find(|a| prototype(a) == proto)
        .unwrap_or_else(|| panic!("missing prototype={proto}: {choices:?}"));
    let LegalAction::CastSpell { casting_method, .. } = action else {
        unreachable!()
    };
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let mut dm = SelectFirstDecisionMaker;
    let mut result = apply_priority_response_with_dm(
        g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(action.clone()),
        &mut dm,
    )
    .unwrap();
    for _ in 0..32 {
        if let Some(pending) = &state.pending_method_selection {
            let index = pending
                .available_methods
                .iter()
                .position(|m| &m.method == casting_method)
                .unwrap();
            result = apply_priority_response_with_dm(
                g,
                &mut q,
                &mut state,
                &PriorityResponse::CastingMethodChoice(index),
                &mut dm,
            )
            .unwrap();
        } else if state.pending_cast.is_some() {
            let GameProgress::NeedsDecisionCtx(ctx) = result else {
                panic!("cast stalled")
            };
            result = apply_decision_context_with_dm(g, &mut q, &mut state, &ctx, &mut dm).unwrap();
        } else {
            break;
        }
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    g.stack.last().unwrap().object_id
}

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn copies(g: &mut GameState, source: ObjectId, id: ObjectId, stats: &Stats, c: &Case) {
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::copy_spell(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
    assert_eq!(g.stack.len(), 2);
    let duplicate = g.stack.last().unwrap().object_id;
    assert_ne!(duplicate, id);
    stats.check(g, duplicate, c, Zone::Stack);
    let stable = g.object(duplicate).unwrap().stable_id;
    resolve(g);
    let token = g.find_object_by_stable_id(stable).unwrap();
    stats.check(g, token, c, Zone::Battlefield);
    assert_eq!(g.object(token).unwrap().kind, ironsmith::ObjectKind::Token);
}

fn trial(c: &Case, kind: &str, normal: &Stats, small: &Stats, proto: bool) {
    let mut g = game();
    let witness = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Land])
        .build();
    let src = g.create_object_from_definition(&witness, A, Zone::Battlefield);
    let origin = match kind {
        "graveyard" => Zone::Graveyard,
        "permission" => Zone::Exile,
        _ => Zone::Hand,
    };
    let id = g.create_object_from_definition(&c.def, A, origin);
    normal.check(&g, id, c, origin);
    let stable = g.object(id).unwrap().stable_id;
    let stats = if proto { small } else { normal };
    let grant = GrantSource::Effect {
        source_id: src,
        expires_end_of_turn: 2,
    };
    if kind == "free" {
        assert!(actions(&g, id).is_empty());
        g.effect_store.grant_registry.grant_to_card(
            id,
            origin,
            A,
            Grantable::AlternativePrice {
                costs: vec![],
                origin: Some(origin),
            },
            grant,
        );
        let methods = actions(&g, id);
        assert!(methods.iter().any(prototype) && methods.iter().any(|m| !prototype(m)));
    } else {
        stats.pay(&mut g);
        if kind == "permission" || kind == "graveyard" {
            if kind == "permission" {
                g.player_mut(A).unwrap().mana_pool.colorless = normal.generic.into();
            }
            assert!(actions(&g, id).is_empty());
            let mut filter = ObjectFilter::default()
                .with_type(CardType::Artifact)
                .in_zone(origin);
            if kind == "permission" {
                filter = filter.with_colors(small.color);
            }
            g.effect_store.grant_registry.grant_to_filter(
                filter,
                origin,
                A,
                Grantable::PlayFrom,
                grant,
            );
            if kind == "permission" {
                assert!(
                    actions(&g, id).iter().all(prototype),
                    "the colorless spell was also offered"
                );
            }
        }
        if kind == "affinity" {
            g.player_mut(A).unwrap().mana_pool.colorless -= 1;
            assert!(actions(&g, id).is_empty());
            let artifact = CardDefinitionBuilder::new(CardId::new(), "Discount")
                .card_types(vec![CardType::Artifact])
                .build();
            g.create_object_from_definition(&artifact, A, Zone::Battlefield);
        }
    }
    let spell = cast(&mut g, id, proto);
    stats.check(&g, spell, c, Zone::Stack);
    if kind == "free" || kind == "affinity" {
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
    if kind == "leaving" {
        let mut branch = g.clone();
        let other = branch
            .move_object_by_effect(spell, Zone::Graveyard)
            .unwrap();
        normal.check(&branch, other, c, Zone::Graveyard);
    }
    if kind == "copy" {
        copies(&mut g.clone(), src, spell, stats, c);
    }
    resolve(&mut g);
    let permanent = g.find_object_by_stable_id(stable).unwrap();
    stats.check(&g, permanent, c, Zone::Battlefield);
    if kind == "copy" {
        let before = g.battlefield.clone();
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::new(CreateTokenCopyEffect::one(
                ChooseSpec::SpecificObject(permanent),
            ))],
        ));
        resolve(&mut g);
        let token = *g
            .battlefield
            .iter()
            .find(|id| !before.contains(id))
            .unwrap();
        stats.check(&g, token, c, Zone::Battlefield);
    }
    if kind == "leaving" {
        let exiled = g.move_object_by_effect(permanent, Zone::Exile).unwrap();
        normal.check(&g, exiled, c, Zone::Exile);
    }
}

fn grave_x(c: &Case, unique: bool) {
    let mut g = game();
    // X must count as zero. It supplies the missing value when all the
    // other cards have positive costs, and duplicates {0} otherwise.
    let oskar = c.name == "Oskar, Rubbish Reclaimer";
    for n in 0..if oskar { 2 } else { 4 } {
        let d = CardDefinitionBuilder::new(CardId::new(), format!("Ordinary {n}"))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(
                n + u8::from(unique),
            )]))
            .build();
        g.create_object_from_definition(&d, A, Zone::Graveyard);
    }
    let x = CardDefinitionBuilder::new(CardId::new(), "Variable")
        .card_types(vec![CardType::Artifact])
        .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::X]))
        .build();
    let variable = g.create_object_from_definition(&x, A, Zone::Graveyard);
    assert_eq!(
        ObjectSnapshot::from_object_with_calculated_characteristics(
            g.object(variable).unwrap(),
            &g
        )
        .mana_value(),
        0
    );
    match c.name.as_str() {
        "Sewer Crocodile" => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.player_mut(A).unwrap().mana_pool.blue = 1;
            let available = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .iter()
                .any(|m| matches!(m,LegalAction::ActivateAbility{source,..} if *source==id));
            assert_eq!(available, unique);
        }
        "Tainted Indulgence" => {
            for _ in 0..2 {
                g.create_object_from_definition(&x, A, Zone::Library);
            }
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(spell, A));
            resolve(&mut g);
            assert_eq!(g.player(A).unwrap().hand.len(), if unique { 2 } else { 1 });
        }
        "Graveyard Shift" | "Oskar, Rubbish Reclaimer" => {
            let spell = g.create_object_from_definition(&c.def, A, Zone::Hand);
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            if oskar {
                pool.blue = 1;
                pool.black = 1;
            } else {
                pool.colorless = 4;
                pool.black = 1;
                g.turn.active_player = B;
            }
            assert_eq!(!actions(&g, spell).is_empty(), unique);
        }
        _ => {
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let bonus = if !unique {
                0
            } else if c.name == "Snooping Newsie" {
                1
            } else {
                2
            };
            assert_eq!(
                g.current_power(id),
                Some(g.object(id).unwrap().power().unwrap() + bonus)
            );
        }
    }
}

fn land(c: &Case) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let wastes = subject(&serde_json::json!({"route":"wastes","faces":["Wastes"]})).remove(0);
    let available = |g: &GameState, id| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .find_map(|a| match a {
                LegalAction::ActivateManaAbility {
                    source,
                    ability_index,
                } if *source == id => Some(*ability_index),
                _ => None,
            })
    };
    if c.scenario == "no-mana" {
        let control = g.create_object_from_definition(&wastes, A, Zone::Battlefield);
        assert!(available(&g, control).is_some());
        assert!(available(&g, id).is_none());
    } else {
        g.create_object_from_definition(&wastes, B, Zone::Battlefield);
        for green in [false, true] {
            let mut branch = g.clone();
            if green {
                let forest =
                    subject(&serde_json::json!({"route":"forest","faces":["Forest"]})).remove(0);
                branch.create_object_from_definition(&forest, B, Zone::Battlefield);
            }
            if let Some(index) = available(&branch, id) {
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut branch,
                    A,
                    id,
                    index,
                    &mut SelectFirstDecisionMaker,
                )
                .unwrap();
            }
            let pool = &branch.player(A).unwrap().mana_pool;
            assert_eq!(pool.colorless, 0);
            assert_eq!(pool.green, u64::from(green));
        }
    }
}

pub(super) fn run(c: &Case) {
    if c.scenario == "grave-x" {
        grave_x(c, false);
        grave_x(c, true);
        return;
    }
    if matches!(c.scenario.as_str(), "no-mana" | "colors-only") {
        return land(c);
    }
    let f: Vec<_> = c.scenario.split(':').collect();
    let (symbol, color) = match &f[5][..1] {
        "W" => (ManaSymbol::White, ColorSet::WHITE),
        "U" => (ManaSymbol::Blue, ColorSet::BLUE),
        "B" => (ManaSymbol::Black, ColorSet::BLACK),
        "R" => (ManaSymbol::Red, ColorSet::RED),
        "G" => (ManaSymbol::Green, ColorSet::GREEN),
        _ => unreachable!(),
    };
    let full = Stats {
        generic: f[1].parse().unwrap(),
        colored: 0,
        symbol,
        color: ColorSet::COLORLESS,
        p: f[2].parse().unwrap(),
        t: f[3].parse().unwrap(),
    };
    let small = Stats {
        generic: f[4].parse().unwrap(),
        colored: f[5].len() as u8,
        symbol,
        color,
        p: f[6].parse().unwrap(),
        t: f[7].parse().unwrap(),
    };
    if f[0] == "zones" {
        let mut g = game();
        for zone in [Zone::Graveyard, Zone::Exile, Zone::Library, Zone::Command] {
            let id = g.create_object_from_definition(&c.def, A, zone);
            full.check(&g, id, c, zone);
        }
    }
    if matches!(f[0], "free" | "compare" | "zones") {
        trial(c, f[0], &full, &small, false);
    }
    if f[0] != "zones" {
        trial(c, f[0], &full, &small, true);
    }
}

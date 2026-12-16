//! Land development using only open lists, own hand and actual legal menus.
use crate::{
    Agent, Seat,
    cards::{self, Features},
};
use ironsmith::{
    GameState, ObjectId, PlayerId, Zone, decision::LegalAction,
    decisions::context::SelectObjectsContext, game_state::Phase,
};

pub mod development;
const COLORS: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];

fn produces(f: &Features, c: &str) -> bool {
    f.contains_key(&format!("intrinsic.output.{c}"))
        || f.contains_key(&format!("activated.output.{c}"))
        || f.contains_key("activated.AddManaOfAnyColorEffect")
}

fn priorities(g: &GameState, p: PlayerId, agent: &Agent<'_>) -> [f32; 5] {
    let mut supply = [0.; 5];
    let mut demand = [0.; 5];
    for &id in &g.battlefield {
        if let Some(o) = g.object(id)
            && !g.is_face_down(id)
            && o.is_land()
            && g.controller_of(o) == p
        {
            let f = cards::features(o);
            for (i, c) in COLORS.iter().enumerate() {
                supply[i] += u8::from(produces(&f, c)) as f32;
            }
        }
    }
    for (_, count, f) in agent.lists.profiles(p.index()) {
        for (i, c) in COLORS.iter().enumerate() {
            demand[i] += 0.025 * count as f32 * f.get(&format!("mana.{c}")).copied().unwrap_or(0.);
        }
    }
    for &id in &g.players[p.index()].hand {
        if let Some(o) = g.object(id)
            && let Some(cost) = &o.mana_cost
        {
            for pip in cost.pips() {
                for sym in pip {
                    if let Some(i) = COLORS.iter().position(|&c| format!("{sym:?}") == c) {
                        demand[i] += 6. / (1. + cost.mana_value() as f32);
                    }
                }
            }
        }
    }
    std::array::from_fn(|i| (0.15 + demand[i]) / (1. + supply[i] * 3.))
}

fn worth(f: &Features, w: &[f32; 5]) -> f32 {
    let mut value = 0.;
    for (i, c) in COLORS.iter().enumerate() {
        if produces(f, c) {
            value += w[i];
        }
    }
    value
}

pub fn enabled(agent: &Agent<'_>, p: PlayerId) -> bool {
    matches!(agent.seats[p.index()],Seat::Network(m) if m.resources)
}

fn fetch(f: &Features) -> bool {
    !f.contains_key("activated.cost.mana")
        && !f
            .keys()
            .any(|s| s.starts_with("activated.") && s.ends_with(".target"))
        && f.contains_key("activated.cost.sacrifice")
        && f.contains_key("effect.ShuffleLibraryEffect")
        && f.contains_key("effect.PutOntoBattlefieldEffect")
        && f.contains_key("effect.ChooseObjectsEffect")
}

pub fn develop<'a>(
    g: &GameState,
    p: PlayerId,
    agent: &Agent<'_>,
    actions: impl Iterator<Item = &'a LegalAction>,
) -> Option<(&'a LegalAction, &'static str)> {
    if g.turn.active_player != p
        || !g.stack.is_empty()
        || !matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain)
    {
        return None;
    }
    let mut lands = Vec::new();
    for action in actions {
        match *action {
            LegalAction::ActivateAbility {
                source,
                ability_index,
            } if g.battlefield.contains(&source) && !g.is_face_down(source) => {
                let Some(o) = g.object(source) else { continue };
                if !o.is_land() || g.controller_of(o) != p {
                    continue;
                }
                if agent.used_sources.contains(&o.stable_id.object_id()) {
                    continue;
                }
                let Some(ability) = g.current_ability(source, ability_index) else {
                    continue;
                };
                let f = cards::ability_features(&ability);
                if fetch(&f)
                    && (g.players[p.index()].life as f32)
                        > f.get("activated.cost.life").copied().unwrap_or(0.)
                    && !g.players[p.index()].library.is_empty()
                {
                    return Some((action, "fetch"));
                }
            }
            LegalAction::PlayLand { land_id } => lands.push((land_id, action)),
            _ => {}
        }
    }
    if lands.len() < 2 {
        return None;
    }
    if matches!(agent.seats[p.index()],Seat::Network(m) if m.land_choice.is_some())
        && let Some(id) = development::choose(
            agent,
            g,
            p,
            &lands.iter().map(|v| v.0).collect::<Vec<_>>(),
            false,
        )
        && let Some((_, act)) = lands.iter().find(|v| v.0 == id)
    {
        return Some((act, "learned_land"));
    }
    let w = priorities(g, p, agent);
    let best = lands
        .into_iter()
        .filter_map(|(id, a)| {
            let f = cards::features(g.object(id)?);
            let value = if fetch(&f) {
                w.iter().copied().fold(0., f32::max) * 0.92
            } else {
                worth(&f, &w)
            };
            Some((value, a))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 > 0.).then_some((best.1, "land_color"))
}

pub fn land_search(g: &GameState, c: &SelectObjectsContext, agent: &Agent<'_>) -> Option<ObjectId> {
    if c.max != Some(1)
        || c.min > 1
        || c.aggregate_constraint.is_some()
        || c.cost_payment.is_some()
        || !(c.private_search || c.allow_partial_completion)
    {
        return None;
    }
    let mut pool = std::collections::BTreeMap::new();
    for item in c.candidates.iter().filter(|v| v.legal) {
        let o = g.object(item.id)?;
        if o.zone != Zone::Library || o.owner != c.player || !o.is_land() {
            return None;
        }
        // Only inspect cards offered by the rules engine during this search.
        pool.entry(o.name.as_str()).or_insert(item.id);
    }
    if pool.is_empty() {
        return None;
    }
    let valid: Vec<_> = pool
        .into_values()
        .filter(|&id| {
            c.selection_satisfies_alternatives(&[id])
                && c.selection_satisfies_relation_filter(g, &[id])
        })
        .collect();
    if let Some(id) = development::choose(agent, g, c.player, &valid, true) {
        return Some(id);
    }
    let w = priorities(g, c.player, agent);
    valid.into_iter().max_by(|&a, &b| {
        let val = |id| worth(&cards::features(g.object(id).unwrap()), &w);
        val(a).total_cmp(&val(b))
    })
}

// Exhaust the supplied actions first. This second-main fallback only spends
// unused resources and tries each physical source at most once per turn.
pub fn use_surplus(
    g: &GameState,
    p: PlayerId,
    agent: &mut Agent<'_>,
    actions: &[LegalAction],
) -> Option<LegalAction> {
    if !matches!(agent.seats[p.index()],Seat::Network(m) if m.engines)
        || g.turn.active_player != p
        || g.turn.phase != Phase::NextMain
        || !g.stack.is_empty()
    {
        return None;
    }
    let pl = &g.players[p.index()];
    let mut best = None;
    for a in actions {
        let LegalAction::ActivateAbility {
            source,
            ability_index,
        } = *a
        else {
            continue;
        };
        if !g.battlefield.contains(&source) || g.is_face_down(source) {
            continue;
        }
        let Some(o) = g.object(source) else { continue };
        let key = o.stable_id.object_id();
        if agent.used_sources.contains(&key) || g.controller_of(o) != p {
            continue;
        }
        let Some(ability) = g.current_ability(source, ability_index) else {
            continue;
        };
        let f = cards::ability_features(&ability);
        let has = |s: &str| {
            f.keys()
                .any(|k| k.starts_with("activated.") && k.ends_with(s))
        };
        if ability.is_mana_ability()
            || has(".target") && !has(".LookAtTopCardsEffect")
            || has(".cost.discard")
            || has(".cost.SacrificeEffect")
            || has(".cost.ExileEffect")
            || has(".cost.life") && pl.life <= 5
            || has(".LoseLifeEffect")
            || has(".DealDamageEffect")
        {
            continue;
        }
        let score = if has(".DrawCardsEffect.player.self")
            && pl.library.len() > 5
            && !has(".DiscardEffect")
        {
            80
        } else if has(".CreateTokenEffect.type.creature") {
            70
        } else if has(".PutCountersEffect.counter.+1/+1") && has(".PutCountersEffect.source") {
            55
        } else if has(".ScryEffect") && !has(".cost.sacrifice") {
            35
        } else if has(".loyalty") && has(".cost.PutCountersEffect.counter.loyalty") {
            20
        } else {
            continue;
        };
        if best.as_ref().is_none_or(|(s, _, _)| score > *s) {
            best = Some((score, key, a))
        }
    }
    let (_, key, a) = best?;
    agent.used_sources.push(key);
    *agent.events[p.index()].entry("ability").or_default() += 1;
    Some(a.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CardDefinitionBuilder, CardId, CardType, Subtype};
    use ironsmith::decisions::context::SelectableObject;
    #[test]
    fn targeted_land_destruction_is_not_a_fetch() {
        for (text, want) in [
            (
                "{T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Swamp card, put it onto the battlefield, then shuffle.",
                true,
            ),
            (
                "{2}, {T}, Sacrifice this land: Destroy target nonbasic land an opponent controls. That land's controller may search their library for a basic land card, put it onto the battlefield, then shuffle. You may search your library for a basic land card, put it onto the battlefield, then shuffle.",
                false,
            ),
        ] {
            let d = ironsmith_compiler_runtime::compile_to_runtime_definition(
                "Source",
                &format!("Type: Land\n{text}"),
                false,
            )
            .unwrap();
            let o = cards::face(&d);
            assert_eq!(
                o.abilities
                    .iter()
                    .any(|a| fetch(&cards::ability_features(a))),
                want
            )
        }
    }
    #[test]
    fn legal_search_uses_own_hand_and_is_invariant_under_menu_order() {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let p = PlayerId::from_index(0);
        let mut agent = Agent::new([Seat::Teacher; 2], 33, false);
        let mut ids = vec![];
        for (name, t) in [("Island", Subtype::Island), ("Forest", Subtype::Forest)] {
            let d = CardDefinitionBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Land])
                .subtypes(vec![t])
                .build();
            let id = g.create_object_from_definition(&d, p, Zone::Library);
            ids.push(SelectableObject::new(id, name.to_string()));
        }
        let green = ids[1].id;
        let d = crate::curriculum::creature("Body", (2, 2))
            .mana_cost(crate::curriculum::mana(2))
            .build();
        g.create_object_from_definition(&d, p, Zone::Hand);
        let mut c = SelectObjectsContext::new(p, None, "Choose a land", ids, 0, Some(1));
        assert!(land_search(&g, &c, &agent).is_none());
        c.private_search = true;
        assert_eq!(land_search(&g, &c, &agent), Some(green));
        c.candidates.reverse();
        let foe = PlayerId::from_index(1);
        g.create_object_from_definition(&d, foe, Zone::Hand);
        assert_eq!(land_search(&g, &c, &agent), Some(green));
        c.candidates[0].legal = false;
        assert_ne!(land_search(&g, &c, &agent), Some(green));
        agent.used_sources.push(green);
        agent.next_turn();
        assert!(agent.used_sources.is_empty());
    }
}

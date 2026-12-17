// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtilCard.chooseColor and PlayerControllerAi.chooseCardName.
//! Forge reads an AILogic$ from the card script. This port reads the
//! compiled instruction that consumes the chosen color or name instead.
use super::*;
use ironsmith::{
    ChooseSpec, Color, ColorSet, Effect,
    ability::ProtectionFrom,
    continuous::EffectTarget,
    effect::Restriction,
    effects::{
        AddManaOfChosenColorEffect, ChooseCardNameEffect, ChooseColorEffect, ChooseModeEffect,
        ForPlayersEffect, MoveToZoneEffect, ReturnToHandEffect, RevealTopEffect,
        continuous::ApplyContinuousEffect,
    },
    mana::ManaSymbol,
    object::ObjectKind,
    target::PlayerFilter,
};
use ironsmith_core::StaticAbilityPayload as P;

/// The AILogic$ of a ChooseColor ability, read from compiled effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Logic {
    /// Hosers, protection and prevention: MostProminentInHumanDeck.
    HumanDeck,
    /// An attack restriction: MostProminentHumanCreatures.
    HumanCreatures,
    /// Mana of the chosen color: MostProminentInComputerDeck.
    ComputerDeck,
    /// An anthem for our creatures: MostProminentComputerControls.
    ComputerControls,
    /// Mana of the chosen color beside a fixed color the source already
    /// makes (Quirion Elves): MostProminentInComputerDeckButGreen.
    ButOwn(Color),
    /// "Choose two colors": MostProminentDualInComputerDeck.
    Dual,
    /// The chosen color is added to every card: MostProminentKeywordInComputerDeck.
    Keyword,
    /// Each player's upkeep choice: MostProminentInActivePlayerHand.
    ActiveHand,
    /// Protection for our creatures this turn: MostProminentAttackers.
    Attackers,
    /// No AILogic: the most prominent color among all our cards.
    Unhinted,
}

fn walk(e: &Effect, depth: u8, f: &mut dyn FnMut(&Effect)) {
    if depth > 24 {
        return;
    }
    let e = cards::instruction(e);
    f(e);
    e.visit_child_effects(&mut |child| walk(child, depth + 1, f));
}

// Each ability's instructions, and the spell's, as separate groups.
fn programs(o: &Object) -> Vec<Vec<&Effect>> {
    fn flat(program: &ironsmith::resolution::ResolutionProgram) -> Vec<&Effect> {
        program
            .segments
            .iter()
            .flat_map(|s| &s.default_effects)
            .collect()
    }
    let mut out: Vec<_> = o.spell_effect.as_deref().map(flat).into_iter().collect();
    for ability in o.abilities.iter() {
        match &ability.kind {
            AbilityKind::Activated(a) => out.push(flat(&a.effects)),
            AbilityKind::Triggered(t) => out.push(flat(&t.effects)),
            AbilityKind::Static(_) => {}
        }
    }
    out
}

fn any(o: &Object, test: &mut dyn FnMut(&Effect) -> bool) -> bool {
    let mut found = false;
    for e in programs(o).into_iter().flatten() {
        walk(e, 0, &mut |x| found = found || test(x));
    }
    found
}

fn mana_color(symbol: &ManaSymbol) -> Option<Color> {
    Some(match symbol {
        ManaSymbol::White => Color::White,
        ManaSymbol::Blue => Color::Blue,
        ManaSymbol::Black => Color::Black,
        ManaSymbol::Red => Color::Red,
        ManaSymbol::Green => Color::Green,
        _ => return None,
    })
}

pub(super) fn classify(o: &Object) -> Option<Logic> {
    let statics = || {
        o.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Static(s) => Some(s),
            _ => None,
        })
    };
    let entering = statics().find_map(|s| s.color_choice_as_enters());
    let chooser = {
        let mut who = None;
        for e in programs(o).into_iter().flatten() {
            walk(e, 0, &mut |x| {
                if who.is_none()
                    && let Some(c) = x.downcast_ref::<ChooseColorEffect>()
                {
                    who = Some(c.chooser.clone());
                }
            });
        }
        who
    };
    if entering.is_none() && chooser.is_none() {
        return None;
    }
    if entering.as_ref().is_some_and(|spec| spec.count > 1) {
        return Some(Logic::Dual);
    }
    for s in statics() {
        if s.id() == Key::AddChosenColor {
            return Some(Logic::Keyword);
        }
        if matches!(s.protection_from(), Some(ProtectionFrom::ChosenColor)) {
            return Some(Logic::HumanDeck);
        }
        match s.compiled_model().map(|m| &m.payload) {
            Some(P::RuleRestriction {
                restriction,
                additional_restrictions,
                ..
            }) => {
                for r in std::iter::once(restriction).chain(additional_restrictions) {
                    match r {
                        Restriction::CastSpellsMatching(PlayerFilter::Opponent, f)
                            if f.chosen_color =>
                        {
                            return Some(Logic::HumanDeck);
                        }
                        Restriction::AttackPlayer { attackers, .. } if attackers.chosen_color => {
                            return Some(Logic::HumanCreatures);
                        }
                        _ => {}
                    }
                }
            }
            Some(P::AttachedAbilityGrant(g)) => {
                if std::iter::once(&g.ability)
                    .chain(&g.additional_abilities)
                    .any(|a| {
                        matches!(&a.kind, ironsmith_core::AbilityKind::Static(k)
                            if matches!(k.payload, P::Protection(ProtectionFrom::ChosenColor)))
                    })
                {
                    return Some(Logic::HumanDeck);
                }
            }
            Some(P::Anthem(a))
                if a.filter
                    .as_ref()
                    .is_some_and(|f| f.chosen_color && f.controller == Some(PlayerFilter::You)) =>
            {
                return Some(Logic::ComputerControls);
            }
            _ => {}
        }
    }
    let mut chosen_mana = false;
    let mut fixed = None;
    for ability in o.abilities.iter() {
        let AbilityKind::Activated(a) = &ability.kind else {
            continue;
        };
        let mut adds_chosen = false;
        for e in a.effects.segments.iter().flat_map(|s| &s.default_effects) {
            walk(e, 0, &mut |x| {
                adds_chosen |= x
                    .downcast_ref::<AddManaOfChosenColorEffect>()
                    .is_some_and(|m| m.fixed_option.is_none() || entering.is_some());
            });
        }
        if adds_chosen {
            chosen_mana = true;
        } else if let Some([symbol]) = a.mana_output.as_deref()
            && a.is_mana_ability()
        {
            fixed = fixed.or(mana_color(symbol));
        }
    }
    if chosen_mana {
        return Some(fixed.map_or(Logic::ComputerDeck, Logic::ButOwn));
    }
    if chooser.as_ref() == Some(&PlayerFilter::IteratedPlayer) {
        return Some(Logic::ActiveHand);
    }
    if any(o, &mut |x| {
        x.downcast_ref::<ApplyContinuousEffect>().is_some_and(|a| {
            matches!(&a.modification, Some(ironsmith::Modification::AddAbility(k))
                if k.protection_from() == Some(&ProtectionFrom::ChosenColor))
                && matches!(&a.target, EffectTarget::Filter(f) if f.controller == Some(PlayerFilter::You))
        })
    }) {
        return Some(Logic::Attackers);
    }
    Some(Logic::Unhinted)
}

fn colors_of(g: &GameState, id: ObjectId) -> ColorSet {
    g.current_colors(id)
        .or_else(|| g.object(id).map(|o| o.colors()))
        .unwrap_or_default()
}

// The cards we control or own in every zone. The library is estimated
// from the registered deck list and never inspected.
fn ours(g: &GameState, p: PlayerId, memory: &Memory) -> Vec<ColorSet> {
    let me = &g.players[p.index()];
    let mut out = vec![];
    let visible = me
        .graveyard
        .iter()
        .chain(&me.hand)
        .chain(
            g.battlefield
                .iter()
                .filter(|&&id| g.current_controller(id) == Some(p)),
        )
        .chain(
            g.exile
                .iter()
                .filter(|&&id| g.object(id).is_some_and(|o| o.owner == p)),
        )
        .chain(
            g.command_zone
                .iter()
                .filter(|&&id| g.object(id).is_some_and(|o| o.owner == p)),
        )
        .chain(
            g.stack
                .iter()
                .filter(|s| s.ability_id.is_none() && s.controller == p)
                .map(|s| &s.object_id),
        );
    for &id in visible {
        out.push(colors_of(g, id));
    }
    match memory.registered_deck.as_deref() {
        Some(deck) => out.extend(deck::remaining(g, p, deck).map(|d| d.card.colors())),
        None => out.extend(
            me.library
                .iter()
                .filter_map(|&id| g.object(id))
                .map(|o| o.colors()),
        ),
    }
    out
}

// Opposing cards in public zones, in Game.forEachCardInGame order.
fn visible_opposing(g: &GameState, p: PlayerId) -> Vec<ObjectId> {
    let mut out = vec![];
    for (i, foe) in g.players.iter().enumerate() {
        let who = PlayerId::from_index(i as u8);
        if !g.are_opponents(p, who) {
            continue;
        }
        out.extend(foe.graveyard.iter().copied());
        out.extend(
            g.battlefield
                .iter()
                .copied()
                .filter(|&id| g.current_controller(id) == Some(who)),
        );
        for zone in [&g.exile, &g.command_zone] {
            out.extend(
                zone.iter()
                    .copied()
                    .filter(|&id| g.object(id).is_some_and(|o| o.owner == who)),
            );
        }
    }
    out.extend(
        g.stack
            .iter()
            .filter(|s| s.ability_id.is_none() && g.are_opponents(p, s.controller))
            .map(|s| s.object_id),
    );
    out.retain(|&id| !g.is_face_down(id));
    out
}

fn creature(g: &GameState, id: ObjectId) -> bool {
    g.calculated_card_types(id).contains(&CardType::Creature)
}

// CardFactoryUtil.getMostProminentColorsFromList: ties go to WUBRG order.
fn prominent(list: &[ColorSet], options: &[Color]) -> Option<Color> {
    let count = |c: Color| list.iter().filter(|s| s.contains(c)).count();
    let best = options.iter().map(|&c| count(c)).max()?;
    Color::ALL
        .into_iter()
        .find(|&c| options.contains(&c) && count(c) == best)
}

// ComputerUtilCard.getColorByProminence: a stable sort of WUBRG.
fn by_prominence(list: &[ColorSet]) -> Vec<Color> {
    let mut order = Color::ALL.to_vec();
    order.sort_by_key(|&c| std::cmp::Reverse(list.iter().filter(|s| s.contains(c)).count()));
    order
}

fn in_play(g: &GameState, who: impl Fn(PlayerId) -> bool) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.current_controller(id).is_some_and(&who) && !g.is_phased_out(id))
        .collect()
}

pub(super) fn colors(g: &GameState, c: &ColorsContext, memory: &Memory) -> Option<Vec<Color>> {
    // Only the color choice itself (an as-enters "choose a color" prompt,
    // which carries no mana). Mana-color prompts from the same source
    // (tapping Thriving Heath for its chosen color) stay with
    // PlayerControllerAi.chooseColor's hand-prominence path.
    let plain = ironsmith::decisions::context::plain_colors_description(
        c.count,
        c.same_color,
        c.distinct_colors,
    );
    if c.description != plain {
        return None;
    }
    let logic = classify(g.object(c.source?)?)?;
    let options = c.available_colors.as_deref().unwrap_or(&Color::ALL);
    let p = c.player;
    let of = |ids: &[ObjectId]| ids.iter().map(|&id| colors_of(g, id)).collect::<Vec<_>>();
    let opposing = || {
        let ids = visible_opposing(g, p);
        of(&ids)
    };
    let one = |list: &[ColorSet]| prominent(list, options).map(|c| vec![c]);
    match logic {
        Logic::HumanDeck => one(&opposing()),
        Logic::HumanCreatures => {
            let creatures: Vec<_> = in_play(g, |who| g.are_opponents(p, who))
                .into_iter()
                .filter(|&id| creature(g, id))
                .collect();
            if creatures.is_empty() {
                let ids: Vec<_> = visible_opposing(g, p)
                    .into_iter()
                    .filter(|&id| {
                        g.object(id)
                            .is_some_and(|o| o.card_types.contains(&CardType::Creature))
                    })
                    .collect();
                one(&of(&ids))
            } else {
                one(&of(&creatures))
            }
        }
        Logic::ComputerDeck | Logic::Unhinted => one(&ours(g, p, memory)),
        Logic::ComputerControls => one(&of(&in_play(g, |who| who == p))),
        Logic::ButOwn(own) => {
            let order = by_prominence(&ours(g, p, memory));
            Some(vec![if order[0] == own { order[1] } else { order[0] }])
        }
        Logic::Dual => Some(by_prominence(&ours(g, p, memory))[..2].to_vec()),
        // CardPredicates.containsKeyword never matches a color name.
        Logic::Keyword => Some(vec![Color::White]),
        Logic::ActiveHand => {
            // Another player's hand is hidden, so it counts as empty.
            let hand = if g.turn.active_player == p {
                of(&g.players[p.index()].hand)
            } else {
                vec![]
            };
            one(&hand)
        }
        Logic::Attackers => match &g.combat {
            // PhaseHandler.inCombat holds even without attackers.
            Some(combat) => {
                let ids: Vec<_> = combat.attackers.iter().map(|a| a.creature).collect();
                one(&of(&ids))
            }
            _ => one(&ours(g, p, memory)),
        },
    }
}

// ComputerUtilCard.evaluatePermanentList for one color.
fn excess(g: &GameState, p: PlayerId, color: Color) -> i64 {
    let value = |who: &dyn Fn(PlayerId) -> bool| {
        in_play(g, who)
            .into_iter()
            .filter(|&id| colors_of(g, id).contains(color))
            .map(|id| g.object(id).map_or(0, |o| i64::from(mana_value(o))) + 1)
            .sum::<i64>()
    };
    value(&|who| g.are_opponents(p, who)) - value(&|who| who == p)
}

// MostExcessOpponentControls for a menu of "all permanents of the color
// of your choice" (Wash Out). Each mode is one color.
pub(super) fn excess_option(g: &GameState, c: &SelectOptionsContext) -> Option<usize> {
    let o = g.object(c.source?)?;
    let program = o.spell_effect.as_deref()?;
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    let [head] = segment.default_effects.as_slice() else {
        return None;
    };
    let modes = &cards::instruction(head)
        .downcast_ref::<ChooseModeEffect>()?
        .modes;
    if modes.len() != c.options.len() || modes.len() < 2 {
        return None;
    }
    let mut colors = vec![];
    for mode in modes {
        let [e] = mode.effects.as_slice() else {
            return None;
        };
        let bounce = cards::instruction(e).downcast_ref::<ReturnToHandEffect>()?;
        let ChooseSpec::All(f) = &bounce.spec else {
            return None;
        };
        let set = f.colors?;
        let [color] = Color::ALL
            .into_iter()
            .filter(|&k| set.contains(k))
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        colors.push(color);
    }
    let mut best = (0, Color::Green);
    for color in Color::ALL {
        let n = excess(g, c.player, color);
        if n > best.0 {
            best = (n, color);
        }
    }
    let index = colors.iter().position(|&k| k == best.1)?;
    c.options
        .iter()
        .find(|o| o.index == index && o.legal)
        .map(|o| o.index)
}

enum Naming {
    // RandomInComputerDeck: each player guesses the top of their library.
    Random,
    // BestCreatureInComputerDeck: we name a card the searching opponent
    // could otherwise put onto the battlefield.
    BestCreature,
    // No AILogic.
    Unhinted,
}

fn naming(o: &Object) -> Option<Naming> {
    for program in programs(o) {
        let (mut named, mut each, mut reveal, mut other, mut steal) =
            (false, false, false, false, false);
        for e in program {
            walk(e, 0, &mut |x| {
                if let Some(f) = x.downcast_ref::<ForPlayersEffect>() {
                    for child in &f.effects {
                        walk(child, 0, &mut |y| {
                            each |= y.downcast_ref::<ChooseCardNameEffect>().is_some()
                        });
                    }
                }
                if let Some(n) = x.downcast_ref::<ChooseCardNameEffect>() {
                    named = true;
                    other |= n.chooser != PlayerFilter::You;
                }
                reveal |= named
                    && x.downcast_ref::<RevealTopEffect>()
                        .is_some_and(|r| r.player == PlayerFilter::IteratedPlayer);
                steal |= named
                    && x.downcast_ref::<MoveToZoneEffect>()
                        .is_some_and(|m| m.zone == Zone::Battlefield);
            });
        }
        if named {
            return Some(if each && reveal {
                Naming::Random
            } else if other && !each && steal {
                Naming::BestCreature
            } else {
                Naming::Unhinted
            });
        }
    }
    o.abilities.iter().any(|ability| {
        matches!(&ability.kind, AbilityKind::Static(s)
            if s.card_name_choice_as_enters().is_some()
                || matches!(s.compiled_model().map(|m| &m.payload), Some(P::AsEntersEffectProgram { .. })))
    })
    .then_some(Naming::Unhinted)
}

pub(super) fn card_name(
    g: &GameState,
    c: &TextInputContext,
    memory: &mut Memory,
) -> Option<String> {
    let source = g.object(c.source?)?;
    let logic = naming(source)?;
    let p = c.player;
    let library = || -> Vec<ironsmith::cards::CardDefinition> {
        match memory.registered_deck.as_deref() {
            Some(deck) => deck::remaining(g, p, deck).cloned().collect(),
            None => vec![],
        }
    };
    let name = match logic {
        Naming::Random => {
            let list = library();
            match list.len() {
                0 => None,
                1 => Some(list[0].name().to_owned()),
                n => Some(list[memory.roll(n as u64) as usize].name().to_owned()),
            }
        }
        Naming::BestCreature => {
            let list = library();
            if list.len() == 1 {
                Some(list[0].name().to_owned())
            } else {
                let mut view = GameState::new(vec!["A".into(), "B".into()], 20);
                let mut best: Option<(i32, &str)> = None;
                for d in list
                    .iter()
                    .filter(|d| d.card.card_types.contains(&CardType::Creature))
                {
                    let id = view.create_object_from_definition(
                        d,
                        PlayerId::from_index(0),
                        Zone::Library,
                    );
                    let value = body(&view, id).value;
                    if best.is_none_or(|(v, _)| value > v) {
                        best = Some((value, d.name()));
                    }
                }
                best.map(|(_, n)| n.to_owned())
            }
        }
        Naming::Unhinted => visible_opposing(g, p)
            .into_iter()
            .filter_map(|id| g.object(id))
            .find(|o| !o.is_land() && o.kind != ObjectKind::Emblem)
            .map(|o| o.name.to_string()),
    };
    let name = name.unwrap_or_else(|| "Morphling".to_owned());
    c.allows_card_name(g, &name).then_some(name)
}

#[derive(Clone, Copy, PartialEq)]
enum Keyword {
    Indestructible,
    Flying,
    Protection(Color),
    Other(Key),
}

fn granted_keyword(
    e: &Effect,
) -> Option<(Keyword, &ironsmith::static_abilities::StaticAbility, bool)> {
    let apply = cards::instruction(e).downcast_ref::<ApplyContinuousEffect>()?;
    let own = matches!(apply.target, EffectTarget::Source) && apply.target_spec.is_none();
    let Some(ironsmith::Modification::AddAbility(k)) = &apply.modification else {
        return None;
    };
    let keyword = match (k.id(), k.protection_from()) {
        (Key::Indestructible, _) => Keyword::Indestructible,
        (Key::Flying, _) => Keyword::Flying,
        (Key::Protection, Some(ProtectionFrom::Color(set))) => {
            let [color] = Color::ALL
                .into_iter()
                .filter(|&c| set.contains(c))
                .collect::<Vec<_>>()[..]
            else {
                return None;
            };
            Keyword::Protection(color)
        }
        (Key::Protection, _) => return None,
        (key, _) => Keyword::Other(key),
    };
    Some((keyword, k, own))
}

// The resolving entry's first object target, else the source for a
// self-grant (Multiform Wonder).
fn pump_target(g: &GameState, source: ObjectId, memory: &Memory) -> Option<ObjectId> {
    if let Some([Target::Object(id), ..]) = Plan::current(g, source, memory)
        .announcement
        .targets
        .as_deref()
    {
        return Some(*id);
    }
    g.stack
        .iter()
        .rev()
        .find(|s| s.object_id == source || s.ability_id == Some(source))
        .and_then(|s| {
            s.targets.iter().find_map(|t| match t {
                Target::Object(id) => Some(*id),
                _ => None,
            })
        })
}

/// PlayerControllerAi.chooseKeywordForPump for "gains your choice of"
/// menus whose modes each grant one keyword ability.
pub(super) fn keyword_option(
    g: &GameState,
    c: &SelectOptionsContext,
    memory: &mut Memory,
) -> Option<usize> {
    let source = c.source?;
    let o = g.object(source)?;
    if c.max != 1 || c.options.len() < 2 {
        return None;
    }
    let mut menu = None;
    for e in programs(o).into_iter().flatten() {
        walk(e, 0, &mut |x| {
            if menu.is_none()
                && let Some(choice) = x.downcast_ref::<ChooseModeEffect>()
                && choice.modes.len() == c.options.len()
            {
                let grants: Option<Vec<_>> = choice
                    .modes
                    .iter()
                    .map(|m| match m.effects.as_slice() {
                        [e] => granted_keyword(e).map(|(k, s, own)| (k, s.clone(), own)),
                        _ => None,
                    })
                    .collect();
                menu = grants;
            }
        });
    }
    let menu = menu?;
    // A menu of protection colors is chooseProtectionType (protect.rs).
    if menu.iter().all(|m| matches!(m.0, Keyword::Protection(_))) {
        return None;
    }
    let p = c.player;
    // A self-grant has no target (Multiform Wonder).
    let target = if menu.iter().all(|m| m.2) {
        Some(source)
    } else {
        pump_target(g, source, memory)
    };
    let untapped: Vec<_> = in_play(g, |who| g.are_opponents(p, who))
        .into_iter()
        .filter(|&id| creature(g, id) && !g.is_tapped(id))
        .collect();
    let mut possible = vec![];
    if let Some(t) = target {
        for (i, (keyword, grant, _)) in menu.iter().enumerate() {
            let has = match keyword {
                Keyword::Protection(_) => g.object(t).is_some_and(|o| {
                    o.abilities.iter().any(|a| {
                        matches!(&a.kind, AbilityKind::Static(s)
                            if s.protection_from().is_some() && s.protection_from() == grant.protection_from())
                    })
                }),
                _ => g.object_has_static_ability_id(t, grant.id()),
            };
            if has {
                continue;
            }
            match keyword {
                Keyword::Indestructible => {
                    if untapped.is_empty() {
                        continue;
                    }
                    possible = vec![i];
                    break;
                }
                Keyword::Flying => {
                    if untapped.is_empty() {
                        continue;
                    }
                    if !untapped.iter().any(|&id| {
                        g.object_has_static_ability_id(id, Key::Flying)
                            || g.object_has_static_ability_id(id, Key::Reach)
                    }) {
                        possible = vec![i];
                        break;
                    }
                }
                Keyword::Protection(color) => {
                    if !in_play(g, |who| g.are_opponents(p, who))
                        .into_iter()
                        .any(|id| colors_of(g, id).contains(*color))
                    {
                        continue;
                    }
                }
                Keyword::Other(_) => {}
            }
            possible.push(i);
        }
    }
    let pool: Vec<usize> = if possible.is_empty() {
        (0..menu.len()).collect()
    } else {
        possible
    };
    // Aggregates.random draws only for two or more items.
    let index = match pool.len() {
        1 => pool[0],
        n => pool[memory.roll(n as u64) as usize],
    };
    c.options
        .iter()
        .find(|o| o.index == index && o.legal)
        .map(|o| o.index)
}

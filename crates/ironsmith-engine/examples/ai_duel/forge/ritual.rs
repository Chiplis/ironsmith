// SPDX-License-Identifier: GPL-3.0-or-later
//! ManaAi: doManaRitualLogic for spells that add mana, the counter battery
//! variant, and the end step activation of a reusable mana ability to fire
//! a trigger limited to once each turn. Shapes come from compiled effects.
//! See NOTICE.md.
use super::*;
use ironsmith::{
    ChooseSpec, PlayerFilter, Value,
    ability::{ActivatedAbility, TriggeredAbility},
    effect::Effect,
    effects::RemoveAnyCountersFromSourceEffect,
    mana::ManaSymbol,
    mana_payment::program::ManaProduction,
    resolution::ResolutionProgram,
};

const ALL: u8 = 0b11111;

// The amount of mana a resolving ritual adds, as Forge's Produced and
// Amount parameters describe it.
#[derive(Default)]
struct Ritual {
    // Amount$ times Produced of the root Mana ability. Later production
    // effects (SubAbility$ DBMana) are not counted, as in Java.
    fixed: i32,
    // Produced color as a WUBRG mask, 0 for colorless.
    colors: u8,
    // Mana for each counter removed by the cost (ManaRitualBattery).
    battery: bool,
    // Mana for each card in the targeted opponent's hand (Rousing Refrain).
    hand: bool,
}

fn bit(symbol: ManaSymbol) -> u8 {
    match symbol {
        ManaSymbol::White => 1,
        ManaSymbol::Blue => 2,
        ManaSymbol::Black => 4,
        ManaSymbol::Red => 8,
        ManaSymbol::Green => 16,
        _ => 0,
    }
}

fn amount(v: &Value) -> Option<i32> {
    v.constant_integer().map(|n| n.clamp(0, 10_000) as i32)
}

// Reads the shape every AILogic$ ManaRitual script shares: mana of one
// color (or colorless) for its controller, optionally retained or
// restricted, with only a target and the card's own exile beside it.
// With a game, dynamic amounts and self-replacement branches are
// evaluated as AbilityUtils.calculateAmount would.
struct Reader<'a> {
    game: Option<(&'a GameState, PlayerId, ObjectId)>,
    ritual: Ritual,
    symbol: Option<ManaSymbol>,
    produced: bool,
}

impl Reader<'_> {
    fn value(&self, v: &Value) -> i32 {
        if let Some(n) = amount(v) {
            return n;
        }
        let Some((g, p, id)) = self.game else {
            return 0;
        };
        let ctx = ironsmith::effects::EffectContext::new_default(id, p);
        ironsmith::effects::helpers::resolve_value(g, v, &ctx)
            .unwrap_or(0)
            .clamp(0, 10_000) as i32
    }

    fn produce(&mut self, symbols: &[ManaSymbol]) -> Option<()> {
        for &s in symbols {
            if bit(s) == 0 && s != ManaSymbol::Colorless {
                return None;
            }
            match self.symbol {
                None => self.symbol = Some(s),
                Some(t) if t == s => {}
                Some(_) => return None,
            }
        }
        self.ritual.colors = self.symbol.map_or(0, bit);
        Some(())
    }

    fn visit(&mut self, e: &Effect, depth: u8) -> Option<()> {
        if depth >= 32 {
            return None;
        }
        let e = cards::instruction(e);
        if let Some(production) = e.mana_production() {
            let root = !self.produced;
            self.produced = true;
            match production {
                ManaProduction::Fixed { symbols, .. } => {
                    self.produce(symbols)?;
                    if root {
                        self.ritual.fixed += symbols.len() as i32;
                    }
                }
                ManaProduction::Repeated {
                    symbols,
                    amount: value,
                    ..
                } => {
                    self.produce(symbols)?;
                    let n = symbols.len() as i32;
                    match value.unhinted() {
                        Value::PriorEffectMetric { .. } => self.ritual.battery = true,
                        Value::Count(filter)
                            if filter.zone == Some(Zone::Hand)
                                && matches!(filter.owner, Some(PlayerFilter::Target(_))) =>
                        {
                            self.ritual.hand = true
                        }
                        // Scaled by an object the cost sacrificed: no
                        // ManaRitual script reads its cost this way.
                        Value::ManaValueOf(spec) if matches!(**spec, ChooseSpec::Tagged(_)) => {
                            return None;
                        }
                        v if root => self.ritual.fixed += n * self.value(v),
                        _ => {}
                    }
                }
                _ => return None,
            }
            return Some(());
        }
        use ironsmith_core::effect_capabilities::EffectKind as K;
        match e.0.effect_kind() {
            K::SequenceEffect | K::ManaRetainedEffect | K::ManaRestrictedEffect => {
                let mut result = Some(());
                e.visit_child_effects(&mut |child| {
                    if result.is_some() {
                        result = self.visit(child, depth + 1);
                    }
                });
                result
            }
            K::TargetOnlyEffect => Some(()),
            _ if e
                .downcast_ref::<ironsmith::effects::ExileEffect>()
                .is_some_and(|x| matches!(x.spec.base(), ChooseSpec::Source)) =>
            {
                Some(())
            }
            _ if e
                .downcast_ref::<ironsmith::effects::PutCountersEffect>()
                .is_some_and(|x| matches!(x.target.base(), ChooseSpec::Source)) =>
            {
                Some(())
            }
            _ => None,
        }
    }
}

impl Ritual {
    fn read_with(
        program: &ResolutionProgram,
        game: Option<(&GameState, PlayerId, ObjectId)>,
    ) -> Option<Self> {
        let mut reader = Reader {
            game,
            ritual: Self::default(),
            symbol: None,
            produced: false,
        };
        for segment in &program.segments {
            let mut effects = &segment.default_effects;
            if let Some((g, p, id)) = game {
                let ctx = ironsmith::effects::EffectContext::new_default(id, p);
                if let Some(branch) = segment.self_replacements.iter().find(|b| {
                    ironsmith::condition_eval::evaluate_condition_resolution(g, &b.condition, &ctx)
                        .unwrap_or(false)
                }) {
                    effects = &branch.replacement_effects;
                }
            }
            for e in effects {
                reader.visit(e, 0)?;
            }
        }
        reader.produced.then_some(reader.ritual)
    }

    // The shape alone, without amounts that depend on the game.
    fn read(program: &ResolutionProgram) -> Option<Self> {
        Self::read_with(program, None)
    }

    // doManaRitualLogic's manaReceived for this game.
    fn evaluate(
        g: &GameState,
        p: PlayerId,
        id: ObjectId,
        program: &ResolutionProgram,
    ) -> Option<Self> {
        Self::read_with(program, Some((g, p, id)))
    }
}

// Every color a mana ability can produce.
fn production_colors(e: &Effect, depth: u8) -> u8 {
    if depth >= 32 {
        return 0;
    }
    let e = cards::instruction(e);
    if let Some(production) = e.mana_production() {
        return match production {
            ManaProduction::Fixed { symbols, .. } | ManaProduction::Repeated { symbols, .. } => {
                symbols.iter().map(|&s| bit(s)).fold(0, |a, b| a | b)
            }
            ManaProduction::ChooseColors { .. } | ManaProduction::ChosenColor { .. } => ALL,
            _ => 0,
        };
    }
    let mut mask = 0;
    e.visit_child_effects(&mut |child| mask |= production_colors(child, depth + 1));
    mask
}

/// The produced and potential colors of untapped mana sources.
fn source_colors(o: &Object) -> Option<u8> {
    let p = production::Production::from(o, &cards::features(o), false);
    let mut mask = p
        .pips
        .iter()
        .take(5)
        .enumerate()
        .filter(|(_, n)| **n > 0)
        .fold(0u8, |m, (i, _)| m | (1 << i));
    let mut any = p.pips.iter().any(|&n| n > 0) || p.estimate > 0;
    for ability in o.abilities.iter().filter(|a| a.is_mana_ability()) {
        any = true;
        if let AbilityKind::Activated(act) = &ability.kind {
            for e in act.effects.segments.iter().flat_map(|s| &s.default_effects) {
                mask |= production_colors(e, 0);
            }
            if let Some(out) = &act.mana_output {
                mask |= out.iter().map(|&s| bit(s)).fold(0, |a, b| a | b);
            }
        }
    }
    any.then_some(mask)
}

// ComputerUtilMana.getAvailableManaSources and
// ComputerUtilCost.getAvailableManaColors. A tapped source cannot pay a
// tap cost, and a summoning sick creature cannot pay it either.
fn sources(g: &GameState, p: PlayerId) -> (i32, u8) {
    let (mut count, mut colors) = (0, 0);
    for &id in &g.battlefield {
        if g.current_controller(id) != Some(p) || g.is_tapped(id) {
            continue;
        }
        let Some(o) = g.object(id) else { continue };
        let Some(mask) = source_colors(o) else {
            continue;
        };
        colors |= mask;
        if !(g.current_has_card_type(id, CardType::Creature)
            && g.is_summoning_sick(id)
            && !g.object_has_static_ability_id(id, Key::Haste))
        {
            count += 1;
        }
    }
    (count, colors)
}

// ManaCost.canBePaidWithAvailable for colored shards.
fn payable_colors(cost: &ironsmith::ManaCost, colors: u8) -> bool {
    cost.pips().iter().all(|pip| {
        pip.iter().any(|&s| {
            let b = bit(s);
            b == 0 || colors & b != 0
        })
    })
}

fn colored(cost: &ironsmith::ManaCost) -> bool {
    cost.pips()
        .iter()
        .any(|pip| pip.iter().all(|&s| bit(s) != 0))
}

fn color_mask(o: &Object) -> u8 {
    let set = o.colors();
    [
        (ironsmith::Color::White, 1),
        (ironsmith::Color::Blue, 2),
        (ironsmith::Color::Black, 4),
        (ironsmith::Color::Red, 8),
        (ironsmith::Color::Green, 16),
    ]
    .iter()
    .filter(|(c, _)| set.contains(*c))
    .fold(0, |m, (_, b)| m | b)
}

fn ritual_program(o: &Object) -> bool {
    o.spell_effect
        .as_ref()
        .is_some_and(|p| Ritual::read(p).is_some())
}

// The cards in hand that the AI would cast with the extra mana, as the
// mana values that pass Forge's filters.
fn castable(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    ritual: &Ritual,
    search: i32,
    colors: u8,
    memory: &mut Memory,
) -> Vec<i32> {
    let name = g.object(id).map(|o| o.name.clone());
    let main2 = g.turn.phase == Phase::NextMain;
    let mut found = vec![];
    for &card in &g.players[p.index()].hand {
        if card == id {
            continue;
        }
        let Some(o) = g.object(card) else { continue };
        if o.is_land() || name.as_deref() == Some(o.name.as_str()) || ritual_program(o) {
            continue;
        }
        let Some(cost) = o.mana_cost.as_deref() else {
            continue;
        };
        if cost.mana_value() == 0 && !cost.has_x() {
            continue;
        }
        if colored(cost) && !payable_colors(cost, colors) {
            continue;
        }
        if o.is_permanent() && !o.has_static_ability_id(Key::Haste) && !main2 {
            continue;
        }
        if o.card_types.contains(&CardType::Instant) {
            continue;
        }
        // canPlaySa on a copy without its mana cost.
        let method = ironsmith::CastingMethod::Normal;
        let (score, _) = spell::cast(g, p, card, o, &method, memory);
        if score <= 0 || (o.is_permanent() && !entrance::willing(g, p, card, o, memory)) {
            continue;
        }
        let mv = mana_value(o);
        let mask = color_mask(o);
        if mv <= search && (mask == 0 || mask & ritual.colors != 0) {
            found.push(mv);
        }
    }
    found
}

fn opponents_by_hand(g: &GameState, p: PlayerId) -> Option<PlayerId> {
    g.players
        .iter()
        .map(|x| x.id)
        .filter(|&q| g.are_opponents(p, q) && g.players[q.index()].is_in_game())
        .max_by_key(|&q| g.players[q.index()].hand.len())
}

fn removable(act: &ActivatedAbility) -> Option<ironsmith::object::CounterType> {
    act.mana_cost.costs().iter().find_map(|cost| {
        cost.effect_ref()
            .and_then(|e| cards::instruction(e).downcast_ref::<RemoveAnyCountersFromSourceEffect>())
            .filter(|e| !e.display_x && !e.remove_all)
            .and_then(|e| e.counter_type)
    })
}

/// A mana ability that removes any number of counters for mana.
pub(super) fn battery(act: &ActivatedAbility) -> bool {
    removable(act).is_some() && Ritual::read(&act.effects).is_some_and(|r| r.battery)
}

/// ManaAi.doManaRitualLogic for a spell or a battery activation.
pub(super) fn spell(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    program: &ResolutionProgram,
    activation: Option<&ActivatedAbility>,
    plan: &mut Plan,
    memory: &mut Memory,
) -> Option<i32> {
    if let Some(act) = activation
        && !battery(act)
    {
        return activation_logic(g, p, id, act, program);
    }
    // ManaAi without AILogic: a Mana spell is never a reusable resource,
    // so checkApiLogic answers CantPlayAi.
    let Some(ritual) = Ritual::evaluate(g, p, id, program) else {
        return activation.is_none().then_some(0);
    };
    let counter = activation.and_then(removable);
    if ritual.battery && counter.is_none() {
        return None;
    }
    plan.primary = Role::Ritual;
    let mut received = ritual.fixed;
    if ritual.hand {
        let Some(foe) = opponents_by_hand(g, p) else {
            return Some(0);
        };
        plan.announcement.targets = Some(vec![Target::Player(foe)]);
        received += g.players[foe.index()].hand.len() as i32;
    }
    let mut counters = 0;
    let surplus = ritual.fixed;
    if let Some(kind) = counter {
        counters = g.counter_count(id, kind) as i32;
        received = counters + surplus;
    }
    let own_cost = match activation {
        Some(act) => act
            .mana_cost
            .costs()
            .iter()
            .filter_map(|c| c.mana_cost_ref())
            .map(|m| m.mana_value() as i32)
            .sum(),
        None => g.object(id).map_or(0, mana_value),
    };
    let (count, colors) = sources(g, p);
    let search = count - own_cost + received;
    if search <= 0 {
        return Some(0);
    }
    let found = castable(g, p, id, &ritual, search, colors, memory);
    if counter.is_some() {
        let most = found.iter().copied().max().unwrap_or(i32::MIN);
        let x = counters.min(most.saturating_sub(surplus));
        // checkRemoveCounterCost declines removing zero counters.
        if counters <= 0 || x <= 0 {
            return Some(0);
        }
        plan.pay_x = Some(x as u32);
    }
    if found.is_empty() {
        return Some(0);
    }
    let own_main =
        g.turn.active_player == p && matches!(g.turn.phase, Phase::FirstMain | Phase::NextMain);
    Some(if own_main { 550 } else { 0 })
}

fn next_turn(g: &GameState) -> Option<PlayerId> {
    g.upcoming_turn_player()
        .or_else(|| g.next_player_in_game_after(g.turn.active_player))
}

fn once_each_turn(t: &TriggeredAbility) -> bool {
    use ironsmith_core::trigger_model::TriggerKind;
    matches!(
        t.intervening_if,
        Some(ironsmith::ConditionExpr::MaxTimesEachTurn(_))
    ) && t
        .trigger
        .compiled_model()
        .is_some_and(|m| matches!(m.kind, TriggerKind::SourceManaAbilityResolves))
}

// AILogic$ ActivateOnce: a trigger on the source that a resolving mana
// ability fires, limited to once each turn and not yet fired.
fn once_pending(g: &GameState, id: ObjectId) -> bool {
    let fired = g
        .turn_store
        .turn_history
        .triggers_fired_this_turn
        .keys()
        .any(|(source, _)| *source == id);
    !fired
        && g.current_abilities(id).is_some_and(|list| {
            list.iter()
                .any(|a| matches!(&a.kind, AbilityKind::Triggered(t) if once_each_turn(t)))
        })
}

// Mana burn is the only loss from an unspent pool in this port.
fn burn_harmless(g: &GameState, p: PlayerId) -> bool {
    !g.can_lose_game(p)
        || !g
            .battlefield
            .iter()
            .any(|&o| g.object_has_static_ability_id(o, Key::LoseLifeForUnspentMana))
}

// ManaAi.improvesPosition. willUntap and canRampPool read authored SVars
// and pool retention, which this port does not recognize.
fn improves(g: &GameState, p: PlayerId, id: ObjectId) -> bool {
    g.turn.step == Some(Step::End)
        && next_turn(g) == Some(p)
        && burn_harmless(g, p)
        && once_pending(g, id)
}

// Cost.hasNoManaCost and isReusuableResource: a tap cost alone.
fn reusable(act: &ActivatedAbility) -> bool {
    act.mana_cost.costs().iter().all(|c| c.requires_tap())
}

/// A mana ability that ManaAi considers outside of payment.
pub(super) fn considered(g: &GameState, id: ObjectId, act: &ActivatedAbility) -> bool {
    battery(act) || (reusable(act) && once_pending(g, id))
}

// checkPhaseRestrictions and checkApiLogic without AILogic.
fn activation_logic(
    g: &GameState,
    p: PlayerId,
    id: ObjectId,
    act: &ActivatedAbility,
    program: &ResolutionProgram,
) -> Option<i32> {
    if !considered(g, id, act) {
        return None;
    }
    let better = improves(g, p, id);
    if !better && g.turn.phase != Phase::NextMain {
        return Some(0);
    }
    let single = program
        .segments
        .iter()
        .map(|s| s.default_effects.len())
        .sum::<usize>()
        <= 1;
    let willing = reusable(act) && single && (better || spell::threat::on_board(g, id, Role::Save));
    Some(if willing { 600 } else { 0 })
}

/// The number of counters removed for a battery, chosen with the ritual.
pub(super) fn counters(g: &GameState, c: &NumberContext, memory: &Memory) -> Option<u32> {
    let id = c.source?;
    let o = g.object(id)?;
    let has_battery = o
        .abilities
        .iter()
        .any(|a| matches!(&a.kind, AbilityKind::Activated(act) if battery(act)));
    if !has_battery {
        return None;
    }
    let x = Plan::current(g, id, memory).pay_x?;
    Some(x.clamp(c.min, c.max))
}

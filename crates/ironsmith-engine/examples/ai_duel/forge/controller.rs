// SPDX-License-Identifier: GPL-3.0-or-later
//! Standalone engine adapter. The training Agent and browser duel API have
//! two fixed seats. This adapter has no model, training arrays, or seat cap.
use super::*;
use ironsmith::{
    cards::CardDefinition,
    decision::{DecisionMaker, SelectFirstDecisionMaker},
    decisions::spec::{AttackerDeclaration, BlockerDeclaration},
    decisions::specs::ProliferateResponse,
    mana_payment::ManaPaymentResponse,
    object::CounterType,
};

#[derive(Clone)]
struct State {
    memory: Memory,
    lands: usize,
    failed: Vec<LegalAction>,
}

/// A Forge policy for engine games of any size. Give each new game a fresh
/// controller. The deck supplies aggregate counts for mulligans and library searches.
/// Seats share a match RNG and keep separate profiles and retry state.
#[derive(Clone)]
pub struct ForgeController {
    seats: Vec<State>,
    turn: Option<u32>,
    last: Option<(PlayerId, LegalAction)>,
    seed: u64,
    random_owner: Option<PlayerId>,
    pub(super) trial: Option<simulation::Trial>,
}

impl ForgeController {
    pub fn new(seed: u64) -> Self {
        Self {
            seats: Vec::new(),
            turn: None,
            last: None,
            seed,
            random_owner: None,
            trial: None,
        }
    }

    /// Configure a seat before the game. Other seats default to the Default
    /// profile and keep their opening hand if no deck was provided.
    pub fn set_seat(&mut self, player: PlayerId, profile: Profile, deck: &[CardDefinition]) {
        let state = self.state(player);
        state.memory.profile = profile;
        state.memory.register_deck(deck);
        state.memory.starting_gates = Some(
            deck.iter()
                .filter(|d| d.card.subtypes.contains(&ironsmith::Subtype::Gate))
                .count(),
        );
        state.memory.native_search = None;
        state.memory.planned.clear();
        state.lands = deck
            .iter()
            .filter(|card| card.card.card_types.contains(&CardType::Land))
            .count();
        let profiles: std::sync::Arc<[_]> = self.seats.iter().map(|s| s.memory.profile).collect();
        for seat in &mut self.seats {
            seat.memory.seat_profiles = profiles.clone();
        }
    }
    /// Enable Forge's simulation picker for one seat. Other seats retain
    /// their own policy and never receive this player's deck information.
    pub fn set_simulation_seat(
        &mut self,
        player: PlayerId,
        profile: Profile,
        deck: &[CardDefinition],
    ) {
        self.set_seat(player, profile, deck);
        self.state(player).memory.set_simulation(deck);
    }
    /// Run before opening hands, with the complete starting deck and
    /// outside-game candidate IDs. Forge shuffles only legal candidates,
    /// using Collections.shuffle independently from the game RNG.
    pub fn assign_companion(
        &mut self,
        g: &mut GameState,
        p: PlayerId,
        starting_deck: &[ObjectId],
        candidates: &[ObjectId],
        minimum_deck_size: usize,
    ) -> Option<ObjectId> {
        if g.player(p)?.companion.is_some() || candidates.is_empty() {
            return None;
        }
        let deck = starting_deck
            .iter()
            .map(|&id| {
                g.object(id)
                    .map(ironsmith::companion_deck_facts_from_object)
            })
            .collect::<Option<Vec<_>>>()?;
        let mut legal = vec![];
        for &id in candidates {
            let Some(card) = g.object(id) else { continue };
            if card.owner != p || card.zone != Zone::OutsideGame || legal.contains(&id) {
                continue;
            }
            if let Some(rule) = card.abilities.iter().find_map(|a| match &a.kind {
                AbilityKind::Static(ability) => ability.companion_deck_condition(),
                _ => None,
            }) && rule.is_fulfilled_by(&deck, minimum_deck_size)
            {
                legal.push(id);
            }
        }
        let mut order: Vec<_> = (0..legal.len()).collect();
        self.state(p).memory.shuffle_modes(&mut order);
        let id = legal[*order.first()?];
        g.designate_companion(p, id, starting_deck, minimum_deck_size)
            .ok()?;
        Some(id)
    }
    /// Apply Forge's optional sideboarding step before the next game. Pass
    /// both lists in deck order and any (main, sideboard) name pairs from
    /// the match plan. The caller opts in by invoking this method. A false
    /// result leaves both lists alone. A true result can include zero swaps.
    pub fn sideboard(
        &mut self,
        player: PlayerId,
        main: &mut Vec<CardDefinition>,
        sideboard: &mut Vec<CardDefinition>,
        won: bool,
        limited: bool,
        plan: &[(&str, &str)],
    ) -> bool {
        let state = self.with_random_stream(player);
        if !sideboard::apply(&mut state.memory, main, sideboard, won, limited, plan) {
            return false;
        }
        let profile = state.memory.profile;
        if state.memory.native_search.is_some() {
            self.set_simulation_seat(player, profile, main);
        } else {
            self.set_seat(player, profile, main);
        }
        true
    }

    /// Priority searches, scored lines and departures from the profile.
    pub fn search_counts(&self, player: PlayerId) -> [u32; 3] {
        self.seats
            .get(player.index())
            .and_then(|s| s.memory.native_search.map(|s| s.1))
            .unwrap_or_default()
    }

    pub(super) fn for_trial(
        g: &GameState,
        p: PlayerId,
        memory: &Memory,
        trial: simulation::Trial,
    ) -> Self {
        let mut chooser = Self::new(0);
        for (i, profile) in memory.seat_profiles.iter().copied().enumerate() {
            let seat = chooser.state(PlayerId::from_index(i as u8));
            seat.memory.profile = profile;
            seat.memory.seat_profiles = memory.seat_profiles.clone();
        }
        chooser.begin(g, p).memory = memory.clone();
        chooser.trial = Some(trial);
        chooser
    }
    fn state(&mut self, player: PlayerId) -> &mut State {
        while self.seats.len() <= player.index() {
            self.seats.push(State {
                memory: Memory::new(self.seed),
                lands: 0,
                failed: Vec::new(),
            });
        }
        &mut self.seats[player.index()]
    }
    fn begin(&mut self, g: &GameState, p: PlayerId) -> &mut State {
        if self.turn != Some(g.turn.turn_number) {
            self.turn = Some(g.turn.turn_number);
            self.last = None;
            for state in &mut self.seats {
                state.memory.next_turn();
                state.failed.clear();
            }
        }
        self.with_random_stream(p)
    }
    #[cfg(test)]
    pub(super) fn next_random(&mut self, bound: u64) -> u64 {
        let p = self.random_owner.unwrap_or(PlayerId::from_index(0));
        self.state(p).memory.roll(bound)
    }
    fn with_random_stream(&mut self, p: PlayerId) -> &mut State {
        if let Some(last) = self.random_owner.replace(p)
            && last != p
        {
            let sequence = self.seats[last.index()].memory.sequence;
            self.state(p).memory.sequence = sequence;
        }
        self.state(p)
    }
}

impl DecisionMaker for ForgeController {
    fn on_auto_pass(&mut self, g: &GameState, p: PlayerId) {
        self.begin(g, p).memory.auto_pass(g, p);
    }

    fn answers_player_choices(&self) -> bool {
        true
    }

    fn view_cards(&mut self, g: &GameState, p: PlayerId, ids: &[ObjectId], c: &ViewCardsContext) {
        self.begin(g, p).memory.view(g, p, ids, c);
    }
    fn on_action_cancelled(&mut self, _: &GameState, _: &str) {
        if let Some(trial) = &mut self.trial {
            trial.failed = true;
        }
        if let Some((p, action)) = self.last.take() {
            let state = self.state(p);
            state.failed.push(action);
            state.memory.intent = None;
        }
    }
    fn decide_priority(&mut self, g: &GameState, c: &PriorityContext) -> LegalAction {
        if let Some(trial) = &mut self.trial {
            let Some(action) = trial.next(g, c) else {
                return LegalAction::PassPriority;
            };
            self.begin(g, c.player).memory.suggestion = Some(action);
        }
        let state = self.begin(g, c.player);
        let lands = state.lands;
        let result = priority(g, c, || lands, &mut state.memory, &state.failed)
            .unwrap_or(LegalAction::PassPriority);
        if result == LegalAction::PassPriority {
            state.failed.clear();
        }
        self.last = (result != LegalAction::PassPriority).then(|| (c.player, result.clone()));
        result
    }
    fn decide_attackers(
        &mut self,
        g: &GameState,
        c: &AttackersContext,
    ) -> Vec<AttackerDeclaration> {
        attackers(g, c, &mut self.begin(g, c.player).memory)
    }
    fn decide_blockers(&mut self, g: &GameState, c: &BlockersContext) -> Vec<BlockerDeclaration> {
        blockers(g, c, &mut self.begin(g, c.player).memory)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        let memory = &mut self.begin(g, c.player).memory;
        // IronSmith asks whether to pay an unless cost before it proposes
        // the payment, so the willingness check belongs to this prompt.
        if c.can_accept
            && let Some(pay) = super::costs::unless(g, c, memory)
        {
            return pay;
        }
        boolean(g, c, memory)
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        if let Some(x) = self.trial.as_mut().and_then(|t| t.announce_x(g, c)) {
            return x;
        }
        number(g, c, &mut self.begin(g, c.player).memory)
    }
    fn decide_order(&mut self, g: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        order(g, c, &self.begin(g, c.player).memory)
    }
    fn decide_partition(&mut self, g: &GameState, c: &PartitionContext) -> Vec<ObjectId> {
        partition(g, c, &mut self.begin(g, c.player).memory)
    }
    fn decide_proliferate(&mut self, g: &GameState, c: &ProliferateContext) -> ProliferateResponse {
        proliferate(g, c, self.begin(g, c.player).memory.profile)
    }
    fn decide_mana_payment(
        &mut self,
        g: &GameState,
        c: &ManaPaymentContext,
    ) -> ManaPaymentResponse {
        if let Some(answer) = reserve(g, c, &self.begin(g, c.player).memory) {
            return answer;
        }
        if c.plan.payable
            && (c.plan.life_to_pay == 0
                || i64::from(c.plan.life_to_pay) < i64::from(g.players[c.player.index()].life))
        {
            ManaPaymentResponse::Confirm {
                plan_id: c.plan.id,
                request_hash: c.plan.request_hash,
            }
        } else {
            ManaPaymentResponse::Cancel
        }
    }
    fn decide_text(&mut self, g: &GameState, c: &TextInputContext) -> String {
        if c.require_known_value
            && let Some(name) = card_name(g, c, &mut self.begin(g, c.player).memory)
        {
            return name;
        }
        SelectFirstDecisionMaker.decide_text(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        let memory = &mut self.begin(g, c.player).memory;
        let mut answer = options(g, c, memory)
            .or_else(|| fallback::options(c))
            .unwrap_or_default();
        if c.source.is_some_and(|id| {
            !c.options.is_empty() && Plan::current(g, id, memory).modes.len() == c.options.len()
        }) && let Some(trial) = &mut self.trial
        {
            trial.mode_choices(g, c, &mut answer);
            if let Some((_, plan)) = &mut self.state(c.player).memory.intent {
                plan.chosen = answer.clone();
            }
        }
        answer
    }
    fn decide_colors(&mut self, g: &GameState, c: &ColorsContext) -> Vec<ironsmith::Color> {
        colors(g, c, &self.begin(g, c.player).memory)
            .or_else(|| fallback::colors(c))
            .unwrap_or_default()
    }
    fn decide_counters(&mut self, g: &GameState, c: &CountersContext) -> Vec<(CounterType, u32)> {
        counters(g, c)
            .or_else(|| fallback::counters(c))
            .unwrap_or_default()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self
            .trial
            .as_mut()
            .and_then(|trial| trial.card_choice(g, c))
        {
            return vec![id];
        }
        objects(g, c, &mut self.begin(g, c.player).memory)
            .or_else(|| fallback::objects(g, c))
            .unwrap_or_default()
    }
    fn decide_distribute(&mut self, g: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        self.begin(g, c.player);
        distribute_with_trial(
            g,
            c,
            &self.seats[c.player.index()].memory,
            self.trial.as_ref(),
        )
        .or_else(|| fallback::distribute(c))
        .unwrap_or_default()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        let mut answer = targets(g, c, &mut self.begin(g, c.player).memory)
            .or_else(|| fallback::targets(c))
            .unwrap_or_default();
        if let Some(trial) = &mut self.trial {
            trial.target_choices(g, c, &mut answer)
        }
        super::mana_order::note_targets(&mut self.state(c.player).memory, c, &answer);
        answer
    }
}

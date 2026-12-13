use super::{
    Rng, fallback, mechanics,
    prompts::{Choice, Trace},
};
use crate::policy::{Model, Row};
#[cfg(test)]
use ironsmith::Zone;
use ironsmith::decision::{DecisionMaker, LegalAction};
use ironsmith::decisions::context::{
    AttackersContext, BlockersContext, PriorityContext, TargetsContext,
};
use ironsmith::decisions::spec::{AttackerDeclaration, BlockerDeclaration};
use ironsmith::{GameState, ObjectId, PlayerId};
use ironsmith::{game_state::Target, targeting::validate_flat_target_assignment};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Seat<'a> {
    Teacher,
    Random,
    Network(&'a Model),
}

pub struct Agent<'a> {
    pub lists: crate::interaction::Lists,
    pub prompts: Trace,
    pub pending_instant: [Option<ObjectId>; 2],
    pub seats: [Seat<'a>; 2],
    rng: Rng,
    record: bool,
    pub samples: Vec<Value>,
    pub self_play: bool,
    pub collect_combat: bool,
    pub observe: bool,
    pub audit: bool,
    pub practice: bool,
    pub signals: [bool; 2],
    pub lessons: Vec<Value>,
    pub combat_boards: Vec<(usize, Vec<f32>)>,
    pub expert: bool,
    pub plan_expert: bool,
    pub export_menus: bool,
    pub ranked: [u64; 2],
    pub reranked: [u64; 2],
    pub spells: bool,
    // Opponent, enemy creature, friendly, missed immediate lethal.
    pub targets: [[u64; 4]; 2],
    pub searched: [u64; 2],
    pub changed: [u64; 2],
    pub search_stats: [crate::duel::SearchStats; 2],
    pub boards: Vec<(usize, crate::duel::Features)>,
    pub decisions: [[u64; 4]; 2],
    cancelled: bool,
    blocked: Option<&'static str>,
    priority_count: usize,
    pub events: [mechanics::Counts; 2],
}

// Fields passed to the original per-card scorer. No object indices,
// card names, deck identities, RNG state, opponent hand contents or outcome.
#[derive(Clone, Copy, Default)]
struct Body {
    cost: u32,
    power: i32,
    toughness: i32,
    damage: i32,
}

fn body(game: &GameState, id: ObjectId) -> Body {
    let Some(obj) = game.object(id) else {
        return Body::default();
    };
    let cost = obj.mana_cost.as_ref().map_or(0, |cost| cost.mana_value());
    Body {
        cost,
        damage: crate::cards::direct_damage(obj).unwrap_or_default(),
        power: obj.power().unwrap_or(0),
        toughness: obj.toughness().unwrap_or(0),
    }
}

#[derive(Clone, Copy)]
enum Action {
    Pass,
    Land,
    Cast,
    Hold,
    Attack,
    Decline,
    Block,
}

struct Board {
    row: Row,
    defenders: Vec<Body>,
    life: i32,
}

impl Board {
    fn observe(game: &GameState, player: PlayerId) -> Self {
        let mut row = [0.; 28];
        let me = &game.players[player.index()];
        let foe = &game.players[1 - player.index()];
        row[0] = me.life as f32 / 20.;
        row[1] = foe.life as f32 / 20.;
        row[2] = me.hand.len() as f32 / 7.;
        row[3] = foe.hand.len() as f32 / 7.;
        let mut defenders = Vec::new();
        for &id in &game.battlefield {
            let Some(obj) = game.object(id) else { continue };
            let enemy = game.controller_of(obj) != player;
            if obj.is_creature() {
                row[4 + enemy as usize] += 0.125;
                if !game.is_tapped(id) {
                    row[6 + enemy as usize] += 0.125;
                    if enemy {
                        defenders.push(body(game, id));
                    }
                }
            }
        }
        Self {
            row,
            defenders,
            life: me.life,
        }
    }

    // Columns 8..15 encode pass, land, cast, hold, attack, decline, block.
    // Columns 15..20 describe the card and the projected vanilla combat.
    fn candidate(&self, kind: Action, unit: Body, opposing: Option<Body>) -> Row {
        let mut row = self.row;
        row[8 + kind as usize] = 1.;
        if unit.damage > 0 {
            row[20] = 1.;
            row[21] = unit.damage as f32 / 6.;
        }
        row[15] = unit.cost as f32 / 6.;
        row[16] = unit.power as f32 / 6.;
        row[17] = unit.toughness as f32 / 6.;
        if let Some(other) = opposing {
            // Damage margins, including even trades. The network never
            // receives the teacher's score or the label as an input.
            row[18] = (other.power - unit.toughness) as f32 / 6.;
            row[19] = (unit.power - other.toughness) as f32 / 6.;
        } else {
            row[18] = -1.;
            row[19] = 1.;
        }
        row
    }
}

impl<'a> Agent<'a> {
    pub fn new(seats: [Seat<'a>; 2], seed: u64, record: bool) -> Self {
        Self {
            lists: Default::default(),
            prompts: Trace::default(),
            pending_instant: [None; 2],
            seats,
            rng: Rng(seed ^ 0x1deacafe),
            record,
            samples: vec![],
            self_play: false,
            collect_combat: false,
            observe: false,
            audit: false,
            signals: [false; 2],
            practice: false,
            lessons: vec![],
            combat_boards: vec![],
            expert: false,
            plan_expert: false,
            export_menus: false,
            ranked: [0; 2],
            reranked: [0; 2],
            spells: false,
            targets: [[0; 4]; 2],
            searched: [0; 2],
            changed: [0; 2],
            search_stats: Default::default(),
            boards: Vec::new(),
            decisions: [[0; 4]; 2],
            cancelled: false,
            blocked: None,
            priority_count: 0,
            events: Default::default(),
        }
    }

    pub fn predictor(model: &'a Model, lists: &crate::interaction::Lists) -> Self {
        let mut agent = Self::new([Seat::Network(model); 2], 0, false);
        agent.lists = lists.clone();
        agent
    }

    // All three policies receive the exact same ordered menu. On a tie,
    // prefer its first option and keep the mapping back to the original ID.
    fn pick(&mut self, player: PlayerId, kind: usize, options: &[(Row, i32)]) -> usize {
        self.pick_with_cards(player, kind, options, &[])
    }
    fn pick_with_cards(
        &mut self,
        player: PlayerId,
        kind: usize,
        options: &[(Row, i32)],
        cards: &[crate::cards::Features],
    ) -> usize {
        if options.len() == 1 {
            return 0;
        }
        let seat = player.index();
        self.decisions[seat][kind] += 1;
        let chosen = match self.seats[seat] {
            Seat::Random => (self.rng.next() % options.len() as u64) as usize,
            Seat::Teacher => {
                options
                    .iter()
                    .enumerate()
                    .rev()
                    .max_by_key(|(_, (_, score))| *score)
                    .unwrap()
                    .0
            }
            // Only explore combat in training. Keep land drops and payment
            // behavior stable, and never perturb evaluation matches.
            Seat::Network(_)
                if self.self_play && matches!(kind, 1 | 2) && self.rng.next() % 10 == 0 =>
            {
                (self.rng.next() % options.len() as u64) as usize
            }
            Seat::Network(model) => {
                let mut best = (0, f32::NEG_INFINITY);
                for (index, (row, _)) in options.iter().enumerate() {
                    let score = match (&model.cards, cards.get(index)) {
                        (Some(head), Some(x)) => head.score(row, x),
                        _ => model.score(row),
                    };
                    if score > best.1 {
                        best = (index, score)
                    }
                }
                best.0
            }
        };
        if self.record && !(self.expert && matches!(kind, 1 | 2)) {
            self.label(player, kind, options, chosen);
        }
        chosen
    }

    fn label(&mut self, player: PlayerId, kind: usize, options: &[(Row, i32)], chosen: usize) {
        if options.len() < 2 {
            return;
        }
        let n = if self.spells { 28 } else { 20 };
        let rows: Vec<_> = options.iter().map(|(row, _)| &row[..n]).collect();
        self.samples
            .push(json!({"seat":player.index(),"kind":kind,"rows":rows,"chosen":chosen}));
    }
}

impl Agent<'_> {
    // DecisionMaker uses awaiting_choice to distinguish a pending prompt
    // from a submitted empty answer. TurnRunner checks the same flag.
    pub(crate) fn checked<T: Default>(&mut self, answer: Option<T>, reason: &'static str) -> T {
        answer.unwrap_or_else(|| {
            self.blocked.get_or_insert(reason);
            T::default()
        })
    }
    pub fn ready(&self) -> Result<(), String> {
        match self.blocked {
            Some(reason) => Err(format!("AI decision pending ({reason})")),
            None => Ok(()),
        }
    }
    pub fn next_turn(&mut self) {
        self.priority_count = 0;
        self.pending_instant = [None; 2];
        self.cancelled = false;
    }
    fn priority_fallback(&mut self, action: Option<&LegalAction>) -> LegalAction {
        if let Some(a) = action {
            return a.clone();
        }
        self.blocked.get_or_insert("no safe priority action");
        LegalAction::PassPriority
    }
}

impl DecisionMaker for Agent<'_> {
    fn awaiting_choice(&self) -> bool {
        self.blocked.is_some()
    }
    fn on_action_cancelled(&mut self, _: &GameState, _: &str) {
        self.prompts.cancelled += 1;
        self.cancelled = true;
        self.pending_instant = [None; 2];
    }
    fn decide_boolean(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        self.compare(
            g,
            c.player,
            c.source,
            "boolean",
            &c.description,
            c.can_accept.then(|| [Choice::amount(0), Choice::amount(1)]),
        )
    }
    fn decide_number(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        let alt = c.min.saturating_add(1);
        let take = self.compare(
            g,
            c.player,
            c.source,
            "number",
            &c.description,
            (c.min < c.max).then(|| [Choice::amount(c.min as usize), Choice::amount(alt as usize)]),
        );
        self.checked(
            (c.min <= c.max).then_some(if take { alt } else { c.min }),
            "number",
        )
    }
    fn decide_order(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.prompts.count(c.player, "order", true);
        c.items.iter().map(|(id, _)| *id).collect()
    }
    fn decide_partition(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        let alt: Vec<_> = c.cards.first().map(|(id, _)| *id).into_iter().collect();
        if self.compare(
            g,
            c.player,
            c.source,
            "partition",
            &c.description,
            (!alt.is_empty()).then(|| [Choice::default(), Choice::objects(&alt)]),
        ) {
            alt
        } else {
            vec![]
        }
    }
    fn decide_proliferate(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ProliferateContext,
    ) -> ironsmith::decisions::specs::ProliferateResponse {
        self.prompts.count(c.player, "proliferate", true);
        Default::default()
    }
    fn decide_mana_payment(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ManaPaymentContext,
    ) -> ironsmith::mana_payment::ManaPaymentResponse {
        use ironsmith::mana_payment::ManaPaymentResponse;
        self.prompts.count(c.player, "mana", false);
        if c.plan.payable {
            ManaPaymentResponse::Confirm {
                plan_id: c.plan.id,
                request_hash: c.plan.request_hash,
            }
        } else {
            ManaPaymentResponse::Cancel
        }
    }
    fn decide_text(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        self.prompts.count(c.player, "text", true);
        if c.require_known_value
            || c.allowed_names.is_some()
            || c.name_filter.is_some()
            || !c.excluded_names.is_empty()
        {
            let answer = c
                .initial_value
                .clone()
                .filter(|s| c.allows_card_name(g, s))
                .or_else(|| c.first_legal_card_name(g));
            self.checked(answer, "card name")
        } else {
            c.initial_value.clone().unwrap_or_default()
        }
    }
    fn decide_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        self.generic_options(g, c)
    }
    fn decide_colors(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::color::Color> {
        self.prompts.count(c.player, "colors", true);
        self.checked(fallback::colors(c), "colors")
    }
    fn decide_counters(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(ironsmith::object::CounterType, u32)> {
        self.prompts.count(c.player, "counters", true);
        self.checked(fallback::counters(c), "counters")
    }

    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        use LegalAction::*;
        self.prompts.count(ctx.player, "priority", false);
        self.priority_count += 1;
        if self.priority_count > 1024 || self.awaiting_choice() {
            self.blocked.get_or_insert("priority limit");
            return PassPriority;
        }
        let seat = ctx.player.index();
        let pass = ctx.actions.iter().find(|a| matches!(a, PassPriority));
        if std::mem::take(&mut self.cancelled) {
            return self.priority_fallback(pass);
        }
        let safe = |a: &LegalAction| {
            if matches!(a, PassPriority) {
                return true;
            }
            if ctx
                .payment_proven_actions
                .as_ref()
                .is_some_and(|v| !v.contains(a))
            {
                return false;
            }
            match a {
                PlayLand { land_id: id }
                | PlayLandBackFace { land_id: id }
                | CastSpell { spell_id: id, .. } => game.object(*id).is_some(),
                ShortcutLoop => false,
                _ => true,
            }
        };
        let forced = || pass.or_else(|| ctx.actions.iter().find(|a| safe(a)));
        if let Some(a) = ctx
            .actions
            .iter()
            .find(|a| safe(a) && matches!(a, KeepOpeningHand | ContinuePregame | BeginGame))
        {
            return a.clone();
        }
        self.pending_instant[seat] = None;
        if ctx.payment_proven_actions.is_none()
            && self.lists.interactive()
            && let Some((action, target)) =
                crate::interaction::priority(game, ctx, &mut self.events[seat])
        {
            self.pending_instant[seat] = Some(target);
            return action;
        }
        // The engine plans mana payment.
        let actions: Vec<_> = ctx
            .actions
            .iter()
            .filter(|a| {
                safe(a)
                    && matches!(
                        a,
                        PassPriority | PlayLand { .. } | PlayLandBackFace { .. } | CastSpell { .. }
                    )
            })
            .filter(|a| !crate::interaction::instant(game, a))
            .filter(|a| mechanics::allow(self, game, ctx.player, &ctx.actions, a))
            .collect();
        if actions.is_empty() {
            return self.priority_fallback(forced());
        }
        if actions.len() == 1 {
            return actions[0].clone();
        }
        let board = Board::observe(game, ctx.player);
        let mut options = vec![];
        let mut mapping = vec![];
        let use_cards = matches!(self.seats[seat],Seat::Network(m) if m.cards.is_some());
        let mut profiles = Vec::new();
        for action in actions {
            let mut burn = None;
            let (kind, card, score) = match action {
                LegalAction::PassPriority => (Action::Pass, Body::default(), 0),
                PlayLand { .. } | PlayLandBackFace { .. } => (Action::Land, Body::default(), 100),
                LegalAction::CastSpell { spell_id, .. } => {
                    let card = body(game, *spell_id);
                    let score = if card.damage > 0 {
                        let lethal = game.players[1 - ctx.player.index()].life <= card.damage;
                        let removal = game.battlefield.iter().any(|&id| {
                            let Some(obj) = game.object(id) else {
                                return false;
                            };
                            game.controller_of(obj) != ctx.player
                                && obj.is_creature()
                                && body(game, id).toughness - game.damage_on(id) as i32
                                    <= card.damage
                        });
                        burn = Some((removal, lethal));
                        if lethal {
                            200
                        } else if removal {
                            50 - card.damage
                        } else {
                            1
                        }
                    } else {
                        10 + card.power * 3 + card.toughness
                    };
                    (Action::Cast, card, score)
                }
                _ => continue,
            };
            let mut row = board.candidate(kind, card, None);
            if let Some((removal, lethal)) = burn {
                row[18] = removal as u8 as f32;
                row[19] = lethal as u8 as f32;
            }
            // Preserve the old menu for old weights. For the card policy
            // keep different programs even when cost and stats coincide.
            let profile = if use_cards {
                match action {
                    LegalAction::CastSpell { spell_id: id, .. }
                    | PlayLand { land_id: id }
                    | PlayLandBackFace { land_id: id } => game
                        .object(*id)
                        .map(crate::cards::features)
                        .unwrap_or_default(),
                    _ => Default::default(),
                }
            } else {
                Default::default()
            };
            if !options
                .iter()
                .enumerate()
                .any(|(i, (r, _))| *r == row && (!use_cards || profiles[i] == profile))
            {
                options.push((row, score));
                mapping.push(action);
                if use_cards {
                    profiles.push(profile)
                }
            }
        }
        if options.is_empty() {
            return self.priority_fallback(forced());
        }
        let chosen = self.pick_with_cards(ctx.player, 0, &options, &profiles);
        if mapping
            .iter()
            .any(|a| matches!(a, LegalAction::PassPriority))
            && crate::reserve::delay(self, game, seat, mapping[chosen])
        {
            return LegalAction::PassPriority;
        }
        mechanics::record_cast(&mut self.events[ctx.player.index()], game, mapping[chosen]);
        mapping[chosen].clone()
    }

    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if let Some(id) = mechanics::beam_payment(self, g, c) {
            self.prompts.count(c.player, "beam", false);
            return vec![id];
        }
        self.generic_objects(g, c)
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        self.prompts.count(c.player, "distribute", true);
        self.checked(fallback::distribute(c), "distribution")
    }

    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let pending = self.pending_instant[ctx.player.index()].take();
        let generic = |agent: &mut Self| agent.generic_targets(game, ctx);
        let [req] = ctx.requirements.as_slice() else {
            return generic(self);
        };
        if (req.min_targets, req.max_targets) != (1, Some(1)) {
            return generic(self);
        }
        if let Some(id) = pending
            && validate_flat_target_assignment(&ctx.requirements, &[Target::Object(id)])
        {
            self.prompts.count(ctx.player, "target_head", false);
            return vec![Target::Object(id)];
        }
        let damage = body(game, ctx.source).damage;
        if damage <= 0 {
            return generic(self);
        }
        let board = Board::observe(game, ctx.player);
        let mut menu = vec![];
        let mut mapping = vec![];
        for &target in &req.legal_targets {
            if !validate_flat_target_assignment(&ctx.requirements, &[target]) {
                continue;
            }
            let mut row = board.row;
            row[21] = damage as f32 / 6.;
            let (friendly, remaining, score) = match target {
                Target::Player(id) => {
                    row[22] = 1.;
                    let Some(player) = game.players.get(id.index()) else {
                        continue;
                    };
                    let life = player.life;
                    (id == ctx.player, life, if life <= damage { 100 } else { 1 })
                }
                Target::Object(id) => {
                    let unit = body(game, id);
                    let marked = game.damage_on(id) as i32;
                    let remaining = unit.toughness - marked;
                    row[15] = unit.cost as f32 / 6.;
                    row[16] = unit.power as f32 / 6.;
                    row[17] = unit.toughness as f32 / 6.;
                    row[23] = 1.;
                    row[26] = marked as f32 / 6.;
                    row[27] = game.is_tapped(id) as u8 as f32;
                    let Some(obj) = game.object(id) else { continue };
                    let own = game.controller_of(obj) == ctx.player;
                    (
                        own,
                        remaining,
                        if remaining <= damage {
                            10 + 3 * unit.power + unit.toughness
                        } else {
                            0
                        },
                    )
                }
            };
            row[24] = friendly as u8 as f32;
            row[25] = (remaining <= damage) as u8 as f32;
            if !menu.iter().any(|(r, _)| *r == row) {
                menu.push((row, if friendly { -100 } else { score }));
                mapping.push(target);
            }
        }
        if menu.is_empty() {
            return generic(self);
        }
        let chosen = self.pick(ctx.player, 3, &menu);
        let row = menu[chosen].0;
        let counts = &mut self.targets[ctx.player.index()];
        let class = if row[24] > 0. {
            2
        } else if row[22] > 0. {
            0
        } else {
            1
        };
        counts[class] += 1;
        if class != 0 && game.players[1 - ctx.player.index()].life <= damage {
            counts[3] += 1;
        }
        self.prompts.count(ctx.player, "target_head", false);
        vec![mapping[chosen]]
    }

    fn decide_attackers(
        &mut self,
        game: &GameState,
        ctx: &AttackersContext,
    ) -> Vec<AttackerDeclaration> {
        self.prompts.count(ctx.player, "attacks", false);
        self.attacks(game, ctx, None)
    }
    fn decide_blockers(
        &mut self,
        game: &GameState,
        ctx: &BlockersContext,
    ) -> Vec<BlockerDeclaration> {
        self.prompts.count(ctx.player, "blocks", false);
        self.blocks(game, ctx, None)
    }
}

impl Agent<'_> {
    // Replay the final declaration against the original position. Earlier
    // blocks determine which alternatives are still available later.
    pub fn attacks(
        &mut self,
        game: &GameState,
        ctx: &AttackersContext,
        plan: Option<&[ironsmith::decision::AttackerDeclaration]>,
    ) -> Vec<AttackerDeclaration> {
        let board = Board::observe(game, ctx.player);
        let mut out = vec![];
        for option in &ctx.attacker_options {
            let Some(target) = option.valid_targets.first() else {
                continue;
            };
            let unit = body(game, option.creature);
            let threat = board
                .defenders
                .iter()
                .copied()
                .max_by_key(|b| (b.power >= unit.toughness, b.toughness, b.power));
            let bad_trade = board
                .defenders
                .iter()
                .any(|b| b.power >= unit.toughness && b.toughness > unit.power);
            let choices = [
                (board.candidate(Action::Hold, unit, threat), 0),
                (
                    board.candidate(Action::Attack, unit, threat),
                    if bad_trade { -1 } else { 1 },
                ),
            ];
            if let Some(plan) = plan {
                if !option.must_attack {
                    let chosen = plan.iter().any(|a| a.creature == option.creature);
                    self.label(ctx.player, 1, &choices, chosen as usize);
                }
            } else if option.must_attack || self.pick(ctx.player, 1, &choices) == 1 {
                out.push(AttackerDeclaration {
                    creature: option.creature,
                    target: target.clone(),
                });
            }
        }
        out
    }

    pub fn blocks(
        &mut self,
        game: &GameState,
        ctx: &BlockersContext,
        plan: Option<&[ironsmith::decision::BlockerDeclaration]>,
    ) -> Vec<BlockerDeclaration> {
        self.assign_blocks(game, ctx, plan, 0)
    }

    // When estimating defense before attacks are declared, account for the
    // attackers that would be tapped in the defender's observation.
    pub fn assign_blocks(
        &mut self,
        game: &GameState,
        ctx: &BlockersContext,
        plan: Option<&[ironsmith::decision::BlockerDeclaration]>,
        tapping: usize,
    ) -> Vec<BlockerDeclaration> {
        let mut board = Board::observe(game, ctx.player);
        board.row[7] -= tapping as f32 / 8.;
        let mut out = vec![];
        let mut used = Vec::new();
        for option in &ctx.blocker_options {
            if option.min_blockers > 1 {
                continue;
            }
            let attacker = body(game, option.attacker);
            let mut options = vec![(
                board.candidate(Action::Decline, attacker, None),
                if board.life <= attacker.power {
                    -100
                } else {
                    0
                },
            )];
            let mut ids = vec![];
            for (id, _) in &option.valid_blockers {
                if used.contains(id) {
                    continue;
                }
                let unit = body(game, *id);
                let dies = attacker.power >= unit.toughness;
                let kills = unit.power >= attacker.toughness;
                let score = match (dies, kills) {
                    (false, true) => 60,
                    (false, false) => 20,
                    (true, true) => 30,
                    (true, false) => -10,
                } - unit.power;
                let row = board.candidate(Action::Block, unit, Some(attacker));
                if !options.iter().any(|(r, _)| *r == row) {
                    options.push((row, score));
                    ids.push(*id);
                }
            }
            if let Some(plan) = plan {
                let mut chosen = 0;
                if let Some(b) = plan.iter().find(|b| b.blocking == option.attacker) {
                    let row = board.candidate(Action::Block, body(game, b.blocker), Some(attacker));
                    let Some(index) = options.iter().position(|(r, _)| *r == row) else {
                        continue;
                    };
                    chosen = index;
                    // Reserve the actual ID, even for interchangeable copies.
                    used.push(b.blocker);
                }
                self.label(ctx.player, 2, &options, chosen);
                continue;
            }
            let chosen = self.pick(ctx.player, 2, &options);
            if chosen > 0 {
                let blocker = ids[chosen - 1];
                used.push(blocker);
                out.push(BlockerDeclaration {
                    blocker,
                    blocking: option.attacker,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{deal, deck, play};

    #[test]
    fn expert_labels_the_final_attack_and_rebuilds_available_blocks() {
        use ironsmith::combat_state::AttackTarget;
        use ironsmith::decisions::context::{AttackerOptionContext, BlockerOptionContext};
        let cards = deck(true);
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let [first, second] =
            [17, 17].map(|i| game.create_object_from_definition(&cards[i], a, Zone::Battlefield));
        let blocker = game.create_object_from_definition(&cards[21], b, Zone::Battlefield);
        let mut agent = Agent::new([Seat::Teacher; 2], 1, true);
        agent.expert = true;
        let attacks = AttackersContext::new(
            a,
            vec![AttackerOptionContext {
                creature: first,
                creature_name: String::new(),
                valid_targets: vec![AttackTarget::Player(b)],
                must_attack: false,
            }],
        );
        assert_eq!(agent.decide_attackers(&game, &attacks).len(), 1);
        assert!(agent.samples.is_empty());
        agent.attacks(&game, &attacks, Some(&[]));
        assert_eq!(agent.samples[0]["chosen"], 0);
        let blocks = BlockersContext::new(
            b,
            [first, second]
                .map(|attacker| BlockerOptionContext {
                    attacker,
                    attacker_name: String::new(),
                    valid_blockers: vec![(blocker, String::new())],
                    min_blockers: 1,
                })
                .to_vec(),
        );
        assert_eq!(agent.decide_blockers(&game, &blocks)[0].blocking, first);
        assert_eq!(agent.samples.len(), 1);
        let final_plan = [ironsmith::decision::BlockerDeclaration {
            blocker,
            blocking: second,
        }];
        agent.blocks(&game, &blocks, Some(&final_plan));
        assert_eq!(agent.samples.len(), 3);
        assert_eq!(agent.samples[1]["chosen"], 0);
        assert_eq!(agent.samples[2]["chosen"], 1);
    }

    #[test]
    fn burn_prefers_lethal_then_removal_and_never_invents_a_target() {
        use ironsmith::decisions::context::TargetRequirementContext;
        let cards = crate::spell_deck(true);
        let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let spark = game.create_object_from_definition(&cards[21], a, Zone::Hand);
        let threat = game.create_object_from_definition(&cards[17], b, Zone::Battlefield);
        let own = game.create_object_from_definition(&cards[33], a, Zone::Battlefield);
        let mut agent = Agent::new([Seat::Teacher; 2], 1, true);
        agent.spells = true;
        let prompt = |targets| {
            TargetsContext::new(
                a,
                spark,
                "burn",
                vec![TargetRequirementContext::single("target", targets)],
            )
        };
        let choices = prompt(vec![
            Target::Object(own),
            Target::Player(a),
            Target::Object(threat),
            Target::Player(b),
        ]);
        assert_eq!(
            agent.decide_targets(&game, &choices),
            vec![Target::Object(threat)]
        );
        game.players[1].life = 2;
        assert_eq!(
            agent.decide_targets(&game, &choices),
            vec![Target::Player(b)]
        );
        let only = prompt(vec![Target::Object(threat)]);
        assert_eq!(
            agent.decide_targets(&game, &only),
            vec![Target::Object(threat)]
        );
        assert_eq!(agent.samples.len(), 2);
        assert_eq!(agent.samples[0]["kind"], 3);
        assert_eq!(agent.samples[0]["rows"][0].as_array().unwrap().len(), 28);
    }

    #[test]
    fn hidden_hand_and_library_do_not_change_an_observation() {
        let cards = deck(true);
        let visible = PlayerId::from_index(0);
        let opponent = PlayerId::from_index(1);
        let observe = |hidden| {
            let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
            let land = game.create_object_from_definition(&cards[0], visible, Zone::Hand);
            game.create_object_from_definition(&cards[hidden], opponent, Zone::Hand);
            game.create_object_from_definition(&cards[hidden], opponent, Zone::Library);
            let ctx = PriorityContext::new(
                &game,
                visible,
                vec![
                    LegalAction::PassPriority,
                    LegalAction::PlayLand { land_id: land },
                ],
            )
            .unwrap();
            let mut agent = Agent::new([Seat::Teacher; 2], 0, true);
            assert!(matches!(agent.decide_priority(&game,&ctx),
                            LegalAction::PlayLand {land_id} if land_id==land));
            agent.samples
        };
        assert_eq!(observe(0), observe(39));
    }

    #[test]
    fn seeded_teacher_game_replays_each_choice() {
        let decks = [deck(true), deck(false)];
        let run = || {
            let mut agent = Agent::new([Seat::Teacher; 2], 1, true);
            let winner = play(deal(1, &decks), &mut agent).unwrap();
            assert!(
                agent
                    .decisions
                    .into_iter()
                    .all(|counts| counts[..3].iter().all(|&n| n > 0))
            );
            for sample in &agent.samples {
                let n = sample["rows"].as_array().unwrap().len();
                assert!(n > 1 && sample["chosen"].as_u64().unwrap() < n as u64);
            }
            (winner, agent.samples)
        };
        assert_eq!(run(), run());
    }
}

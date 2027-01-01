mod filtering;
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
    Forge(crate::forge::Profile),
    Random,
    Network(&'a Model),
}

/// Called before each top-level priority, attack or block decision with the
/// state a search can fork from (see cantrip/guide.rs). Native drivers only.
pub type GuideHook<'a> = std::rc::Rc<
    dyn Fn(
            &mut Agent<'a>,
            &GameState,
            Option<&ironsmith::TurnRunner>,
            &ironsmith::TriggerQueue,
            &ironsmith::PriorityLoopState,
            &ironsmith::decisions::context::DecisionContext,
        ) + 'a,
>;

#[derive(Clone)]
pub struct Agent<'a> {
    pub scratch_port: Option<Box<crate::port::Port>>,
    pub scratch: [bool; 2],
    pub port: Option<Box<crate::port::Port>>,
    pub guide: Option<GuideHook<'a>>,
    pub guide_runner: Option<ironsmith::TurnRunner>,
    pub defense: Option<Box<crate::defense::State>>,
    pub study: Option<Box<crate::unified::Study>>,
    pub horizon: Option<Box<crate::horizon::Probe>>,
    pub lesson: Option<Box<crate::academy::Trace>>,
    pub planner: crate::planner::Planner,
    pub used_sources: Vec<ObjectId>,
    pub lists: crate::interaction::Lists,
    pub prompts: Trace,
    pub payments: crate::payment::Payments,
    ponder: [Option<(ObjectId, bool)>; 2],
    pub temporary: [Option<(ObjectId, u32)>; 2],
    pub pending_instant: [Option<ObjectId>; 2],
    pub(crate) forge: [crate::forge::Memory; 2],
    forge_random_owner: usize,
    pub seats: [Seat<'a>; 2],
    rng: Rng,
    record: bool,
    pub samples: Vec<Value>,
    /// Who answered each decision of a Forge seat, for filtering labels.
    pub forge_decisions: Vec<crate::forge::DecisionSource>,
    /// DAgger: at each scored decision of a network seat, ask Forge what it
    /// would do (on a copy of that seat's Forge memory) and record that as
    /// the label, with the network's own choice as "played".
    pub forge_teacher: bool,
    /// Hybrid seats: decision kinds a network seat hands to Forge, as a
    /// bitmask of the DELEGATE_* constants.
    pub forge_delegate: [u8; 2],
    pub(crate) competitive_opening: [bool; 2],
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
    pub(crate) blocked: Option<&'static str>,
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

pub const DELEGATE_COMBAT: u8 = 1;
pub const DELEGATE_TARGETS: u8 = 2;
pub const DELEGATE_PRIORITY: u8 = 4;
pub const DELEGATE_CHOICES: u8 = 8;

impl<'a> Agent<'a> {
    // Whether this seat asks Forge for this kind of decision.
    // A Forge seat, or a network seat delegating this kind to Forge.
    pub(crate) fn forge_for(&self, player: PlayerId, kind: u8) -> bool {
        matches!(self.seats.get(player.index()), Some(Seat::Forge(_))) || self.delegates(player, kind)
    }
    pub(crate) fn delegates(&self, player: PlayerId, kind: u8) -> bool {
        matches!(self.seats.get(player.index()), Some(Seat::Network(_)))
            && self.forge_delegate[player.index()] & kind != 0
    }
    pub fn new(seats: [Seat<'a>; 2], seed: u64, record: bool) -> Self {
        Self {
            scratch: [false; 2],
            scratch_port: None,
            port: None,
            guide: None,
            guide_runner: None,
            defense: seats
                .iter()
                .any(|s| matches!(s,Seat::Network(m) if m.defense.is_some()))
                .then(Default::default),
            study: None,
            horizon: None,
            lesson: None,
            planner: Default::default(),
            used_sources: vec![],
            lists: Default::default(),
            prompts: Trace::default(),
            payments: Default::default(),
            ponder: [None; 2],
            temporary: [None; 2],
            pending_instant: [None; 2],
            seats,
            forge_random_owner: 0,
            forge: std::array::from_fn(|i| {
                let mut memory = crate::forge::Memory::new(seed ^ i as u64);
                if let Seat::Forge(profile) = seats[i] {
                    memory.profile = profile;
                    memory.seat_profiles = seats.map(|seat| match seat {
                        Seat::Forge(other) => other,
                        _ => profile,
                    }).into();
                }
                memory
            }),
            rng: Rng(seed ^ 0x1deacafe),
            record,
            samples: vec![],
            forge_decisions: vec![],
            forge_teacher: false,
            forge_delegate: [0; 2],
            competitive_opening: [false; 2],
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
            Seat::Teacher | Seat::Forge(_) => {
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

    // A Forge-labelled menu. "played" is the move actually made, which
    // differs from the label only for DAgger samples of a network seat.
    #[allow(clippy::too_many_arguments)]
    fn forge_label(
        &mut self,
        player: PlayerId,
        kind: usize,
        options: &[(Row, i32)],
        chosen: usize,
        played: Option<usize>,
        origin: crate::forge::Origin,
        handler: &'static str,
    ) {
        if options.len() < 2 || chosen >= options.len() {
            return;
        }
        let n = if self.spells { 28 } else { 20 };
        let rows: Vec<_> = options.iter().map(|(row, _)| &row[..n]).collect();
        self.samples.push(json!({
            "seat": player.index(), "kind": kind, "rows": rows, "chosen": chosen,
            "played": played.unwrap_or(chosen),
            "source": {"origin": format!("{origin:?}"), "handler": handler},
        }));
    }
    // Attack and block labels for a Forge declaration, with the menus of
    // the declaration actually made supplying "played".
    fn forge_attack_labels(
        &mut self,
        game: &GameState,
        ctx: &AttackersContext,
        forge: &[AttackerDeclaration],
        played: &[AttackerDeclaration],
    ) {
        let plan = |d: &[AttackerDeclaration]| -> Vec<ironsmith::decision::AttackerDeclaration> {
            d.iter()
                .map(|a| ironsmith::decision::AttackerDeclaration {
                    creature: a.creature,
                    target: a.target.clone(),
                })
                .collect()
        };
        let (forge, played) = (plan(forge), plan(played));
        let start = self.samples.len();
        self.attacks(game, ctx, Some(&forge));
        let labels: Vec<_> = self.samples.drain(start..).collect();
        self.attacks(game, ctx, Some(&played));
        let actual: Vec<_> = self.samples.drain(start..).collect();
        self.merge_combat(labels, actual);
    }
    fn forge_block_labels(
        &mut self,
        game: &GameState,
        ctx: &BlockersContext,
        forge: &[BlockerDeclaration],
        played: &[BlockerDeclaration],
    ) {
        let plan = |d: &[BlockerDeclaration]| -> Vec<ironsmith::decision::BlockerDeclaration> {
            d.iter()
                .map(|b| ironsmith::decision::BlockerDeclaration {
                    blocker: b.blocker,
                    blocking: b.blocking,
                })
                .collect()
        };
        let (forge, played) = (plan(forge), plan(played));
        let start = self.samples.len();
        self.blocks(game, ctx, Some(&forge));
        let labels: Vec<_> = self.samples.drain(start..).collect();
        self.blocks(game, ctx, Some(&played));
        let actual: Vec<_> = self.samples.drain(start..).collect();
        self.merge_combat(labels, actual);
    }
    // Label a priority decision on the policy's pass/land/cast menu.
    // Decisions outside that menu (abilities, special actions) are skipped.
    fn forge_priority_label(
        &mut self,
        game: &GameState,
        ctx: &PriorityContext,
        chosen: &LegalAction,
        played: &LegalAction,
        origin: crate::forge::Origin,
        handler: &'static str,
    ) {
        use LegalAction::*;
        let scored = |a: &LegalAction| {
            matches!(
                a,
                PassPriority | PlayLand { .. } | PlayLandBackFace { .. } | CastSpell { .. }
            )
        };
        if !scored(chosen) {
            return;
        }
        let actions: Vec<_> = ctx
            .actions
            .iter()
            .filter(|a| {
                scored(a)
                    && (matches!(a, PassPriority)
                        || ctx
                            .payment_proven_actions
                            .as_ref()
                            .is_none_or(|proven| proven.contains(a)))
            })
            .collect();
        let (options, mapping, _) = priority_menu(game, ctx, actions, false);
        // A deduplicated action shares its row with an earlier one.
        let locate = |a: &LegalAction| {
            mapping.iter().position(|m| *m == a).or_else(|| {
                let (own, _, _) = priority_menu(game, ctx, vec![a], false);
                let row = own.first()?.0;
                options.iter().position(|(r, _)| *r == row)
            })
        };
        let Some(label) = locate(chosen) else { return };
        let played = scored(played).then(|| locate(played)).flatten();
        self.forge_label(ctx.player, 0, &options, label, played, origin, handler);
    }
    // Label a single damage target on the policy's target menu.
    fn forge_target_label(
        &mut self,
        game: &GameState,
        ctx: &TargetsContext,
        chosen: &[Target],
        played: &[Target],
    ) {
        let [req] = ctx.requirements.as_slice() else { return };
        let ([chosen], (1, Some(1))) = (chosen, (req.min_targets, req.max_targets)) else {
            return;
        };
        let damage = body(game, ctx.source).damage;
        if damage <= 0 {
            return;
        }
        let (menu, mapping) = target_menu(game, ctx, req, damage);
        let locate = |t: &Target| {
            mapping.iter().position(|m| m == t).or_else(|| {
                let mut only = req.clone();
                only.legal_targets = vec![*t];
                let (own, _) = target_menu(game, ctx, &only, damage);
                let row = own.first()?.0;
                menu.iter().position(|(r, _)| *r == row)
            })
        };
        let Some(label) = locate(chosen) else { return };
        let played = match played {
            [t] => locate(t),
            _ => None,
        };
        self.forge_label(ctx.player, 3, &menu, label, played, crate::forge::Origin::Forge, "choices");
    }
    // Forge's answer for a network seat, on a copy of its Forge memory.
    fn forge_shadow(&self, player: PlayerId) -> crate::forge::Memory {
        let mut memory = self.forge[player.index()].clone();
        memory.resume_random(&self.forge[self.forge_random_owner]);
        memory
    }
    fn merge_combat(&mut self, labels: Vec<Value>, actual: Vec<Value>) {
        for (i, mut sample) in labels.into_iter().enumerate() {
            // Earlier blocks change later menus; pair rows only when equal.
            let played = actual
                .get(i)
                .filter(|a| a["rows"] == sample["rows"])
                .map_or(sample["chosen"].clone(), |a| a["chosen"].clone());
            sample["played"] = played;
            sample["source"] = json!({"origin": "Forge", "handler": "combat"});
            self.samples.push(sample);
        }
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
        self.planner.continuation = None;
        self.used_sources.clear();
        for memory in &mut self.forge {
            memory.next_turn();
        }
        self.priority_count = 0;
        self.ponder = [None; 2];
        self.payments.reset();
        self.pending_instant = [None; 2];
        self.cancelled = false;
    }
    fn forge_state(&mut self, player: PlayerId) -> &mut crate::forge::Memory {
        let i = player.index();
        if self.forge_random_owner != i && matches!(self.seats[self.forge_random_owner], Seat::Forge(_)) {
            let [first, second] = &mut self.forge;
            if i == 0 {
                first.resume_random(second);
            } else {
                second.resume_random(first);
            }
        }
        self.forge_random_owner = i;
        &mut self.forge[i]
    }
    // Record a decision of a Forge seat. Other seats are not tagged.
    fn forge_tag(
        &mut self,
        g: &GameState,
        player: PlayerId,
        decision: &'static str,
        origin: crate::forge::Origin,
        handler: &'static str,
    ) {
        if matches!(self.seats.get(player.index()), Some(Seat::Forge(_))) {
            self.forge_decisions.push(crate::forge::DecisionSource {
                player,
                turn: g.turn.turn_number,
                decision,
                origin,
                handler,
            });
        }
    }
    // Forge's answer, or the default when it had none, which also
    // marks the agent blocked.
    fn forge_checked<T: Default>(
        &mut self,
        g: &GameState,
        player: PlayerId,
        decision: &'static str,
        answer: Option<T>,
        reason: &'static str,
    ) -> T {
        use crate::forge::Origin;
        let (origin, handler) = if answer.is_some() {
            (Origin::Forge, "choices")
        } else {
            (Origin::Fallback, "default")
        };
        self.forge_tag(g, player, decision, origin, handler);
        self.checked(answer, reason)
    }
    fn priority_fallback(&mut self, action: Option<&LegalAction>) -> LegalAction {
        if let Some(a) = action {
            return a.clone();
        }
        self.blocked.get_or_insert("no safe priority action");
        LegalAction::PassPriority
    }
}

impl<'a> DecisionMaker for Agent<'a> {
    fn before_priority_context(
        &mut self,
        g: &GameState,
        queue: &ironsmith::TriggerQueue,
        state: &ironsmith::PriorityLoopState,
        ctx: &ironsmith::decisions::context::DecisionContext,
    ) {
        if let Some(hook) = self.guide.clone() {
            let runner = self.guide_runner.clone();
            hook(self, g, runner.as_ref(), queue, state, ctx);
        }
        if let Some(observation) = self.port.as_ref().and_then(|port|port.observation.as_ref()) {
            observation.set(crate::port::Observation::at(state));
        }
    }

    fn on_auto_pass(&mut self, g: &GameState, p: PlayerId) {
        if matches!(self.seats.get(p.index()), Some(Seat::Forge(_))) {
            self.forge_state(p).auto_pass(g, p);
        } else if self.forge_teacher || self.forge_delegate[p.index()] != 0 {
            self.forge[p.index()].auto_pass(g, p);
        }
        if matches!(self.seats.get(p.index()), Some(Seat::Network(_))) {
            crate::planner::pass_root(self, g, p.index(), &LegalAction::PassPriority);
        }
    }

    fn view_cards(
        &mut self,
        g: &GameState,
        viewer: PlayerId,
        ids: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if matches!(self.seats.get(viewer.index()), Some(Seat::Forge(_))) {
            self.forge_state(viewer).view(g, viewer, ids, c);
        } else if self.forge_teacher || self.forge_delegate[viewer.index()] != 0 {
            self.forge[viewer.index()].view(g, viewer, ids, c);
        }
    }
    fn awaiting_choice(&self) -> bool {
        self.blocked.is_some() || self.port.as_ref().is_some_and(|v| (v.suspended)())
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
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_boolean")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            use crate::forge::Origin;
            if self.priority_count > 128 && self.payments.decline_loop(g,c.player) {
                self.forge_tag(g, c.player, "boolean", Origin::Harness, "decline_loop");
                return false;
            }
            self.forge_tag(g, c.player, "boolean", Origin::Forge, "choices");
            return crate::forge::boolean(g, c, self.forge_state(c.player));
        }
        let old = !self.scratch[c.player.index()] && self.incumbent_boolean(g, c);
        if let Some(port) = (if self.scratch[c.player.index()] {
            &self.scratch_port
        } else {
            &self.port
        }) && c.can_accept
            && !c.private_acceptance
        {
            use crate::port::Item;
            return port.pick(
                g,
                &self.lists,
                c.player,
                c.source,
                &[Item::Yes(false), Item::Yes(true)],
                old as usize,
            ) == 1;
        }
        old
    }
    fn decide_number(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_number")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            self.forge_tag(g, c.player, "number", crate::forge::Origin::Forge, "choices");
            return crate::forge::number(g, c, self.forge_state(c.player));
        }
        let old = if self.scratch[c.player.index()] {
            c.min
        } else {
            self.incumbent_number(g, c)
        };
        if let Some(port) = (if self.scratch[c.player.index()] {
            &self.scratch_port
        } else {
            &self.port
        }) && c.min <= old
            && old <= c.max
            && c.max - c.min <= 31
        {
            let opts = (c.min..=c.max)
                .map(crate::port::Item::Number)
                .collect::<Vec<_>>();
            return c.min
                + port.pick(
                    g,
                    &self.lists,
                    c.player,
                    c.source,
                    &opts,
                    (old - c.min) as usize,
                ) as u32;
        }
        old
    }
    fn decide_order(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_order")
                .or_default() += 1;
        }
        if self.scratch[c.player.index()] {
            let mut ids: Vec<_> = c.items.iter().map(|x| x.0).collect();
            let mut answer = vec![];
            while !ids.is_empty() {
                let items: Vec<_> = ids.iter().copied().map(crate::port::Item::Card).collect();
                answer.push(ids.remove(self.scratch_port.as_ref().unwrap().pick(
                    g,
                    &self.lists,
                    c.player,
                    c.source,
                    &items,
                    0,
                )));
            }
            return answer;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            self.forge_tag(g, c.player, "order", crate::forge::Origin::Forge, "library");
            return crate::forge::order(g, c, &self.forge[c.player.index()]);
        }
        if crate::combo::active(self, c.player)
            && let Some((ids, shuffle)) = crate::combo::order(g, c)
        {
            self.ponder[c.player.index()] = c.source.map(|id| (id, shuffle));
            self.prompts.count(c.player, "combo_ponder", false);
            *self.events[c.player.index()]
                .entry("combo_ponder")
                .or_default() += 1;
            return ids;
        }
        if let Some((ids, shuffle)) = filtering::order(self, g, c) {
            self.ponder[c.player.index()] = c.source.map(|id| (id, shuffle));
            self.prompts.count(c.player, "filter_order", false);
            *self.events[c.player.index()]
                .entry("filter_order")
                .or_default() += 1;
            return ids;
        }
        self.prompts.count(c.player, "order", true);
        c.items.iter().map(|(id, _)| *id).collect()
    }
    fn decide_partition(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_partition")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            self.forge_tag(g, c.player, "partition", crate::forge::Origin::Forge, "library");
            return crate::forge::partition(g, c, self.forge_state(c.player));
        }
        if let Some(ids) = filtering::partition(self, g, c) {
            self.prompts.count(c.player, "filter_top", false);
            *self.events[c.player.index()]
                .entry("filter_top")
                .or_default() += 1;
            return ids;
        }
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
        g: &GameState,
        c: &ironsmith::decisions::context::ProliferateContext,
    ) -> ironsmith::decisions::specs::ProliferateResponse {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_proliferate")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            self.forge_tag(g, c.player, "proliferate", crate::forge::Origin::Forge, "proliferate");
            return crate::forge::proliferate(g, c, self.forge[c.player.index()].profile);
        }
        self.prompts.count(c.player, "proliferate", true);
        Default::default()
    }
    fn decide_mana_payment(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ManaPaymentContext,
    ) -> ironsmith::mana_payment::ManaPaymentResponse {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_mana_payment")
                .or_default() += 1;
        }
        use ironsmith::mana_payment::ManaPaymentResponse;
        self.prompts.count(c.player, "mana", false);
        if self.forge_for(c.player, DELEGATE_PRIORITY)
            && let Some(answer) = crate::forge::reserve(g, c, &self.forge[c.player.index()])
        {
            if matches!(answer, ManaPaymentResponse::Cancel) {
                self.payments.reject(c.player);
                self.pending_instant[c.player.index()] = None;
            }
            self.forge_tag(g, c.player, "mana_payment", crate::forge::Origin::Forge, "lotus");
            return answer;
        }
        // Forge pays any payable cost it chose to play. The declined-plan
        // memory below is the agent's retry guard.
        let declined = self.payments.declined_plans.contains(&(
            g.turn.turn_number,
            c.player,
            c.plan.id,
            c.plan.request_hash,
        ));
        self.forge_tag(
            g,
            c.player,
            "mana_payment",
            if declined {
                crate::forge::Origin::Harness
            } else {
                crate::forge::Origin::Forge
            },
            if declined { "declined_plan" } else { "payment" },
        );
        let key = (g.turn.turn_number, c.player, c.plan.id, c.plan.request_hash);
        if c.plan.payable
            && !self.payments.declined_plans.contains(&key)
            && (c.plan.life_to_pay == 0
                || i64::from(c.plan.life_to_pay) < i64::from(g.players[c.player.index()].life))
        {
            self.payments.last_confirmation = Some(key);
            self.payments.funded(c.player);
            ManaPaymentResponse::Confirm {
                plan_id: c.plan.id,
                request_hash: c.plan.request_hash,
            }
        } else {
            self.payments.reject(c.player);
            self.pending_instant[c.player.index()] = None;
            ManaPaymentResponse::Cancel
        }
    }
    fn decide_text(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_text")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES)
            && c.require_known_value
            && let Some(name) = crate::forge::card_name(g, c, self.forge_state(c.player))
        {
            self.forge_tag(g, c.player, "text", crate::forge::Origin::Forge, "color_choice");
            return name;
        }
        self.forge_tag(g, c.player, "text", crate::forge::Origin::Fallback, "default");
        if crate::finishers::enabled(self, c.player)
            && let Some(name) = crate::finishers::answer(self, g, c)
        {
            *self.events[c.player.index()]
                .entry("oracle_name")
                .or_default() += 1;
            self.prompts.count(c.player, "oracle_name", false);
            return name;
        }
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
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_options")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            use crate::forge::Origin;
            if let Some(answer) = crate::forge::options(g, c, self.forge_state(c.player)) {
                if let Some(other) = fallback::options(c)
                    && other != answer
                    && let Some(retry) = self.payments.alternative(c.player, &answer, &other)
                {
                    self.forge_tag(g, c.player, "options", Origin::Harness, "payment_retry");
                    return retry;
                }
                self.payments.remember(c.player, &answer);
                self.forge_tag(g, c.player, "options", Origin::Forge, "choices");
                return answer;
            }
            self.forge_tag(g, c.player, "options", Origin::Fallback, "default");
        }
        let old = if self.scratch[c.player.index()] {
            fallback::options(c).unwrap_or_default()
        } else {
            self.incumbent_options(g, c)
        };
        let mut old = old;
        if let Some(port) = (if self.scratch[c.player.index()] {
            &self.scratch_port
        } else {
            &self.port
        }) {
            port.modes(g, &self.lists, c, &mut old)
        }
        old
    }
    fn decide_colors(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ColorsContext,
    ) -> Vec<ironsmith::color::Color> {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_colors")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            let answer = crate::forge::colors(g, c, self.forge_state(c.player));
            return self.forge_checked(g, c.player, "colors", answer, "forge colors");
        }
        if crate::storm::plan(self, c.player) != crate::storm::Plan::Off
            && let Some(colors) = crate::storm::colors(g, c)
        {
            self.prompts.count(c.player, "ruby_colors", false);
            *self.events[c.player.index()]
                .entry("ruby_colors")
                .or_default() += 1;
            return colors;
        }
        self.prompts.count(c.player, "colors", true);
        self.checked(fallback::colors(c), "colors")
    }
    fn decide_counters(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::CountersContext,
    ) -> Vec<(ironsmith::object::CounterType, u32)> {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_counters")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            let answer = crate::forge::counters(g, c);
            return self.forge_checked(g, c.player, "counters", answer, "forge counters");
        }
        self.prompts.count(c.player, "counters", true);
        self.checked(fallback::counters(c), "counters")
    }

    fn decide_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        if self.scratch[ctx.player.index()] {
            *self.events[ctx.player.index()]
                .entry("prompt_priority")
                .or_default() += 1;
        }
        self.payments.check_rollback(game);
        if self.scratch[ctx.player.index()] {
            use LegalAction::*;
            let port = self.scratch_port.as_mut().expect("scratch priority");
            port.safe = ctx
                .actions
                .iter()
                .filter(|a| {
                    !matches!(a, ActivateManaAbility { .. })
                        && (matches!(a, PassPriority)
                            || ctx
                                .payment_proven_actions
                                .as_ref()
                                .is_none_or(|v| v.contains(a)))
                })
                .cloned()
                .collect();
            let base = port.safe.first().expect("empty priority");
            let action = port
                .priority(game, &self.lists, ctx, base)
                .unwrap_or_else(|| base.clone());
            self.payments.begin(ctx.player, &action);
            return action;
        }
        let cancelled = self.cancelled;
        let mut action = if let Some((seat, action)) = self.planner.forced.take() {
            if ctx.player.index() != seat || !ctx.actions.contains(&action) {
                self.blocked = Some("sampled priority menu mismatch");
                return LegalAction::PassPriority;
            }
            self.forge_tag(game, ctx.player, "priority", crate::forge::Origin::Trial, "planner");
            action
        } else {
            if let Some(s) = self.defense.as_mut() {
                s.clear()
            }
            if let Some(port) = self.port.as_mut() {
                port.safe.clear()
            }
            let base = self.choose_priority(game, ctx);
            if self.forge_for(ctx.player, DELEGATE_PRIORITY) {
                base
            } else if !cancelled
                && !self.awaiting_choice()
                && self.defense.is_some()
                && (self.port.is_none()
                    || matches!(self.seats[ctx.player.index()],Seat::Network(m) if m.defense.is_some()))
            {
                crate::defense::choose(self, game, ctx, &base).unwrap_or(base)
            } else if !cancelled
                && !self.awaiting_choice()
                && let Some(port) = &self.port
                && let Some(v) = port.priority(game, &self.lists, ctx, &base)
            {
                self.pending_instant[ctx.player.index()] = None;
                v
            } else {
                base
            }
        };
        if matches!(action, LegalAction::PassPriority)
            && !cancelled
            && !self.awaiting_choice()
            && !self.forge_for(ctx.player, DELEGATE_PRIORITY)
            && ctx.payment_proven_actions.is_none()
            && let Some(extra) = crate::resources::use_surplus(game, ctx.player, self, &ctx.actions)
        {
            action = extra;
        }
        if ctx.actions.contains(&LegalAction::PassPriority)
            && self.payments.repeated_with_progress(
                game,
                ctx.player,
                &action,
                crate::venture::enabled(self, ctx.player),
            )
        {
            self.pending_instant[ctx.player.index()] = None;
            if action != LegalAction::PassPriority
                && matches!(self.seats[ctx.player.index()], Seat::Forge(_))
                && let Some(last) = self.forge_decisions.last_mut()
            {
                last.origin = crate::forge::Origin::Harness;
                last.handler = "repeat_guard";
            }
            action = LegalAction::PassPriority;
        }
        if self.forge_teacher && matches!(self.seats[ctx.player.index()], Seat::Network(_)) {
            let mut memory = self.forge_shadow(ctx.player);
            let lists = &self.lists;
            let forge = crate::forge::priority(
                game,
                ctx,
                || crate::forge::starting_lands(lists, ctx.player),
                &mut memory,
                &[],
            );
            if let Some(forge) = forge
                && memory.source != "fallback"
            {
                let origin = crate::forge::Origin::Forge;
                self.forge_priority_label(game, ctx, &forge, &action, origin, memory.source);
            }
        }
        self.payments.begin(ctx.player, &action);
        action
    }

    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_objects")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            return self.choose_objects(g, c);
        }
        if self.scratch[c.player.index()] {
            let mut ids = fallback::objects(g, c).expect("object shape");
            self.scratch_port
                .as_ref()
                .unwrap()
                .cards(g, &self.lists, c, &mut ids);
            return ids;
        }
        let wildfire = crate::wildfire::plan(self, c.player);
        let ids = if crate::combo::active(self, c.player)
            && let Some((choice, tag)) = crate::combo::select(g, c)
        {
            self.prompts.count(c.player, tag, false);
            *self.events[c.player.index()].entry(tag).or_default() += 1;
            choice
        } else if crate::venture::enabled(self, c.player)
            && let Some((choice, tag)) = crate::venture::choose(g, c)
        {
            self.prompts.count(c.player, tag, false);
            *self.events[c.player.index()].entry(tag).or_default() += 1;
            choice
        } else if crate::faeries::plan(self, c.player) >= crate::faeries::Plan::Ninja
            && let Some(id) = crate::faeries::choose(g, c)
        {
            self.prompts.count(c.player, "fae_return", false);
            *self.events[c.player.index()]
                .entry("fae_return")
                .or_default() += 1;
            vec![id]
        } else if wildfire >= crate::wildfire::Plan::Sweep
            && let Some(id) = crate::wildfire::shaman_cost(wildfire, g, c)
        {
            if wildfire == crate::wildfire::Plan::Timing
                && g.object(id)
                    .is_some_and(|o| o.name.as_str() == "Ichor Wellspring")
            {
                *self.events[c.player.index()]
                    .entry("shaman_well")
                    .or_default() += 1;
            }
            self.prompts.count(c.player, "shaman_sacrifice", false);
            *self.events[c.player.index()]
                .entry("shaman_sacrifice")
                .or_default() += 1;
            vec![id]
        } else if wildfire >= crate::wildfire::Plan::Conserve
            && let Some(id) = crate::wildfire::select(g, c)
        {
            self.prompts.count(c.player, "sac_draw", false);
            vec![id]
        } else {
            self.choose_objects(g, c)
        };
        let mut ids = crate::burn::discard(self, g, c, ids);
        if let Some(port) = &self.port {
            port.cards(g, &self.lists, c, &mut ids)
        }
        crate::wildfire::observe_payment(self, g, c, &ids);
        ids
    }
    fn decide_distribute(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        if self.scratch[c.player.index()] {
            *self.events[c.player.index()]
                .entry("prompt_distribute")
                .or_default() += 1;
        }
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            let answer = crate::forge::distribute(g, c, &self.forge[c.player.index()]);
            return self.forge_checked(g, c.player, "distribute", answer, "forge distribute");
        }
        self.prompts.count(c.player, "distribute", true);
        self.checked(fallback::distribute(c), "distribution")
    }

    fn decide_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        if self.scratch[ctx.player.index()] {
            *self.events[ctx.player.index()]
                .entry("prompt_targets")
                .or_default() += 1;
        }
        if self.forge_for(ctx.player, DELEGATE_TARGETS) {
            return self.choose_targets(game, ctx);
        }
        if self.scratch[ctx.player.index()] {
            let mut ts = fallback::targets(ctx).expect("target shape");
            self.scratch_port
                .as_ref()
                .unwrap()
                .targets(game, &self.lists, ctx, &mut ts);
            return ts;
        }
        let wildfire = crate::wildfire::plan(self, ctx.player);
        let mut ts = if crate::faeries::plan(self, ctx.player) >= crate::faeries::Plan::Tempo
            && let Some(t) = crate::faeries::disruptive_target(game, ctx)
        {
            self.prompts.count(ctx.player, "fae_disrupt", false);
            self.pending_instant[ctx.player.index()] = None;
            *self.events[ctx.player.index()]
                .entry("fae_disrupt")
                .or_default() += 1;
            vec![t]
        } else if crate::faeries::plan(self, ctx.player) != crate::faeries::Plan::Off
            && let Some(t) = crate::faeries::target(game, ctx)
        {
            self.prompts.count(ctx.player, "fae_target", false);
            self.pending_instant[ctx.player.index()] = None;
            *self.events[ctx.player.index()]
                .entry("fae_target")
                .or_default() += 1;
            vec![t]
        } else if wildfire >= crate::wildfire::Plan::Sweep
            && let Some(t) = crate::wildfire::toxin_target(game, ctx)
        {
            if wildfire == crate::wildfire::Plan::Timing {
                *self.events[ctx.player.index()]
                    .entry("shaman_target")
                    .or_default() += 1;
            }
            self.prompts.count(ctx.player, "shaman_target", false);
            self.pending_instant[ctx.player.index()] = None;
            vec![t]
        } else if wildfire >= crate::wildfire::Plan::Bridge
            && let Some(t) = crate::wildfire::target(game, ctx)
        {
            self.prompts.count(ctx.player, "wild_target", false);
            self.pending_instant[ctx.player.index()] = None;
            vec![t]
        } else {
            self.choose_targets(game, ctx)
        };
        crate::burn::target(self, game, ctx, &mut ts);
        crate::horizon::target(self, game, ctx, &mut ts);
        if let Some(port) = &self.port {
            port.targets(game, &self.lists, ctx, &mut ts)
        }
        crate::wildfire::observe_target(self, game, ctx, &ts);
        if self.forge_teacher && matches!(self.seats[ctx.player.index()], Seat::Network(_)) {
            let mut memory = self.forge_shadow(ctx.player);
            if let Some(forge) = crate::forge::targets(game, ctx, &mut memory) {
                self.forge_target_label(game, ctx, &forge, &ts);
            }
        }
        ts
    }
    fn decide_attackers(
        &mut self,
        game: &GameState,
        ctx: &AttackersContext,
    ) -> Vec<AttackerDeclaration> {
        self.prompts.count(ctx.player, "attacks", false);
        if matches!(self.seats[ctx.player.index()], Seat::Forge(_)) {
            self.forge_tag(game, ctx.player, "attackers", crate::forge::Origin::Forge, "combat");
            let out = crate::forge::attackers(game, ctx, self.forge_state(ctx.player));
            if self.record {
                self.forge_attack_labels(game, ctx, &out, &out);
            }
            return out;
        }
        if self.delegates(ctx.player, DELEGATE_COMBAT) {
            return crate::forge::attackers(game, ctx, self.forge_state(ctx.player));
        }
        let out = self.attacks(game, ctx, None);
        if self.forge_teacher && matches!(self.seats[ctx.player.index()], Seat::Network(_)) {
            let mut memory = self.forge_shadow(ctx.player);
            let forge = crate::forge::attackers(game, ctx, &mut memory);
            self.forge_attack_labels(game, ctx, &forge, &out);
        }
        out
    }
    fn decide_blockers(
        &mut self,
        game: &GameState,
        ctx: &BlockersContext,
    ) -> Vec<BlockerDeclaration> {
        self.prompts.count(ctx.player, "blocks", false);
        if matches!(self.seats[ctx.player.index()], Seat::Forge(_)) {
            self.forge_tag(game, ctx.player, "blockers", crate::forge::Origin::Forge, "combat");
            let out = crate::forge::blockers(game, ctx, self.forge_state(ctx.player));
            if self.record {
                self.forge_block_labels(game, ctx, &out, &out);
            }
            return out;
        }
        if self.delegates(ctx.player, DELEGATE_COMBAT) {
            return crate::forge::blockers(game, ctx, self.forge_state(ctx.player));
        }
        let out = self.blocks(game, ctx, None);
        if self.forge_teacher && matches!(self.seats[ctx.player.index()], Seat::Network(_)) {
            let mut memory = self.forge_shadow(ctx.player);
            let forge = crate::forge::blockers(game, ctx, &mut memory);
            self.forge_block_labels(game, ctx, &forge, &out);
        }
        out
    }
}

impl Agent<'_> {
    fn choose_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        if self.forge_for(c.player, DELEGATE_CHOICES) {
            let answer = crate::forge::objects(g, c, self.forge_state(c.player));
            return self.forge_checked(g, c.player, "objects", answer, "forge objects");
        }
        if crate::opening::enabled(self, c.player)
            && let Some(ids) = crate::opening::prompt(
                g,
                c,
                crate::opening::Plan::new(
                    self.seats[c.player.index()],
                    &self.lists.starting()[c.player.index()],
                ),
            )
        {
            self.prompts.count(c.player, "mulligan_bottom", false);
            return ids;
        }
        // Decline this optional tap when a partial attack declaration can
        // make the pre-declaration selection invalid during replay.
        if matches!(self.seats[c.player.index()],Seat::Network(m) if m.battle!=0 || m.resources || m.tactics || m.engines)
            && c.min == 0
            && c.max == Some(1)
            && c.description == "Choose up to one creature to tap for enlist"
        {
            self.prompts.count(c.player, "decline_enlist", false);
            return vec![];
        }
        if crate::sequence::enabled(self, c.player)
            && let Some(id) = crate::sequence::select(g, c)
        {
            self.prompts.count(c.player, "line_choice", false);
            *self.events[c.player.index()]
                .entry("line_choice")
                .or_default() += 1;
            return vec![id];
        }
        if crate::finishers::enabled(self, c.player)
            && let Some(ids) = crate::finishers::pile(g, c)
        {
            *self.events[c.player.index()]
                .entry("doomsday_pile")
                .or_default() += 1;
            self.prompts.count(c.player, "doomsday_pile", false);
            return ids;
        }
        if let Some(id) = mechanics::beam_payment(self, g, c) {
            self.prompts.count(c.player, "beam", false);
            return vec![id];
        }
        if crate::prison::enabled(self, c.player)
            && let Some(id) = crate::prison::dig(self, g, c)
        {
            self.prompts.count(c.player, "narset_pick", false);
            *self.events[c.player.index()]
                .entry("narset_pick")
                .or_default() += 1;
            return vec![id];
        }
        if crate::prison::enabled(self, c.player)
            && let Some(id) = crate::prison::imprint(g, c)
        {
            self.prompts.count(c.player, "imprint", false);
            *self.events[c.player.index()].entry("imprint").or_default() += 1;
            return vec![id];
        }
        if crate::storm::plan(self, c.player) >= crate::storm::Plan::Reserve
            && let Some(id) = crate::storm::discard(g, c)
        {
            self.prompts.count(c.player, "ruby_discard", false);
            *self.events[c.player.index()]
                .entry("ruby_discard")
                .or_default() += 1;
            return vec![id];
        }
        if crate::grave_plan::decline_splice(self, g, c) {
            self.prompts.count(c.player, "skip_splice", false);
            *self.events[c.player.index()]
                .entry("skip_splice")
                .or_default() += 1;
            return vec![];
        }
        if crate::grave_plan::enabled(self, c.player)
            && let Some(ids) = crate::grave_plan::discard(self, g, c)
        {
            self.prompts.count(c.player, "discard_setup", false);
            *self.events[c.player.index()]
                .entry("discard_setup")
                .or_default() += 1;
            return ids;
        }
        if crate::ramp::nexus_enabled(self, c.player)
            && let Some(id) = crate::ramp::nexus_search(g, c)
        {
            self.prompts.count(c.player, "nexus_search", false);
            *self.events[c.player.index()]
                .entry("nexus_search")
                .or_default() += 1;
            return vec![id];
        }
        if crate::ramp::enabled(self, c.player)
            && let Some(id) = crate::ramp::search(g, c)
        {
            self.prompts.count(c.player, "trio_search", false);
            *self.events[c.player.index()]
                .entry("trio_search")
                .or_default() += 1;
            return vec![id];
        }
        if crate::control::plan(self, c.player) >= crate::control::Plan::Mana
            && let Some((id, key)) = crate::control::object(g, c)
        {
            self.prompts.count(c.player, key, false);
            *self.events[c.player.index()].entry(key).or_default() += 1;
            return vec![id];
        }
        if crate::resources::enabled(self, c.player)
            && let Some(id) = crate::resources::land_search(g, c, self)
        {
            self.prompts.count(c.player, "land_search", false);
            *self.events[c.player.index()]
                .entry("land_search")
                .or_default() += 1;
            return vec![id];
        }
        if let Some(ids) = filtering::select(self, g, c) {
            self.prompts.count(c.player, "filter_choice", false);
            *self.events[c.player.index()]
                .entry("filter_choice")
                .or_default() += 1;
            return ids;
        }
        self.generic_objects(g, c)
    }
    fn choose_targets(&mut self, game: &GameState, ctx: &TargetsContext) -> Vec<Target> {
        let pending = self.pending_instant[ctx.player.index()].take();
        // X or a chosen mode can leave a mandatory role with no legal target.
        // During a cast, let the rules engine validate the empty response and
        // roll back its checkpoint. Suspending here bypasses that rollback.
        if self.payments.announcing(ctx.player)
            && ctx
                .requirements
                .iter()
                .any(|r| r.min_targets > r.legal_targets.len())
        {
            self.prompts.count(ctx.player, "target_cancel", true);
            self.payments.reject(ctx.player);
            self.forge_tag(game, ctx.player, "targets", crate::forge::Origin::Harness, "target_cancel");
            return vec![];
        }
        if self.forge_for(ctx.player, DELEGATE_TARGETS) {
            let answer = crate::forge::targets(game, ctx, self.forge_state(ctx.player));
            if self.record
                && let Some(t) = &answer
            {
                self.forge_target_label(game, ctx, t, t);
            }
            return self.forge_checked(game, ctx.player, "targets", answer, "forge targets");
        }
        if pending.is_none()
            && crate::tactics::damage::enabled(self, ctx.player)
            && let Some(targets) = crate::tactics::damage::choose(game, ctx)
        {
            self.prompts.count(ctx.player, "aim", false);
            *self.events[ctx.player.index()].entry("aim").or_default() += 1;
            return targets;
        }
        if pending.is_none()
            && crate::tactics::removal::roles(self, ctx.player)
            && let Some((t, event)) = crate::tactics::removal::role_target(game, ctx)
        {
            self.prompts.count(ctx.player, event, false);
            *self.events[ctx.player.index()].entry(event).or_default() += 1;
            return vec![t];
        }
        if pending.is_none()
            && crate::tactics::removal::enabled(self, ctx.player)
            && let Some(t) = crate::tactics::removal::target(game, ctx)
        {
            self.prompts.count(ctx.player, "removal_target", false);
            *self.events[ctx.player.index()]
                .entry("removal_target")
                .or_default() += 1;
            return vec![t];
        }
        let generic = |agent: &mut Self| agent.generic_targets(game, ctx);
        let [req] = ctx.requirements.as_slice() else {
            return generic(self);
        };
        if crate::prison::enabled(self, ctx.player)
            && let Some(choices) = crate::prison::bounce_target(self, game, ctx)
        {
            let event = if choices.is_empty() {
                "teferi_decline"
            } else {
                "teferi_target"
            };
            self.prompts.count(ctx.player, event, false);
            *self.events[ctx.player.index()].entry(event).or_default() += 1;
            return choices;
        }
        if crate::tactics::guard(self, ctx.player)
            && let Some(choices) = crate::tactics::solitude(game, ctx)
        {
            let event = if choices.is_empty() {
                "solitude_decline"
            } else {
                "solitude_exile"
            };
            self.prompts.count(ctx.player, event, false);
            *self.events[ctx.player.index()].entry(event).or_default() += 1;
            return choices;
        }
        if (req.min_targets, req.max_targets) != (1, Some(1)) {
            return generic(self);
        }
        if let Some(id) = pending
            && validate_flat_target_assignment(&ctx.requirements, &[Target::Object(id)])
        {
            self.prompts.count(ctx.player, "target_head", false);
            return vec![Target::Object(id)];
        }
        if crate::prison::enabled(self, ctx.player)
            && let Some(t) = crate::prison::target(game, ctx)
        {
            self.prompts.count(ctx.player, "chant_target", false);
            *self.events[ctx.player.index()]
                .entry("chant_target")
                .or_default() += 1;
            return vec![t];
        }
        if let Some(t) = crate::grave_plan::self_target(self, game, ctx) {
            self.prompts.count(ctx.player, "self_target", false);
            *self.events[ctx.player.index()]
                .entry("self_target")
                .or_default() += 1;
            return vec![t];
        }
        if crate::grave_plan::blink_enabled(self, ctx.player)
            && let Some(t) = crate::grave_plan::blink_target(self, game, ctx)
        {
            self.temporary[ctx.player.index()] = None;
            self.prompts.count(ctx.player, "blink_target", false);
            *self.events[ctx.player.index()]
                .entry("blink_target")
                .or_default() += 1;
            return vec![t];
        }
        if crate::grave_plan::enabled(self, ctx.player)
            && let Some(t) = crate::grave_plan::target(game, ctx)
        {
            crate::grave_plan::remember(self, game, ctx, t);
            self.prompts.count(ctx.player, "return_target", false);
            *self.events[ctx.player.index()]
                .entry("return_target")
                .or_default() += 1;
            return vec![t];
        }
        if crate::sequence::enabled(self, ctx.player)
            && let Some(t) = crate::sequence::target(game, ctx)
        {
            self.prompts.count(ctx.player, "line_target", false);
            *self.events[ctx.player.index()]
                .entry("line_target")
                .or_default() += 1;
            return vec![t];
        }
        if crate::tactics::enabled(self, ctx.player)
            && let Some((t, event)) = crate::tactics::target(game, ctx)
        {
            self.prompts.count(ctx.player, "tactical_target", false);
            *self.events[ctx.player.index()].entry(event).or_default() += 1;
            return vec![crate::impact::target(self, game, ctx, t)];
        }
        let damage = body(game, ctx.source).damage;
        if damage <= 0 {
            return generic(self);
        }
        let (menu, mapping) = target_menu(game, ctx, req, damage);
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

    fn incumbent_boolean(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::BooleanContext,
    ) -> bool {
        if c.description == "Shuffle your library"
            && c.can_accept
            && let Some((source, answer)) = self.ponder[c.player.index()].take()
            && c.source == Some(source)
            && (crate::combo::active(self, c.player) || filtering::net(self, c.player).is_some())
        {
            self.prompts.count(c.player, "combo_shuffle", false);
            *self.events[c.player.index()]
                .entry("combo_shuffle")
                .or_default() += 1;
            return answer;
        }
        if self.priority_count > 128 && c.can_accept && self.payments.decline_loop(g, c.player) {
            self.prompts.count(c.player, "optional_loop", true);
            return false;
        }
        if crate::faeries::plan(self, c.player) >= crate::faeries::Plan::Ninja
            && crate::faeries::draw(g, c)
        {
            self.prompts.count(c.player, "fae_draw", false);
            *self.events[c.player.index()].entry("fae_draw").or_default() += 1;
            return true;
        }
        if crate::wildfire::plan(self, c.player) >= crate::wildfire::Plan::Bridge
            && crate::wildfire::search(g, c)
        {
            self.prompts.count(c.player, "wild_search", false);
            *self.events[c.player.index()]
                .entry("wild_search")
                .or_default() += 1;
            return true;
        }
        if c.can_accept
            && crate::sequence::flurry(self, c.player)
            && c.source
                .is_some_and(|id| crate::sequence::attach(g, c.player, id))
        {
            self.prompts.count(c.player, "flurry_attach", false);
            *self.events[c.player.index()]
                .entry("flurry_attach")
                .or_default() += 1;
            return true;
        }
        if crate::prison::enabled(self, c.player) && crate::prison::accept(g, c) {
            self.prompts.count(c.player, "scepter_copy", false);
            *self.events[c.player.index()]
                .entry("scepter_copy")
                .or_default() += 1;
            return true;
        }
        if c.can_accept
            && crate::sequence::enabled(self, c.player)
            && let Some(answer) = c
                .source
                .and_then(|id| crate::sequence::accept(g, c.player, id))
        {
            self.prompts.count(c.player, "line_accept", false);
            *self.events[c.player.index()]
                .entry("line_accept")
                .or_default() += 1;
            return answer;
        }
        self.compare(
            g,
            c.player,
            c.source,
            "boolean",
            &c.description,
            c.can_accept.then(|| [Choice::amount(0), Choice::amount(1)]),
        )
    }
    fn incumbent_number(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        if crate::tactics::variable::enabled(self, c.player)
            && let Some(value) = crate::tactics::variable::number(self, g, c)
        {
            self.prompts.count(c.player, "variable", false);
            *self.events[c.player.index()]
                .entry(if value > 1 {
                    "variable_large"
                } else {
                    "variable_small"
                })
                .or_default() += 1;
            return value;
        }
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
    fn incumbent_options(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        // An assist or mode selection can be mandatory while every presented
        // option is disabled. Let the engine reject the announcement itself.
        if c.min > 0
            && self.payments.announcing(c.player)
            && !c.options.iter().any(|o| o.legal && o.max_count != Some(0))
        {
            self.prompts.count(c.player, "option_cancel", true);
            self.payments.reject(c.player);
            return vec![];
        }
        if crate::venture::enabled(self, c.player)
            && let Some(answer) = crate::venture::room(g, c)
        {
            self.prompts.count(c.player, "venture_room", false);
            *self.events[c.player.index()]
                .entry("venture_room")
                .or_default() += 1;
            return vec![answer];
        }
        if crate::prison::enabled(self, c.player)
            && let Some(answer) = crate::prison::kicker(self, g, c)
        {
            let event = if answer.is_empty() {
                "chant_plain"
            } else {
                "chant_kick"
            };
            self.prompts.count(c.player, event, false);
            *self.events[c.player.index()].entry(event).or_default() += 1;
            return answer;
        }
        if crate::tactics::removal::enabled(self, c.player)
            && let Some(i) = crate::tactics::removal::mode(g, c)
        {
            self.prompts.count(c.player, "removal_mode", false);
            *self.events[c.player.index()]
                .entry("removal_mode")
                .or_default() += 1;
            return vec![i];
        }
        self.generic_options(g, c)
    }
    fn choose_priority(&mut self, game: &GameState, ctx: &PriorityContext) -> LegalAction {
        use LegalAction::*;
        crate::ramp::observe(self, game, ctx.player);
        crate::wildfire::observe(self, game, ctx.player);
        self.prompts.count(ctx.player, "priority", false);
        self.priority_count += 1;
        use crate::forge::Origin;
        if self.priority_count > 1024 || self.awaiting_choice() {
            self.blocked.get_or_insert("priority limit");
            self.forge_tag(game, ctx.player, "priority", Origin::Harness, "priority_limit");
            return PassPriority;
        }
        let seat = ctx.player.index();
        let pass = ctx.actions.iter().find(|a| matches!(a, PassPriority));
        if std::mem::take(&mut self.cancelled) {
            self.forge_tag(game, ctx.player, "priority", Origin::Harness, "cancelled");
            return self.priority_fallback(pass);
        }
        if self.forge_for(ctx.player, DELEGATE_PRIORITY) {
            let exhausted = self.payments.exhausted(ctx.player);
            self.forge_state(ctx.player);
            self.forge[seat].starting_gates.get_or_insert_with(|| {
                self.lists
                    .profiles(seat)
                    .filter(|(_, _, f)| f.contains_key("subtype.Gate"))
                    .map(|(_, n, _)| n)
                    .sum()
            });
            let answer = crate::forge::priority(
                game,
                ctx,
                || crate::forge::starting_lands(&self.lists, ctx.player),
                &mut self.forge[seat],
                &exhausted,
            );
            let handler = match answer {
                Some(_) => self.forge[seat].source,
                None => "fallback",
            };
            let origin = if handler == "fallback" {
                Origin::Fallback
            } else {
                Origin::Forge
            };
            self.forge_tag(game, ctx.player, "priority", origin, handler);
            if self.record
                && origin == Origin::Forge
                && let Some(a) = &answer
            {
                self.forge_priority_label(game, ctx, a, a, origin, handler);
            }
            return answer.unwrap_or_else(|| self.priority_fallback(pass));
        }
        let burn = crate::burn::plan(self, ctx.player);
        let fae = crate::faeries::plan(self, ctx.player);
        let storm = crate::storm::plan(self, ctx.player);
        let mana = crate::combo::mana(self, ctx.player);
        let artifacts = crate::artifact::plan(self.seats[seat], &self.lists.starting()[seat]);
        let reserve = (artifacts.reserve() && ctx.payment_proven_actions.is_none())
            .then(|| crate::artifact::Reserve::new(game, ctx.player));
        let venture = crate::venture::enabled(self, ctx.player);
        let exhausted = self.payments.exhausted(ctx.player);
        let mut avoid = Vec::new();
        if crate::tactics::removal::enabled(self, ctx.player) && pass.is_some() {
            for a in &ctx.actions {
                if crate::tactics::removal::avoid(game, ctx.player, a) {
                    avoid.push(a);
                }
            }
            if !avoid.is_empty() {
                *self.events[seat].entry("removal_held").or_default() += 1;
            }
        }
        let safe = |a: &LegalAction| {
            if exhausted.contains(a)
                || avoid.contains(&a)
                || (mana && crate::combo::defer(game, ctx.player, a))
                || reserve
                    .as_ref()
                    .is_some_and(|r| r.hold(game, ctx.player, a))
                || (venture && crate::venture::hold(game, ctx.player, a))
                || (fae != crate::faeries::Plan::Off
                    && crate::faeries::hold(fae, game, ctx.player, a))
                || (burn >= crate::burn::Plan::Reserve && crate::burn::hold(game, ctx.player, a))
                || (storm >= crate::storm::Plan::Chain && crate::storm::hold(game, ctx.player, a))
            {
                return false;
            }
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
        if let Some(s) = self.defense.as_mut() {
            crate::defense::prepare(
                s,
                self.seats[seat],
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            );
        }
        if let Some(port) = self.port.as_mut() {
            if port.full && port.expanded[seat] {
                // In the full adapter the incumbent's strategic holds are
                // labels only. Retain engine legality and payment safeguards.
                port.safe.extend(
                    ctx.actions
                        .iter()
                        .filter(|a| {
                            !exhausted.contains(*a)
                                && (matches!(a, PassPriority)
                                    || ctx
                                        .payment_proven_actions
                                        .as_ref()
                                        .is_none_or(|v| v.contains(*a)))
                        })
                        .cloned(),
                );
            } else {
                port.safe
                    .extend(ctx.actions.iter().filter(|a| safe(a)).cloned());
            }
        }
        let forced = || pass.or_else(|| ctx.actions.iter().find(|a| safe(a)));
        if crate::opening::enabled(self, ctx.player)
            && ctx.actions.contains(&KeepOpeningHand)
            && ctx.actions.contains(&TakeMulligan)
            && safe(&TakeMulligan)
            && {
                let first = !self.events[seat].contains_key("mulligans");
                let decision = if first && self.competitive_opening[seat] {
                    crate::opening::competitive_redraw(game, ctx.player, &self.lists)
                } else {
                    None
                };
                decision.unwrap_or_else(|| crate::opening::wants_redraw(
                    game,
                    ctx.player,
                    crate::opening::Plan::new(self.seats[seat], &self.lists.starting()[seat]),
                    first,
                ))
            }
        {
            *self.events[seat].entry("mulligans").or_default() += 1;
            return TakeMulligan;
        }
        if let Some(a) = ctx
            .actions
            .iter()
            .find(|a| safe(a) && matches!(a, KeepOpeningHand | ContinuePregame | BeginGame))
        {
            return a.clone();
        }
        self.pending_instant[seat] = None;
        if (artifacts.sequence()
            || (artifacts == crate::artifact::Plan::Selective
                && self.lists.starting()[seat].contains_key("Thoughtcast")))
            && let Some((act, tag)) =
                crate::artifact::priority(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry(tag).or_default() += 1;
            return act.clone();
        }
        if mana
            && let Some((act, tag)) =
                crate::combo::develop(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry(tag).or_default() += 1;
            return act.clone();
        }
        if venture
            && let Some((act, tag)) =
                crate::venture::priority(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry(tag).or_default() += 1;
            return act.clone();
        }
        if fae != crate::faeries::Plan::Off
            && let Some((act, key)) = crate::faeries::priority(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = act
                && let Some(o) = game.object(*source)
            {
                self.used_sources.push(o.stable_id.object_id());
            }
            *self.events[seat].entry(key).or_default() += 1;
            return act.clone();
        }
        if ctx.payment_proven_actions.is_none()
            && self.lists.interactive()
            && let Some((action, target)) =
                crate::interaction::priority(game, ctx, &mut self.events[seat])
        {
            if !safe(&action) {
                return self.priority_fallback(pass);
            }
            self.pending_instant[seat] = Some(target);
            return action;
        }
        if crate::ramp::nexus_enabled(self, ctx.player)
            && let Some(action) =
                crate::ramp::nexus_land(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry("nexus_land").or_default() += 1;
            return action.clone();
        }
        if crate::ramp::enabled(self, ctx.player)
            && let Some((action, event)) = crate::ramp::priority(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = action
                && let Some(o) = game.object(*source)
            {
                self.used_sources.push(o.stable_id.object_id());
            }
            *self.events[seat].entry(event).or_default() += 1;
            return action.clone();
        }
        if burn >= crate::burn::Plan::Curve
            && let Some((act, key)) =
                crate::burn::curve(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry(key).or_default() += 1;
            return act.clone();
        }
        if storm >= crate::storm::Plan::Surge
            && let Some((act, key)) =
                crate::storm::line(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry(key).or_default() += 1;
            return act.clone();
        }
        let control = crate::control::plan(self, ctx.player);
        if control >= crate::control::Plan::Mana
            && let Some((act, event)) = crate::control::priority(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = act
                && let Some(o) = game.object(*source)
            {
                self.used_sources.push(o.stable_id.object_id());
            }
            *self.events[seat].entry(event).or_default() += 1;
            return act.clone();
        }
        let wildfire = crate::wildfire::plan(self, ctx.player);
        if wildfire >= crate::wildfire::Plan::Sweep
            && let Some((act, event)) = crate::wildfire::sweep(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = act
                && let Some(o) = game.object(*source)
            {
                self.used_sources.push(o.stable_id.object_id());
            }
            *self.events[seat].entry(event).or_default() += 1;
            return act.clone();
        }
        if wildfire >= crate::wildfire::Plan::Bridge
            && let Some((act, event)) =
                crate::wildfire::priority(game, ctx.player, ctx.actions.iter().filter(|a| safe(a)))
        {
            *self.events[seat].entry(event).or_default() += 1;
            return act.clone();
        }
        if crate::resources::enabled(self, ctx.player)
            && let Some((choice, event)) = crate::resources::develop(
                game,
                ctx.player,
                self,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = choice
                && let Some(card) = game.object(*source)
            {
                self.used_sources.push(card.stable_id.object_id());
            }
            *self.events[seat].entry(event).or_default() += 1;
            return choice.clone();
        }
        let flurry = crate::sequence::flurry(self, ctx.player);
        if flurry
            && let Some((act, ev)) = crate::sequence::flurry_line(
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            *self.events[seat].entry(ev).or_default() += 1;
            return act.clone();
        }

        let prison = crate::prison::enabled(self, ctx.player);
        if prison
            && let Some((act, event)) = crate::prison::priority(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = act
                && let Some(o) = game.object(*source)
            {
                self.used_sources.push(o.stable_id.object_id());
            }
            *self.events[seat].entry(event).or_default() += 1;
            return act.clone();
        }
        if crate::grave_plan::blink_enabled(self, ctx.player)
            && let Some((act, event)) = crate::grave_plan::blink(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            *self.events[seat].entry(event).or_default() += 1;
            return act.clone();
        }
        let return_plan = crate::grave_plan::enabled(self, ctx.player);
        if return_plan
            && let Some((act, event)) = crate::grave_plan::priority(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            if let ActivateAbility { source, .. } = act
                && let Some(o) = game.object(*source)
            {
                self.used_sources.push(o.stable_id.object_id());
            }
            *self.events[seat].entry(event).or_default() += 1;
            return act.clone();
        }
        let finishing = crate::finishers::enabled(self, ctx.player);
        if finishing
            && let Some((action, tag)) = crate::finishers::priority(
                self,
                game,
                ctx.player,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            *self.events[seat].entry(tag).or_default() += 1;
            return action;
        }
        let sequence = crate::sequence::enabled(self, ctx.player);
        if sequence
            && let Some(a) = crate::sequence::priority(
                game,
                ctx.player,
                &mut self.used_sources,
                ctx.actions.iter().filter(|a| safe(a)),
            )
        {
            *self.events[seat].entry("line_play").or_default() += 1;
            return a;
        }
        // The engine plans mana payment.
        let variable = crate::tactics::variable::enabled(self, ctx.player);
        let aim = crate::tactics::damage::enabled(self, ctx.player);
        let tactics = crate::tactics::enabled(self, ctx.player);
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
            .filter(|a| !tactics || crate::tactics::consider(game, ctx.player, a))
            .filter(|a| !aim || crate::tactics::damage::allow(game, ctx.player, a))
            .filter(|a| !variable || crate::tactics::variable::allow(game, ctx.player, a))
            .filter(|a| !sequence || crate::sequence::consider(game, ctx.player, a))
            .filter(|a| {
                if control >= crate::control::Plan::Hold
                    && crate::control::wait(game, ctx.player, a)
                {
                    self.events[seat].entry("mana_hold").or_insert(1);
                    return false;
                }
                if crate::tactics::guard(self, ctx.player)
                    && let Some(event) = crate::tactics::conserve(game, ctx.player, a)
                {
                    *self.events[seat].entry(event).or_default() += 1;
                    return false;
                }
                (wildfire == crate::wildfire::Plan::Off
                    || crate::wildfire::allow(game, ctx.player, a))
                    && (!flurry || !crate::sequence::save_bauble(game, ctx.player, a))
                    && (!prison || crate::prison::allow(self, game, ctx.player, a))
                    && (!return_plan || crate::grave_plan::allow(self, game, ctx.player, a))
                    && (!finishing || crate::finishers::allow(self, game, ctx.player, a))
                    && mechanics::allow(self, game, ctx.player, &ctx.actions, a)
            })
            .collect();
        if actions.is_empty() {
            return self.priority_fallback(forced());
        }
        if actions.len() == 1 {
            let only = actions[0].clone();
            if matches!(only, LegalAction::PassPriority) {
                crate::planner::pass_root(self, game, ctx.player.index(), &only);
            }
            return only;
        }
        if tactics
            && let Some((action, event)) = crate::tactics::reaction(
                control >= crate::control::Plan::Hold
                    || matches!(self.seats[seat],Seat::Network(m) if m.reserve),
                game,
                ctx.player,
                &actions,
            )
        {
            *self.events[seat].entry(event).or_default() += 1;
            return action.clone();
        }
        let use_cards = matches!(self.seats[seat],Seat::Network(m) if m.cards.is_some());
        let (options, mapping, profiles) = priority_menu(game, ctx, actions, use_cards);
        if options.is_empty() {
            return self.priority_fallback(forced());
        }
        let mut chosen = self.pick_with_cards(ctx.player, 0, &options, &profiles);
        // Record each type of priority choice at most once per turn. Prefer a
        // second spell/land over simply passing. Never probe a lone land drop.
        if self.prompts.strategy
            && options.len() > 1
            && let Seat::Network(m) = self.seats[seat]
            && let Some(head) = &m.cards
        {
            let land = options[chosen].0[9] > 0.;
            let slot = usize::from(land);
            let alt = (0..options.len())
                .filter(|&i| i != chosen && (!land || options[i].0[9] > 0.))
                .max_by(|&i, &j| {
                    let score = |i: usize| {
                        (
                            options[i].0[10] > 0.,
                            head.score(&options[i].0, &profiles[i]),
                        )
                    };
                    score(i)
                        .partial_cmp(&score(j))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            if let Some(other) = alt
                && self.prompts.choices_seen[slot] != game.turn.turn_number
            {
                self.prompts.choices_seen[slot] = game.turn.turn_number;
                let rows = [chosen, other].map(|i| head.encode(&options[i].0, &profiles[i]));
                let take = self.prompts.record_strategy(
                    json!({"kind":"priority","p":seat,"turn":game.turn.turn_number,
                    "alt":false,"rows":rows}),
                );
                if take {
                    chosen = other;
                }
            }
        }
        if mapping
            .iter()
            .any(|a| matches!(a, LegalAction::PassPriority))
            && crate::reserve::delay(self, game, seat, mapping[chosen])
        {
            return LegalAction::PassPriority;
        }
        chosen = crate::planner::choose(self, game, seat, chosen, &mapping, &options, &profiles);
        chosen = crate::impact::spell(
            self, game, ctx.player, chosen, &mapping, &options, &profiles,
        );
        chosen = crate::spell_sequence::choose(self, game, seat, chosen, &options, &profiles);
        if seat == game.turn.active_player.index()
            && let Some(comparison) = self.planner.comparison.as_mut()
        {
            chosen = comparison.observe(game, &self.lists, &mapping, &options, &profiles, chosen);
        }
        chosen = crate::horizon::choose(self, game, ctx.player, &mapping, chosen)
            .unwrap_or_else(|| crate::academy::choose(self, game, ctx.player, &mapping, chosen));
        mechanics::record_cast(&mut self.events[ctx.player.index()], game, mapping[chosen]);
        mapping[chosen].clone()
    }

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

// The priority menu the policy scores: one row per distinct pass, land
// or cast, with the action and (for card policies) the card profile.
pub(crate) fn priority_menu<'a>(
    game: &GameState,
    ctx: &PriorityContext,
    actions: Vec<&'a LegalAction>,
    use_cards: bool,
) -> (
    Vec<(Row, i32)>,
    Vec<&'a LegalAction>,
    Vec<crate::cards::Features>,
) {
    use LegalAction::*;
        let board = Board::observe(game, ctx.player);
        let mut options = vec![];
        let mut mapping = vec![];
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
        (options, mapping, profiles)
}

// The damage-target menu the policy scores, with the target of each row.
// Rows repeat for interchangeable targets; the first one is kept.
pub(crate) fn target_menu(
    game: &GameState,
    ctx: &TargetsContext,
    req: &ironsmith::decisions::context::TargetRequirementContext,
    damage: i32,
) -> (Vec<(Row, i32)>, Vec<Target>) {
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
        (menu, mapping)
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

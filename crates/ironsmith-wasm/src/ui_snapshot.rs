use super::bounded_cache::BoundedCache;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

use ironsmith::cards::{CardDefinition, CardRegistry};
use ironsmith::combat_state::AttackTarget;
use ironsmith::decision::GameResult;
use ironsmith::decisions::context::DecisionContext;
use ironsmith::game_state::{
    GameState, Target, UiBattlefieldTransition, UiBattlefieldTransitionKind,
};
use ironsmith::ids::{ObjectId, PlayerId, StableId};
use ironsmith::object::AttachmentTarget;
use ironsmith::static_abilities::StaticAbilityId;
use ironsmith::types::{CardType, Subtype};
use ironsmith::zone::Zone;

use super::{
    ActiveViewedCards, CryptoRequirementView, DecisionView, GameOverView, ManaPaymentView,
    hidden_object_label, object_visible_to_perspective,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum BattlefieldLane {
    Artifacts,
    Lands,
    Creatures,
    Enchantments,
    Planeswalkers,
    Battles,
    Other,
}

impl BattlefieldLane {
    fn as_str(self) -> &'static str {
        match self {
            BattlefieldLane::Artifacts => "artifacts",
            BattlefieldLane::Lands => "lands",
            BattlefieldLane::Creatures => "creatures",
            BattlefieldLane::Enchantments => "enchantments",
            BattlefieldLane::Planeswalkers => "planeswalkers",
            BattlefieldLane::Battles => "battles",
            BattlefieldLane::Other => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct BattlefieldGroupKey {
    lane: BattlefieldLane,
    name: String,
    tapped: bool,
    phased_out: bool,
    damage: u32,
    summoning_sick: bool,
    has_active_aura: bool,
    characteristic_signature: String,
    counter_signature: String,
    token: bool,
    force_single_object: Option<u64>,
    chosen_values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PermanentObjectViewCacheKey {
    dependency_revision: u64,
    object_id: ObjectId,
    object_revision: u64,
    continuous_revision: u64,
    turn_number: u32,
    active_player: PlayerId,
    priority_player: Option<PlayerId>,
    phase: u8,
    step: Option<u8>,
    tapped: bool,
    damage: u32,
    summoning_sick: bool,
    has_active_aura: bool,
    flipped: bool,
    face_down: bool,
    manifested: bool,
    phased_out: bool,
    counter_signature: String,
    chosen_values: Vec<String>,
}

impl PermanentObjectView {
    /// Whether this permanent grants a look at hidden cards, the one thing
    /// the snapshot reads from its characteristics beyond the view's fields.
    fn reveals_hidden_cards(&self) -> bool {
        self.characteristics.as_ref().is_some_and(|chars| {
            chars.static_abilities.iter().any(|ability| {
                matches!(
                    ability.id(),
                    StaticAbilityId::LookAtTopCardOfLibrary
                        | StaticAbilityId::AllPlayersLookAtYourTopLibraryCard
                        | StaticAbilityId::AllPlayersLookAtTopCardsOfLibraries
                        | StaticAbilityId::OpponentsPlayWithHandsRevealed
                        | StaticAbilityId::ControllerPlaysWithHandRevealed
                        | StaticAbilityId::PlayersPlayWithHandsRevealed
                )
            })
        })
    }

    /// Whether a snapshot built from `other` shows exactly what one built
    /// from this view shows: every rendered field is equal and both reveal
    /// the same hidden cards.
    fn renders_as(&self, other: &Self) -> bool {
        self.reveals_hidden_cards() == other.reveals_hidden_cards()
            && self.id == other.id
            && self.stable_id == other.stable_id
            && self.name == other.name
            && self.token == other.token
            && self.tapped == other.tapped
            && self.damage == other.damage
            && self.lane == other.lane
            && self.face_down == other.face_down
            && self.phased_out == other.phased_out
            && self.characteristic_signature == other.characteristic_signature
            && self.counter_signature == other.counter_signature
            && self.mana_cost == other.mana_cost
            && self.oracle_text == other.oracle_text
            && self.abilities == other.abilities
            && self.power_toughness == other.power_toughness
            && self.summoning_sick == other.summoning_sick
            && self.has_active_aura == other.has_active_aura
            && self.power_toughness_without_counters == other.power_toughness_without_counters
            && self.pt_modified_by_effect == other.pt_modified_by_effect
            && self.counters == other.counters
            && self.intrinsic_mana == other.intrinsic_mana
            && self.color_identity == other.color_identity
            && self.card_types == other.card_types
            && self.colors == other.colors
            && self.chosen_values == other.chosen_values
    }
}

#[derive(Debug, Clone)]
struct PermanentObjectView {
    characteristics: Option<Arc<ironsmith::continuous::CalculatedCharacteristics>>,
    id: u64,
    stable_id: u64,
    name: String,
    token: bool,
    tapped: bool,
    damage: u32,
    lane: BattlefieldLane,
    face_down: bool,
    phased_out: bool,
    characteristic_signature: String,
    counter_signature: String,
    mana_cost: Option<String>,
    oracle_text: String,
    /// Surface lines for a changed current ability list. The normal oracle
    /// text remains the authoritative source when the list is unchanged.
    abilities: Vec<String>,
    power_toughness: Option<String>,
    summoning_sick: bool,
    has_active_aura: bool,
    power_toughness_without_counters: Option<String>,
    pt_modified_by_effect: bool,
    counters: Vec<CounterSnapshot>,
    intrinsic_mana: Vec<&'static str>,
    color_identity: Vec<&'static str>,
    card_types: Vec<&'static str>,
    colors: Vec<&'static str>,
    chosen_values: Vec<String>,
}

/// Current colors by name ("green"), in WUBRG order; empty when colorless.
pub(super) fn color_names(colors: ironsmith::color::ColorSet) -> Vec<&'static str> {
    ironsmith::color::Color::ALL
        .into_iter()
        .filter(|color| colors.contains(*color))
        .map(|color| color.name())
        .collect()
}

/// Color identity (CR 903.4) as mana letters in WUBRG order; empty when
/// colorless. Read from the object's own printed values, so a face-down
/// permanent stays colorless instead of revealing its hidden face.
fn color_identity_codes(game: &GameState, object: &ironsmith::object::Object) -> Vec<&'static str> {
    use ironsmith::color::Color;
    let identity = game.object_color_identity(object);
    [
        (Color::White, "W"),
        (Color::Blue, "U"),
        (Color::Black, "B"),
        (Color::Red, "R"),
        (Color::Green, "G"),
    ]
    .into_iter()
    .filter(|(color, _)| identity.contains(*color))
    .map(|(_, code)| code)
    .collect()
}

/// Colors of the intrinsic mana abilities a land has from its basic land
/// types (CR 305.6), e.g. a Forest's "{T}: Add {G}.". The UI taps lands for
/// these from their mana strip rather than from a printed rules line.
fn intrinsic_mana_colors(card_types: &[CardType], subtypes: &[Subtype]) -> Vec<&'static str> {
    if !card_types.contains(&CardType::Land) {
        return Vec::new();
    }
    [
        (Subtype::Plains, "W"),
        (Subtype::Island, "U"),
        (Subtype::Swamp, "B"),
        (Subtype::Mountain, "R"),
        (Subtype::Forest, "G"),
    ]
    .into_iter()
    .filter(|(subtype, _)| subtypes.contains(subtype))
    .map(|(_, color)| color)
    .collect()
}

const SNAPSHOT_OBJECT_VIEW_CACHE_LIMIT: usize = 8_192;

#[derive(Debug, Default)]
pub(super) struct SnapshotObjectViewCache {
    battlefield: RefCell<
        BoundedCache<
            PermanentObjectViewCacheKey,
            Arc<PermanentObjectView>,
            SNAPSHOT_OBJECT_VIEW_CACHE_LIMIT,
        >,
    >,
    dependency_clock: std::cell::Cell<u64>,
    dependency_revisions: RefCell<HashMap<ObjectId, u64>>,
    groups: RefCell<IncrementalBattlefieldGroups>,
    hands: RefCell<HashMap<PlayerId, IncrementalZoneCards<HandCardSnapshot>>>,
    hand_prices: RefCell<HashMap<PlayerId, HandManaCostCache>>,
    zones: RefCell<HashMap<(PlayerId, Zone), IncrementalZoneCards<ZoneCardSnapshot>>>,
    looks: RefCell<HashMap<(PlayerId, Zone), IncrementalZoneCards<ViewedCardSnapshot>>>,
    combined_looks: RefCell<HashMap<PlayerId, CombinedLookCards>>,
    grant_sources: RefCell<IncrementalGrantSources>,
}

#[derive(Debug)]
struct HandManaCostCache {
    key: ZoneRenderKey,
    visible: Arc<Vec<Arc<HandCardSnapshot>>>,
    prices: Arc<Vec<HandManaCostSnapshot>>,
}

#[derive(Debug, Default)]
struct IncrementalGrantSources {
    cursor: Option<ironsmith::incremental::ChangeCursor>,
    sources: HashSet<ObjectId>,
}
impl IncrementalGrantSources {
    fn update(&mut self, game: &GameState) -> bool {
        let dirty = if let Some(changed) = self
            .cursor
            .as_ref()
            .and_then(|cursor| game.render_changes_since(cursor))
        {
            changed
        } else {
            self.sources.clear();
            game.objects_in_deterministic_order()
                .iter()
                .map(|object| object.id)
                .collect()
        };
        for id in dirty {
            let potential = game.object(id).is_some_and(|object|
                matches!(object.zone, Zone::Battlefield | Zone::Graveyard | Zone::Exile | Zone::Command)
                && object.abilities.iter().any(|ability| matches!(&ability.kind,
                    ironsmith::ability::AbilityKind::Static(ability) if ability.grant_spec().is_some())));
            if potential {
                self.sources.insert(id);
            } else {
                self.sources.remove(&id);
            }
        }
        self.cursor = Some(game.render_change_cursor());
        !self.sources.is_empty() || !game.effect_store.grant_registry.grants.is_empty()
    }
}

#[derive(Debug, Default)]
struct CombinedLookCards {
    top: Option<ViewedCardSnapshot>,
    hand: Arc<Vec<Arc<ViewedCardSnapshot>>>,
    exile: Arc<Vec<Arc<ViewedCardSnapshot>>>,
    output: Arc<Vec<Arc<ViewedCardSnapshot>>>,
}
pub(super) fn viewed_card_snapshot(object: &ironsmith::object::Object) -> ViewedCardSnapshot {
    ViewedCardSnapshot {
        id: object.id.0,
        stable_id: object.stable_id.0.0,
        name: object.name.to_string(),
        oracle_text: object.compiled_card_text.to_string(),
        owner: Some(object.owner.0),
        zone: Some(super::decision_zone_name(object.zone)),
        position: None,
    }
}

/// The printed front a player sees when allowed to look at a face-down card.
pub(super) fn inspected_face_snapshot(object: &ironsmith::object::Object) -> ViewedCardSnapshot {
    let printed = object.enters_as_copy_restore_state.as_ref().map(|copy| &copy.printed)
        .or(object.face_down_cast_state.as_deref());
    let mut card = viewed_card_snapshot(object);
    if let Some(printed) = printed {
        card.name = printed.name.to_string();
        card.oracle_text = printed.compiled_card_text.to_string();
    }
    card
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ZoneRenderKey {
    perspective: PlayerId,
    revision: Option<(u64, u64)>,
    grant_inputs: Option<ironsmith::incremental::ChangeCursor>,
    auxiliary: Option<(
        ironsmith::incremental::ChangeCursor,
        (
            ironsmith::incremental::ChangeCursor,
            ironsmith::incremental::ChangeCursor,
        ),
    )>,
    turn: Option<(u32, PlayerId, Option<PlayerId>, u8, Option<u8>)>,
    viewed: Option<ActiveViewedCards>,
    revealed_hand_cards: Vec<ObjectId>,
    visibility: u8,
}
impl ZoneRenderKey {
    fn new(
        game: &GameState,
        perspective: PlayerId,
        viewed: Option<&ActiveViewedCards>,
        visibility: u8,
    ) -> Self {
        Self {
            perspective,
            revision: Some(game.derived_view_revision()),
            grant_inputs: None,
            auxiliary: Some(game.zone_view_identity()),
            turn: Some((
                game.turn.turn_number,
                game.turn.active_player,
                game.turn.priority_player,
                game.turn.phase as u8,
                game.turn.step.map(|step| step as u8),
            )),
            viewed: viewed.cloned(),
            revealed_hand_cards: Vec::new(),
            visibility,
        }
    }
    fn for_hand(mut self, game: &GameState, owner: PlayerId) -> Self {
        self.revealed_hand_cards.extend(game.individually_revealed_hand_cards(owner));
        self.revealed_hand_cards.sort_unstable();
        self.revealed_hand_cards.dedup();
        self.raw_card_fields()
    }

    fn raw_card_fields(mut self) -> Self {
        self.revision = None;
        self.auxiliary = None;
        self.turn = None;
        self
    }
}

#[derive(Debug)]
struct IncrementalZoneCards<T> {
    order: ironsmith::zone_sequence::ZoneOrder,
    cursor: Option<ironsmith::incremental::ChangeCursor>,
    key: Option<ZoneRenderKey>,
    by_id: HashMap<ObjectId, Arc<T>>,
    labels: HashMap<ObjectId, u128>,
    ordered: std::collections::BTreeMap<u128, Arc<T>>,
    output: Arc<Vec<Arc<T>>>,
    rendered: usize,
}
impl<T> Default for IncrementalZoneCards<T> {
    fn default() -> Self {
        Self {
            order: Default::default(),
            cursor: None,
            key: None,
            by_id: HashMap::new(),
            labels: HashMap::new(),
            ordered: Default::default(),
            output: Arc::new(Vec::new()),
            rendered: 0,
        }
    }
}
impl<T: PartialEq> IncrementalZoneCards<T> {
    fn update(
        &mut self,
        game: &GameState,
        zone: &ironsmith::zone_sequence::ZoneSequence,
        key: ZoneRenderKey,
        reverse: bool,
        mut render: impl FnMut(ObjectId) -> Option<T>,
    ) -> Arc<Vec<Arc<T>>> {
        let membership = self.order.synchronize(zone);
        let changes = self
            .cursor
            .as_ref()
            .and_then(|cursor| game.render_changes_since(cursor));
        let rebuild = membership.is_none() || changes.is_none() || self.key.as_ref() != Some(&key);
        let mut output_changed = rebuild;
        let mut dirty = if rebuild {
            self.ordered.clear();
            self.labels.clear();
            self.by_id.retain(|id, _| self.order.label(*id).is_some());
            zone.iter().copied().collect::<Vec<_>>()
        } else {
            let mut dirty = changes.unwrap_or_default();
            dirty.extend(membership.unwrap_or_default());
            dirty
        };
        dirty.sort_unstable();
        dirty.dedup();
        for id in dirty {
            let old_label = self.labels.get(&id).copied();
            let new_label = self.order.label(id);
            let new = if new_label.is_some() {
                self.rendered += 1;
                render(id)
            } else {
                None
            };
            match new {
                Some(new) => {
                    let value = match self.by_id.get(&id) {
                        Some(old) if old.as_ref() == &new => old.clone(),
                        _ => Arc::new(new),
                    };
                    let label = new_label.expect("rendered zone member has an order label");
                    let unchanged = old_label == Some(label)
                        && self
                            .by_id
                            .get(&id)
                            .is_some_and(|old| Arc::ptr_eq(old, &value));
                    if !unchanged {
                        if let Some(old) = old_label {
                            self.ordered.remove(&old);
                        }
                        self.ordered.insert(label, value.clone());
                        self.labels.insert(id, label);
                        self.by_id.insert(id, value);
                        output_changed = true;
                    }
                }
                None => {
                    if let Some(label) = self.labels.remove(&id) {
                        self.ordered.remove(&label);
                        output_changed = true;
                    }
                    self.by_id.remove(&id);
                }
            }
        }
        if output_changed {
            let mut output: Vec<_> = self.ordered.values().cloned().collect();
            if reverse {
                output.reverse();
            }
            if self.output.len() != output.len()
                || !self
                    .output
                    .iter()
                    .zip(&output)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
            {
                self.output = Arc::new(output);
            }
        }
        self.cursor = Some(game.render_change_cursor());
        self.key = Some(key);
        self.output.clone()
    }
}

#[derive(Debug, Default)]
struct IncrementalBattlefieldGroups {
    objects_updated: usize,
    groups_rebuilt: usize,
    order: ironsmith::zone_sequence::ZoneOrder,
    cursor: Option<ironsmith::incremental::ChangeCursor>,
    revision: Option<((u64, u64), u32, PlayerId, Option<PlayerId>, u8, Option<u8>)>,
    protected: HashSet<ObjectId>,
    dependencies: HashMap<ObjectId, HashSet<ObjectId>>,
    dependents: HashMap<ObjectId, HashSet<ObjectId>>,
    visibility_cursor: Option<ironsmith::incremental::ChangeCursor>,
    visibility_candidates: HashSet<ObjectId>,
    visibility: HashMap<ObjectId, (PlayerId, u8)>,
    membership: HashMap<ObjectId, (PlayerId, BattlefieldGroupKey, u128)>,
    /// The view each member was grouped from.
    member_views: HashMap<ObjectId, Arc<PermanentObjectView>>,
    members: HashMap<(PlayerId, BattlefieldGroupKey), std::collections::BTreeMap<u128, ObjectId>>,
    snapshots: HashMap<(PlayerId, BattlefieldGroupKey), Arc<PermanentSnapshot>>,
    player_outputs: HashMap<PlayerId, (Arc<Vec<Arc<PermanentSnapshot>>>, usize)>,
    empty: Arc<Vec<Arc<PermanentSnapshot>>>,
}

impl IncrementalBattlefieldGroups {
    fn update(
        &mut self,
        game: &GameState,
        protected: &HashSet<ObjectId>,
        views: &SnapshotObjectViewCache,
    ) {
        let membership = self.order.synchronize(&game.battlefield);
        let changed = self
            .cursor
            .as_ref()
            .and_then(|cursor| game.render_changes_since(cursor));
        let revision = (
            game.derived_view_revision(),
            game.turn.turn_number,
            game.turn.active_player,
            game.turn.priority_player,
            game.turn.phase as u8,
            game.turn.step.map(|step| step as u8),
        );
        let rebuild = membership.is_none() || changed.is_none() || self.revision.is_none();
        // A new derived revision can change any permanent's view without a
        // render change; every permanent the journal does not name is
        // re-checked below rather than regrouped from scratch.
        let recheck = !rebuild && self.revision != Some(revision);
        let mut dirty = if rebuild {
            self.member_views.clear();
            self.membership.clear();
            self.members.clear();
            self.snapshots.clear();
            self.visibility_candidates.clear();
            self.visibility.clear();
            self.player_outputs.clear();
            self.dependencies.clear();
            self.dependents.clear();
            game.battlefield.iter().copied().collect::<Vec<_>>()
        } else {
            let mut dirty = changed.unwrap_or_default();
            dirty.extend(membership.unwrap_or_default());
            dirty.extend(self.protected.symmetric_difference(protected).copied());
            dirty
        };
        if recheck {
            // An unnamed permanent whose view renders exactly as the one it
            // was grouped from, under the same controller and sickness, keeps
            // its group: a group snapshot reads only its members' views and
            // their (journaled) objects.
            let named: HashSet<ObjectId> = dirty.iter().copied().collect();
            let mut regrouped = Vec::new();
            for id in game.battlefield.iter().copied().filter(|id| !named.contains(id)) {
                let Some(object) = game.object(id) else { continue };
                let unchanged = self.membership.get(&id).is_some_and(|(player, key, _)| {
                    let view = views.battlefield_view(game, object);
                    self.member_views
                        .get(&id)
                        .is_some_and(|held| Arc::ptr_eq(held, &view) || held.renders_as(&view))
                        && *player == game.current_controller(id).unwrap_or(object.owner)
                        && key.summoning_sick == game.is_summoning_sick(id)
                        && key.force_single_object
                            == stands_alone(game, protected, &view, id).then_some(id.0)
                });
                if !unchanged {
                    regrouped.push(id);
                }
            }
            dirty.extend(regrouped);
        }
        if !rebuild {
            let mut pending = dirty.clone();
            let mut seen: HashSet<_> = dirty.iter().copied().collect();
            while let Some(id) = pending.pop() {
                if let Some(dependents) = self.dependents.get(&id) {
                    for dependent in dependents.iter().copied() {
                        if seen.insert(dependent) {
                            dirty.push(dependent);
                            pending.push(dependent);
                        }
                    }
                }
            }
        } else {
            views
                .dependency_revisions
                .borrow_mut()
                .retain(|id, _| self.order.label(*id).is_some());
        }
        dirty.sort_unstable();
        dirty.dedup();
        let refresh_visibility = !dirty.is_empty()
            || self
                .visibility_cursor
                .as_ref()
                .and_then(|cursor| game.object_changes_since(cursor))
                .is_none_or(|changes| !changes.is_empty());
        self.visibility_cursor = Some(game.object_change_cursor());
        self.objects_updated += dirty.len();
        game.prewarm_calculated_characteristics(&dirty);
        let mut affected = HashSet::new();
        for id in dirty {
            views.invalidate_dependency(id);
            if let Some(previous) = self.dependencies.remove(&id) {
                for dependency in previous {
                    if let Some(dependents) = self.dependents.get_mut(&dependency) {
                        dependents.remove(&id);
                        if dependents.is_empty() {
                            self.dependents.remove(&dependency);
                        }
                    }
                }
            }
            self.visibility_candidates.remove(&id);
            self.visibility.remove(&id);
            self.member_views.remove(&id);
            if let Some((player, key, label)) = self.membership.remove(&id) {
                let group = (player, key);
                if let Some(members) = self.members.get_mut(&group) {
                    members.remove(&label);
                }
                affected.insert(group);
            }
            let Some(label) = self.order.label(id) else {
                continue;
            };
            let Some(object) = game.object(id) else {
                continue;
            };
            let player = game.current_controller(id).unwrap_or(object.owner);
            let dependencies: HashSet<_> = object
                .attachments
                .iter()
                .copied()
                .chain(object.attached_to.and_then(|target| target.object_id()))
                // A held card leaving exile or turning over changes this view.
                .chain(game.held_exiled_cards(id))
                .collect();
            for dependency in dependencies.iter().copied() {
                self.dependents.entry(dependency).or_default().insert(id);
            }
            if !dependencies.is_empty() {
                self.dependencies.insert(id, dependencies);
            }

            let view = views.battlefield_view(game, object);
            if view.reveals_hidden_cards() {
                self.visibility_candidates.insert(id);
            }

            let key = BattlefieldGroupKey {
                chosen_values: view.chosen_values.clone(),
                lane: view.lane,
                name: view.name.clone(),
                tapped: view.tapped,
                phased_out: view.phased_out,
                damage: view.damage,
                summoning_sick: game.is_summoning_sick(id),
                has_active_aura: view.has_active_aura,
                characteristic_signature: view.characteristic_signature.clone(),
                counter_signature: view.counter_signature.clone(),
                token: view.token,
                force_single_object: stands_alone(game, protected, &view, id).then_some(id.0),
            };
            self.membership.insert(id, (player, key.clone(), label));
            self.member_views.insert(id, view.clone());
            let group = (player, key);
            self.members
                .entry(group.clone())
                .or_default()
                .insert(label, id);
            affected.insert(group);
        }
        if refresh_visibility {
            for id in self.visibility_candidates.iter().copied() {
                let flags = [
                    StaticAbilityId::LookAtTopCardOfLibrary,
                    StaticAbilityId::AllPlayersLookAtYourTopLibraryCard,
                    StaticAbilityId::AllPlayersLookAtTopCardsOfLibraries,
                    StaticAbilityId::OpponentsPlayWithHandsRevealed,
                    StaticAbilityId::ControllerPlaysWithHandRevealed,
                    StaticAbilityId::PlayersPlayWithHandsRevealed,
                ]
                .into_iter()
                .enumerate()
                .fold(0u8, |flags, (bit, ability)| {
                    flags | (u8::from(game.object_has_static_ability_id(id, ability)) << bit)
                });
                if let Some(object) = game.object(id) {
                    self.visibility.insert(
                        id,
                        (game.current_controller(id).unwrap_or(object.owner), flags),
                    );
                }
            }
        }
        let dirty_players: HashSet<_> = affected.iter().map(|(player, _)| *player).collect();
        for group in affected {
            if self
                .members
                .get(&group)
                .is_none_or(|members| members.is_empty())
            {
                self.members.remove(&group);
                self.snapshots.remove(&group);
                continue;
            }
            // Every member was grouped from the view recorded for it.
            let member_views: Vec<_> = self.members[&group]
                .values()
                .map(|id| self.member_views[id].clone())
                .collect();
            let snapshot = permanent_group_snapshot(game, &group.1, member_views);
            self.groups_rebuilt += 1;
            #[cfg(debug_assertions)]
            {
                let (snapshots, _) = grouped_battlefield_for_ids(
                    game, self.members[&group].values().copied(), protected, views,
                );
                debug_assert_eq!(snapshots.len(), 1);
                debug_assert_eq!(
                    format!("{:?}", snapshots[0]), format!("{snapshot:?}"),
                    "a group snapshot from recorded views must match one from fresh views"
                );
            }
            self.snapshots.insert(group, Arc::new(snapshot));
        }
        for player in dirty_players {
            let output = self.collect_for_player(player);
            self.player_outputs.insert(player, output);
        }
        self.player_outputs
            .retain(|player, _| game.players.iter().any(|current| current.id == *player));
        self.cursor = Some(game.render_change_cursor());
        self.revision = Some(revision);
        self.protected.clone_from(protected);
    }

    fn visibility_for_player(
        &self,
        game: &GameState,
        perspective: PlayerId,
        player: PlayerId,
    ) -> (bool, bool) {
        let own = perspective == player || game.controlling_player_for(player) == perspective;
        let top = (own && game.effect_store.grant_registry.grants_private_library_top_view(game, player))
            || (!own && game.effect_store.grant_registry.grants_private_library_top_view_of(game, perspective, player))
            || self.visibility.values().any(|(controller, flags)| {
            flags & 4 != 0 || (*controller == player && (flags & 2 != 0 || (own && flags & 1 != 0)))
        });
        let hand = self
            .visibility
            .values()
            .any(|(controller, flags)| flags & 32 != 0
                || (*controller == player && flags & 16 != 0)
                || (game.are_opponents(*controller, player) && flags & 8 != 0));
        (top, hand)
    }

    fn for_player(&self, player: PlayerId) -> (Arc<Vec<Arc<PermanentSnapshot>>>, usize) {
        self.player_outputs
            .get(&player)
            .cloned()
            .unwrap_or_else(|| (self.empty.clone(), 0))
    }

    fn collect_for_player(&self, player: PlayerId) -> (Arc<Vec<Arc<PermanentSnapshot>>>, usize) {
        let mut groups: Vec<_> = self
            .snapshots
            .iter()
            .filter(|((owner, _), _)| *owner == player)
            .collect();
        groups.sort_unstable_by(|(left, _), (right, _)| {
            let a = &left.1;
            let b = &right.1;
            a.lane
                .cmp(&b.lane)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.tapped.cmp(&b.tapped))
                .then_with(|| a.token.cmp(&b.token))
                .then_with(|| {
                    self.members[*left]
                        .first_key_value()
                        .map(|(_, id)| *id)
                        .cmp(&self.members[*right].first_key_value().map(|(_, id)| *id))
                })
        });
        let total = groups.iter().map(|(_, snapshot)| snapshot.count).sum();
        (
            Arc::new(
                groups
                    .into_iter()
                    .map(|(_, snapshot)| snapshot.clone())
                    .collect(),
            ),
            total,
        )
    }
}

impl SnapshotObjectViewCache {
    fn invalidate_dependency(&self, id: ObjectId) {
        let next = self
            .dependency_clock
            .get()
            .checked_add(1)
            .expect("snapshot dependency generation exhausted");
        self.dependency_clock.set(next);
        self.dependency_revisions.borrow_mut().insert(id, next);
    }

    fn persistent_look_cards(
        &self,
        game: &GameState,
        owner: PlayerId,
        perspective: PlayerId,
        library_top: bool,
        hand_revealed: bool,
    ) -> Arc<Vec<Arc<ViewedCardSnapshot>>> {
        let Some(player) = game.players.iter().find(|player| player.id == owner) else {
            return Arc::new(Vec::new());
        };
        let top = library_top
            .then(|| {
                player
                    .library
                    .last()
                    .and_then(|id| game.object(*id))
                    .map(viewed_card_snapshot)
            })
            .flatten();
        let mut looks = self.looks.borrow_mut();
        let exile = looks.entry((owner, Zone::Exile)).or_default().update(
            game,
            &game.exile,
            ZoneRenderKey::new(game, perspective, None, 0),
            false,
            |id| {
                let object = game.object(id)?;
                (object.owner == owner
                    && game.is_face_down(id)
                    && game.can_player_look_at_face_down_exiled_card(id, perspective))
                .then(|| viewed_card_snapshot(object))
            },
        );
        let key = ZoneRenderKey::new(game, perspective, None, u8::from(hand_revealed)).for_hand(game, owner);
        let revealed = key.revealed_hand_cards.clone();
        let hand = looks.entry((owner, Zone::Hand)).or_default().update(
            game,
            &player.hand,
            key,
            false,
            |id| {
                if !hand_revealed && revealed.binary_search(&id).is_err() {
                    return None;
                }
                game.object(id).map(viewed_card_snapshot)
            },
        );
        let mut combined = self.combined_looks.borrow_mut();
        let cached = combined.entry(owner).or_default();
        if cached.top != top
            || !Arc::ptr_eq(&cached.hand, &hand)
            || !Arc::ptr_eq(&cached.exile, &exile)
        {
            cached.output = Arc::new(
                top.iter()
                    .cloned()
                    .map(Arc::new)
                    .chain(exile.iter().cloned())
                    .chain(hand.iter().cloned())
                    .collect(),
            );
            cached.top = top;
            cached.hand = hand;
            cached.exile = exile;
        }
        cached.output.clone()
    }

    // Called separately after publishing the printed hand snapshot. Reuse only
    // cards already admitted by that snapshot's visibility boundary.
    pub(super) fn preview_visible_hand_mana_costs(
        &self,
        game: &GameState,
        perspective: PlayerId,
    ) -> Vec<HandManaCostSnapshot> {
        let hands = self
            .hands
            .borrow()
            .iter()
            .filter(|(_, hand)| {
                hand.key
                    .as_ref()
                    .is_some_and(|key| key.perspective == perspective)
            })
            .map(|(owner, hand)| (*owner, hand.output.clone()))
            .collect::<Vec<_>>();
        hands
            .into_iter()
            .flat_map(|(owner, cards)| {
                self.hand_mana_costs(game, owner, perspective, &cards)
                    .as_ref()
                    .clone()
            })
            .collect()
    }

    fn hand_mana_costs(
        &self,
        game: &GameState,
        owner: PlayerId,
        perspective: PlayerId,
        visible: &Arc<Vec<Arc<HandCardSnapshot>>>,
    ) -> Arc<Vec<HandManaCostSnapshot>> {
        let key = ZoneRenderKey::new(game, perspective, None, 0);
        let mut cache = self.hand_prices.borrow_mut();
        if let Some(cached) = cache.get(&owner)
            && cached.key == key
            && Arc::ptr_eq(&cached.visible, visible)
        {
            return cached.prices.clone();
        }
        let values = hand_mana_cost_previews(game, owner, visible);
        let prices = cache
            .get(&owner)
            .filter(|cached| *cached.prices == values)
            .map(|cached| cached.prices.clone())
            .unwrap_or_else(|| Arc::new(values));
        cache.insert(
            owner,
            HandManaCostCache {
                key,
                visible: visible.clone(),
                prices: prices.clone(),
            },
        );
        prices
    }

    fn hand_cards(
        &self,
        game: &GameState,
        owner: PlayerId,
        perspective: PlayerId,
        viewed: Option<&ActiveViewedCards>,
        visibility: u8,
    ) -> Arc<Vec<Arc<HandCardSnapshot>>> {
        let Some(player) = game.players.iter().find(|player| player.id == owner) else {
            return Arc::new(Vec::new());
        };
        let key = ZoneRenderKey::new(game, perspective, viewed, visibility).for_hand(game, owner);
        let revealed = key.revealed_hand_cards.clone();
        self.hands.borrow_mut().entry(owner).or_default().update(
            game,
            &player.hand,
            key,
            true,
            |id| {
                if visibility != 2
                    && revealed.binary_search(&id).is_err()
                    && !(visibility == 1
                        && viewed.is_some_and(|view| view.contains_object(game, id)))
                {
                    return None;
                }
                let object = game.object(id)?;
                Some(HandCardSnapshot {
                    id: object.id.0,
                    stable_id: object.stable_id.0.0,
                    name: object.name.to_string(),
                    mana_cost: object.mana_cost.as_ref().map(|cost| cost.to_oracle()),
                    color_identity: color_identity_codes(game, object),
                    oracle_text: object.compiled_card_text.to_string(),
                    power_toughness: match (object.power(), object.toughness()) {
                        (Some(power), Some(toughness)) => Some(format!("{power}/{toughness}")),
                        _ => None,
                    },
                    loyalty: object.loyalty(),
                    defense: object.defense(),
                    card_types: object
                        .card_types
                        .iter()
                        .map(|kind| kind.name().to_string())
                        .collect(),
                })
            },
        )
    }

    fn zone_cards(
        &self,
        game: &GameState,
        owner: PlayerId,
        perspective: PlayerId,
        zone: Zone,
        viewed: Option<&ActiveViewedCards>,
        grants: &std::cell::OnceCell<Vec<ironsmith::grant_registry::Grant>>,
        potential_grants: bool,
    ) -> Arc<Vec<Arc<ZoneCardSnapshot>>> {
        let Some(player) = game.players.iter().find(|player| player.id == owner) else {
            return Arc::new(Vec::new());
        };
        let (ids, filter_owner) = match zone {
            Zone::Graveyard => (&player.graveyard, false),
            Zone::Exile => (&game.exile, true),
            Zone::Command => (&game.command_zone, true),
            Zone::Ante => (&game.ante, true),
            Zone::OutsideGame => (&player.sideboard, false),
            _ => unreachable!("zone card projection has a public-zone or sideboard input"),
        };
        let visible = zone != Zone::OutsideGame || owner == perspective;
        let mut key = ZoneRenderKey::new(game, perspective, viewed, u8::from(visible));
        if potential_grants {
            key.grant_inputs = Some(game.object_change_cursor());
        } else {
            key.revision = None;
            if !matches!(zone, Zone::Exile | Zone::Command) {
                key.auxiliary = None;
                key.turn = None;
            }
        }
        self.zones
            .borrow_mut()
            .entry((owner, zone))
            .or_default()
            .update(game, ids, key, zone != Zone::Ante, |id| {
                if !visible {
                    return None;
                }
                let object = game.object(id)?;
                if filter_owner && object.owner != owner {
                    return None;
                }
                Some(build_zone_card_snapshot_with_grants(
                    game,
                    perspective,
                    viewed,
                    object,
                    zone,
                    Some(grants),
                ))
            })
    }

    fn battlefield_view(
        &self,
        game: &GameState,
        obj: &ironsmith::object::Object,
    ) -> Arc<PermanentObjectView> {
        let current = game.calculated_characteristics_arc(obj.id);
        // The engine keeps the battlefield-entry flag for every permanent so
        // it can be cleared consistently on turn changes.  The UI indicator,
        // however, represents summoning sickness: only creatures can have it
        // and be unable to attack.  A newly-entered Aura or land must not get
        // the creature-only badge.
        let is_creature = current
            .as_ref()
            .map(|chars| chars.card_types.contains(&CardType::Creature))
            .unwrap_or_else(|| obj.card_types.contains(&CardType::Creature));
        let summoning_sick = is_creature
            && game.is_summoning_sick(obj.id)
            && !game.current_has_static_ability_id(obj.id, StaticAbilityId::Haste)
            && !game.current_has_static_ability_id(
                obj.id,
                StaticAbilityId::CanAttackAsThoughHaste,
            );
        let tapped = game.is_tapped(obj.id);
        let damage = game.damage_on(obj.id);
        let counter_signature = counter_signature_for_group(obj);
        let key = PermanentObjectViewCacheKey {
            chosen_values: public_chosen_values(game, obj.id),
            dependency_revision: self
                .dependency_revisions
                .borrow()
                .get(&obj.id)
                .copied()
                .unwrap_or(0),
            object_id: obj.id,
            object_revision: obj.last_modified,
            continuous_revision: game.effect_store.continuous_effects.revision(),
            turn_number: game.turn.turn_number,
            active_player: game.turn.active_player,
            priority_player: game.turn.priority_player,
            phase: game.turn.phase as u8,
            step: game.turn.step.map(|step| step as u8),
            tapped,
            damage,
            summoning_sick,
            has_active_aura: has_active_aura(game, obj),
            flipped: game.is_flipped(obj.id),
            face_down: game.is_face_down(obj.id),
            manifested: game.is_manifested(obj.id),
            phased_out: game.is_phased_out(obj.id),
            counter_signature,
        };

        if let Some(view) = self.battlefield.borrow_mut().get(&key).cloned()
            && match (&view.characteristics, &current) {
                (Some(before), Some(after)) => Arc::ptr_eq(before, after),
                (None, None) => true,
                _ => false,
            }
        {
            return view;
        }
        let current_card_types = current
            .as_ref()
            .map(|chars| chars.card_types.as_slice())
            .unwrap_or(&obj.card_types);
        let aura_active = has_active_aura(game, obj);
        let name = current
            .as_ref()
            .map(|chars| chars.name.to_owned_string())
            .unwrap_or_else(|| obj.name.to_string());
        let name = permanent_display_name(game, obj.id, name);
        let (power, toughness) = snapshot_power_toughness(obj, current.as_deref());
        let power_toughness = format_power_toughness(power, toughness);
        let power_toughness_without_counters =
            format_power_toughness_without_pt_counters(obj, power, toughness);
        let pt_modified_by_effect = power_toughness_without_counters.is_some()
            && power_toughness_without_counters
                != format_power_toughness_without_pt_counters(obj, obj.power(), obj.toughness());
        let oracle_text = current
            .as_ref()
            .map(|chars| chars.compiled_card_text.to_string())
            .unwrap_or_else(|| obj.compiled_card_text.to_string());
        let abilities =
            current_ability_surface_texts_for_battlefield(game, obj, current.as_deref());
        let oracle_text = if abilities.is_empty() {
            oracle_text
        } else {
            abilities.join("\n")
        };
        let counter_signature = key.counter_signature.clone();
        let intrinsic_mana = intrinsic_mana_colors(
            current_card_types,
            current
                .as_ref()
                .map(|chars| chars.subtypes.as_slice())
                .unwrap_or(&obj.subtypes),
        );
        let card_types = current_card_types.iter().map(|card_type| card_type.name()).collect();
        let colors = color_names(
            current
                .as_ref()
                .map(|chars| chars.colors)
                .unwrap_or_else(|| obj.colors()),
        );
        let view = Arc::new(PermanentObjectView {
            chosen_values: key.chosen_values.clone(),
            characteristics: current.clone(),
            id: obj.id.0,
            stable_id: obj.stable_id.0.0,
            name,
            token: matches!(obj.kind, ironsmith::object::ObjectKind::Token),
            tapped,
            damage,
            lane: battlefield_lane_for_card_types(current_card_types),
            face_down: key.face_down,
            phased_out: key.phased_out,
            characteristic_signature: object_characteristic_signature(game, obj, true),
            counter_signature,
            mana_cost: obj.mana_cost.as_ref().map(|mc| mc.to_oracle()),
            oracle_text,
            abilities,
            power_toughness,
            summoning_sick,
            has_active_aura: aura_active,
            power_toughness_without_counters,
            pt_modified_by_effect,
            counters: counter_snapshots_for_object(obj),
            intrinsic_mana,
            color_identity: if key.face_down { Vec::new() } else { color_identity_codes(game, obj) },
            card_types,
            colors,
        });

        let mut cache = self.battlefield.borrow_mut();
        cache.insert(key, view.clone());
        view
    }
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SnapshotEncodedSubtreeKind {
    Permanent,
    HandCard,
    ZoneCard,
    ViewedCard,
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SnapshotEncodedSubtreeKey {
    kind: SnapshotEncodedSubtreeKind,
    id: u64,
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone)]
struct SnapshotEncodedSubtreeValue {
    content: EncodedSubtreeContent,
    value: JsValue,
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone)]
enum EncodedSubtreeContent {
    Permanent(Arc<PermanentSnapshot>),
    Hand(Arc<HandCardSnapshot>),
    Zone(Arc<ZoneCardSnapshot>),
    Viewed(Arc<ViewedCardSnapshot>),
}
#[cfg(target_arch = "wasm32")]
trait CachedSubtree {
    fn object_id(&self) -> u64;
    fn matches(&self, previous: &EncodedSubtreeContent) -> bool;
    fn to_cached(&self) -> EncodedSubtreeContent;
}
#[cfg(target_arch = "wasm32")]
macro_rules! cached_subtree {
    ($kind:ty, $variant:ident) => {
        impl CachedSubtree for Arc<$kind> {
            fn object_id(&self) -> u64 { self.id }
            fn matches(&self, previous: &EncodedSubtreeContent) -> bool {
                matches!(previous, EncodedSubtreeContent::$variant(value) if Arc::ptr_eq(value, self))
            }
            fn to_cached(&self) -> EncodedSubtreeContent { EncodedSubtreeContent::$variant(self.clone()) }
        }
    };
}
#[cfg(target_arch = "wasm32")]
cached_subtree!(PermanentSnapshot, Permanent);
#[cfg(target_arch = "wasm32")]
cached_subtree!(ViewedCardSnapshot, Viewed);
#[cfg(target_arch = "wasm32")]
cached_subtree!(HandCardSnapshot, Hand);
#[cfg(target_arch = "wasm32")]
cached_subtree!(ZoneCardSnapshot, Zone);

#[cfg(target_arch = "wasm32")]
const SNAPSHOT_JS_ENCODING_CACHE_LIMIT: usize = 16_384;

#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone)]
// Owning references prevent pointer-address reuse while array keys are cached.
#[allow(dead_code)]
enum EncodedArrayIdentity {
    Permanents(Arc<Vec<Arc<PermanentSnapshot>>>),
    Hand(Arc<Vec<Arc<HandCardSnapshot>>>),
    Zone(Arc<Vec<Arc<ZoneCardSnapshot>>>),
    Viewed(Arc<Vec<Arc<ViewedCardSnapshot>>>),
}

#[derive(Debug, Default)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(super) struct SnapshotJsEncodingCache {
    #[cfg(target_arch = "wasm32")]
    subtrees: RefCell<
        BoundedCache<
            SnapshotEncodedSubtreeKey,
            SnapshotEncodedSubtreeValue,
            SNAPSHOT_JS_ENCODING_CACHE_LIMIT,
        >,
    >,
    #[cfg(target_arch = "wasm32")]
    arrays: RefCell<BoundedCache<(u8, usize), (EncodedArrayIdentity, JsValue), 512>>,
}

#[cfg(target_arch = "wasm32")]
impl SnapshotJsEncodingCache {
    pub(super) fn encode_snapshot(&self, snapshot: &GameSnapshot) -> Result<JsValue, JsValue> {
        let object = js_sys::Object::new();
        self.set_serde(&object, "snapshot_id", &snapshot.snapshot_id)?;
        if let Some(seat) = snapshot.duel_ai_seat {
            self.set_serde(&object, "duel_ai_seat", &seat)?;
        }
        self.set_serde(&object, "perspective", &snapshot.perspective)?;
        self.set_serde(&object, "turn_number", &snapshot.turn_number)?;
        self.set_serde(&object, "active_player_turn", &snapshot.active_player_turn)?;
        self.set_serde(&object, "storm_count", &snapshot.storm_count)?;
        self.set_serde(&object, "active_player", &snapshot.active_player)?;
        self.set_serde(&object, "active_players", &snapshot.active_players)?;
        self.set_serde(&object, "priority_player", &snapshot.priority_player)?;
        self.set_serde(
            &object,
            "priority_team_players",
            &snapshot.priority_team_players,
        )?;
        self.set_serde(&object, "phase", &snapshot.phase)?;
        self.set_serde(&object, "step", &snapshot.step)?;
        self.set_serde(&object, "combat_damage_step", &snapshot.combat_damage_step)?;
        self.set_serde(&object, "priority_policies", &snapshot.priority_policies)?;
        self.set_serde(&object, "pass_intents", &snapshot.pass_intents)?;
        self.set_serde(&object, "sticker_sheets", &snapshot.sticker_sheets)?;
        // The recorded steps are arbitrary JSON; encode maps as plain objects.
        let loop_shortcut = snapshot
            .loop_shortcut
            .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| JsValue::from_str(&format!("snapshot field loop_shortcut encode failed: {error}")))?;
        self.set_value(&object, "loop_shortcut", &loop_shortcut)?;
        let loop_offer = snapshot
            .loop_offer
            .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
            .map_err(|error| JsValue::from_str(&format!("snapshot field loop_offer encode failed: {error}")))?;
        self.set_value(&object, "loop_offer", &loop_offer)?;
        self.set_serde(&object, "loop_serial", &snapshot.loop_serial)?;
        self.set_serde(&object, "stack_size", &snapshot.stack_size)?;
        self.set_serde(&object, "stack_preview", &snapshot.stack_preview)?;
        self.set_serde(&object, "stack_objects", &snapshot.stack_objects)?;
        self.set_serde(
            &object,
            "resolving_stack_object",
            &snapshot.resolving_stack_object,
        )?;
        self.set_serde(&object, "battlefield_size", &snapshot.battlefield_size)?;
        self.set_serde(&object, "exile_size", &snapshot.exile_size)?;
        self.set_serde(&object, "planechase", &snapshot.planechase)?;
        self.set_serde(&object, "vanguard", &snapshot.vanguard)?;
        self.set_serde(&object, "archenemy", &snapshot.archenemy)?;
        self.set_serde(&object, "conspiracy", &snapshot.conspiracy)?;
        self.set_serde(&object, "grand_melee", &snapshot.grand_melee)?;
        self.set_serde(&object, "combat", &snapshot.combat)?;
        self.set_value(
            &object,
            "players",
            self.encode_players(&snapshot.players)?.as_ref(),
        )?;
        self.set_serde(
            &object,
            "battlefield_transitions",
            &snapshot.battlefield_transitions,
        )?;
        self.set_serde(&object, "zone_transitions", &snapshot.zone_transitions)?;
        self.set_serde(&object, "effect_events", &snapshot.effect_events)?;
        self.set_serde(&object, "public_card_reveals", &snapshot.public_card_reveals)?;
        self.set_serde(
            &object,
            "crypto_requirements",
            &snapshot.crypto_requirements,
        )?;
        self.set_serde(&object, "viewed_cards", &snapshot.viewed_cards)?;
        self.set_serde(&object, "decision", &snapshot.decision)?;
        // The owner client answers batched-consult prompts from this hint.
        self.set_serde(&object, "verified_consult", &snapshot.verified_consult)?;
        // Flattened payment-editor fields serialize through Serde's map path.
        // Keep the public snapshot field a plain object like all other UI views.
        let payment = snapshot
            .mana_payment
            .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
            .map_err(|error| {
                JsValue::from_str(&format!("snapshot field mana_payment encode failed: {error}"))
            })?;
        self.set_value(&object, "mana_payment", &payment)?;
        self.set_serde(&object, "game_over", &snapshot.game_over)?;
        self.set_serde(&object, "cancelable", &snapshot.cancelable)?;
        self.set_serde(
            &object,
            "undo_land_stable_id",
            &snapshot.undo_land_stable_id,
        )?;
        Ok(object.into())
    }

    fn encode_players(&self, players: &[PlayerSnapshot]) -> Result<JsValue, JsValue> {
        let array = js_sys::Array::new();
        for player in players {
            array.push(&self.encode_player(player)?);
        }
        Ok(array.into())
    }

    fn encode_player(&self, player: &PlayerSnapshot) -> Result<JsValue, JsValue> {
        let object = js_sys::Object::new();
        self.set_serde(&object, "id", &player.id)?;
        self.set_serde(&object, "name", &player.name)?;
        self.set_serde(&object, "life", &player.life)?;
        self.set_serde(&object, "poison_counters", &player.poison_counters)?;
        self.set_serde(&object, "counters", &player.counters)?;
        self.set_serde(&object, "mana_pool", &player.mana_pool)?;
        self.set_serde(&object, "can_view_hand", &player.can_view_hand)?;
        self.set_serde(
            &object,
            "can_view_library_top",
            &player.can_view_library_top,
        )?;
        self.set_serde(&object, "hand_size", &player.hand_size)?;
        self.set_serde(&object, "library_size", &player.library_size)?;
        self.set_serde(&object, "graveyard_size", &player.graveyard_size)?;
        self.set_serde(&object, "command_size", &player.command_size)?;
        self.set_serde(&object, "ante_size", &player.ante_size)?;
        self.set_value(
            &object,
            "hand_cards",
            self.encode_hand_cards(&player.hand_cards)?.as_ref(),
        )?;
        self.set_value(
            &object,
            "graveyard_cards",
            self.encode_zone_cards(&player.graveyard_cards)?.as_ref(),
        )?;
        self.set_value(
            &object,
            "exile_cards",
            self.encode_zone_cards(&player.exile_cards)?.as_ref(),
        )?;
        self.set_value(
            &object,
            "command_cards",
            self.encode_zone_cards(&player.command_cards)?.as_ref(),
        )?;
        self.set_value(
            &object,
            "ante_cards",
            self.encode_zone_cards(&player.ante_cards)?.as_ref(),
        )?;
        self.set_value(
            &object,
            "sideboard_cards",
            self.encode_zone_cards(&player.sideboard_cards)?.as_ref(),
        )?;
        self.set_value(
            &object,
            "library_cards",
            self.encode_zone_cards(&player.library_cards)?.as_ref(),
        )?;
        self.set_serde(&object, "library_memory", &player.library_memory)?;
        self.set_serde(&object, "library_top", &player.library_top)?;
        self.set_value(
            &object,
            "persistent_look_cards",
            self.encode_viewed_cards(&player.persistent_look_cards)?
                .as_ref(),
        )?;
        self.set_serde(&object, "graveyard_top", &player.graveyard_top)?;
        self.set_value(
            &object,
            "battlefield",
            self.encode_permanents(&player.battlefield)?.as_ref(),
        )?;
        self.set_serde(&object, "battlefield_total", &player.battlefield_total)?;
        Ok(object.into())
    }

    fn encode_array(
        &self,
        key: (u8, usize),
        identity: EncodedArrayIdentity,
        build: impl FnOnce() -> Result<JsValue, JsValue>,
    ) -> Result<JsValue, JsValue> {
        if let Some((_, value)) = self.arrays.borrow_mut().get(&key) {
            return Ok(value.clone());
        }
        let value = build()?;
        freeze_snapshot_subtree(&value);
        self.arrays
            .borrow_mut()
            .insert(key, (identity, value.clone()));
        Ok(value)
    }

    fn encode_permanents(
        &self,
        cards: &Arc<Vec<Arc<PermanentSnapshot>>>,
    ) -> Result<JsValue, JsValue> {
        self.encode_array(
            (0, Arc::as_ptr(cards) as usize),
            EncodedArrayIdentity::Permanents(cards.clone()),
            || {
                let array = js_sys::Array::new();
                for card in cards.iter() {
                    array.push(
                        &self.encode_cached_subtree(SnapshotEncodedSubtreeKind::Permanent, card)?,
                    );
                }
                Ok(array.into())
            },
        )
    }
    fn encode_hand_cards(
        &self,
        cards: &Arc<Vec<Arc<HandCardSnapshot>>>,
    ) -> Result<JsValue, JsValue> {
        self.encode_array(
            (1, Arc::as_ptr(cards) as usize),
            EncodedArrayIdentity::Hand(cards.clone()),
            || {
                let array = js_sys::Array::new();
                for card in cards.iter() {
                    array.push(
                        &self.encode_cached_subtree(SnapshotEncodedSubtreeKind::HandCard, card)?,
                    );
                }
                Ok(array.into())
            },
        )
    }
    fn encode_zone_cards(
        &self,
        cards: &Arc<Vec<Arc<ZoneCardSnapshot>>>,
    ) -> Result<JsValue, JsValue> {
        self.encode_array(
            (2, Arc::as_ptr(cards) as usize),
            EncodedArrayIdentity::Zone(cards.clone()),
            || {
                let array = js_sys::Array::new();
                for card in cards.iter() {
                    array.push(
                        &self.encode_cached_subtree(SnapshotEncodedSubtreeKind::ZoneCard, card)?,
                    );
                }
                Ok(array.into())
            },
        )
    }
    fn encode_viewed_cards(
        &self,
        cards: &Arc<Vec<Arc<ViewedCardSnapshot>>>,
    ) -> Result<JsValue, JsValue> {
        self.encode_array(
            (3, Arc::as_ptr(cards) as usize),
            EncodedArrayIdentity::Viewed(cards.clone()),
            || {
                let array = js_sys::Array::new();
                for card in cards.iter() {
                    array.push(
                        &self
                            .encode_cached_subtree(SnapshotEncodedSubtreeKind::ViewedCard, card)?,
                    );
                }
                Ok(array.into())
            },
        )
    }

    fn encode_cached_subtree<T>(
        &self,
        kind: SnapshotEncodedSubtreeKind,
        value: &T,
    ) -> Result<JsValue, JsValue>
    where
        T: Serialize + CachedSubtree,
    {
        let key = SnapshotEncodedSubtreeKey {
            kind,
            id: value.object_id(),
        };
        if let Some(cached) = self.subtrees.borrow_mut().get(&key)
            && value.matches(&cached.content)
        {
            return Ok(cached.value.clone());
        }

        let encoded = serde_wasm_bindgen::to_value(value).map_err(|error| {
            JsValue::from_str(&format!("snapshot subtree encode failed: {error}"))
        })?;
        freeze_snapshot_subtree(&encoded);
        let mut subtrees = self.subtrees.borrow_mut();
        subtrees.insert(
            key,
            SnapshotEncodedSubtreeValue {
                content: value.to_cached(),
                value: encoded.clone(),
            },
        );
        Ok(encoded)
    }

    fn set_serde<T>(&self, object: &js_sys::Object, key: &str, value: &T) -> Result<(), JsValue>
    where
        T: Serialize,
    {
        let value = serde_wasm_bindgen::to_value(value).map_err(|error| {
            JsValue::from_str(&format!("snapshot field {key} encode failed: {error}"))
        })?;
        self.set_value(object, key, &value)
    }

    fn set_value(
        &self,
        object: &js_sys::Object,
        key: &str,
        value: &JsValue,
    ) -> Result<(), JsValue> {
        js_sys::Reflect::set(object, &JsValue::from_str(key), value).map(|_| ())
    }
}

#[cfg(target_arch = "wasm32")]
fn freeze_snapshot_subtree(value: &JsValue) {
    #[cfg(debug_assertions)]
    if value.is_object() {
        let object = js_sys::Object::from(value.clone());
        js_sys::Object::freeze(&object);
    }

    #[cfg(not(debug_assertions))]
    let _ = value;
}

fn battlefield_lane_for_card_types(card_types: &[CardType]) -> BattlefieldLane {
    // Presentation only: land Sagas belong with the other resource permanents.
    if card_types.contains(&CardType::Land)
        && card_types.contains(&CardType::Enchantment)
        && !card_types.contains(&CardType::Creature)
    {
        return BattlefieldLane::Lands;
    }
    if card_types.contains(&CardType::Enchantment) {
        return BattlefieldLane::Enchantments;
    }
    if card_types.contains(&CardType::Creature) {
        return BattlefieldLane::Creatures;
    }
    if card_types.contains(&CardType::Artifact) {
        return BattlefieldLane::Artifacts;
    }
    if card_types.contains(&CardType::Land) {
        return BattlefieldLane::Lands;
    }
    if card_types.contains(&CardType::Planeswalker) {
        return BattlefieldLane::Planeswalkers;
    }
    if card_types.contains(&CardType::Battle) {
        return BattlefieldLane::Battles;
    }
    BattlefieldLane::Other
}

fn counter_signature_for_group(obj: &ironsmith::object::Object) -> String {
    let mut parts: Vec<(String, u32)> = obj
        .counters
        .iter()
        .map(|(counter_type, amount)| (counter_type.description().into_owned(), *amount))
        .collect();
    parts.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    if parts.is_empty() {
        return "-".to_string();
    }
    parts
        .into_iter()
        .map(|(kind, amount)| format!("{kind}:{amount}"))
        .collect::<Vec<_>>()
        .join("|")
}

// A calculated absence is meaningful: a creature returned as an Aura has
// no power or toughness (CR 208.3), even though its printed face still does.
fn snapshot_power_toughness(
    obj: &ironsmith::object::Object,
    current: Option<&ironsmith::continuous::CalculatedCharacteristics>,
) -> (Option<i32>, Option<i32>) {
    match current {
        Some(chars) => (chars.power, chars.toughness),
        None => (obj.power(), obj.toughness()),
    }
}

fn format_power_toughness(power: Option<i32>, toughness: Option<i32>) -> Option<String> {
    match (power, toughness) {
        (Some(power), Some(toughness)) => Some(format!("{power}/{toughness}")),
        _ => None,
    }
}

/// Keep the current calculated P/T for rules and inspection, while exposing a
/// display value with numeric P/T counter deltas removed for the battlefield
/// footer. Continuous effects and other non-counter changes remain included.
fn format_power_toughness_without_pt_counters(
    obj: &ironsmith::object::Object,
    power: Option<i32>,
    toughness: Option<i32>,
) -> Option<String> {
    let (power_delta, toughness_delta) = obj.pt_counter_deltas();
    format_power_toughness(
        power.and_then(|value| i32::try_from(i128::from(value) - power_delta).ok()),
        toughness.and_then(|value| i32::try_from(i128::from(value) - toughness_delta).ok()),
    )
}

fn sorted_name_signature<T, F>(items: &[T], mut name: F) -> String
where
    F: FnMut(&T) -> String,
{
    let mut parts = items.iter().map(&mut name).collect::<Vec<_>>();
    parts.sort_unstable();
    parts.join(",")
}

fn color_signature(colors: ironsmith::color::ColorSet) -> String {
    let mut parts = Vec::new();
    for color in ironsmith::color::Color::ALL {
        if colors.contains(color) {
            parts.push(color.name());
        }
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(",")
    }
}

fn ability_signature(abilities: &[ironsmith::ability::Ability]) -> String {
    let mut parts = abilities
        .iter()
        .map(|ability| format!("{:?}", ability.kind))
        .collect::<Vec<_>>();
    parts.sort_unstable();
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join("|")
    }
}

fn static_ability_signature(
    static_abilities: &[ironsmith::static_abilities::StaticAbility],
) -> String {
    let mut parts = static_abilities
        .iter()
        .map(|ability| format!("{ability:?}"))
        .collect::<Vec<_>>();
    parts.sort_unstable();
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join("|")
    }
}

fn attached_to_signature(
    game: &GameState,
    obj: &ironsmith::object::Object,
    visiting: &mut HashSet<ObjectId>,
) -> String {
    match obj.attached_to {
        Some(AttachmentTarget::Object(id)) => game
            .object(id)
            .map(|target| object_characteristic_signature_inner(game, target, false, visiting))
            .unwrap_or_else(|| "object:missing".to_string()),
        Some(AttachmentTarget::Player(id)) => format!("player:{}", id.0),
        None => "-".to_string(),
    }
}

fn has_active_aura(game: &GameState, obj: &ironsmith::object::Object) -> bool {
    obj.attachments.iter().copied().any(|attachment_id| {
        let Some(attachment) = game.object(attachment_id) else {
            return false;
        };
        attachment.zone == Zone::Battlefield
            && !game.is_phased_out(attachment_id)
            && matches!(
                attachment.attached_to,
                Some(AttachmentTarget::Object(target_id)) if target_id == obj.id
            )
            && game.current_has_subtype(attachment_id, Subtype::Aura)
    })
}

fn attachment_signature(
    game: &GameState,
    obj: &ironsmith::object::Object,
    visiting: &mut HashSet<ObjectId>,
) -> String {
    let mut parts = obj
        .attachments
        .iter()
        .filter_map(|attachment_id| game.object(*attachment_id))
        .map(|attachment| object_characteristic_signature_inner(game, attachment, false, visiting))
        .collect::<Vec<_>>();
    parts.sort_unstable();
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join("||")
    }
}

fn object_characteristic_signature(
    game: &GameState,
    obj: &ironsmith::object::Object,
    include_attachments: bool,
) -> String {
    object_characteristic_signature_inner(game, obj, include_attachments, &mut HashSet::new())
}

fn object_characteristic_signature_inner(
    game: &GameState,
    obj: &ironsmith::object::Object,
    include_attachments: bool,
    visiting: &mut HashSet<ObjectId>,
) -> String {
    if !visiting.insert(obj.id) {
        return "attachment_cycle:".to_owned();
    }
    let current = game.current_characteristics(obj.id);
    let name = current
        .as_ref()
        .map(|chars| chars.name.to_owned_string())
        .unwrap_or_else(|| obj.name.to_string());
    let compiled_card_text = current
        .as_ref()
        .map(|chars| chars.compiled_card_text.to_string())
        .unwrap_or_else(|| obj.compiled_card_text.to_string());
    let (power, toughness) = snapshot_power_toughness(obj, current.as_ref());
    let card_types: &[CardType] = current
        .as_ref()
        .map(|chars| chars.card_types.as_slice())
        .unwrap_or(&obj.card_types);
    let subtypes: &[Subtype] = current
        .as_ref()
        .map(|chars| chars.subtypes.as_slice())
        .unwrap_or(&obj.subtypes);
    let supertypes: &[ironsmith::types::Supertype] = current
        .as_ref()
        .map(|chars| chars.supertypes.as_slice())
        .unwrap_or(&obj.supertypes);
    let colors = current
        .as_ref()
        .map(|chars| chars.colors)
        .unwrap_or_else(|| obj.colors());
    let owned_abilities: Vec<ironsmith::ability::Ability>;
    let abilities = if let Some(chars) = current.as_ref() {
        chars.abilities.as_slice()
    } else {
        owned_abilities = obj.abilities_vec();
        owned_abilities.as_slice()
    };
    let owned_static_abilities: Vec<ironsmith::static_abilities::StaticAbility>;
    let static_abilities = if let Some(chars) = current.as_ref() {
        chars.static_abilities.as_slice()
    } else {
        owned_static_abilities = obj
            .abilities
            .iter()
            .filter_map(|ability| match &ability.kind {
                ironsmith::ability::AbilityKind::Static(static_ability) => {
                    Some(static_ability.clone())
                }
                _ => None,
            })
            .collect();
        owned_static_abilities.as_slice()
    };
    let controller = current
        .as_ref()
        .map(|chars| chars.controller)
        .unwrap_or(obj.owner);

    let card_type_signature =
        sorted_name_signature(card_types, |card_type| card_type.name().to_string());
    let subtype_signature = sorted_name_signature(subtypes, |subtype| subtype.display_name());
    let supertype_signature =
        sorted_name_signature(supertypes, |supertype| supertype.name().to_string());
    let attachment_part = if include_attachments {
        attachment_signature(game, obj, visiting)
    } else {
        "-".to_string()
    };

    let signature = [
        format!("owner:{}", obj.owner.0),
        format!("controller:{}", controller.0),
        format!("kind:{}", obj.kind.name()),
        format!("name:{name}"),
        format!(
            "mana:{}",
            obj.mana_cost
                .as_ref()
                .map(|mana_cost| mana_cost.to_oracle())
                .unwrap_or_else(|| "-".to_string())
        ),
        format!("colors:{}", color_signature(colors)),
        format!("supertypes:{supertype_signature}"),
        format!("types:{card_type_signature}"),
        format!("subtypes:{subtype_signature}"),
        format!("oracle:{compiled_card_text}"),
        format!(
            "pt:{}/{}",
            power.map_or("-".to_string(), |p| p.to_string()),
            toughness.map_or("-".to_string(), |t| t.to_string())
        ),
        format!(
            "loyalty:{}",
            obj.loyalty()
                .map_or_else(|| "-".to_string(), |loyalty| loyalty.to_string())
        ),
        format!(
            "defense:{}",
            obj.defense()
                .map_or_else(|| "-".to_string(), |defense| defense.to_string())
        ),
        format!("counters:{}", counter_signature_for_group(obj)),
        format!("abilities:{}", ability_signature(abilities)),
        format!("static:{}", static_ability_signature(static_abilities)),
        format!("attached_to:{}", attached_to_signature(game, obj, visiting)),
        format!("attachments:{attachment_part}"),
    ]
    .join("\n");
    visiting.remove(&obj.id);
    signature
}

fn current_ability_surface_texts_for_battlefield(
    game: &GameState,
    object: &ironsmith::object::Object,
    current: Option<&ironsmith::continuous::CalculatedCharacteristics>,
) -> Vec<String> {
    let Some(current) = current else {
        return Vec::new();
    };

    // Keep the compact battlefield snapshot cheap and backwards-compatible
    // for ordinary cards. Its oracle_text already contains the complete
    // current text whenever the executable ability list is unchanged.
    if current.abilities.as_slice() == object.abilities.as_slice() {
        return Vec::new();
    }

    let current_lines = current
        .compiled_card_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    // Only layer 1 (copies, text-box overlays) rewrites compiled_card_text.
    // Ability loss leaves the printed text in place, so a matching line count
    // proves nothing: Magus of the Moon swaps Urza's Tower's one printed
    // ability for the Mountain's intrinsic one (CR 305.7).
    if current_lines.len() == current.abilities.len()
        && current.compiled_card_text != object.compiled_card_text
    {
        return current_lines;
    }

    // Ability additions do not rewrite compiled_card_text. Each current
    // ability reads as its printed text (its own, or a borrowed source's) or,
    // without a canonical origin, as the lightweight runtime wording. Modal
    // abilities own several lines; compare both sides line by line so their
    // complete label is not appended after its already-printed mode lines.
    let texts: Vec<String> = (0..current.abilities.len())
        .flat_map(|index| {
            current_indexed_ability_surface_text(game, object, current, index)
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();

    // Walk the printed text in order. A line some current ability reads as is
    // printed where it stands, once, however many abilities share it. A line
    // no ability ever owned (Class reminder text) is kept in place; a line
    // whose ability the object no longer has is dropped. Whatever is left,
    // the granted abilities, follows in ability order.
    let printed_owned = |line: &str| {
        object
            .ability_labels
            .iter()
            .flat_map(|label| label.lines())
            .any(|label| label.trim() == line)
    };
    let labels_known =
        object.ability_labels.len() == object.abilities.len() && !object.ability_labels.is_empty();
    let mut emitted = vec![false; texts.len()];
    let mut lines = Vec::with_capacity(current_lines.len() + texts.len());
    for line in &current_lines {
        let mut owned = false;
        for (index, text) in texts.iter().enumerate() {
            if !emitted[index] && text == line {
                emitted[index] = true;
                owned = true;
            }
        }
        if owned || !labels_known || !printed_owned(line) {
            lines.push(line.clone());
        }
    }
    lines.extend(
        texts
            .into_iter()
            .zip(emitted)
            .filter(|(_, emitted)| !emitted)
            .map(|(text, _)| text),
    );
    ironsmith::runtime_display::dedupe_consecutive_lines(lines)
}

/// Presentation text for one ability of an object's current characteristics.
///
/// A permanent that gained abilities (Agatha's Soul Cauldron copying an exiled
/// creature's activated abilities, say) no longer maps one-to-one onto its own
/// compiled text, so a granted ability is resolved back to the printed line of
/// whichever card lent it. Every surface that names an ability shares this
/// resolution: a text box and the action that activates it must agree word for
/// word, because the inspector pairs actions with rules lines by their text.
pub(super) fn current_indexed_ability_surface_text(
    game: &GameState,
    object: &ironsmith::object::Object,
    current: &ironsmith::continuous::CalculatedCharacteristics,
    ability_index: usize,
) -> String {
    let current_lines = current
        .compiled_card_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    // Indexing printed text by ability position is only sound while layer 1
    // wrote that text for these abilities (see the battlefield surface).
    let text_matches_abilities = current.abilities.as_slice() == object.abilities.as_slice()
        || current.compiled_card_text != object.compiled_card_text;
    if text_matches_abilities
        && current_lines.len() == current.abilities.len()
        && let Some(line) = current_lines.get(ability_index)
    {
        return (*line).to_string();
    }

    ironsmith::runtime_display::printed_ability_line(
        game,
        object,
        &current.abilities,
        ability_index,
    )
    .or_else(|| {
        current
            .abilities
            .get(ability_index)
            .map(ironsmith::runtime_display::ability_surface_text)
    })
    .unwrap_or_default()
}

pub(super) fn counter_snapshots_for_object(
    obj: &ironsmith::object::Object,
) -> Vec<CounterSnapshot> {
    let mut counters: Vec<CounterSnapshot> = obj
        .counters
        .iter()
        .map(|(kind, amount)| CounterSnapshot {
            kind: kind.description().into_owned(),
            amount: *amount,
        })
        .collect();
    counters.sort_unstable_by(|left, right| left.kind.cmp(&right.kind));
    counters
}

pub(super) fn protected_object_ids_for_decision(
    decision: Option<&DecisionContext>,
) -> HashSet<ObjectId> {
    let mut ids = HashSet::new();
    let Some(decision) = decision else {
        return ids;
    };

    // Keep the source distinct throughout targeting, choices, and payment.
    ids.extend(decision.source());

    match decision {
        DecisionContext::ManaPayment(payment) => {
            ids.insert(payment.source);
            ids.extend(
                payment
                    .plan
                    .mana_ability_steps
                    .iter()
                    .map(|step| step.source),
            );
            ids.extend(payment.plan.allocations.iter().filter_map(|allocation| {
                match allocation.payment {
                    ironsmith::mana_payment::PlannedPipPayment::Convoke(source)
                    | ironsmith::mana_payment::PlannedPipPayment::Improvise(source)
                    | ironsmith::mana_payment::PlannedPipPayment::Waterbend(source) => Some(source),
                    _ => None,
                }
            }));
        }
        DecisionContext::Priority(_) => {}
        DecisionContext::Targets(targets) => {
            for requirement in &targets.requirements {
                for target in &requirement.legal_targets {
                    if let Target::Object(object_id) = target {
                        ids.insert(*object_id);
                    }
                }
            }
        }
        DecisionContext::SelectObjects(objects) => {
            for candidate in &objects.candidates {
                if candidate.legal {
                    ids.insert(candidate.id);
                }
            }
        }
        DecisionContext::Attackers(attackers) => {
            for option in &attackers.attacker_options {
                ids.insert(option.creature);
                for target in &option.valid_targets {
                    if let AttackTarget::Planeswalker(object_id) | AttackTarget::Battle(object_id) =
                        target
                    {
                        ids.insert(*object_id);
                    }
                }
            }
        }
        DecisionContext::Blockers(blockers) => {
            for option in &blockers.blocker_options {
                ids.insert(option.attacker);
                for (blocker, _) in &option.valid_blockers {
                    ids.insert(*blocker);
                }
            }
        }
        DecisionContext::SelectOptions(options)
            if options
                .description
                .starts_with("Activate mana abilities before paying costs")
                && options.options.iter().any(|option| {
                    option
                        .description
                        .eq_ignore_ascii_case("Finish activating mana abilities")
                }) =>
        {
            // Mana-window actions use the battlefield groups to collapse
            // equivalent sources into one UI option. Keep those source IDs
            // groupable; the selected member is carried by the option itself.
        }
        DecisionContext::SelectOptions(options) => {
            for option in &options.options {
                if let Some(object_id) = option.object_id {
                    ids.insert(object_id);
                }
                if let Some(related_object_ids) = &option.related_object_ids {
                    ids.extend(related_object_ids.iter().copied());
                }
            }
        }
        DecisionContext::Modes(_)
        | DecisionContext::HybridChoice(_)
        | DecisionContext::TextInput(_)
        | DecisionContext::Boolean(_)
        | DecisionContext::Number(_)
        | DecisionContext::Order(_)
        | DecisionContext::Distribute(_)
        | DecisionContext::Colors(_)
        | DecisionContext::Counters(_)
        | DecisionContext::Partition(_)
        | DecisionContext::Proliferate(_) => {}
    }

    ids
}

#[cfg(test)]
pub(super) fn grouped_battlefield_for_player(
    game: &GameState,
    player: PlayerId,
    protected_ids: &HashSet<ObjectId>,
) -> (Vec<PermanentSnapshot>, usize) {
    let object_view_cache = SnapshotObjectViewCache::default();
    grouped_battlefield_for_player_with_cache(game, player, protected_ids, &object_view_cache)
}

#[cfg(test)]
fn grouped_battlefield_for_player_with_cache(
    game: &GameState,
    player: PlayerId,
    protected_ids: &HashSet<ObjectId>,
    object_view_cache: &SnapshotObjectViewCache,
) -> (Vec<PermanentSnapshot>, usize) {
    let ids = game.battlefield.iter().copied().filter(|id| {
        game.object(*id)
            .is_some_and(|object| game.current_controller(*id).unwrap_or(object.owner) == player)
    });
    grouped_battlefield_for_ids(game, ids, protected_ids, object_view_cache)
}

#[cfg(any(test, debug_assertions))]
fn grouped_battlefield_for_ids(
    game: &GameState,
    ids: impl Iterator<Item = ObjectId>,
    protected_ids: &HashSet<ObjectId>,
    object_view_cache: &SnapshotObjectViewCache,
) -> (Vec<PermanentSnapshot>, usize) {
    let mut grouped: HashMap<BattlefieldGroupKey, Vec<Arc<PermanentObjectView>>> = HashMap::new();
    let mut total = 0usize;

    for object_id in ids {
        let Some(obj) = game.object(object_id) else {
            continue;
        };
        total += 1;

        let view = object_view_cache.battlefield_view(game, obj);
        let force_single =
            stands_alone(game, protected_ids, &view, obj.id).then_some(obj.id.0);
        let key = BattlefieldGroupKey {
            chosen_values: view.chosen_values.clone(),
            lane: view.lane,
            name: view.name.clone(),
            tapped: view.tapped,
            phased_out: view.phased_out,
            damage: view.damage,
            summoning_sick: game.is_summoning_sick(obj.id),
            has_active_aura: view.has_active_aura,
            characteristic_signature: view.characteristic_signature.clone(),
            counter_signature: view.counter_signature.clone(),
            token: view.token,
            force_single_object: force_single,
        };
        grouped.entry(key).or_default().push(view);
    }

    let mut groups: Vec<(BattlefieldGroupKey, Vec<Arc<PermanentObjectView>>)> =
        grouped.into_iter().collect();
    groups.sort_unstable_by(|(left_key, left_members), (right_key, right_members)| {
        left_key
            .lane
            .cmp(&right_key.lane)
            .then_with(|| left_key.name.cmp(&right_key.name))
            .then_with(|| left_key.tapped.cmp(&right_key.tapped))
            .then_with(|| left_key.token.cmp(&right_key.token))
            .then_with(|| {
                left_members
                    .first()
                    .map(|view| view.id)
                    .cmp(&right_members.first().map(|view| view.id))
            })
    });

    let snapshots = groups
        .into_iter()
        .map(|(key, members)| permanent_group_snapshot(game, &key, members))
        .collect();

    (snapshots, total)
}

/// One battlefield group's snapshot, from its key and its members' views.
fn permanent_group_snapshot(
    game: &GameState,
    key: &BattlefieldGroupKey,
    mut members: Vec<Arc<PermanentObjectView>>,
) -> PermanentSnapshot {
    {
        {
            members.sort_unstable_by_key(|view| view.id);
            let representative = members.first();
            let member_ids: Vec<u64> = members.iter().map(|view| view.id).collect();
            let member_stable_ids: Vec<u64> = members.iter().map(|view| view.stable_id).collect();
            let id = representative.map(|view| view.id).unwrap_or_default();
            let stable_id = representative
                .map(|view| view.stable_id)
                .unwrap_or_default();
            let name = representative
                .map(|view| view.name.clone())
                .unwrap_or_else(|| key.name.clone());
            let power_toughness = representative.and_then(|view| view.power_toughness.clone());
            let summoning_sick = representative.is_some_and(|view| view.summoning_sick);
            let has_active_aura = representative.is_some_and(|view| view.has_active_aura);
            let power_toughness_without_counters = representative
                .and_then(|view| view.power_toughness_without_counters.clone());
            let mana_cost = representative.and_then(|view| view.mana_cost.clone());
            let compiled_card_text = representative
                .map(|view| view.oracle_text.clone())
                .unwrap_or_default();
            let abilities = representative
                .map(|view| view.abilities.clone())
                .unwrap_or_default();
            let counters = representative
                .map(|view| view.counters.clone())
                .unwrap_or_default();
            let intrinsic_mana = representative
                .map(|view| view.intrinsic_mana.clone())
                .unwrap_or_default();
            let color_identity = representative
                .map(|view| view.color_identity.clone())
                .unwrap_or_default();
            let card_types = representative
                .map(|view| view.card_types.clone())
                .unwrap_or_default();
            let colors = representative
                .map(|view| view.colors.clone())
                .unwrap_or_default();
            PermanentSnapshot {
                owner: game.object(ObjectId(id)).map(|object| object.owner.0),
                chosen_values: key.chosen_values.clone(),
                view_identity: PermanentViewIdentity(members.clone()),
                id,
                stable_id,
                name,
                token: key.token,
                face_down: representative.is_some_and(|view| view.face_down),
                tapped: key.tapped,
                phased_out: key.phased_out,
                damage: key.damage,
                count: member_ids.len().max(1),
                member_ids,
                member_stable_ids,
                attached_to_ids: members.iter()
                    .filter_map(|view| game.object(ObjectId(view.id)))
                    .filter_map(|object| object.attached_to.and_then(|target| target.object_id()))
                    .map(|id| id.0)
                    .collect(),
                battle_protector: game.battle_protector(ObjectId(id)).map(|player| player.0),
                lane: key.lane.as_str().to_string(),
                mana_cost,
                oracle_text: compiled_card_text,
                abilities,
                power_toughness,
                summoning_sick,
                has_active_aura,
                power_toughness_without_counters,
                pt_modified_by_effect: representative.is_some_and(|view| view.pt_modified_by_effect),
                counter_signature: key.counter_signature.clone(),
                counters,
                intrinsic_mana,
                color_identity,
                card_types,
                colors,
            }
        }
    }
}

fn pseudo_hand_glow_kind_with_grants(
    game: &GameState,
    perspective: PlayerId,
    object: &ironsmith::object::Object,
    zone: Zone,
    grants: Option<&std::cell::OnceCell<Vec<ironsmith::grant_registry::Grant>>>,
) -> Option<&'static str> {
    if object.zone != zone
        || matches!(
            zone,
            Zone::Hand | Zone::Battlefield | Zone::Stack
        )
    {
        return None;
    }

    if zone == Zone::Command && object.owner == perspective && game.is_commander(object.id) {
        return Some("extra");
    }

    // A prepare spell copy and an Adventure-exiled card carry their casting
    // permission on the game state rather than as a grant or an alternative
    // cast, so neither is visible to the checks below. Both belong in the
    // pseudo-hand of whoever may cast them: for a prepare copy that is the
    // current controller of the prepared permanent, which is also the copy's
    // controller.
    if zone == Zone::Exile
        && (game.is_prepared_spell_copy(object.id) || game.is_adventure_exiled(object.id))
        && game.controller_of(object) == perspective
    {
        return Some("extra");
    }

    let kinds = if let Some(grants) = grants {
        game.effect_store
            .grant_registry
            .zone_card_grant_kinds_from_snapshot(
                game,
                object.id,
                zone,
                perspective,
                grants.get_or_init(|| game.effect_store.grant_registry.active_grants(game)),
            )
    } else {
        (
            !game
                .effect_store
                .grant_registry
                .granted_play_from_for_card(game, object.id, zone, perspective)
                .is_empty(),
            !game
                .effect_store
                .grant_registry
                .granted_alternative_casts_for_card(game, object.id, zone, perspective)
                .is_empty(),
        )
    };
    if kinds.0 {
        return Some("play-from");
    }
    if kinds.1 {
        return Some("extra");
    }

    if object.owner != perspective {
        return None;
    }

    object
        .alternative_casts
        .iter()
        .any(|method| method.cast_from_zone() == zone)
        .then_some("extra")
}

#[cfg(test)]
fn battlefield_has_static_ability(game: &GameState, ability_id: StaticAbilityId) -> bool {
    game.battlefield.iter().any(|id| {
        game.object(*id)
            .is_some_and(|_| game.object_has_static_ability_id(*id, ability_id))
    })
}

#[cfg(test)]
fn can_view_own_library_top(game: &GameState, player: PlayerId) -> bool {
    game.effect_store.grant_registry.grants_private_library_top_view(game, player) || game.battlefield.iter().any(|id| {
        game.object(*id).is_some_and(|object| {
            game.current_controller(*id).unwrap_or(object.owner) == player
                && game.object_has_static_ability_id(*id, StaticAbilityId::LookAtTopCardOfLibrary)
        })
    })
}

#[cfg(test)]
fn library_top_revealed_by_static_ability(game: &GameState, player: PlayerId) -> bool {
    game.battlefield.iter().any(|id| {
        game.object(*id).is_some_and(|object| {
            game.current_controller(*id).unwrap_or(object.owner) == player
                && game.object_has_static_ability_id(
                    *id,
                    StaticAbilityId::AllPlayersLookAtYourTopLibraryCard,
                )
        })
    })
}

#[cfg(test)]
fn can_view_library_top(game: &GameState, perspective: PlayerId, player: PlayerId) -> bool {
    if (perspective == player || game.controlling_player_for(player) == perspective)
        && can_view_own_library_top(game, player)
    {
        return true;
    }

    if library_top_revealed_by_static_ability(game, player) {
        return true;
    }

    battlefield_has_static_ability(game, StaticAbilityId::AllPlayersLookAtTopCardsOfLibraries)
}

#[cfg(test)]
fn hand_revealed_by_static_ability(game: &GameState, player: PlayerId) -> bool {
    game.hand_is_public(player)
}

fn build_zone_card_snapshot(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    object: &ironsmith::object::Object,
    zone: Zone,
) -> ZoneCardSnapshot {
    build_zone_card_snapshot_with_grants(game, perspective, viewed_cards, object, zone, None)
}

fn build_zone_card_snapshot_with_grants(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
    object: &ironsmith::object::Object,
    zone: Zone,
    grants: Option<&std::cell::OnceCell<Vec<ironsmith::grant_registry::Grant>>>,
) -> ZoneCardSnapshot {
    let visible = object_visible_to_perspective(game, perspective, viewed_cards, object.id);
    build_zone_card_snapshot_with_visibility(game, perspective, object, zone, grants, visible)
}

fn build_zone_card_snapshot_with_visibility(
    game: &GameState,
    perspective: PlayerId,
    object: &ironsmith::object::Object,
    zone: Zone,
    grants: Option<&std::cell::OnceCell<Vec<ironsmith::grant_registry::Grant>>>,
    visible: bool,
) -> ZoneCardSnapshot {
    let pseudo_hand_glow_kind = visible
        .then(|| pseudo_hand_glow_kind_with_grants(game, perspective, object, zone, grants))
        .flatten()
        .map(str::to_string);
    let power_toughness = visible
        .then(|| match (object.power(), object.toughness()) {
            (Some(power), Some(toughness)) => Some(format!("{power}/{toughness}")),
            _ => None,
        })
        .flatten();

    ZoneCardSnapshot {
        id: object.id.0,
        stable_id: if !visible && game.is_in_shuffled_exile_pile(object.id) {
            object.id.0
        } else {
            object.stable_id.0.0
        },
        face_down: game.is_face_down(object.id) || game.is_face_down_conspiracy(object.id),
        name: if visible {
            object.name.to_string()
        } else {
            hidden_object_label()
        },
        mana_cost: visible
            .then(|| object.mana_cost.as_ref().map(|mc| mc.to_oracle()))
            .flatten(),
        color_identity: (visible
            && !(matches!(object.zone, Zone::Battlefield | Zone::Stack) && game.is_face_down(object.id)))
            .then(|| color_identity_codes(game, object)),
        oracle_text: if visible {
            object.compiled_card_text.to_string()
        } else {
            String::new()
        },
        power_toughness,
        loyalty: visible.then(|| object.loyalty()).flatten(),
        defense: visible.then(|| object.defense()).flatten(),
        card_types: if visible {
            object
                .card_types
                .iter()
                .map(|ct| ct.name().to_string())
                .collect()
        } else {
            Vec::new()
        },
        counter_signature: visible
            .then(|| counter_signature_for_group(object))
            .unwrap_or_else(|| "-".to_string()),
        counters: visible
            .then(|| counter_snapshots_for_object(object))
            .unwrap_or_default(),
        show_in_pseudo_hand: visible && pseudo_hand_glow_kind.is_some(),
        pseudo_hand_glow_kind,
    }
}

// Retaining the Arc identities makes cache lookup collision-free and avoids
// reformatting or comparing oracle text on unchanged battlefield groups.
#[derive(Debug, Clone)]
struct PermanentViewIdentity(Vec<Arc<PermanentObjectView>>);
impl PartialEq for PermanentViewIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}
impl Eq for PermanentViewIdentity {}

/// Whether a permanent is never merged with others that look like it. A
/// face-down permanent, or one holding a face-down exiled card, may be known
/// to a perspective while an identical-looking one is not.
fn stands_alone(
    game: &GameState,
    protected: &HashSet<ObjectId>,
    view: &PermanentObjectView,
    id: ObjectId,
) -> bool {
    protected.contains(&id)
        || view.face_down
        || game.held_exiled_cards(id).into_iter().any(|held| game.is_face_down(held))
}

/// "Exiled: Orim's Chant" for each card this permanent holds in exile, in name
/// order. Face-down cards are only counted, whoever is looking.
fn held_exile_values(game: &GameState, id: ObjectId) -> Vec<String> {
    let mut names = std::collections::BTreeMap::<String, usize>::new();
    let mut face_down = 0usize;
    for held in game.held_exiled_cards(id) {
        if game.is_face_down(held) {
            face_down += 1;
        } else if let Some(object) = game.object(held) {
            *names.entry(object.name.to_string()).or_default() += 1;
        }
    }
    let label = |name: &str, count: usize| match count {
        1 => format!("Exiled: {name}"),
        _ => format!("Exiled: {name} ×{count}"),
    };
    let mut values: Vec<_> = names.iter().map(|(name, count)| label(name, *count)).collect();
    if face_down > 0 {
        values.push(label("face-down card", face_down));
    }
    values
}

// Public choices only: secret choices are stored separately by the engine.
fn public_chosen_values(game: &GameState, id: ObjectId) -> Vec<String> {
    if game.is_face_down(id) {
        return Vec::new();
    }
    let mut values = held_exile_values(game, id);
    for (sides, results) in game.all_stored_die_results(id) {
        let values_text = results.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
        values.push(format!("Stored d{sides} results: {values_text}"));
    }
    if let Some(life) = game.noted_life_total_for_source(id) {
        values.push(format!("Noted life: {life}"));
    }
    if let Some(colors) = game.chosen_colors(id) {
        for color in color_names(colors) {
            values.push(format!("Color: {color}"));
        }
    }
    if let Some(types) = game.chosen_subtypes(id) {
        let mut types: Vec<_> = types.iter().map(|kind| format!("Type: {kind}")).collect();
        types.sort();
        values.extend(types);
    }
    if let Some(kind) = game.chosen_creature_type(id) {
        values.push(format!("Type: {kind}"));
    }
    if let Some(kind) = game.chosen_card_type(id) {
        values.push(format!("Type: {}", kind.name()));
    }
    if let Some(kind) = game.chosen_basic_land_type(id) {
        values.push(format!("Type: {kind}"));
    }
    if let Some(kind) = game.chosen_land_type(id) {
        values.push(format!("Type: {kind}"));
    }
    if let Some(types) = game.chosen_basic_land_type_sequence(id) {
        for (index, kind) in types.iter().enumerate() {
            values.push(format!("Type {}: {kind}", index + 1));
        }
    }
    for player in game.chosen_players(id) {
        if let Some(player) = game.player(player) {
            values.push(format!("Player: {}", player.name));
        }
    }
    if let Some(object) = game.chosen_object(id) {
        values.push(format!("Object: {}", object.name));
    }
    // Named options include parity (even/odd), card names, and arbitrary ETB modes.
    if let Some(option) = game.chosen_named_option(id) {
        for option in option.lines() {
            values.push(format!("Choice: {option}"));
        }
    }
    for (player, option) in game.player_named_option_choices(id) {
        if let Some(player) = game.player(*player) {
            values.push(format!("{}: {option}", player.name));
        }
    }
    // Numeric acquisition records are also used by general choose-a-number effects.
    let memory = game.numeric_choice_memory(id);
    let mut records: Vec<_> = memory.values().collect();
    records.sort_by_key(|record| record.public_group);
    for record in records {
        values.push(format!("Number: {}", record.number));
    }
    for number in game.numbers_chosen_by_source(id) {
        values.push(format!("Number: {number}"));
    }
    let mut seen = HashSet::new();
    values.retain(|value| seen.insert(value.clone()));
    values
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct PermanentSnapshot {
    pub(super) owner: Option<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) chosen_values: Vec<String>,
    #[serde(skip)]
    view_identity: PermanentViewIdentity,
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) token: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) face_down: bool,
    pub(super) tapped: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) phased_out: bool,
    pub(super) damage: u32,
    pub(super) count: usize,
    pub(super) member_ids: Vec<u64>,
    pub(super) member_stable_ids: Vec<u64>,
    /// Public attachment edges for every member of a visual group. The client
    /// may fan the group behind a host only when all edges resolve to that host.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) attached_to_ids: Vec<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) battle_protector: Option<u8>,
    pub(super) lane: String,
    pub(super) mana_cost: Option<String>,
    pub(super) oracle_text: String,
    pub(super) abilities: Vec<String>,
    pub(super) power_toughness: Option<String>,
    pub(super) summoning_sick: bool,
    pub(super) has_active_aura: bool,
    pub(super) power_toughness_without_counters: Option<String>,
    pub(super) pt_modified_by_effect: bool,
    pub(super) counter_signature: String,
    pub(super) counters: Vec<CounterSnapshot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) intrinsic_mana: Vec<&'static str>,
    /// Color identity as mana letters; an empty list means colorless.
    pub(super) color_identity: Vec<&'static str>,
    /// Current card types ("land", "creature"), so the UI can tell a land
    /// creature such as Dryad Arbor apart from its lane.
    pub(super) card_types: Vec<&'static str>,
    /// Current colors by name; an empty list means colorless, not unknown.
    pub(super) colors: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct CounterSnapshot {
    pub(super) kind: String,
    pub(super) amount: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum BattlefieldTransitionKindSnapshot {
    Damaged,
    Destroyed,
    Sacrificed,
    Exiled,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct BattlefieldTransitionSnapshot {
    pub(super) stable_id: u64,
    pub(super) kind: BattlefieldTransitionKindSnapshot,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ZoneTransitionSnapshot {
    // Event identity is only for deduplication, never a card tracking key.
    pub(super) id: u64,
    pub(super) identity_hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) old_object_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) new_object_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) stable_id: Option<u64>,
    pub(super) owner: u8,
    pub(super) controller: u8,
    pub(super) from_zone: String,
    pub(super) to_zone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) card: Option<ZoneCardSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct PublicCardRevealSnapshot {
    player: u8,
    stable_id: u64,
    name: String,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct UiEffectEventSnapshot {
    pub(super) id: u64,
    pub(super) kind: String,
    pub(super) player: Option<u8>,
    pub(super) other_player: Option<u8>,
    pub(super) stable_ids: Vec<u64>,
    pub(super) value: Option<i64>,
    pub(super) text: Option<String>,
}

fn effect_event_snapshots(game: &GameState) -> Vec<UiEffectEventSnapshot> {
    game.ui_effect_events()
        .map(|event| UiEffectEventSnapshot {
            id: event.id,
            kind: event.kind.clone(),
            player: event.player.map(|p| p.0),
            other_player: event.other_player.map(|p| p.0),
            stable_ids: event.stable_ids.iter().map(|sid| sid.0.0).collect(),
            value: event.value,
            text: event.text.clone(),
        })
        .collect()
}

pub(super) fn battlefield_transition_snapshots(
    transitions: impl IntoIterator<Item = UiBattlefieldTransition>,
) -> Vec<BattlefieldTransitionSnapshot> {
    transitions
        .into_iter()
        .map(|transition| BattlefieldTransitionSnapshot {
            stable_id: transition.stable_id.0.0,
            kind: match transition.kind {
                UiBattlefieldTransitionKind::Damaged => BattlefieldTransitionKindSnapshot::Damaged,
                UiBattlefieldTransitionKind::Destroyed => {
                    BattlefieldTransitionKindSnapshot::Destroyed
                }
                UiBattlefieldTransitionKind::Sacrificed => {
                    BattlefieldTransitionKindSnapshot::Sacrificed
                }
                UiBattlefieldTransitionKind::Exiled => BattlefieldTransitionKindSnapshot::Exiled,
            },
        })
        .collect()
}

fn zone_transition_snapshots(
    game: &GameState,
    perspective: PlayerId,
    viewed_cards: Option<&ActiveViewedCards>,
) -> Vec<ZoneTransitionSnapshot> {
    let hidden_label = hidden_object_label().to_ascii_lowercase();
    game.ui_zone_transitions()
        .map(|transition| {
            // A bounded event can outlive its destination object (several moves
            // may resolve in one action). Keep the movement, but never recover
            // identity from a later object via its stable ID.
            let card = game.object(transition.new_object_id)
                .filter(|object| object_visible_to_perspective(game, perspective, viewed_cards, object.id))
                // A face-down permanent is public, but linking it back to the
                // card in the previous zone reveals private information.
                .filter(|object| {
                    !matches!(object.zone, Zone::Battlefield | Zone::Stack)
                        || !game.is_face_down(object.id)
                        || game.physical_card_viewable_by(object.id, perspective)
                })
                .map(|object| build_zone_card_snapshot(game, perspective, viewed_cards, object, transition.to))
                .filter(|card| card.name.trim().to_ascii_lowercase() != hidden_label);
            let visible = card.is_some();
            ZoneTransitionSnapshot {
                id: transition.id,
                identity_hidden: !visible,
                old_object_id: visible.then_some(transition.old_object_id.0),
                new_object_id: visible.then_some(transition.new_object_id.0),
                stable_id: visible.then_some(transition.stable_id.0.0),
                owner: transition.owner.0,
                controller: transition.controller.0,
                from_zone: transition.from.to_string(),
                to_zone: transition.to.to_string(),
                card,
            }
        })
        .collect()
}

/// One current ability and the printed line it reads as.
///
/// `ability_index` is the index legal actions use (`ActivateAbility` and
/// `ActivateManaAbility`), so the UI binds actions to rules lines exactly
/// instead of matching their wording.
#[derive(Debug, Clone, Serialize)]
pub(super) struct AbilityLineSnapshot {
    pub(super) ability_index: usize,
    pub(super) kind: &'static str,
    pub(super) text: String,
}

// Kept out of line: the details builder is already near the wasm local limit.
#[inline(never)]
fn object_ability_lines(
    game: &GameState,
    obj: &ironsmith::object::Object,
    current: Option<&ironsmith::continuous::CalculatedCharacteristics>,
    abilities: &[ironsmith::ability::Ability],
) -> Vec<AbilityLineSnapshot> {
    use ironsmith::ability::AbilityKind;
    abilities.iter().enumerate().map(|(index, ability)| AbilityLineSnapshot {
        ability_index: index,
        kind: match &ability.kind {
            AbilityKind::Static(_) => "static",
            AbilityKind::Triggered(_) => "triggered",
            AbilityKind::Activated(_) => "activated",
        },
        text: match current {
            Some(current) => current_indexed_ability_surface_text(game, obj, current, index),
            None => obj.ability_label(index)
                .unwrap_or_else(|| ironsmith::runtime_display::ability_surface_text(ability)),
        },
    }).collect()
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ObjectDetailsSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) zone: String,
    pub(super) owner: u8,
    pub(super) controller: u8,
    pub(super) type_line: String,
    pub(super) type_line_display: String,
    pub(super) type_line_badges: Vec<String>,
    pub(super) mana_cost: Option<String>,
    pub(super) colors: Vec<&'static str>,
    pub(super) characteristic_signature: String,
    pub(super) color_identity: Vec<&'static str>,
    pub(super) oracle_text: String,
    pub(super) power: Option<i32>,
    pub(super) toughness: Option<i32>,
    pub(super) base_power: Option<i32>,
    pub(super) base_toughness: Option<i32>,
    pub(super) loyalty: Option<u32>,
    pub(super) tapped: bool,
    pub(super) counters: Vec<CounterSnapshot>,
    pub(super) compiled_text: Vec<String>,
    pub(super) abilities: Vec<String>,
    pub(super) ability_lines: Vec<AbilityLineSnapshot>,
    pub(super) has_granted_abilities: bool,
    pub(super) ability_preferences: Vec<serde_json::Value>,
    pub(super) chosen_color: Option<String>,
    pub(super) chosen_values: Vec<String>,
    pub(super) raw_compilation: String,
    pub(super) semantic_score: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct PlayerStickerSheetsView {
    pub(super) player: u8,
    pub(super) sheets: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct GameSnapshot {
    pub(super) priority_policies: Vec<Option<crate::wasm_game_impl::SharedPriorityPolicy>>,
    pub(super) pass_intents: Vec<u8>,
    /// Sticker sheets each player chose; they stay revealed (CR 123.2c).
    pub(super) sticker_sheets: Vec<PlayerStickerSheetsView>,
    /// The CR 732.2 loop shortcut being agreed or replayed.
    pub(super) loop_shortcut: Option<serde_json::Value>,
    /// A loop the engine detected in the priority player's own actions and
    /// proved repeatable (CR 732.2a); the client may propose repeating it.
    pub(super) loop_offer: Option<serde_json::Value>,
    /// Engine counter of recorded player steps; a client tags the commands it
    /// submits with it to find the commands that make up an offered loop.
    pub(super) loop_serial: u64,
    pub(super) snapshot_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) duel_ai_seat: Option<u8>,
    pub(super) perspective: u8,
    pub(super) turn_number: u32,
    /// The active player's own turn count, counting the current turn: each
    /// player's first turn is 1, whatever their seat in the rotation.
    pub(super) active_player_turn: u32,
    pub(super) storm_count: u32,
    pub(super) active_player: u8,
    pub(super) active_players: Vec<u8>,
    pub(super) priority_player: Option<u8>,
    pub(super) priority_team_players: Vec<u8>,
    pub(super) phase: String,
    pub(super) step: Option<String>,
    pub(super) combat_damage_step: Option<&'static str>,
    pub(super) stack_size: usize,
    pub(super) subgame_depth: usize,
    pub(super) subgame_starting_procedure_pending: bool,
    pub(super) stack_preview: Vec<String>,
    pub(super) stack_objects: Vec<super::StackObjectSnapshot>,
    pub(super) resolving_stack_object: Option<super::StackObjectSnapshot>,
    pub(super) battlefield_size: usize,
    pub(super) exile_size: usize,
    pub(super) players: Vec<PlayerSnapshot>,
    pub(super) planechase: Option<PlanechaseSnapshot>,
    pub(super) vanguard: Option<VanguardSnapshot>,
    pub(super) archenemy: Option<ArchenemySnapshot>,
    pub(super) conspiracy: Option<ConspiracySnapshot>,
    pub(super) grand_melee: Option<GrandMeleeSnapshot>,
    /// Declared attackers and blockers for the combat in progress, visible to
    /// every seat so the table can keep drawing combat arrows until combat ends.
    pub(super) combat: Option<CombatSnapshot>,
    pub(super) battlefield_transitions: Vec<BattlefieldTransitionSnapshot>,
    pub(super) zone_transitions: Vec<ZoneTransitionSnapshot>,
    pub(super) effect_events: Vec<UiEffectEventSnapshot>,
    pub(super) public_card_reveals: Vec<PublicCardRevealSnapshot>,
    pub(super) crypto_requirements: Vec<CryptoRequirementView>,
    pub(super) viewed_cards: Option<ViewedCardsSnapshot>,
    pub(super) decision: Option<DecisionView>,
    /// Set while the pending decision is a step of a batched Verified-mode
    /// consultation, so the owner client can answer it.
    pub(super) verified_consult: Option<VerifiedConsultView>,
    pub(super) mana_payment: Option<ManaPaymentView>,
    pub(super) game_over: Option<GameOverView>,
    pub(super) cancelable: bool,
    pub(super) undo_land_stable_id: Option<u64>,
}

/// Client view of `VerifiedConsultHint`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "step", rename_all = "snake_case")]
pub(super) enum VerifiedConsultView {
    PeekOffer { cards: usize },
    RevealPrefix { suggested_count: usize, peeked: bool },
}

impl VerifiedConsultView {
    fn from_context(ctx: &DecisionContext) -> Option<Self> {
        use ironsmith::decisions::context::VerifiedConsultHint;
        let hint = match ctx {
            DecisionContext::Boolean(boolean) => boolean.ui_hints.verified_consult,
            DecisionContext::SelectObjects(objects) => objects.ui_hints.verified_consult,
            _ => None,
        }?;
        Some(match hint {
            VerifiedConsultHint::PeekOffer { cards } => Self::PeekOffer { cards },
            VerifiedConsultHint::RevealPrefix { suggested_count, peeked } => {
                Self::RevealPrefix { suggested_count, peeked }
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct CombatSnapshot {
    pub(super) attackers: Vec<CombatAttackerSnapshot>,
    pub(super) blockers: Vec<CombatBlockerSnapshot>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct CombatAttackerSnapshot {
    pub(super) creature: u64,
    pub(super) target: CombatAttackTargetSnapshot,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum CombatAttackTargetSnapshot {
    Player {
        player: u8,
    },
    Planeswalker {
        object: u64,
    },
    Battle {
        object: u64,
    },
    /// CR 506.4c: the planeswalker or battle it was attacking was removed from
    /// combat; it's still attacking, but not attacking anything.
    Nothing,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct CombatBlockerSnapshot {
    pub(super) blocker: u64,
    pub(super) blocking: u64,
}

/// Public combat information: who attacks what and who blocks whom. Combat
/// state stays populated from declare attackers through the end of combat
/// step, and `end_combat` empties it, so an empty attacker list is treated as
/// no combat.
pub(super) fn combat_snapshot(game: &GameState) -> Option<CombatSnapshot> {
    let combat = game.combat.as_ref()?;
    if combat.attackers.is_empty() {
        return None;
    }
    let attackers = combat
        .attackers
        .iter()
        .map(|attacker| CombatAttackerSnapshot {
            creature: attacker.creature.0,
            target: match attacker.target {
                AttackTarget::Player(player) => {
                    CombatAttackTargetSnapshot::Player { player: player.0 }
                }
                AttackTarget::Planeswalker(object) => {
                    CombatAttackTargetSnapshot::Planeswalker { object: object.0 }
                }
                AttackTarget::Battle(object) => {
                    CombatAttackTargetSnapshot::Battle { object: object.0 }
                }
                AttackTarget::Nothing { .. } => CombatAttackTargetSnapshot::Nothing,
            },
        })
        .collect();
    // Blockers are keyed by attacker in a HashMap; emit them in attacker
    // declaration order so the snapshot is deterministic across seats.
    let mut blockers = Vec::new();
    for attacker in &combat.attackers {
        for blocker in ironsmith::combat_state::get_blockers(combat, attacker.creature) {
            blockers.push(CombatBlockerSnapshot {
                blocker: blocker.0,
                blocking: attacker.creature.0,
            });
        }
    }
    Some(CombatSnapshot {
        attackers,
        blockers,
    })
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct PlanechaseSnapshot {
    pub(super) planar_controller: u8,
    pub(super) planar_controllers: Vec<u8>,
    pub(super) die_roll_cost: u32,
    pub(super) planeswalk_count: u64,
    pub(super) communal_deck: bool,
    pub(super) deck_sizes: Vec<PlanarDeckSizeSnapshot>,
    pub(super) face_up: Vec<PlanarCardSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct GrandMeleeSnapshot {
    pub(super) seats: Vec<u8>,
    pub(super) starting_player_count: usize,
    pub(super) focused_marker: u32,
    pub(super) markers: Vec<GrandMeleeMarkerSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct GrandMeleeMarkerSnapshot {
    pub(super) number: u32,
    pub(super) holder: u8,
    pub(super) status: String,
    pub(super) stack_size: usize,
    pub(super) removal_designations: usize,
    pub(super) normal_turn_pending: bool,
    pub(super) retained_extra_turn_waiting: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct VanguardSnapshot {
    pub(super) cards: Vec<VanguardCardSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ArchenemySnapshot {
    pub(super) variant: String,
    pub(super) archenemies: Vec<u8>,
    pub(super) deck_sizes: Vec<ArchenemyDeckSizeSnapshot>,
    pub(super) face_up: Vec<SchemeCardSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ArchenemyDeckSizeSnapshot {
    pub(super) owner: u8,
    pub(super) size: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct SchemeCardSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) owner: u8,
    pub(super) ongoing: bool,
    pub(super) oracle_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ConspiracySnapshot {
    pub(super) cards: Vec<ConspiracyCardSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ConspiracyCardSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) owner: u8,
    pub(super) face_down: bool,
    pub(super) name: Option<String>,
    pub(super) oracle_text: Option<String>,
    pub(super) agenda_names: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct VanguardCardSnapshot {
    pub(super) owner: u8,
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) hand_modifier: i32,
    pub(super) life_modifier: i32,
    pub(super) oracle_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct PlanarDeckSizeSnapshot {
    pub(super) owner: Option<u8>,
    pub(super) size: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct PlanarCardSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) controller: u8,
    pub(super) oracle_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ManaPoolSnapshot {
    pub(super) white: u64,
    pub(super) blue: u64,
    pub(super) black: u64,
    pub(super) red: u64,
    pub(super) green: u64,
    pub(super) colorless: u64,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct PlayerSnapshot {
    pub(super) id: u8,
    pub(super) name: String,
    pub(super) life: i32,
    pub(super) poison_counters: u32,
    pub(super) counters: Vec<CounterSnapshot>,
    pub(super) mana_pool: ManaPoolSnapshot,
    pub(super) can_view_hand: bool,
    pub(super) can_view_library_top: bool,
    pub(super) hand_size: usize,
    pub(super) library_size: usize,
    pub(super) graveyard_size: usize,
    pub(super) command_size: usize,
    pub(super) ante_size: usize,
    pub(super) hand_cards: Arc<Vec<Arc<HandCardSnapshot>>>,
    /// Current normal-cast previews, kept separate from cached printed card data.
    pub(super) graveyard_cards: Arc<Vec<Arc<ZoneCardSnapshot>>>,
    pub(super) exile_cards: Arc<Vec<Arc<ZoneCardSnapshot>>>,
    pub(super) command_cards: Arc<Vec<Arc<ZoneCardSnapshot>>>,
    pub(super) ante_cards: Arc<Vec<Arc<ZoneCardSnapshot>>>,
    pub(super) sideboard_cards: Arc<Vec<Arc<ZoneCardSnapshot>>>,
    /// Only the currently visible library top, never the rest of the library.
    pub(super) library_cards: Arc<Vec<Arc<ZoneCardSnapshot>>>,
    pub(super) library_top: Option<String>,
    pub(super) library_memory: Vec<LibraryMemoryRow>,
    pub(super) persistent_look_cards: Arc<Vec<Arc<ViewedCardSnapshot>>>,
    pub(super) graveyard_top: Option<String>,
    pub(super) battlefield: Arc<Vec<Arc<PermanentSnapshot>>>,
    pub(super) battlefield_total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct ViewedCardsSnapshot {
    pub(super) inspector_only: bool,
    pub(super) acknowledged: bool,
    pub(super) viewer: u8,
    pub(super) subject: u8,
    pub(super) zone: String,
    pub(super) visibility: String,
    pub(super) cards: Vec<ViewedCardSnapshot>,
    pub(super) card_ids: Vec<u64>,
    pub(super) source: Option<u64>,
    pub(super) description: String,
}

/// A reveal can span several owners or zones. The audit retains the separate
/// openings. Keep every still-relevant card visible through the decision that
/// chooses among them (CR 701.20a), without extending the underlying view.
fn public_revealed_choice(
    game: &GameState,
    decision: Option<&DecisionContext>,
    active: Option<&ActiveViewedCards>,
    openings: &[ActiveViewedCards],
) -> Option<ActiveViewedCards> {
    let DecisionContext::SelectObjects(choice) = decision? else { return None };
    let active = active.filter(|view| view.public && view.source.is_some() && view.source == choice.source)?;
    if openings.len() < 2 { return None; }
    let candidates: HashSet<_> = choice.candidates.iter().map(|candidate| candidate.id).collect();
    let mut combined = None;
    for opening in openings.iter().filter(|view| {
        view.public && view.source == active.source && view.description == active.description
    }) {
        for &id in &opening.cards {
            if candidates.contains(&id) && !active.cards.contains(&id)
                && game.object(id).is_some_and(|card| card.zone == opening.zone && card.owner == opening.subject)
            {
                combined.get_or_insert_with(|| active.clone()).push_unique_card(game, id);
            }
        }
    }
    combined
}

fn include_private_search_views(
    snapshot: &mut Option<ViewedCardsSnapshot>,
    game: &GameState,
    decision: Option<&DecisionContext>,
    perspective: PlayerId,
    inspector_only: bool,
) {
    let Some(DecisionContext::SelectObjects(objects)) = decision else { return };
    if !objects.private_search || (objects.player != perspective
        && game.controlling_player_for(objects.player) != perspective)
    {
        return;
    }

    if let Some(view) = snapshot.as_mut()
        && view.visibility == "private"
        && view.source == super::ui_source_object_id(objects.source)
    {
        view.viewer = perspective.0;
    }

    // Each native inspection window belongs to a single zone.
    // Present all cards the viewer can inspect in this search.
    let mut shown: std::collections::HashSet<_> = snapshot.as_ref()
        .into_iter().flat_map(|view| view.card_ids.iter().copied()).collect();
    for hint in &objects.ui_hints.hidden_card_views {
        if hint.visibility != super::DecisionHiddenCardVisibility::PrivateToDecisionPlayer {
            continue;
        }
        for id in &hint.object_ids {
            let Some(card) = game.object(*id) else { continue };
            if !card.zone.is_hidden()
                || (card.zone == Zone::OutsideGame && objects.player != perspective)
                || !shown.insert(id.0)
            {
                continue;
            }
            let view = snapshot.get_or_insert_with(|| ViewedCardsSnapshot {
                inspector_only,
                acknowledged: false,
                viewer: perspective.0,
                subject: card.owner.0,
                zone: card.zone.to_string(),
                visibility: "private".to_string(),
                cards: Vec::new(),
                card_ids: Vec::new(),
                source: super::ui_source_object_id(objects.source),
                description: hint.description.clone(),
            });
            if view.visibility != "private" || view.source != super::ui_source_object_id(objects.source) {
                continue;
            }
            if view.zone != card.zone.to_string() {
                view.zone = "multiple zones".to_owned();
            }
            view.card_ids.push(id.0);
            view.cards.push(viewed_card_snapshot(card));
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct LibraryMemoryRow {
    pub(super) name: String,
    pub(super) count: usize,
    pub(super) position: Option<usize>,
    pub(super) range_start: Option<usize>,
    pub(super) range_end: Option<usize>,
    pub(super) id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct ViewedCardSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) oracle_text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) owner: Option<u8>,
    /// The zone the card is in now, so the UI can mark that zone as looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) zone: Option<String>,
    /// Library cards only: how many cards sit above it (0 is the top).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) position: Option<usize>,
}

fn resolve_viewed_card(
    game: &GameState,
    id: ObjectId,
    stable_id: StableId,
    view_zone: Zone,
) -> Option<ViewedCardSnapshot> {
    if view_zone == Zone::Battlefield
        && let Some((physical, zone)) = game.hidden_card_physical_object(id)
        && zone == view_zone && physical.stable_id == stable_id && !game.is_hidden_card_placeholder(id)
    {
        let mut card = if game.physical_card_is_face_down(id) {
            inspected_face_snapshot(physical)
        } else {
            viewed_card_snapshot(physical)
        };
        card.zone = Some(super::decision_zone_name(zone));
        return Some(card);
    }
    let current = game.find_object_by_stable_id(stable_id)
        .or_else(|| game.object(id).map(|_| id))
        .or_else(|| game.find_object_by_stable_id(StableId::from_raw(id.0)));
    if let Some(current) = current
        && let Some(object) = game.object(current)
    {
        // A search view can follow a revealed card to a public zone, but
        // cannot associate its former identity with a shuffled pile member.
        if current != id && game.is_in_shuffled_exile_pile(current) {
            return None;
        }
        if current == id && object.zone == view_zone
            && view_zone == Zone::Stack
            && game.is_face_down(current) && !game.is_hidden_card_placeholder(current)
        {
            return Some(inspected_face_snapshot(object));
        }
        return Some(viewed_card_snapshot(object));
    }
    Some(ViewedCardSnapshot {
        id: id.0,
        stable_id: stable_id.0.0,
        name: format!("Card #{}", id.0),
        oracle_text: String::new(),
        owner: None,
        zone: None,
        position: None,
    })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct HandManaCostSnapshot {
    pub(super) id: u64,
    pub(super) name: String,
    pub(super) mana_cost: String,
}

// Derive prices only for cards already admitted by the hand visibility boundary.
// Keep raw hand frames cached: a cost modifier can change without touching any
// hand object, and printed mana cost still determines colors and mana value.
fn hand_mana_cost_previews(
    game: &GameState,
    caster: PlayerId,
    visible_cards: &[Arc<HandCardSnapshot>],
) -> Vec<HandManaCostSnapshot> {
    visible_cards
        .iter()
        .filter_map(|card| {
            let object = game.object(ObjectId(card.id))?;
            if object.zone != Zone::Hand || object.card_types.contains(&CardType::Land) {
                return None;
            }
            let printed = object.mana_cost.as_ref()?;
            let cost =
                ironsmith::decision::calculate_effective_mana_cost(game, caster, object, printed);
            let text = cost.to_oracle();
            Some(HandManaCostSnapshot {
                id: card.id,
                name: card.name.clone(),
                mana_cost: if text.is_empty() { "{0}".into() } else { text },
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct HandCardSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) name: String,
    pub(super) mana_cost: Option<String>,
    pub(super) color_identity: Vec<&'static str>,
    pub(super) oracle_text: String,
    pub(super) power_toughness: Option<String>,
    pub(super) loyalty: Option<u32>,
    pub(super) defense: Option<u32>,
    pub(super) card_types: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct ZoneCardSnapshot {
    pub(super) id: u64,
    pub(super) stable_id: u64,
    pub(super) face_down: bool,
    pub(super) name: String,
    pub(super) mana_cost: Option<String>,
    /// Absent for a card hidden from this perspective, so it reads as unknown
    /// rather than colorless.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) color_identity: Option<Vec<&'static str>>,
    pub(super) oracle_text: String,
    pub(super) power_toughness: Option<String>,
    pub(super) loyalty: Option<u32>,
    pub(super) defense: Option<u32>,
    pub(super) card_types: Vec<String>,
    pub(super) counter_signature: String,
    pub(super) counters: Vec<CounterSnapshot>,
    pub(super) show_in_pseudo_hand: bool,
    pub(super) pseudo_hand_glow_kind: Option<String>,
}

impl GameSnapshot {
    pub(super) fn include_payment_disclosure(
        &mut self, game: &GameState, view: &ActiveViewedCards, cache: &SnapshotObjectViewCache,
    ) {
        let Some(player) = self.players.iter_mut().find(|player| player.id == view.subject.0) else { return; };
        if matches!(view.zone, Zone::Battlefield | Zone::Exile) && view.public {
            let mut looks = player.persistent_look_cards.as_ref().clone();
            for id in &view.cards {
                let Some(object) = game.object(*id) else { continue; };
                if game.is_hidden_card_placeholder(*id) || looks.iter().any(|held| held.id == id.0) { continue; }
                // Inspect the disclosed face without removing the live 2/2
                // face-down overlay or granting any of its printed abilities.
                let card = if game.is_face_down(*id) {
                    inspected_face_snapshot(object)
                } else {
                    viewed_card_snapshot(object)
                };
                looks.push(Arc::new(card));
            }
            player.persistent_look_cards = Arc::new(looks);
            return;
        }
        let disclosed = cache.hand_cards(game, view.subject, PlayerId::from_index(self.perspective), Some(view), 1);
        if disclosed.is_empty() { return; }
        let mut cards = player.hand_cards.as_ref().clone();
        for card in disclosed.iter() {
            if !cards.iter().any(|known| known.id == card.id) { cards.push(card.clone()); }
        }
        if let Some(owner) = game.player(view.subject) {
            cards.sort_by_key(|card| owner.hand.iter().position(|id| id.0 == card.id));
        }
        player.hand_cards = Arc::new(cards);
        player.can_view_hand = true;
    }

    #[cfg(test)]
    pub(super) fn from_game(
        game: &GameState,
        perspective: PlayerId,
        decision: Option<&DecisionContext>,
        mana_payment: Option<ManaPaymentView>,
        game_over: Option<&GameResult>,
        pending_cast_stack_id: Option<ObjectId>,
        resolving_stack_object: Option<super::StackObjectSnapshot>,
        battlefield_transitions: Vec<BattlefieldTransitionSnapshot>,
        viewed_cards: Option<&ActiveViewedCards>,
        cancelable: bool,
        undo_land_stable_id: Option<u64>,
        snapshot_id: u64,
    ) -> Self {
        let object_view_cache = SnapshotObjectViewCache::default();
        Self::from_game_with_object_view_cache(
            game,
            perspective,
            decision,
            mana_payment,
            game_over,
            pending_cast_stack_id,
            resolving_stack_object,
            battlefield_transitions,
            viewed_cards,
            cancelable,
            undo_land_stable_id,
            snapshot_id,
            &object_view_cache,
        )
    }

    #[cfg(test)]
    pub(super) fn from_game_with_object_view_cache(
        game: &GameState,
        perspective: PlayerId,
        decision: Option<&DecisionContext>,
        mana_payment: Option<ManaPaymentView>,
        game_over: Option<&GameResult>,
        pending_cast_stack_id: Option<ObjectId>,
        resolving_stack_object: Option<super::StackObjectSnapshot>,
        battlefield_transitions: Vec<BattlefieldTransitionSnapshot>,
        viewed_cards: Option<&ActiveViewedCards>,
        cancelable: bool,
        undo_land_stable_id: Option<u64>,
        snapshot_id: u64,
        object_view_cache: &SnapshotObjectViewCache,
    ) -> Self {
        Self::from_game_with_object_view_cache_during_action(
            game, perspective, decision, mana_payment, game_over, pending_cast_stack_id,
            resolving_stack_object, battlefield_transitions, viewed_cards, &[], cancelable,
            undo_land_stable_id, snapshot_id, object_view_cache, Default::default(),
        )
    }

    pub(super) fn from_game_with_object_view_cache_during_action(
        game: &GameState,
        perspective: PlayerId,
        decision: Option<&DecisionContext>,
        mana_payment: Option<ManaPaymentView>,
        game_over: Option<&GameResult>,
        pending_cast_stack_id: Option<ObjectId>,
        resolving_stack_object: Option<super::StackObjectSnapshot>,
        battlefield_transitions: Vec<BattlefieldTransitionSnapshot>,
        viewed_cards: Option<&ActiveViewedCards>,
        openings: &[ActiveViewedCards],
        cancelable: bool,
        undo_land_stable_id: Option<u64>,
        snapshot_id: u64,
        object_view_cache: &SnapshotObjectViewCache,
        top_visibility: super::StaticLibraryTopVisibilityWindow<'_>,
    ) -> Self {
        let stack_viewed_cards = super::stack_revealed_view(game);
        // A source snapshot grants ongoing inspection while its entry is on
        // the stack. It does not execute a new reveal or look instruction.
        let inspector_only = viewed_cards.is_none() && stack_viewed_cards.is_some();
        let revealed_choice = public_revealed_choice(game, decision, viewed_cards, openings);
        let viewed_cards = revealed_choice.as_ref().or(viewed_cards).or(stack_viewed_cards.as_ref());
        let mut protected_ids = protected_object_ids_for_decision(decision);
        if cancelable && let Some(stable_id) = undo_land_stable_id {
            protected_ids.extend(game.battlefield.iter().copied().filter(|id| {
                game.object(*id).is_some_and(|object| object.stable_id.0.0 == stable_id)
            }));
        }
        let mut characteristic_ids = Vec::new();
        characteristic_ids.extend(game.stack.iter().map(|entry| entry.object_id));
        if let Some(stack_id) = pending_cast_stack_id {
            characteristic_ids.push(stack_id);
        }
        characteristic_ids.sort_unstable();
        characteristic_ids.dedup();
        game.prewarm_calculated_characteristics(&characteristic_ids);
        object_view_cache
            .groups
            .borrow_mut()
            .update(game, &protected_ids, object_view_cache);
        object_view_cache
            .hands
            .borrow_mut()
            .retain(|owner, _| game.players.iter().any(|player| player.id == *owner));
        object_view_cache.hand_prices.borrow_mut()
            .retain(|owner, _| game.players.iter().any(|player| player.id == *owner));
        object_view_cache
            .zones
            .borrow_mut()
            .retain(|(owner, _), _| game.players.iter().any(|player| player.id == *owner));
        object_view_cache
            .looks
            .borrow_mut()
            .retain(|(owner, _), _| game.players.iter().any(|player| player.id == *owner));
        object_view_cache
            .combined_looks
            .borrow_mut()
            .retain(|owner, _| game.players.iter().any(|player| player.id == *owner));
        let potential_grants = object_view_cache.grant_sources.borrow_mut().update(game);
        let active_grants = std::cell::OnceCell::new();
        if !potential_grants {
            let _ = active_grants.set(Vec::new());
        }
        let players = game
            .players
            .iter()
            .map(|p| {
                let (battlefield, battlefield_total) =
                    object_view_cache.groups.borrow().for_player(p.id);
                let is_perspective_player = p.id == perspective;
                let controls_player = game.controlling_player_for(p.id) == perspective;
                let visible_hand_view = viewed_cards.filter(|view| {
                    view.zone == Zone::Hand
                        && view.subject == p.id
                        && (view.public
                            || view.viewer == perspective
                            || game.controlling_player_for(view.viewer) == perspective)
                });
                let (can_view_library_top, hand_revealed_by_static) = object_view_cache
                    .groups
                    .borrow()
                    .visibility_for_player(game, perspective, p.id);
                let can_view_library_top = can_view_library_top && top_visibility.allows(game, p.id);
                let can_view_hand = is_perspective_player
                    || controls_player
                    || game.can_review_teammate_hand(perspective, p.id)
                    || visible_hand_view.is_some()
                    || hand_revealed_by_static;

                // Only ongoing permissions belong here; resolution views have their own lifetime.
                let persistent_look_cards = object_view_cache.persistent_look_cards(
                    game,
                    p.id,
                    perspective,
                    can_view_library_top,
                    hand_revealed_by_static,
                );
                let hand_cards = object_view_cache.hand_cards(
                    game, p.id, perspective, visible_hand_view,
                    if is_perspective_player || controls_player
                        || game.can_review_teammate_hand(perspective, p.id) || hand_revealed_by_static
                    { 2 } else if can_view_hand { 1 } else { 0 },
                );
                PlayerSnapshot {
                    persistent_look_cards,
                    can_view_hand: can_view_hand || !hand_cards.is_empty(),
                    can_view_library_top,
                    hand_cards,
                    graveyard_cards: object_view_cache.zone_cards(
                        game,
                        p.id,
                        perspective,
                        Zone::Graveyard,
                        viewed_cards,
                        &active_grants,
                        potential_grants,
                    ),
                    exile_cards: object_view_cache.zone_cards(
                        game,
                        p.id,
                        perspective,
                        Zone::Exile,
                        viewed_cards,
                        &active_grants,
                        potential_grants,
                    ),
                    command_cards: object_view_cache.zone_cards(
                        game,
                        p.id,
                        perspective,
                        Zone::Command,
                        viewed_cards,
                        &active_grants,
                        potential_grants,
                    ),
                    ante_cards: object_view_cache.zone_cards(
                        game,
                        p.id,
                        perspective,
                        Zone::Ante,
                        viewed_cards,
                        &active_grants,
                        potential_grants,
                    ),
                    sideboard_cards: object_view_cache.zone_cards(
                        game,
                        p.id,
                        perspective,
                        Zone::OutsideGame,
                        viewed_cards,
                        &active_grants,
                        potential_grants,
                    ),
                    library_cards: Arc::new(if can_view_library_top {
                        p.library
                            .last()
                            .and_then(|id| game.object(*id))
                            .map(|object| {
                                vec![Arc::new(build_zone_card_snapshot_with_visibility(
                                    game,
                                    perspective,
                                    object,
                                    Zone::Library,
                                    Some(&active_grants),
                                    true,
                                ))]
                            })
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    }),
                    library_memory: Vec::new(),
                    library_top: can_view_library_top
                        .then(|| {
                            p.library
                                .last()
                                .and_then(|id| game.object(*id))
                                .map(|o| o.name.to_string())
                        })
                        .flatten(),
                    graveyard_top: p
                        .graveyard
                        .last()
                        .and_then(|id| game.object(*id))
                        .map(|o| o.name.to_string()),
                    battlefield,
                    battlefield_total,
                    id: p.id.0,
                    name: p.name.clone(),
                    life: p.life,
                    poison_counters: p.poison_counters,
                    counters: p
                        .counter_types_with_counters()
                        .into_iter()
                        .map(|kind| CounterSnapshot {
                            kind: kind.description().into_owned(),
                            amount: p.counter_count(kind),
                        })
                        .collect(),
                    mana_pool: ManaPoolSnapshot {
                        white: p.mana_pool.white.min(crate::MAX_JS_SAFE_MANA),
                        blue: p.mana_pool.blue.min(crate::MAX_JS_SAFE_MANA),
                        black: p.mana_pool.black.min(crate::MAX_JS_SAFE_MANA),
                        red: p.mana_pool.red.min(crate::MAX_JS_SAFE_MANA),
                        green: p.mana_pool.green.min(crate::MAX_JS_SAFE_MANA),
                        colorless: p.mana_pool.colorless.min(crate::MAX_JS_SAFE_MANA),
                    },
                    hand_size: p.hand.len(),
                    library_size: p.library.len(),
                    graveyard_size: p.graveyard.len(),
                    command_size: object_view_cache
                        .zone_cards(
                            game,
                            p.id,
                            perspective,
                            Zone::Command,
                            viewed_cards,
                            &active_grants,
                            potential_grants,
                        )
                        .len(),
                    ante_size: object_view_cache
                        .zone_cards(
                            game,
                            p.id,
                            perspective,
                            Zone::Ante,
                            viewed_cards,
                            &active_grants,
                            potential_grants,
                        )
                        .len(),
                }
            })
            .collect();
        let zone_transitions = zone_transition_snapshots(game, perspective, viewed_cards);
        let effect_events = effect_event_snapshots(game);
        let planechase = game.planechase.as_ref().map(|state| {
            let communal_deck = state.communal_deck.is_some();
            let deck_sizes = if let Some(deck) = state.communal_deck.as_ref() {
                vec![PlanarDeckSizeSnapshot {
                    owner: None,
                    size: deck.len(),
                }]
            } else {
                game.turn_store
                    .turn_order
                    .iter()
                    .map(|player| PlanarDeckSizeSnapshot {
                        owner: Some(player.0),
                        size: state.decks.get(player).map_or(0, Vec::len),
                    })
                    .collect()
            };
            let face_up = state
                .face_up
                .iter()
                .filter_map(|id| {
                    let object = game.object(*id)?;
                    let kind = match state.card_kinds.get(id)? {
                        ironsmith::game_state::PlanarCardKind::Plane => "plane",
                        ironsmith::game_state::PlanarCardKind::Phenomenon => "phenomenon",
                    };
                    Some(PlanarCardSnapshot {
                        id: id.0,
                        stable_id: object.stable_id.0.0,
                        name: object.name.to_string(),
                        kind: kind.to_string(),
                        controller: state
                            .face_up_controllers
                            .get(id)
                            .copied()
                            .unwrap_or(state.planar_controller)
                            .0,
                        oracle_text: object.compiled_card_text.to_string(),
                    })
                })
                .collect();
            PlanechaseSnapshot {
                planar_controller: state.planar_controller.0,
                planar_controllers: game
                    .planar_controllers()
                    .into_iter()
                    .map(|player| player.0)
                    .collect(),
                die_roll_cost: state
                    .voluntary_rolls_this_turn
                    .get(&state.planar_controller)
                    .copied()
                    .unwrap_or(0),
                planeswalk_count: state.planeswalk_count,
                communal_deck,
                deck_sizes,
                face_up,
            }
        });
        let vanguard = game.vanguard.as_ref().map(|state| {
            let mut cards = state
                .cards
                .iter()
                .filter_map(|(owner, id)| {
                    let object = game.object(*id)?;
                    Some(VanguardCardSnapshot {
                        owner: owner.0,
                        id: id.0,
                        stable_id: object.stable_id.0.0,
                        name: object.name.to_string(),
                        hand_modifier: object.hand_modifier,
                        life_modifier: object.life_modifier,
                        oracle_text: object.compiled_card_text.to_string(),
                    })
                })
                .collect::<Vec<_>>();
            cards.sort_by_key(|card| card.owner);
            VanguardSnapshot { cards }
        });
        let archenemy = game.archenemy.as_ref().map(|state| {
            let variant = match state.variant {
                ironsmith::game_state::ArchenemyVariant::Default => "default",
                ironsmith::game_state::ArchenemyVariant::SupervillainRumble => {
                    "supervillain_rumble"
                }
                ironsmith::game_state::ArchenemyVariant::Commander => "commander",
            }
            .to_string();
            let mut archenemies = state
                .archenemies
                .iter()
                .map(|player| player.0)
                .collect::<Vec<_>>();
            archenemies.sort_unstable();
            let mut deck_sizes = state
                .scheme_decks
                .iter()
                .map(|(owner, deck)| ArchenemyDeckSizeSnapshot {
                    owner: owner.0,
                    size: deck.len(),
                })
                .collect::<Vec<_>>();
            deck_sizes.sort_by_key(|deck| deck.owner);
            let face_up = state
                .face_up
                .iter()
                .filter_map(|id| {
                    let object = game.object(*id)?;
                    Some(SchemeCardSnapshot {
                        id: id.0,
                        stable_id: object.stable_id.0.0,
                        name: object.name.to_string(),
                        owner: object.owner.0,
                        ongoing: object
                            .supertypes
                            .contains(&ironsmith::types::Supertype::Ongoing),
                        oracle_text: object.compiled_card_text.to_string(),
                    })
                })
                .collect();
            ArchenemySnapshot {
                variant,
                archenemies,
                deck_sizes,
                face_up,
            }
        });
        let conspiracy = game.conspiracy.as_ref().map(|state| {
            let mut cards = state
                .cards
                .iter()
                .flat_map(|(owner, objects)| {
                    objects.iter().filter_map(|object_id| {
                        let object = game.object(*object_id)?;
                        let face_down = state.face_down.contains(object_id);
                        let visible = game.physical_card_viewable_by(*object_id, perspective);
                        Some(ConspiracyCardSnapshot {
                            id: object_id.0,
                            stable_id: object.stable_id.0.0,
                            owner: owner.0,
                            face_down,
                            name: visible.then(|| object.name.to_string()),
                            oracle_text: visible.then(|| object.compiled_card_text.to_string()),
                            agenda_names: game.agenda_names_for(perspective, *object_id)
                                .map(<[String]>::to_vec),
                        })
                    })
                })
                .collect::<Vec<_>>();
            cards.sort_by_key(|card| (card.owner, card.id));
            ConspiracySnapshot { cards }
        });
        let grand_melee = game.grand_melee().map(|state| GrandMeleeSnapshot {
            seats: state.seats().iter().map(|player| player.0).collect(),
            starting_player_count: state.starting_player_count(),
            focused_marker: state.focused_marker(),
            markers: game
                .grand_melee_marker_views()
                .into_iter()
                .map(|marker| GrandMeleeMarkerSnapshot {
                    number: marker.number,
                    holder: marker.holder.0,
                    status: match marker.status {
                        ironsmith::GrandMeleeMarkerStatus::Active => "active",
                        ironsmith::GrandMeleeMarkerStatus::Waiting => "waiting",
                    }
                    .to_string(),
                    stack_size: marker.stack_size,
                    removal_designations: marker.removal_designations,
                    normal_turn_pending: marker.normal_turn_pending,
                    retained_extra_turn_waiting: marker.retained_extra_turn_waiting,
                })
                .collect(),
        });

        let mut stack_preview: Vec<String> = game
            .stack
            .iter()
            .rev()
            .map(|entry| {
                game.object(entry.object_id)
                    .map(|obj| obj.name.to_string())
                    .or_else(|| entry.source_name.clone())
                    .unwrap_or_else(|| format!("Object#{}", entry.object_id.0))
            })
            .collect();
        let mut stack_objects: Vec<super::StackObjectSnapshot> = game
            .stack
            .iter()
            .rev()
            .map(|entry| super::build_stack_object_snapshot(game, perspective, viewed_cards, entry))
            .collect();
        let mut stack_size = game.stack.len();

        if let Some(stack_id) = pending_cast_stack_id
            && !game
                .stack
                .iter()
                .any(|entry| !entry.is_ability && entry.object_id == stack_id)
            && let Some(obj) = game.object(stack_id)
        {
            stack_preview.insert(0, obj.name.to_string());
            let pending_effect_text = {
                let lines: Vec<_> = obj
                    .compiled_card_text
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .collect();
                if lines.is_empty() {
                    None
                } else {
                    Some(lines.join("; "))
                }
            };
            stack_objects.insert(
                0,
                super::StackObjectSnapshot {
                    owner: Some(obj.owner.0),
                    source_kind: None,
                    id: stack_id.0,
                    inspect_object_id: Some(stack_id.0),
                    target_object_id: Some(stack_id.0),
                    stable_id: Some(obj.stable_id.0.0),
                    source_stable_id: None,
                    controller: game.current_controller(stack_id).unwrap_or(obj.owner).0,
                    name: obj.name.to_string(),
                    mana_cost: obj.mana_cost.as_ref().map(|mc| mc.to_oracle()),
                    colors: Some(color_names(
                        game.current_characteristics(stack_id)
                            .map(|chars| chars.colors)
                            .unwrap_or_else(|| obj.colors()),
                    )),
                    effect_text: pending_effect_text,
                    ability_kind: None,
                    ability_text: None,
                    source_ability_text: None,
                    automation_identity: None,
                    targets: Vec::new(),
                },
            );
            stack_size += 1;
        }
        Self {
            snapshot_id,
            duel_ai_seat: None,
            perspective: perspective.0,
            priority_policies: Vec::new(),
            pass_intents: Vec::new(),
            sticker_sheets: Vec::new(),
            loop_shortcut: None,
            loop_offer: None,
            loop_serial: game.loop_shortcut_serial(),
            turn_number: game.turn.turn_number,
            active_player_turn: game.turns_taken_by(game.turn.active_player).max(1),
            storm_count: game.turn_store.turn_history.total_spells_cast_this_turn(),
            active_player: game.turn.active_player.0,
            active_players: game
                .active_players()
                .into_iter()
                .map(|player| player.0)
                .collect(),
            priority_player: game.turn.priority_player.map(|p| p.0),
            priority_team_players: game
                .priority_team_players()
                .into_iter()
                .map(|player| player.0)
                .collect(),
            phase: game.turn.phase.to_string(),
            step: game.turn.step.map(|step| step.to_string()),
            combat_damage_step: None,
            stack_size,
            subgame_depth: game.subgame_depth(),
            subgame_starting_procedure_pending: game.subgame_starting_procedure_pending(),
            stack_preview,
            stack_objects,
            resolving_stack_object,
            battlefield_size: game.battlefield.len(),
            exile_size: game.exile.len(),
            players,
            planechase,
            combat: combat_snapshot(game),
            vanguard,
            archenemy,
            conspiracy,
            grand_melee,
            battlefield_transitions,
            zone_transitions,
            effect_events,
            public_card_reveals: game.public_card_reveals().map(|reveal| PublicCardRevealSnapshot {
                player: reveal.player.0,
                stable_id: reveal.stable_id.0.0,
                name: reveal.name.clone(),
            }).collect(),
            crypto_requirements: Vec::new(),
            viewed_cards: {
                let mut snapshot = viewed_cards
                    .filter(|view| {
                        view.public
                            || view.viewer == perspective
                            || (view.zone != Zone::OutsideGame
                                && game.controlling_player_for(view.viewer) == perspective)
                    })
                    .and_then(|view| {
                        let cards: Vec<_> = view.cards.iter().enumerate().filter_map(|(index, id)| {
                            resolve_viewed_card(game, *id, view.stable_id_at(index, *id), view.zone)
                        }).collect();
                        if cards.is_empty() && !view.cards.is_empty() {
                            return None;
                        }
                        Some(ViewedCardsSnapshot {
                            inspector_only,
                            acknowledged: view
                                .acknowledged_by
                                .iter()
                                .any(|player| game.controlling_player_for(*player) == perspective),
                            viewer: view.viewer.0,
                            subject: view.subject.0,
                            zone: view.zone.to_string(),
                            visibility: if view.public {
                                "public".to_string()
                            } else {
                                "private".to_string()
                            },
                            card_ids: cards.iter().map(|card| card.id).collect(),
                            cards,
                            source: super::ui_source_object_id(view.source),
                            description: view.description.clone(),
                        })
                    });
                if let Some(view) = snapshot.as_mut()
                    && revealed_choice.is_some()
                    && let Some(first) = view.cards.first()
                    && view.cards.iter().any(|card| card.zone != first.zone)
                {
                    view.zone = "multiple zones".to_owned();
                }
                include_private_search_views(&mut snapshot, game, decision, perspective, inspector_only);
                snapshot
            },
            decision: decision.map(|ctx| {
                DecisionView::from_context(
                    game,
                    ctx,
                    perspective,
                    viewed_cards,
                    undo_land_stable_id,
                )
            }),
            verified_consult: decision.and_then(VerifiedConsultView::from_context),
            mana_payment,
            game_over: game_over.map(|r| GameOverView::from_result(game, r)),
            cancelable,
            undo_land_stable_id,
        }
    }
}

/// A Room with both doors locked has no name (CR 709.5). Show its printed
/// halves so the client can identify the card and its art.
fn permanent_display_name(game: &GameState, id: ObjectId, name: String) -> String {
    if !name.is_empty() {
        return name;
    }
    ironsmith::special_actions::fully_locked_room_display_name(game, id).unwrap_or(name)
}

pub(super) fn build_object_details_snapshot(
    game: &GameState,
    id: ObjectId,
    definition: Option<&CardDefinition>,
) -> Option<ObjectDetailsSnapshot> {
    let obj = game.object(id)?;
    let face_down_in_play = matches!(obj.zone, Zone::Battlefield | Zone::Stack) && game.is_face_down(id);
    // The inspector admits only entitled viewers for a face-down conspiracy.
    // Show them the printed face even though it has no characteristics in play.
    let current = (!game.is_face_down_conspiracy(id))
        .then(|| game.current_characteristics(id))
        .flatten();
    let current_name = current.as_ref()
        .map(|chars| chars.name.to_string())
        .unwrap_or_else(|| obj.name.to_string());
    let current_name = permanent_display_name(game, id, current_name);
    let current_controller = game.current_controller(id).unwrap_or(obj.owner);
    let current_supertypes = current.as_ref()
        .map(|chars| chars.supertypes.to_vec())
        .unwrap_or_else(|| obj.supertypes.to_vec());
    let current_card_types = current.as_ref()
        .map(|chars| chars.card_types.to_vec())
        .unwrap_or_else(|| obj.card_types.to_vec());
    let current_subtypes = current.as_ref()
        .map(|chars| chars.subtypes.to_vec())
        .unwrap_or_else(|| obj.subtypes.to_vec());
    let (power, toughness) = snapshot_power_toughness(
        obj,
        current.as_ref().filter(|_| obj.zone == Zone::Battlefield),
    );
    let counters = counter_snapshots_for_object(obj);
    let printed_compiled_text =
        ironsmith::runtime_display::compiled_text_lines(&obj.to_card_definition());

    let type_line =
        format_type_line_parts(&current_supertypes, &current_card_types, &current_subtypes);
    let (type_line_display, type_line_badges) = format_type_line_display_parts(
        &current_supertypes,
        &current_card_types,
        &current_subtypes,
        &obj.subtypes,
    );

    let abilities = if face_down_in_play {
        // A printed ability label can describe other abilities the hidden card
        // has. For example, disguise grants only ward to the face-down spell.
        current.iter().flat_map(|chars| chars.abilities.iter())
            .map(ironsmith::runtime_display::ability_surface_text).collect()
    } else if let Some(current) = current
        .as_ref()
        .filter(|_| obj.zone == Zone::Battlefield)
    {
        current_ability_surface_texts_for_battlefield(game, obj, Some(current))
    } else {
        let current_abilities = current
            .as_ref()
            .map(|current| current.abilities.to_vec())
            .unwrap_or_else(|| obj.abilities_vec());
        ironsmith::runtime_display::object_ability_surface_texts(
            obj,
            &current_abilities,
            definition,
        )
    };
    // Ability labels are not the complete text box: spells also have effect
    // text, and cards can have alternative casting instructions. Use the
    // layered rules surface, preserving copies and actual ability loss.
    let compiled_text = if let Some(current) = current.as_ref() {
        if current.abilities.as_slice() == obj.abilities.as_slice() {
            // The card text covers only the half first unlocked; a fully
            // unlocked Room has both halves' rules (CR 709.5).
            let other_half = obj.split_combined.as_ref()
                .filter(|_| game.is_room_fully_unlocked(id)
                    && !current.compiled_card_text.is_empty()
                    && current.compiled_card_text == obj.compiled_card_text)
                .map(|combined| combined.other_half_compiled_text.as_ref())
                .unwrap_or_default();
            let lines = current
                .compiled_card_text
                .lines()
                .chain(other_half.lines())
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>();
            if lines.is_empty() && current.compiled_card_text == obj.compiled_card_text {
                printed_compiled_text
            } else {
                lines
            }
        } else {
            // An empty surface here is real ability loss, not a request to
            // restore the original card's rules through the printed fallback.
            current_ability_surface_texts_for_battlefield(game, obj, Some(current))
        }
    } else {
        printed_compiled_text
    };
    let oracle_text = compiled_text.join("\n");

    // Use the same identities as stack entries, including the retained activated
    // definition so preferences survive payment, modal selection and copying.
    let live_abilities = current.as_ref().map(|chars| chars.abilities.to_vec())
        .unwrap_or_else(|| obj.abilities_vec());
    let ability_lines = object_ability_lines(game, obj, current.as_ref(), &live_abilities);
    let ability_preferences = live_abilities.iter().enumerate().filter_map(|(index, ability)| {
        use ironsmith::ability::{AbilityKind, ActivatedAbilityRuntimeExt};
        let (kind, identity) = match &ability.kind {
            AbilityKind::Triggered(triggered) => ("Triggered",
                super::stack_snapshots::triggered_automation_identity(Some(&triggered.effects),
                    Some(ironsmith::triggers::compute_trigger_identity(triggered)))?),
            AbilityKind::Activated(activated)
                if !activated.is_runtime_mana_ability(game, obj.id, current_controller) => {
                ("Activated", super::stack_snapshots::activated_automation_identity(
                    activated, index,
                ))
            }
            _ => return None,
        };
        Some(serde_json::json!({
            "name": current_name,
            "controller": current_controller.0,
            "source_stable_id": obj.stable_id.0.0,
            "ability_kind": kind,
            "automation_identity": identity,
            "source_ability_text": ironsmith::runtime_display::ability_surface_text(ability),
        }))
    }).collect();

    Some(ObjectDetailsSnapshot {
        id: obj.id.0,
        stable_id: obj.stable_id.0.0,
        name: current_name,
        kind: obj.kind.to_string(),
        zone: zone_label(obj.zone),
        owner: obj.owner.0,
        controller: current_controller.0,
        type_line,
        type_line_display,
        type_line_badges,
        // A permanent's current mana cost (CR 709.5: a locked Room door has
        // none) comes from its calculated characteristics.
        mana_cost: match current.as_ref().filter(|_| obj.zone == Zone::Battlefield) {
            Some(chars) => chars.mana_cost.as_deref().map(|cost| cost.to_oracle()),
            None => obj.mana_cost.as_ref().map(|cost| cost.to_oracle()),
        },
        color_identity: if face_down_in_play { Vec::new() } else { color_identity_codes(game, obj) },
        colors: color_names(
            current.as_ref().map(|chars| chars.colors).unwrap_or_else(|| obj.colors()),
        ),
        characteristic_signature: object_characteristic_signature(game, obj, false),
        oracle_text,
        power,
        toughness,
        base_power: current.as_ref().and_then(|chars| chars.base_power),
        base_toughness: current.as_ref().and_then(|chars| chars.base_toughness),
        loyalty: obj.loyalty(),
        tapped: game.is_tapped(obj.id),
        counters,
        compiled_text,
        abilities,
        ability_lines,
        has_granted_abilities: current.as_ref().is_some_and(|c| c.abilities.has_granted_abilities()),
        ability_preferences,
        chosen_values: public_chosen_values(game, obj.id),
        chosen_color: game
            .chosen_color(obj.id)
            .map(|color| color.name().to_string()),
        // The definition contains the underlying registry card ID even when
        // the displayed name and rules text have been overwritten by morph.
        raw_compilation: if face_down_in_play { String::new() } else { format!("{:#?}", obj.to_card_definition()) },
        semantic_score: CardRegistry::generated_parser_semantic_score(obj.name.as_str()),
    })
}

fn format_type_line_parts(
    supertypes: &[ironsmith::types::Supertype],
    card_types: &[ironsmith::types::CardType],
    subtypes: &[ironsmith::types::Subtype],
) -> String {
    let mut left = Vec::new();
    left.extend(supertypes.iter().map(|value| crate::type_labels::supertype_label(value)));
    left.extend(card_types.iter().map(|value| crate::type_labels::card_type_label(value)));

    let mut type_line = left.join(" ");
    if !subtypes.is_empty() {
        let subtypes = subtypes
            .iter()
            .map(|value| crate::type_labels::subtype_label(value))
            .collect::<Vec<_>>()
            .join(" ");
        if type_line.is_empty() {
            type_line = subtypes;
        } else {
            type_line.push_str(" - ");
            type_line.push_str(&subtypes);
        }
    }

    // A permanent can lose every card type (March of the Machines' Sol Ring
    // after Neurok Transmuter says it isn't an artifact). Name what it is.
    if type_line.is_empty() {
        "Permanent".to_string()
    } else {
        type_line
    }
}

fn format_type_line_display_parts(
    supertypes: &[ironsmith::types::Supertype],
    card_types: &[ironsmith::types::CardType],
    subtypes: &[ironsmith::types::Subtype],
    printed_subtypes: &[ironsmith::types::Subtype],
) -> (String, Vec<String>) {
    if object_has_all_creature_types(card_types, subtypes) {
        let display_subtypes =
            compact_all_creature_type_display_subtypes(printed_subtypes, subtypes);
        return (
            format_type_line_parts(supertypes, card_types, &display_subtypes),
            vec!["All creature types".to_string()],
        );
    }

    (
        format_type_line_parts(supertypes, card_types, subtypes),
        Vec::new(),
    )
}

fn object_has_all_creature_types(
    card_types: &[ironsmith::types::CardType],
    subtypes: &[ironsmith::types::Subtype],
) -> bool {
    let can_have_creature_types = card_types
        .iter()
        .any(|card_type| matches!(card_type, CardType::Creature | CardType::Kindred));
    can_have_creature_types
        && Subtype::all_creature_types()
            .iter()
            .all(|subtype| subtypes.contains(subtype))
}

fn compact_all_creature_type_display_subtypes(
    printed_subtypes: &[ironsmith::types::Subtype],
    current_subtypes: &[ironsmith::types::Subtype],
) -> Vec<ironsmith::types::Subtype> {
    let mut display_subtypes = Vec::new();
    for subtype in printed_subtypes.iter().chain(
        current_subtypes
            .iter()
            .filter(|subtype| !subtype.is_creature_type()),
    ) {
        if current_subtypes.contains(subtype) && !display_subtypes.contains(subtype) {
            display_subtypes.push(*subtype);
        }
    }
    display_subtypes
}

fn zone_label(zone: Zone) -> String {
    match zone {
        Zone::Library => "library",
        Zone::Hand => "hand",
        Zone::Battlefield => "battlefield",
        Zone::Graveyard => "graveyard",
        Zone::Exile => "exile",
        Zone::Stack => "stack",
        Zone::Command => "command",
        Zone::Ante => "ante",
        Zone::OutsideGame => "outside_game",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::describe_action;

    /// `uiState()` goes through the hand-written wasm32 encoder, not serde, so
    /// a new `GameSnapshot` field is invisible to the browser until it is
    /// added there (the consult hint was lost this way).
    #[test]
    fn js_snapshot_encoder_writes_every_snapshot_field() {
        let source = include_str!("ui_snapshot.rs");
        let start = source.find("pub(super) struct GameSnapshot {").expect("snapshot struct");
        let body = &source[start..start + source[start..].find("\n}\n").expect("struct end")];
        let encoder_start = source.find("fn encode_snapshot(").expect("encoder");
        let encoder = &source[encoder_start..source.find("fn encode_players(").expect("encoder end")];
        // Not read by the UI.
        let unencoded = ["subgame_depth", "subgame_starting_procedure_pending"];
        let missing: Vec<&str> = body
            .lines()
            .filter_map(|line| line.trim().strip_prefix("pub(super) "))
            .filter_map(|line| line.split_once(':').map(|(name, _)| name.trim()))
            .filter(|name| !unencoded.contains(name) && !encoder.contains(&format!("\"{name}\"")))
            .collect();
        assert!(missing.is_empty(), "encode_snapshot does not write: {missing:?}");
    }
    use ironsmith::ability::{Ability, AbilityKind};
    use ironsmith::alternative_cast::AlternativeCastingMethod;
    use ironsmith::card::{Card, CardBuilder, PowerToughness};
    use ironsmith::cards::tokens::cursed_role_token_definition;
    use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
    use ironsmith::costs::Cost;
    use ironsmith::decision::LegalAction;
    use ironsmith::decisions::context::{DecisionContext, SelectObjectsContext, SelectableObject};
    use ironsmith::effect::Effect;
    use ironsmith::game_state::{GameState, PlayerControlDuration, PlayerControlStart};
    use ironsmith::ids::{CardId, PlayerId};
    use ironsmith::mana::{ManaCost, ManaSymbol};
    use ironsmith::object::{AttachmentTarget, CounterType};
    use ironsmith::static_abilities::{CopyActivatedAbilities, StaticAbility};
    use ironsmith::target::{ChooseSpec, ObjectFilter};
    use ironsmith::types::{CardType, Subtype};
    use ironsmith::zone::Zone;
    use ironsmith_registry_test::cards::builders::CardDefinitionBuilder;

    #[test]
    fn hand_mana_cost_previews_update_without_rewriting_printed_hand_cards() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let spell = CardBuilder::new(CardId::new(), "Cost preview spell")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_symbols(vec![
                ManaSymbol::Generic(2),
                ManaSymbol::Blue,
            ]))
            .build();
        let spell_id = game.create_object_from_card(&spell, alice, Zone::Hand);
        let cache = SnapshotObjectViewCache::default();
        let cards = cache.hand_cards(&game, alice, alice, None, 2);
        let initial = cache.hand_mana_costs(&game, alice, alice, &cards);
        assert_eq!(initial[0].mana_cost, "{2}{U}");
        assert!(Arc::ptr_eq(
            &initial,
            &cache.hand_mana_costs(&game, alice, alice, &cards)
        ));
        let hidden_cache = SnapshotObjectViewCache::default();
        let hidden = hidden_cache.hand_cards(&game, alice, bob, None, 0);
        assert!(
            hidden_cache
                .hand_mana_costs(&game, alice, bob, &hidden)
                .is_empty()
        );
        let holder = CardBuilder::new(CardId::new(), "Cost modifier")
            .card_types(vec![CardType::Artifact])
            .build();
        let tax = game.create_object_from_card(&holder, bob, Zone::Battlefield);
        game.object_mut(tax)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::new(
                ironsmith::static_abilities::CostIncrease::new(
                    ObjectFilter::default(),
                    ironsmith::effect::Value::Fixed(1),
                ),
            )));
        let taxed = cache.hand_mana_costs(&game, alice, alice, &cards);
        assert_eq!(taxed[0].mana_cost, "{3}{U}");
        let reducer = game.create_object_from_card(&holder, alice, Zone::Battlefield);
        game.object_mut(reducer)
            .unwrap()
            .abilities_mut()
            .push(Ability::static_ability(StaticAbility::new(
                ironsmith::static_abilities::CostReduction::new(
                    ObjectFilter::default(),
                    ironsmith::effect::Value::Fixed(2),
                ),
            )));
        assert_eq!(
            cache.hand_mana_costs(&game, alice, alice, &cards)[0].mana_cost,
            "{1}{U}"
        );
        game.move_object_by_effect(reducer, Zone::Graveyard)
            .unwrap();
        assert_eq!(
            cache.hand_mana_costs(&game, alice, alice, &cards)[0].mana_cost,
            "{3}{U}"
        );
        game.move_object_by_effect(tax, Zone::Graveyard).unwrap();
        assert_eq!(
            cache.hand_mana_costs(&game, alice, alice, &cards)[0].mana_cost,
            "{2}{U}"
        );
        assert!(
            Arc::ptr_eq(&cards, &cache.hand_cards(&game, alice, alice, None, 2)),
            "only price data changes"
        );
        assert_eq!(
            game.object(spell_id)
                .unwrap()
                .mana_cost
                .as_ref()
                .unwrap()
                .to_oracle(),
            "{2}{U}"
        );
        assert_eq!(cards[0].mana_cost.as_deref(), Some("{2}{U}"));
    }

    #[test]
    fn hand_mana_cost_previews_keep_x_and_distinguish_zero_from_no_cost() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let make = |name: &str, cost| {
            CardBuilder::new(CardId::new(), name)
                .card_types(vec![CardType::Sorcery])
                .mana_cost(cost)
                .build()
        };
        let x = game.create_object_from_card(
            &make(
                "X preview",
                ManaCost::from_symbols(vec![ManaSymbol::X, ManaSymbol::Blue]),
            ),
            alice,
            Zone::Hand,
        );
        let zero =
            game.create_object_from_card(&make("Zero preview", ManaCost::new()), alice, Zone::Hand);
        let no_cost = CardBuilder::new(CardId::new(), "No printed cost")
            .card_types(vec![CardType::Sorcery])
            .build();
        let absent = game.create_object_from_card(&no_cost, alice, Zone::Hand);
        let cache = SnapshotObjectViewCache::default();
        let cards = cache.hand_cards(&game, alice, alice, None, 2);
        let prices = cache.hand_mana_costs(&game, alice, alice, &cards);
        assert_eq!(
            prices
                .iter()
                .find(|price| price.id == x.0)
                .unwrap()
                .mana_cost,
            "{X}{U}"
        );
        assert_eq!(
            prices
                .iter()
                .find(|price| price.id == zero.0)
                .unwrap()
                .mana_cost,
            "{0}"
        );
        assert!(!prices.iter().any(|price| price.id == absent.0));
    }

    #[test]
    fn public_chosen_values_cover_etb_options_and_keep_distinct_copies_separate() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(CardId::new(), "Choice source")
            .card_types(vec![CardType::Land]).build();
        let first = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let second = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.set_chosen_creature_type(first, Subtype::Human);
        game.set_chosen_named_option(first, "odd".into());
        game.set_chosen_named_option(second, "even".into());
        game.set_chosen_color(first, ironsmith::color::Color::Blue);
        game.set_chosen_players(first, vec![bob, alice]);
        game.set_chosen_basic_land_type_sequence(first, vec![Subtype::Island, Subtype::Forest]);
        game.set_player_named_option_choices(first, vec![(alice,"war".into()),(bob,"peace".into())]);
        game.record_number_chosen_by_source(first, 3);
        let values = public_chosen_values(&game, first);
        for expected in ["Type: Human", "Choice: odd", "Color: blue", "Player: Bob", "Player: Alice",
            "Type 1: Island", "Type 2: Forest", "Alice: war", "Bob: peace", "Number: 3"] {
            assert!(values.iter().any(|value| value == expected), "missing {expected}: {values:?}");
        }
        let cache = SnapshotObjectViewCache::default();
        let (groups, total) = grouped_battlefield_for_player_with_cache(&game, alice, &HashSet::new(), &cache);
        assert_eq!(total, 2);
        assert_eq!(groups.len(), 2, "different choices must not visually merge");
        game.set_chosen_named_option(first, "even".into());
        let (groups, _) = grouped_battlefield_for_player_with_cache(&game, alice, &HashSet::new(), &cache);
        let first_view = groups.iter().find(|group| group.id == first.0).unwrap();
        assert!(first_view.chosen_values.iter().any(|value| value == "Choice: even"));
        assert!(!first_view.chosen_values.iter().any(|value| value == "Choice: odd"));
        let object = ironsmith::snapshot::ObjectSnapshot::from_object(game.object(second).unwrap(), &game);
        game.set_chosen_object(first, object);
        assert!(public_chosen_values(&game, first).iter().any(|value| value == "Object: Choice source"));
        for option in ["even", "odd", "left", "Khans", "Lightning Bolt\nForest", "0", "-2"] {
            game.set_chosen_named_option(first, option.into());
            let values = public_chosen_values(&game, first);
            for line in option.lines() { assert!(values.contains(&format!("Choice: {line}"))); }
        }
        game.set_face_down(first);
        assert!(public_chosen_values(&game, first).is_empty());
        let secret = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.set_secret_chosen_subtype(secret, alice, Subtype::Goblin);
        game.set_secret_chosen_player(secret, alice, bob);
        assert!(public_chosen_values(&game, secret).is_empty());
    }

    #[test]
    fn copies_holding_different_exiled_cards_are_shown_apart() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = |name: &str, kind| CardBuilder::new(CardId::new(), name).card_types(vec![kind]).build();
        let scepter = card("Isochron Scepter", CardType::Artifact);
        let chant = card("Orim's Chant", CardType::Instant);
        let charts = card("Consult the Star Charts", CardType::Instant);
        let first = game.create_object_from_card(&scepter, alice, Zone::Battlefield);
        let second = game.create_object_from_card(&scepter, alice, Zone::Battlefield);
        let exile = |game: &mut GameState, card| game.create_object_from_card(card, alice, Zone::Exile);
        let views = SnapshotObjectViewCache::default();
        let none = HashSet::new();
        let shown = |game: &GameState| {
            let mut groups = views.groups.borrow_mut();
            groups.update(game, &none, &views);
            let (output, _) = groups.for_player(alice);
            output.iter().map(|group| (group.member_ids.clone(), group.chosen_values.clone())).collect::<Vec<_>>()
        };
        assert_eq!(shown(&game).len(), 1);

        // Exiled in passing: not something the permanent refers back to.
        let passing = exile(&mut game, &charts);
        game.add_exiled_with_source_link(first, passing);
        assert_eq!(shown(&game).len(), 1);

        let first_chant = exile(&mut game, &chant);
        game.add_exiled_with_source_link(first, first_chant);
        game.imprint_card(first, first_chant);
        let held = exile(&mut game, &charts);
        game.add_exiled_with_source_link(second, held);
        game.imprint_card(second, held);
        let groups = shown(&game);
        assert_eq!(groups.len(), 2);
        assert!(groups.contains(&(vec![first.0], vec!["Exiled: Orim's Chant".into()])));
        assert!(groups.contains(&(vec![second.0], vec!["Exiled: Consult the Star Charts".into()])));

        // A held card turned face down is counted, never named.
        game.set_face_down(held);
        assert!(shown(&game).contains(&(vec![second.0], vec!["Exiled: face-down card".into()])));

        // A held card leaving exile is no longer shown.
        game.move_object_by_effect(held, Zone::Graveyard);
        assert!(shown(&game).contains(&(vec![second.0], vec![])));

        // Copies holding the same card still stack.
        let second_chant = exile(&mut game, &chant);
        game.add_exiled_with_source_link(second, second_chant);
        game.imprint_card(second, second_chant);
        assert_eq!(shown(&game).len(), 1);
    }

    #[test]
    fn dungeon_search_and_target_snapshots_have_only_js_safe_numbers() {
        fn assert_safe(value: &serde_json::Value, path: &str) {
            match value {
                serde_json::Value::Number(number) => {
                    if let Some(raw) = number.as_u64() {
                        assert!(raw <= super::super::JS_SAFE_INTEGER_MAX, "{path}: {raw}");
                    }
                }
                serde_json::Value::Object(fields) => for (key, value) in fields {
                    assert_safe(value, &format!("{path}.{key}"));
                },
                serde_json::Value::Array(items) => for (index, value) in items.iter().enumerate() {
                    assert_safe(value, &format!("{path}[{index}]"));
                },
                _ => {}
            }
        }
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = game.create_object_from_card(&test_bears_card(), alice, Zone::Library);
        for raw in [u64::MAX - 0x1_0000, u64::MAX - 0x1_0001, u64::MAX - 1, u64::MAX, card.0] {
            let source = ObjectId::from_raw(raw);
            let view = ActiveViewedCards {
                acknowledged_by: vec![], viewer: alice, subject: alice,
                zone: Zone::Library, cards: vec![card],
                card_stable_ids: vec![game.object(card).unwrap().stable_id],
                public: false, source: Some(source), description: "Search your library".into(),
            };
            let decision = DecisionContext::SelectObjects(SelectObjectsContext::new(
                alice, Some(source), "Choose a card",
                vec![SelectableObject::new(card, "Grizzly Bears")], 0, Some(1),
            ));
            let snapshot = GameSnapshot::from_game(
                &game, alice, Some(&decision), None, None, None, None, vec![],
                Some(&view), false, None, 1,
            );
            assert_safe(&serde_json::to_value(&snapshot).unwrap(), "snapshot");
            let viewed = snapshot.viewed_cards.unwrap();
            assert_eq!(viewed.cards[0].name, "Grizzly Bears");
            assert_eq!(viewed.source, (raw == card.0).then_some(raw));
            // Presentation must not erase the engine's source identity.
            assert_eq!(view.source, Some(source));
            let targets = DecisionContext::Targets(
                ironsmith::decisions::context::TargetsContext::new(alice, source, "Room target", vec![]),
            );
            let snapshot = GameSnapshot::from_game(
                &game, alice, Some(&targets), None, None, None, None, vec![],
                None, false, None, 2,
            );
            assert_safe(&serde_json::to_value(snapshot).unwrap(), "target_snapshot");
        }
    }

    #[test]
    fn land_sagas_use_the_land_presentation_lane() {
        assert_eq!(
            battlefield_lane_for_card_types(&[CardType::Enchantment, CardType::Land]),
            BattlefieldLane::Lands
        );
        assert_eq!(
            battlefield_lane_for_card_types(&[CardType::Enchantment]),
            BattlefieldLane::Enchantments
        );
    }

    fn test_bears_card() -> Card {
        CardBuilder::new(CardId::from_raw(90_001), "Grizzly Bears")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Bear])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build()
    }

    fn assert_anonymous_zone_transition(event: &ZoneTransitionSnapshot) {
        let value = serde_json::to_value(event).expect("serialize transition");
        let keys: std::collections::BTreeSet<_> = value.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["id", "identity_hidden", "owner", "controller", "from_zone", "to_zone"].into_iter().collect());
        assert_eq!(value["identity_hidden"], true);
    }

    #[test]
    fn hidden_zone_moves_emit_only_anonymous_animation_metadata() {
        let _guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        for from in [Zone::Library, Zone::Hand, Zone::Battlefield, Zone::Graveyard,
            Zone::Stack, Zone::Exile, Zone::Command, Zone::Ante, Zone::OutsideGame] {
            for to in [Zone::Library, Zone::Hand, Zone::OutsideGame] {
                if from == to { continue; }
                let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
                let object = game.create_object_from_card(&test_bears_card(), alice, from);
                game.move_object_by_effect(object, to).expect("move card");
                let events = zone_transition_snapshots(&game, bob, None);
                assert_eq!(events.len(), 1, "{from} -> {to}");
                assert_anonymous_zone_transition(&events[0]);
                assert_eq!(events[0].from_zone, from.to_string());
                assert_eq!(events[0].to_zone, to.to_string());
            }
        }
    }

    #[test]
    fn phase_rules_face_down_journal_is_anonymous() {
        let _guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let card = game.create_object_from_card(&test_bears_card(), alice, Zone::Library);
        let permanent = game.move_object_by_effect(card, Zone::Battlefield).unwrap();
        game.set_face_down(permanent);
        assert_anonymous_zone_transition(&zone_transition_snapshots(&game, bob, None)[0]);
        let owner = zone_transition_snapshots(&game, alice, None);
        assert_eq!(owner[0].new_object_id, Some(permanent.0));
        assert!(owner[0].card.as_ref().unwrap().color_identity.is_none());
    }

    #[test]
    fn phase_rules_combat_chooser_receives_defenders_prompt() {
        let _guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        game.add_combat_choice_control(alice, false, true);
        let ctx = DecisionContext::Blockers(ironsmith::decisions::context::BlockersContext::new(
            bob, vec![],
        ));
        let view = crate::DecisionView::from_context(&game, &ctx, bob, None, None);
        assert!(matches!(view, crate::DecisionView::Blockers { player, .. } if player == alice.0));
        assert_eq!(ctx.player(), bob);
    }

    #[test]
    fn phase_rules_casting_method_observers_see_no_identity_or_costs() {
        use ironsmith::decisions::context::{SelectOptionsContext, SelectableOption};
        let _guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let card = game.create_object_from_card(&test_bears_card(), alice, Zone::Hand);
        let mut prompt = SelectOptionsContext::new(
            alice, Some(card), "Choose casting method for Grizzly Bears",
            vec![SelectableOption::new(0, "Morph: {3}")], 1, 1,
        );
        prompt.casting_method_choice = true;
        let ctx = DecisionContext::SelectOptions(prompt);
        let view = |viewer| crate::DecisionView::from_context(&game, &ctx, viewer, None, None);
        assert!(matches!(view(bob), crate::DecisionView::SelectOptions {
            description, options, source_id: None, source_name: None, ..
        } if options.is_empty() && !description.contains("Bears")));
        assert!(matches!(view(alice), crate::DecisionView::SelectOptions {
            description, options, ..
        } if options.len() == 1 && description.contains("Bears")));
    }

    #[test]
    fn hidden_zone_moves_respect_each_viewers_visibility() {
        let _guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let library = game.create_object_from_card(&test_bears_card(), alice, Zone::Library);
        let hand = game.move_object_by_effect(library, Zone::Hand).unwrap();
        let owner = zone_transition_snapshots(&game, alice, None);
        let opponent = zone_transition_snapshots(&game, bob, None);
        assert!(!owner[0].identity_hidden);
        assert_eq!(owner[0].new_object_id, Some(hand.0));
        assert_eq!(owner[0].card.as_ref().unwrap().name, "Grizzly Bears");
        assert_anonymous_zone_transition(&opponent[0]);
        assert_eq!(owner[0].id, opponent[0].id);
        let deck = game.move_object_by_effect(hand, Zone::Library).unwrap();
        for viewer in [alice, bob] {
            let events = zone_transition_snapshots(&game, viewer, None);
            assert_eq!(events.len(), 2);
            for event in &events { assert_anonymous_zone_transition(event); }
        }
        // Revealing this card later must not recover the vanished intermediate
        // objects through their shared stable ID.
        game.move_object_by_effect(deck, Zone::Graveyard).unwrap();
        let events = zone_transition_snapshots(&game, bob, None);
        assert_eq!(events.len(), 3);
        assert_anonymous_zone_transition(&events[0]);
        assert_anonymous_zone_transition(&events[1]);
        assert!(!events[2].identity_hidden);
        assert_eq!(events[2].card.as_ref().unwrap().name, "Grizzly Bears");
    }

    #[test]
    fn hidden_zone_moves_keep_face_down_and_vanished_objects_anonymous() {
        let _guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let hand = game.create_object_from_card(&test_bears_card(), alice, Zone::Hand);
        let exile = game.move_object_by_effect(hand, Zone::Exile).unwrap();
        game.set_face_down(exile);
        let events = zone_transition_snapshots(&game, bob, None);
        assert_eq!(events.len(), 1);
        assert_anonymous_zone_transition(&events[0]);
        game.remove_object(exile);
        let events = zone_transition_snapshots(&game, bob, None);
        assert_eq!(events.len(), 1);
        assert_anonymous_zone_transition(&events[0]);
    }

    #[test]
    fn inspector_ability_lines_name_each_ability_by_its_action_index() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = ironsmith_registry_test::compile_to_runtime_definition(
            "The Eternity Elevator",
            "Mana cost: {5}\nType: Legendary Artifact — Spacecraft\n{T}: Add {C}{C}{C}.\nStation (Tap another creature you control: Put charge counters equal to its power on this Spacecraft. Station only as a sorcery.)\n20+ | {T}: Add X mana of any one color, where X is the number of charge counters on The Eternity Elevator.",
            false,
        ).unwrap();
        let id = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let details = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
        let abilities = game.current_characteristics(id).unwrap().abilities.to_vec();
        assert_eq!(details.ability_lines.len(), abilities.len());
        for line in &details.ability_lines {
            let activated = matches!(abilities[line.ability_index].kind, ironsmith::ability::AbilityKind::Activated(_));
            assert_eq!(line.kind == "activated", activated, "{line:?}");
        }
        let station = details.ability_lines.iter().find(|line| line.text == "Station")
            .unwrap_or_else(|| panic!("Station names its own line: {:?}", details.ability_lines));
        assert_eq!(station.kind, "activated");
        assert!(details.compiled_text.iter().any(|line| line == "Station"), "{:?}", details.compiled_text);
    }

    #[test]
    fn inspector_rules_keep_inactive_conditional_abilities_in_every_zone() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = ironsmith_registry_test::compile_to_runtime_definition(
            "Rhox Pummeler",
            "Type: Creature — Rhino Soldier\nPower/Toughness: 6/3\nThis creature enters with a shield counter on it.\nThis creature has trample as long as it has a shield counter on it.",
            false,
        ).unwrap();
        for zone in [Zone::Hand, Zone::Stack, Zone::Battlefield, Zone::Graveyard] {
            let id = game.create_object_from_definition(&definition, alice, zone);
            game.object_mut(id)
                .unwrap()
                .remove_counters(CounterType::Shield, u32::MAX);
            let inactive = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
            assert!(
                inactive
                    .compiled_text
                    .iter()
                    .any(|line| line.contains("shield counter") && line.contains("trample")),
                "inactive conditional rule must remain in {zone:?}: {:?}",
                inactive.compiled_text
            );
            if zone == Zone::Battlefield {
                assert!(!game.current_has_static_ability_id(
                    id,
                    ironsmith::static_abilities::StaticAbilityId::Trample
                ));
                game.object_mut(id)
                    .unwrap()
                    .add_counters(CounterType::Shield, 1);
                assert!(game.current_has_static_ability_id(
                    id,
                    ironsmith::static_abilities::StaticAbilityId::Trample
                ));
                let active = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
                assert!(
                    active
                        .compiled_text
                        .iter()
                        .any(|line| line.contains("shield counter") && line.contains("trample"))
                );
                game.object_mut(id)
                    .unwrap()
                    .remove_counters(CounterType::Shield, 1);
                assert!(!game.current_has_static_ability_id(
                    id,
                    ironsmith::static_abilities::StaticAbilityId::Trample
                ));
                assert_eq!(
                    build_object_details_snapshot(&game, id, Some(&definition))
                        .unwrap()
                        .compiled_text,
                    inactive.compiled_text
                );
            }
        }
    }

    #[test]
    fn inspector_rules_keep_conditional_stats_but_honor_actual_ability_loss() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = ironsmith_registry_test::compile_to_runtime_definition(
            "Nimble Mongoose",
            "Type: Creature — Mongoose\nPower/Toughness: 1/1\nShroud\nThis creature gets +2/+2 as long as there are seven or more cards in your graveyard.",
            false,
        ).unwrap();
        let id = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let before = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
        assert_eq!(before.power, Some(1));
        assert!(
            before
                .compiled_text
                .iter()
                .any(|line| line.contains("seven") || line.contains("7")),
            "{:?}",
            before.compiled_text
        );
        for _ in 0..7 {
            game.create_object_from_card(&test_bears_card(), alice, Zone::Graveyard);
        }
        let active = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
        assert_eq!(active.power, Some(3));
        assert!(
            active
                .compiled_text
                .iter()
                .any(|line| line.contains("+2/+2"))
        );
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                id,
                alice,
                EffectTarget::Specific(id),
                Modification::RemoveAllAbilities,
            ));
        let blank = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
        assert!(
            blank.compiled_text.is_empty(),
            "actual ability loss must not restore printed rules: {:?}",
            blank.compiled_text
        );
        assert!(blank.oracle_text.is_empty());
    }

    #[test]
    fn inspector_rules_keep_spell_effects_alongside_uncounterability() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = ironsmith_registry_test::compile_to_runtime_definition(
            "Supreme Verdict",
            "Type: Sorcery\nThis spell can't be countered.\nDestroy all creatures.",
            false,
        )
        .unwrap();
        for zone in [Zone::Hand, Zone::Stack, Zone::Graveyard] {
            let id = game.create_object_from_definition(&definition, alice, zone);
            let details = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
            assert!(
                details
                    .compiled_text
                    .iter()
                    .any(|line| line.contains("can't be countered")),
                "{:?}",
                details.compiled_text
            );
            assert!(
                details
                    .compiled_text
                    .iter()
                    .any(|line| line.contains("Destroy all creatures")),
                "spell effects must survive alongside static abilities in {zone:?}: {:?}",
                details.compiled_text
            );
            assert_eq!(details.oracle_text, details.compiled_text.join("\n"));
        }
    }

    #[test]
    fn inspector_rules_follow_copies_instead_of_restoring_original_text() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let definition = ironsmith_registry_test::compile_to_runtime_definition(
            "Rules Copy Fixture",
            "Type: Creature\nPower/Toughness: 1/1\nFlying",
            false,
        )
        .unwrap();
        let id = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let donor = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        let values = ironsmith::snapshot::CopiableValues::from_object(game.object(donor).unwrap());
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                id,
                alice,
                EffectTarget::Specific(id),
                Modification::CopyOf {
retain_original_types: false, retain_original_name: false,
                    target_id: donor,
                    copiable_values: Box::new(values),
                    preserve_source_abilities: false,
                    name_override: None,
                    name_override_surface: None,
                    add_supertypes: Vec::new(),
                },
            ));
        let copied = build_object_details_snapshot(&game, id, Some(&definition)).unwrap();
        assert_eq!(copied.name, "Grizzly Bears");
        assert!(
            copied.compiled_text.is_empty(),
            "a vanilla copy must not regain the original Flying text: {:?}",
            copied.compiled_text
        );
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                id,
                alice,
                EffectTarget::Specific(id),
                Modification::AddAbility(StaticAbility::lifelink()),
            ));
        assert_eq!(
            build_object_details_snapshot(&game, id, Some(&definition))
                .unwrap()
                .compiled_text,
            vec!["Lifelink"]
        );
    }

    fn add_native_escape_to_object(game: &mut GameState, id: ironsmith::ids::ObjectId) {
        game.object_mut(id)
            .expect("escape object should exist")
            .alternative_casts
            .push(AlternativeCastingMethod::Escape {
                cost: Some(ManaCost::from_pips(vec![
                    vec![ManaSymbol::Red],
                    vec![ManaSymbol::Red],
                ])),
                exile_count: 2,
                additional_cost: ironsmith::TotalCost::from_cost(
                    ironsmith::costs::Cost::exile_from_graveyard(2, None),
                ),
            });
    }

    /// The rules lines the battlefield frame draws: the changed-ability
    /// surface when there is one, otherwise the object's oracle text.
    fn battlefield_frame_lines(
        game: &GameState,
        controller: PlayerId,
        id: ironsmith::ids::ObjectId,
    ) -> Vec<String> {
        let (battlefield, _) = grouped_battlefield_for_player(game, controller, &HashSet::new());
        let snapshot = battlefield
            .iter()
            .find(|permanent| permanent.id == id.0)
            .expect("permanent should be in the battlefield snapshot");
        if snapshot.abilities.is_empty() {
            snapshot.oracle_text.lines().map(str::to_string).collect()
        } else {
            snapshot.abilities.clone()
        }
    }

    fn flying_bear_definition() -> ironsmith::cards::CardDefinition {
        CardDefinitionBuilder::new(CardId::from_raw(90_101), "Flying Bear")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build()
    }

    #[test]
    fn clone_entering_as_a_copy_shows_the_exception_granted_keyword() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let original =
            game.create_object_from_definition(&flying_bear_definition(), bob, Zone::Battlefield);
        let clone = ironsmith_registry_test::compile_to_runtime_definition(
            "Menace Clone",
            "Mana cost: {3}{U}\nType: Creature — Shapeshifter\nPower/Toughness: 0/0\nYou may have this creature enter as a copy of any creature on the battlefield, except it has menace.",
            false,
        )
        .expect("clone should compile");
        // The optional copy lists "don't copy" first; pick the bear.
        struct CopyChoice(ironsmith::ids::ObjectId);
        impl ironsmith::decision::DecisionMaker for CopyChoice {
            fn decide_options(
                &mut self,
                game: &GameState,
                ctx: &ironsmith::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                ctx.options
                    .iter()
                    .find(|option| {
                        option.legal
                            && option
                                .related_object_ids
                                .as_ref()
                                .is_some_and(|objects| objects.contains(&self.0))
                    })
                    .map(|option| vec![option.index])
                    .unwrap_or_else(|| {
                        ironsmith::decision::SelectFirstDecisionMaker.decide_options(game, ctx)
                    })
            }
        }
        let entrant = game.create_object_from_definition(&clone, alice, Zone::Hand);
        let receipt = game
            .move_object_with_etb_processing_with_dm(entrant, Zone::Battlefield, &mut CopyChoice(original))
            .unwrap();
        let ironsmith::events::processing::EventOutcome::Proceed(result) = receipt.original else {
            panic!("the clone should enter");
        };
        let copy = result.new_id;
        assert_eq!(game.object(copy).unwrap().name.as_ref(), "Flying Bear");
        assert_eq!(battlefield_frame_lines(&game, alice, copy), vec!["Flying", "Menace"]);
    }

    #[test]
    fn becoming_a_copy_shows_the_exception_granted_keyword() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let original =
            game.create_object_from_definition(&flying_bear_definition(), bob, Zone::Battlefield);
        let shifter = ironsmith_registry_test::compile_to_runtime_definition(
            "Menace Shifter",
            "Mana cost: {2}{U}\nType: Creature — Shapeshifter\nPower/Toughness: 1/1\n{T}: This creature becomes a copy of target creature until end of turn, except it has menace.",
            false,
        )
        .expect("shifter should compile");
        let shifter_id = game.create_object_from_definition(&shifter, alice, Zone::Battlefield);
        let program = shifter
            .abilities
            .iter()
            .find_map(|ability| match &ability.kind {
                AbilityKind::Activated(activated) => Some(activated.effects.clone()),
                _ => None,
            })
            .expect("become-copy ability");
        let mut dm = ironsmith::decision::SelectFirstDecisionMaker;
        let mut ctx = ironsmith::effects::EffectContext::new(shifter_id, alice, &mut dm)
            .with_targets(vec![ironsmith::effects::ResolvedTarget::Object(original)]);
        for effect in program.all_effects() {
            ironsmith::effects::execute_effect(&mut game, effect, &mut ctx).unwrap();
        }
        drop(ctx);
        let current = game.calculated_characteristics(shifter_id).unwrap();
        assert_eq!(current.name.as_ref(), "Flying Bear");
        assert_eq!(battlefield_frame_lines(&game, alice, shifter_id), vec!["Flying", "Menace"]);
    }

    #[test]
    fn battlefield_ability_surface_includes_granted_ability() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let object_id = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                object_id,
                alice,
                EffectTarget::Specific(object_id),
                Modification::AddAbility(StaticAbility::lifelink()),
            ));

        let object = game.object(object_id).expect("object should exist");
        let current = game
            .calculated_characteristics(object_id)
            .expect("current characteristics should exist");

        assert_eq!(
            current_ability_surface_texts_for_battlefield(&game, object, Some(&current)),
            vec!["Lifelink"]
        );

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let snapshot = battlefield
            .iter()
            .find(|permanent| permanent.id == object_id.0)
            .expect("expected Bears in battlefield snapshot");
        let encoded = serde_json::to_value(snapshot).expect("snapshot should serialize");
        assert_eq!(encoded["abilities"], serde_json::json!(["Lifelink"]));
    }

    #[test]
    fn territorial_kavu_modal_ability_is_displayed_once_on_battlefield() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let definition = ironsmith_registry_test::compile_to_runtime_definition(
            "Territorial Kavu",
            "Type: Creature — Kavu\nPower/Toughness: */*\nDomain — This creature's power and toughness are each equal to the number of basic land types among lands you control.\nWhenever this creature attacks, choose one —\n• Discard a card. If you do, draw a card.\n• Exile up to one target card from a graveyard.",
            false,
        )
        .expect("Territorial Kavu should compile");
        let stack_id = game.create_object_from_definition(&definition, alice, Zone::Stack);
        let battlefield_id =
            game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let stack_details = build_object_details_snapshot(&game, stack_id, Some(&definition))
            .expect("stack details should build");
        let battlefield_details =
            build_object_details_snapshot(&game, battlefield_id, Some(&definition))
                .expect("battlefield details should build");

        assert!(!battlefield_details.has_granted_abilities);
        assert_eq!(
            battlefield_details.oracle_text, stack_details.oracle_text,
            "the battlefield must display each printed ability exactly as it does on the stack"
        );
        assert_eq!(
            battlefield_details
                .oracle_text
                .matches("Whenever this creature attacks")
                .count(),
            1
        );
        let current = game.calculated_characteristics(battlefield_id).unwrap();
        assert_eq!(
            current
                .abilities
                .iter()
                .filter(|ability| matches!(ability.kind, AbilityKind::Triggered(_)))
                .count(),
            1,
            "the duplicate was presentation text, not a second executable trigger"
        );

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        assert_eq!(
            battlefield
                .iter()
                .find(|permanent| permanent.id == battlefield_id.0)
                .unwrap()
                .oracle_text,
            stack_details.oracle_text
        );

        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                battlefield_id,
                alice,
                EffectTarget::Specific(battlefield_id),
                Modification::AddAbility(StaticAbility::lifelink()),
            ));
        let granted_details =
            build_object_details_snapshot(&game, battlefield_id, Some(&definition)).unwrap();
        assert!(granted_details.has_granted_abilities);
        assert_eq!(
            granted_details.oracle_text,
            format!("{}\nLifelink", stack_details.oracle_text),
            "a granted ability must not duplicate the printed modal ability"
        );

        let object = game.object(battlefield_id).unwrap();
        let mut without_trigger = game.calculated_characteristics(battlefield_id).unwrap();
        without_trigger
            .abilities
            .retain(|ability| !matches!(ability.kind, AbilityKind::Triggered(_)));
        assert_eq!(
            current_ability_surface_texts_for_battlefield(&game, object, Some(&without_trigger)),
            vec![definition.ability_labels[0].clone(), "Lifelink".to_string()],
            "losing a multiline ability must remove its header and every mode line"
        );
    }

    /// The battlefield abilities of a Grizzly Bears sharing a battlefield with
    /// `granting`, which grants it abilities in quotation marks.
    fn bears_abilities_granted_by(name: &str, granting: &str) -> serde_json::Value {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let definition =
            ironsmith_registry_test::compile_to_runtime_definition(name, granting, false)
                .expect("granting card should compile");
        game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        let bears_id = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let bears = battlefield
            .iter()
            .find(|permanent| permanent.id == bears_id.0)
            .expect("expected Bears in battlefield snapshot");
        serde_json::to_value(bears).expect("snapshot should serialize")["abilities"].clone()
    }

    #[test]
    fn battlefield_granted_quoted_abilities_read_as_the_granting_cards_quotation() {
        // Effect-granted abilities have no printed line of their own; without
        // the granting card's quotation they read as the runtime summarizer's
        // "unless pays sacrifice target".
        assert_eq!(
            bears_abilities_granted_by(
                "Vile Consumption",
                "Type: Enchantment\nAll creatures have \"At the beginning of your upkeep, sacrifice this creature unless you pay 1 life.\"",
            ),
            serde_json::json!([
                "At the beginning of your upkeep, sacrifice this creature unless you pay 1 life."
            ])
        );
        assert_eq!(
            bears_abilities_granted_by(
                "Cryptolith Rite",
                "Type: Enchantment\nCreatures you control have \"{T}: Add one mana of any color.\"",
            ),
            serde_json::json!(["{T}: Add one mana of any color."])
        );
        assert_eq!(
            bears_abilities_granted_by(
                "Grant Probe",
                "Type: Enchantment\nCreatures you control have \"{1}, {T}: This creature deals 1 damage to any target.\"",
            ),
            serde_json::json!(["{1}, {T}: This creature deals 1 damage to any target."])
        );
    }

    #[test]
    fn battlefield_grants_quoting_several_abilities_pair_each_with_its_own_quote() {
        assert_eq!(
            bears_abilities_granted_by(
                "Grant Probe",
                "Type: Enchantment\nCreatures you control have \"{T}: Draw a card.\" and \"{2}: This creature gets +1/+1 until end of turn.\"",
            ),
            serde_json::json!([
                "{T}: Draw a card.",
                "{2}: This creature gets +1/+1 until end of turn."
            ])
        );
    }

    #[test]
    fn battlefield_equipment_granted_abilities_read_as_the_equipments_quotations() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let wand = ironsmith_registry_test::compile_to_runtime_definition(
            "Diviner's Wand",
            "Type: Artifact — Equipment\nEquipped creature has \"Whenever you draw a card, this creature gets +1/+1 and gains flying until end of turn\" and \"{4}: Draw a card.\"\nEquip {3}",
            false,
        )
        .expect("Diviner's Wand should compile");
        let equipment = game.create_object_from_definition(&wand, alice, Zone::Battlefield);
        let bears_id = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        game.object_mut(equipment).unwrap().attached_to = Some(AttachmentTarget::Object(bears_id));
        game.object_mut(bears_id)
            .unwrap()
            .attachments
            .push(equipment);

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let bears = battlefield
            .iter()
            .find(|permanent| permanent.id == bears_id.0)
            .expect("expected Bears in battlefield snapshot");
        let abilities =
            serde_json::to_value(bears).expect("snapshot should serialize")["abilities"].clone();
        assert_eq!(
            abilities,
            serde_json::json!([
                "Whenever you draw a card, this creature gets +1/+1 and gains flying until end of turn.",
                "{4}: Draw a card."
            ])
        );
    }

    #[test]
    fn battlefield_granted_keyword_does_not_borrow_a_sibling_quotation() {
        assert_eq!(
            bears_abilities_granted_by(
                "Grant Probe",
                "Type: Enchantment\nCreatures you control have flying and \"{T}: Draw a card.\"",
            ),
            serde_json::json!(["Flying", "{T}: Draw a card."])
        );
    }

    fn equipment_shaped_definition() -> ironsmith::cards::CardDefinition {
        // Three statics compiled out of one printed sentence plus an activated
        // ability on a line of its own: more abilities than printed lines.
        let mut definition = CardDefinitionBuilder::new(CardId::from_raw(92_001), "Cutter Probe")
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::static_ability(StaticAbility::trample()))
            .with_ability(Ability::static_ability(StaticAbility::haste()))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .with_ability(Ability::activated(
                ironsmith::TotalCost::from_cost(Cost::remove_counters(
                    CounterType::PlusOnePlusOne,
                    1,
                )),
                vec![Effect::deal_damage(1, ChooseSpec::AnyTarget)],
            ))
            .build();
        definition.canonical_text = "(Reminder text stands on its own.)\nEquipped creature gets +1/+1 and has trample and haste.\nEquip {1}{R}".to_string();
        definition.ability_labels = vec![
            "Equipped creature gets +1/+1 and has trample and haste.".to_string(),
            "Equipped creature gets +1/+1 and has trample and haste.".to_string(),
            "Equipped creature gets +1/+1 and has trample and haste.".to_string(),
            "Equip {1}{R}".to_string(),
        ];
        definition
    }

    #[test]
    fn battlefield_surface_keeps_printed_lines_when_abilities_outnumber_them() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let definition = equipment_shaped_definition();
        let object_id = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                object_id,
                alice,
                EffectTarget::Specific(object_id),
                Modification::AddAbility(StaticAbility::lifelink()),
            ));

        let object = game.object(object_id).expect("object should exist");
        let current = game
            .calculated_characteristics(object_id)
            .expect("current characteristics should exist");
        assert_ne!(
            current.abilities.len(),
            3,
            "the granted ability changes the list"
        );

        // Each printed line once, the reminder line in place, the grant last:
        // never a neighbour's wording and never the ability's structure.
        assert_eq!(
            current_ability_surface_texts_for_battlefield(&game, object, Some(&current)),
            vec![
                "(Reminder text stands on its own.)",
                "Equipped creature gets +1/+1 and has trample and haste.",
                "Equip {1}{R}",
                "Lifelink",
            ]
        );
        assert_eq!(
            current_indexed_ability_surface_text(&game, object, &current, 3),
            "Equip {1}{R}"
        );
        for index in 0..current.abilities.len() {
            let text = current_indexed_ability_surface_text(&game, object, &current, index);
            assert!(
                !ironsmith::runtime_display::effect_sentences::looks_like_compiled_structure(&text),
                "ability {index} reads as structure: {text}"
            );
        }
    }

    #[test]
    fn object_details_share_one_line_between_abilities_off_the_battlefield() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let definition = equipment_shaped_definition();
        let object_id = game.create_object_from_definition(&definition, alice, Zone::Hand);
        let details = build_object_details_snapshot(&game, object_id, Some(&definition))
            .expect("details should build");
        assert_eq!(
            details.abilities,
            vec![
                "Equipped creature gets +1/+1 and has trample and haste.",
                "Equip {1}{R}",
            ]
        );
        assert!(
            !ironsmith::runtime_display::effect_sentences::looks_like_compiled_structure(
                &details.oracle_text
            ),
            "{}",
            details.oracle_text
        );
    }

    #[test]
    fn battlefield_snapshot_includes_copied_activated_ability() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let ballista = CardDefinitionBuilder::new(CardId::from_raw(91_001), "Walking Ballista")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .power_toughness(PowerToughness::fixed(0, 0))
            .oracle_text(
                "Remove a +1/+1 counter from Walking Ballista: It deals 1 damage to any target.",
            )
            .with_ability(Ability::activated(
                ironsmith::TotalCost::from_cost(Cost::remove_counters(
                    CounterType::PlusOnePlusOne,
                    1,
                )),
                vec![Effect::deal_damage(1, ChooseSpec::AnyTarget)],
            ))
            .build();
        let ballista_id = game.create_object_from_definition(&ballista, alice, Zone::Exile);

        let recipients = ObjectFilter::creature()
            .you_control()
            .with_counter_type(CounterType::PlusOnePlusOne);
        let exiled_creatures = ObjectFilter::creature()
            .match_tagged(
                ironsmith::tag::SOURCE_EXILED_TAG,
                ironsmith::filter::TaggedOpbjectRelation::IsTaggedObject,
            )
            .in_zone(Zone::Exile);
        let copied = StaticAbility::copy_activated_abilities(
            CopyActivatedAbilities::new(exiled_creatures)
                .with_display("Has all activated abilities of exiled creatures".to_string()),
        );
        let cauldron = CardDefinitionBuilder::new(CardId::from_raw(91_002), "Agatha's Soul Cauldron")
            .card_types(vec![CardType::Artifact])
            .with_ability(Ability::static_ability(
                StaticAbility::grant_object_ability_for_filter(
                recipients,
                Ability::static_ability(copied),
                "Creatures you control with +1/+1 counters have all activated abilities of exiled creature cards".to_string(),
                ),
            ))
            .build();
        let cauldron_id = game.create_object_from_definition(&cauldron, alice, Zone::Battlefield);
        game.add_exiled_with_source_link(cauldron_id, ballista_id);

        let yawgmoth_def = ironsmith_registry_test::cards::definitions::yawgmoth_thran_physician();
        let yawgmoth_id =
            game.create_object_from_definition(&yawgmoth_def, alice, Zone::Battlefield);
        game.object_mut(yawgmoth_id)
            .expect("Yawgmoth should exist")
            .add_counters(CounterType::PlusOnePlusOne, 1);

        let current = game
            .calculated_characteristics(yawgmoth_id)
            .expect("Yawgmoth characteristics should calculate");
        assert_eq!(game.objects_in_zone(Zone::Exile), vec![ballista_id]);
        let ballista_current = game
            .calculated_characteristics(ballista_id)
            .expect("Ballista characteristics should calculate");
        assert!(
            ballista_current
                .abilities
                .iter()
                .any(|ability| matches!(ability.kind, AbilityKind::Activated(_))),
            "Ballista should have its printed activated ability: {ballista_current:?}"
        );
        let copied_activated = current
            .abilities
            .iter()
            .filter(|ability| matches!(ability.kind, AbilityKind::Activated(_)))
            .count();
        assert!(
            copied_activated >= 3,
            "expected Yawgmoth to gain Ballista's activated ability, got {} abilities: {:?}",
            copied_activated,
            current
                .abilities
                .iter()
                .map(|ability| match &ability.kind {
                    AbilityKind::Activated(_) => "activated",
                    AbilityKind::Triggered(_) => "triggered",
                    AbilityKind::Static(_) => "static",
                })
                .collect::<Vec<_>>()
        );

        let object = game.object(yawgmoth_id).expect("Yawgmoth should exist");
        let surface = current_ability_surface_texts_for_battlefield(&game, object, Some(&current));
        assert!(
            surface.iter().any(|line| line.contains("damage")),
            "expected copied Ballista text, got {surface:?}"
        );

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let snapshot = battlefield
            .iter()
            .find(|permanent| permanent.id == yawgmoth_id.0)
            .expect("expected Yawgmoth in battlefield snapshot");
        assert!(
            snapshot
                .abilities
                .iter()
                .any(|line| line.contains("damage")),
            "expected copied Ballista ability in battlefield snapshot, got {:?}",
            snapshot.abilities
        );

        game.refresh_continuous_state().expect("test continuous state should refresh");
        let refreshed_effects = game.all_continuous_effects();
        let explicit_refreshed = game
            .calculated_characteristics_with_effects(yawgmoth_id, &refreshed_effects)
            .expect("explicit refreshed characteristics should calculate");
        assert!(
            explicit_refreshed
                .abilities
                .iter()
                .filter(|ability| matches!(ability.kind, AbilityKind::Activated(_)))
                .count()
                >= 3,
            "expected copied ability in explicit refreshed calculation"
        );
        let refreshed = game
            .calculated_characteristics(yawgmoth_id)
            .expect("Yawgmoth characteristics should calculate after refresh");
        let refreshed_object = game.object(yawgmoth_id).expect("Yawgmoth should exist");
        let refreshed_surface = current_ability_surface_texts_for_battlefield(
            &game,
            refreshed_object,
            Some(&refreshed),
        );
        assert!(
            refreshed_surface.iter().any(|line| line.contains("damage")),
            "expected copied Ballista text after cached refresh, got {refreshed_surface:?}"
        );

        // The inspector pairs a priority action with the rules line it should
        // light up by comparing their text, so the action for a copied ability
        // has to read as the very sentence the text box prints. A debug
        // rendering matches no line and leaves the ability visible but
        // unclickable.
        let copied_index = refreshed
            .abilities
            .iter()
            .enumerate()
            .filter(|(_, ability)| matches!(ability.kind, AbilityKind::Activated(_)))
            .map(|(index, _)| index)
            .find(|index| refreshed_surface[*index].contains("damage"))
            .expect("Yawgmoth should have gained Ballista's damage ability");
        let label = describe_action(
            &game,
            &LegalAction::ActivateAbility {
                source: yawgmoth_id,
                ability_index: copied_index,
            },
        ).expect("fixture has complete replacement state");
        assert_eq!(
            label,
            format!(
                "Activate Yawgmoth, Thran Physician: {}",
                refreshed_surface[copied_index]
            ),
            "the copied ability's action label should quote its printed sentence"
        );
        assert!(
            !label.contains("ActivatedAbility"),
            "the copied ability's action label should not fall back to a debug rendering: {label}"
        );

        // Prompts raised while the copied ability resolves quote its printed
        // sentence too. Scored against Yawgmoth's own printed lines instead,
        // a damage effect lands on "Put a -1/-1 counter ... and draw a card".
        let AbilityKind::Activated(copied_ability) = &refreshed.abilities[copied_index].kind else {
            panic!("the copied ability should be activated");
        };
        let prompt_text = ironsmith::runtime_display::effect_sentences::effect_summary_text(
            &game,
            yawgmoth_id,
            None,
            Some(copied_index),
            copied_ability.effects.flattened_default_effects(),
        );
        assert_eq!(
            prompt_text
                .as_deref()
                .map(|text| text.trim_end_matches('.')),
            Some(refreshed_surface[copied_index].trim_end_matches('.')),
            "a prompt for the copied ability should quote the lending card's sentence"
        );
    }

    #[test]
    fn snapshot_with_two_conditionally_animated_artifacts_terminates() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);

        let animate_artifact =
            CardDefinitionBuilder::new(CardId::from_raw(90_030), "Animate Artifact")
                .mana_cost(ManaCost::from_pips(vec![
                    vec![ManaSymbol::Generic(1)],
                    vec![ManaSymbol::Blue],
                ]))
                .card_types(vec![CardType::Enchantment])
                .subtypes(vec![Subtype::Aura])
                .parse_text(
                    "Enchant artifact\nAs long as enchanted artifact isn't a creature, it's an artifact creature with power and toughness each equal to its mana value.",
                )
                .expect("Animate Artifact should parse");
        let mine = CardBuilder::new(CardId::from_raw(90_031), "Howling Mine")
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(2)]]))
            .card_types(vec![CardType::Artifact])
            .build();

        let mine_one = game.create_object_from_card(&mine, alice, Zone::Battlefield);
        let mine_two = game.create_object_from_card(&mine, alice, Zone::Battlefield);
        let aura_one =
            game.create_object_from_definition(&animate_artifact, alice, Zone::Battlefield);
        let aura_two =
            game.create_object_from_definition(&animate_artifact, alice, Zone::Battlefield);
        for (aura, host) in [(aura_one, mine_one), (aura_two, mine_two)] {
            game.object_mut(aura).unwrap().attached_to = Some(AttachmentTarget::Object(host));
            game.object_mut(host).unwrap().attachments.push(aura);
        }

        let snapshot = GameSnapshot::from_game(
            &game,
            alice,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let alice_snapshot = snapshot
            .players
            .iter()
            .find(|player| player.id == alice.0)
            .expect("Alice snapshot should exist");
        assert!(
            alice_snapshot.battlefield_total >= 2,
            "animated mines should appear on the battlefield snapshot"
        );
    }

    #[test]
    fn snapshot_exposes_declared_attackers_and_blockers_to_every_seat() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let bear = CardBuilder::new(CardId::from_raw(90_040), "Grizzly Bears")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        let attacker = game.create_object_from_card(&bear, alice, Zone::Battlefield);
        let unblocked = game.create_object_from_card(&bear, alice, Zone::Battlefield);
        let blocker = game.create_object_from_card(&bear, bob, Zone::Battlefield);

        let snapshot_for = |game: &GameState, perspective: PlayerId| {
            GameSnapshot::from_game(
                game,
                perspective,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                None,
                0,
            )
        };
        assert!(
            snapshot_for(&game, alice).combat.is_none(),
            "no combat state means no combat in the snapshot"
        );

        let mut combat = ironsmith::combat_state::new_combat();
        game.combat = Some(combat.clone());
        assert!(
            snapshot_for(&game, alice).combat.is_none(),
            "combat before any attackers are declared stays out of the snapshot"
        );

        combat
            .attackers
            .push(ironsmith::combat_state::AttackerInfo {
                creature: attacker,
                target: AttackTarget::Player(bob),
            });
        combat
            .attackers
            .push(ironsmith::combat_state::AttackerInfo {
                creature: unblocked,
                target: AttackTarget::Player(bob),
            });
        combat.blockers.insert(attacker, vec![blocker]);
        game.combat = Some(combat);

        let expected = CombatSnapshot {
            attackers: vec![
                CombatAttackerSnapshot {
                    creature: attacker.0,
                    target: CombatAttackTargetSnapshot::Player { player: bob.0 },
                },
                CombatAttackerSnapshot {
                    creature: unblocked.0,
                    target: CombatAttackTargetSnapshot::Player { player: bob.0 },
                },
            ],
            blockers: vec![CombatBlockerSnapshot {
                blocker: blocker.0,
                blocking: attacker.0,
            }],
        };
        // The attacking seat, the defending seat, and the snapshot JSON all
        // carry the same public combat facts.
        assert_eq!(snapshot_for(&game, alice).combat.as_ref(), Some(&expected));
        let bob_snapshot = snapshot_for(&game, bob);
        assert_eq!(bob_snapshot.combat.as_ref(), Some(&expected));
        let json = serde_json::to_value(&bob_snapshot).expect("snapshot should serialize");
        assert_eq!(
            json["combat"]["attackers"][0]["target"],
            serde_json::json!({ "kind": "player", "player": bob.0 })
        );
        assert_eq!(json["combat"]["blockers"][0]["blocking"], attacker.0);

        ironsmith::combat_state::end_combat(game.combat.as_mut().unwrap());
        assert!(
            snapshot_for(&game, alice).combat.is_none(),
            "end of combat clears the snapshot's combat"
        );
    }

    #[test]
    fn visible_hand_snapshots_include_oracle_text() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let definition = CardDefinitionBuilder::new(CardId::from_raw(90_012), "Hand Flying Probe")
            .card_types(vec![CardType::Creature])
            .flying()
            .build();
        let object_id = game.create_object_from_definition(&definition, alice, Zone::Hand);

        let snapshot = GameSnapshot::from_game(
            &game,
            alice,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let alice_snapshot = snapshot
            .players
            .iter()
            .find(|player| player.id == alice.0)
            .expect("Alice snapshot should exist");
        let card = alice_snapshot
            .hand_cards
            .iter()
            .find(|card| card.id == object_id.0)
            .expect("visible hand card should be in snapshot");

        assert!(
            card.oracle_text.contains("Flying"),
            "hand snapshots should carry oracle text for inspector fallback"
        );
    }

    #[test]
    fn team_vs_team_snapshots_reveal_hands_to_teammates_only() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(
            vec![
                "Alice".to_string(),
                "Bob".to_string(),
                "Charlie".to_string(),
                "Diana".to_string(),
            ],
            20,
        );
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let charlie = PlayerId::from_index(2);
        game.restore_team_vs_team(
            vec![vec![alice, bob], vec![charlie, PlayerId::from_index(3)]],
            vec![alice, bob, charlie, PlayerId::from_index(3)],
            0,
            alice,
        )
        .expect("Team vs. Team profile");
        let card = CardBuilder::new(CardId::from_raw(90_808), "Teammate Secret")
            .card_types(vec![CardType::Instant])
            .build();
        game.create_object_from_card(&card, bob, Zone::Hand);

        let alice_snapshot = GameSnapshot::from_game(
            &game,
            alice,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let bob_for_alice = alice_snapshot
            .players
            .iter()
            .find(|player| player.id == bob.0)
            .expect("Bob in teammate snapshot");
        assert!(bob_for_alice.can_view_hand);
        assert_eq!(bob_for_alice.hand_cards[0].name, "Teammate Secret");

        let charlie_snapshot = GameSnapshot::from_game(
            &game,
            charlie,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let bob_for_charlie = charlie_snapshot
            .players
            .iter()
            .find(|player| player.id == bob.0)
            .expect("Bob in opponent snapshot");
        assert!(!bob_for_charlie.can_view_hand);
        assert!(bob_for_charlie.hand_cards.is_empty());
    }

    #[test]
    fn emperor_snapshots_reveal_hands_to_teammates_only() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new((0..6).map(|index| format!("Player {index}")).collect(), 20);
        let seats = (0..6)
            .map(|index| PlayerId::from_index(index as u8))
            .collect::<Vec<_>>();
        game.restore_emperor(
            vec![seats[0..3].to_vec(), seats[3..6].to_vec()],
            seats.clone(),
            0,
            seats[1],
            vec![1, 2, 1, 1, 2, 1],
        )
        .expect("Emperor profile");
        let card = CardBuilder::new(CardId::from_raw(90_809), "General Secret")
            .card_types(vec![CardType::Instant])
            .build();
        game.create_object_from_card(&card, seats[2], Zone::Hand);

        let snapshot_for = |perspective| {
            GameSnapshot::from_game(
                &game,
                perspective,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                None,
                0,
            )
        };
        let teammate = snapshot_for(seats[0]);
        let hand = teammate
            .players
            .iter()
            .find(|player| player.id == seats[2].0)
            .expect("teammate hand");
        assert!(hand.can_view_hand);
        assert_eq!(hand.hand_cards[0].name, "General Secret");

        let opponent = snapshot_for(seats[3]);
        let hand = opponent
            .players
            .iter()
            .find(|player| player.id == seats[2].0)
            .expect("opponent hand");
        assert!(!hand.can_view_hand);
        assert!(hand.hand_cards.is_empty());
    }

    #[test]
    fn two_headed_giant_snapshots_reveal_teammate_hands_and_shared_pools() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new((0..4).map(|index| format!("Player {index}")).collect(), 20);
        let seats = (0..4)
            .map(|index| PlayerId::from_index(index as u8))
            .collect::<Vec<_>>();
        game.set_random_seed(810);
        game.enable_two_headed_giant(vec![seats[0..2].to_vec(), seats[2..4].to_vec()])
            .expect("Two-Headed Giant profile");
        game.lose_life(seats[0], 6);
        game.add_player_counters_with_source(
            seats[1],
            ironsmith::CounterType::Poison,
            3,
            None,
            None,
        ).unwrap();
        let card = CardBuilder::new(CardId::from_raw(90_810), "Other Head Secret")
            .card_types(vec![CardType::Instant])
            .build();
        game.create_object_from_card(&card, seats[1], Zone::Hand);

        let snapshot_for = |perspective| {
            GameSnapshot::from_game(
                &game,
                perspective,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                None,
                0,
            )
        };
        let teammate = snapshot_for(seats[0]);
        let head = teammate
            .players
            .iter()
            .find(|player| player.id == seats[1].0)
            .expect("teammate snapshot");
        assert!(head.can_view_hand);
        assert_eq!(head.hand_cards[0].name, "Other Head Secret");
        assert_eq!(head.life, 24);
        assert_eq!(head.poison_counters, 3);

        let opponent = snapshot_for(seats[2]);
        let head = opponent
            .players
            .iter()
            .find(|player| player.id == seats[1].0)
            .expect("opponent snapshot");
        assert!(!head.can_view_hand);
        assert!(head.hand_cards.is_empty());
        assert_eq!(head.life, 24);
        assert_eq!(head.poison_counters, 3);
    }

    #[test]
    fn alternating_teams_snapshots_keep_nonadjacent_teammate_hands_hidden() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new((0..4).map(|index| format!("Player {index}")).collect(), 20);
        let seats = (0..4)
            .map(|index| PlayerId::from_index(index as u8))
            .collect::<Vec<_>>();
        game.restore_alternating_teams(
            vec![vec![seats[0], seats[1]], vec![seats[2], seats[3]]],
            vec![seats[0], seats[2], seats[1], seats[3]],
            seats[0],
            ironsmith::FreeForAllAttackOption::MultiplePlayers,
            Some(2),
            false,
        )
        .expect("Alternating Teams profile");
        let card = CardBuilder::new(CardId::from_raw(90_811), "Distant Teammate Secret")
            .card_types(vec![CardType::Instant])
            .build();
        game.create_object_from_card(&card, seats[1], Zone::Hand);

        let snapshot = GameSnapshot::from_game(
            &game,
            seats[0],
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let teammate = snapshot
            .players
            .iter()
            .find(|player| player.id == seats[1].0)
            .expect("teammate snapshot");
        assert!(!teammate.can_view_hand);
        assert!(teammate.hand_cards.is_empty());
    }

    #[test]
    fn visible_zone_snapshots_include_oracle_text() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let definition = CardDefinitionBuilder::new(CardId::from_raw(90_013), "Zone Flying Probe")
            .card_types(vec![CardType::Creature])
            .flying()
            .build();
        let object_id = game.create_object_from_definition(&definition, bob, Zone::Graveyard);

        let snapshot = GameSnapshot::from_game(
            &game,
            alice,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let bob_snapshot = snapshot
            .players
            .iter()
            .find(|player| player.id == bob.0)
            .expect("Bob snapshot should exist");
        let card = bob_snapshot
            .graveyard_cards
            .iter()
            .find(|card| card.id == object_id.0)
            .expect("visible graveyard card should be in snapshot");

        assert!(
            card.oracle_text.contains("Flying"),
            "zone snapshots should carry oracle text for inspector fallback"
        );
    }

    #[test]
    fn ante_cards_are_in_every_perspectives_public_zone_snapshot() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let definition = CardDefinitionBuilder::new(CardId::from_raw(407_002), "Ante Snapshot")
            .card_types(vec![CardType::Artifact])
            .build();
        let object_id = game.create_object_from_definition(&definition, alice, Zone::Ante);

        for perspective in [alice, bob] {
            let snapshot = GameSnapshot::from_game(
                &game,
                perspective,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                None,
                0,
            );
            let alice_snapshot = snapshot
                .players
                .iter()
                .find(|player| player.id == alice.0)
                .expect("Alice snapshot should exist");
            assert_eq!(alice_snapshot.ante_size, 1);
            assert_eq!(alice_snapshot.ante_cards.len(), 1);
            assert_eq!(alice_snapshot.ante_cards[0].id, object_id.0);
        }
    }

    #[test]
    fn a_fully_locked_room_is_shown_with_both_printed_names() {
        // CR 709.5d: a Room put onto the battlefield without being cast has
        // neither door unlocked, so it has no name in the game.
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let ids = [CardId::from_raw(90_030), CardId::from_raw(90_031)];
        let names = ["Front Door", "Back Door"];
        let halves = [0, 1].map(|half| {
            let definition = CardDefinitionBuilder::new(ids[half], names[half])
                .card_types(vec![CardType::Enchantment])
                .subtypes(vec![Subtype::Room])
                .other_face(ids[1 - half])
                .other_face_name(names[1 - half])
                .linked_face_layout(ironsmith::card::LinkedFaceLayout::Split)
                .build();
            game.register_linked_face_definition(&definition);
            definition
        });
        let room = game.create_object_from_definition(&halves[0], alice, Zone::Battlefield);
        game.mark_room_entered_with_no_unlocked_door(room);
        game.refresh_continuous_state().expect("continuous state");

        assert_eq!(game.current_characteristics(room).unwrap().name.to_string(), "");
        let details = build_object_details_snapshot(&game, room, None).expect("room details");
        assert_eq!(details.name, "Front Door // Back Door");
        let (permanents, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        assert_eq!(permanents[0].name, "Front Door // Back Door");
    }

    #[test]
    fn pseudo_hand_surfaces_a_prepare_spell_copy_for_its_caster_only() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);

        let spell = ironsmith::cards::CardDefinition::new(
            CardBuilder::new(CardId::from_raw(90_020), "Raise Dead")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Black]]))
                .build(),
        );
        game.register_linked_face_definition(&spell);

        let mut creature = CardBuilder::new(CardId::from_raw(90_021), "Cheerful Osteomancer")
            .card_types(vec![CardType::Creature])
            .build();
        creature.linked_face_layout = ironsmith::card::LinkedFaceLayout::Prepare;
        creature.other_face = Some(spell.card.id);
        let permanent = game.create_object_from_card(&creature, alice, Zone::Battlefield);
        assert!(game.set_prepared(permanent));
        let copy_id = *game
            .exile
            .first()
            .expect("the prepare spell copy is in exile");

        let pseudo_hand_entry = |perspective: PlayerId| {
            let snapshot = GameSnapshot::from_game(
                &game,
                perspective,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                None,
                0,
            );
            snapshot
                .players
                .iter()
                .find(|player| player.id == alice.0)
                .expect("Alice snapshot should exist")
                .exile_cards
                .iter()
                .find(|card| card.id == copy_id.0)
                .map(|card| (card.show_in_pseudo_hand, card.pseudo_hand_glow_kind.clone()))
                .expect("the copy should be listed in exile")
        };

        assert_eq!(
            pseudo_hand_entry(alice),
            (true, Some("extra".to_string())),
            "the prepared permanent's controller sees the copy among their playable cards"
        );
        assert_eq!(
            pseudo_hand_entry(bob).0,
            false,
            "an opponent cannot cast the copy, so it is not in their pseudo-hand"
        );
    }

    #[test]
    fn pseudo_hand_hides_opponent_native_escape_card() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let escape_card = CardBuilder::new(CardId::from_raw(90_010), "Escape Probe")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Red],
            ]))
            .card_types(vec![CardType::Creature])
            .build();
        let escape_id = game.create_object_from_card(&escape_card, bob, Zone::Graveyard);
        add_native_escape_to_object(&mut game, escape_id);

        let snapshot = GameSnapshot::from_game(
            &game,
            alice,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let bob_snapshot = snapshot
            .players
            .iter()
            .find(|player| player.id == bob.0)
            .expect("opponent snapshot should exist");
        let graveyard_card = bob_snapshot
            .graveyard_cards
            .iter()
            .find(|card| card.id == escape_id.0)
            .expect("opponent graveyard card should be visible");

        assert!(
            !graveyard_card.show_in_pseudo_hand,
            "an opponent-owned native escape card should not be surfaced in Alice's pseudo-hand"
        );
        assert_eq!(graveyard_card.pseudo_hand_glow_kind, None);
    }

    #[test]
    fn pseudo_hand_library_top_requires_visibility_and_play_permission() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        for playable in [false, true] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
            let text = if playable {
                "You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost."
            } else {
                "You may look at the top card of your library any time."
            };
            let source = CardDefinitionBuilder::new(CardId::new(), "Library permission probe")
                .card_types(vec![CardType::Artifact]).parse_text(text).unwrap();
            let source_id = game.create_object_from_definition(&source, alice, Zone::Battlefield);
            let card = CardBuilder::new(CardId::new(), "Library spell")
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(30)]))
                .card_types(vec![CardType::Sorcery])
                .build();
            game.create_object_from_card(&card, alice, Zone::Library);
            let top = game.create_object_from_card(&card, alice, Zone::Library);
            let snapshot = |game: &GameState, perspective| GameSnapshot::from_game(
                game, perspective, None, None, None, None, None, Vec::new(), None, false, None, 0,
            );
            let own = snapshot(&game, alice);
            let cards = &own.players[0].library_cards;
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].id, top.0);
            assert_eq!(cards[0].name, "Library spell");
            assert_eq!(cards[0].show_in_pseudo_hand, playable);
            assert!(snapshot(&game, bob).players[0].library_cards.is_empty());
            // A cast of the viewable top names that card (Mystic Forge), so the
            // pseudo-hand entry can be dragged; the owner's opponent still sees
            // a redacted action.
            let cast = LegalAction::CastSpell {
                spell_id: top,
                from_zone: Zone::Library,
                casting_method: ironsmith::alternative_cast::CastingMethod::Normal,
            };
            let own_view = crate::wasm_game_impl::build_action_view(&game, alice, None, 0, &cast, None);
            assert_eq!(own_view.object_id, Some(top.0));
            let other_view = crate::wasm_game_impl::build_action_view(&game, bob, None, 0, &cast, None);
            assert_eq!(other_view.object_id, None);
            let land = CardBuilder::new(CardId::new(), "Library land")
                .card_types(vec![CardType::Land])
                .build();
            let next_top = game.create_object_from_card(&land, alice, Zone::Library);
            let next = snapshot(&game, alice);
            assert_eq!(next.players[0].library_cards.len(), 1);
            assert_eq!(next.players[0].library_cards[0].id, next_top.0);
            assert_eq!(next.players[0].library_cards[0].show_in_pseudo_hand, playable);
            game.move_object_by_game_rule(source_id, Zone::Graveyard);
            assert!(snapshot(&game, alice).players[0].library_cards.is_empty());
        }
    }

    #[test]
    fn pseudo_hand_keeps_own_native_escape_card() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let escape_card = CardBuilder::new(CardId::from_raw(90_011), "Own Escape Probe")
            .mana_cost(ManaCost::from_pips(vec![
                vec![ManaSymbol::Generic(1)],
                vec![ManaSymbol::Red],
            ]))
            .card_types(vec![CardType::Creature])
            .build();
        let escape_id = game.create_object_from_card(&escape_card, alice, Zone::Graveyard);
        add_native_escape_to_object(&mut game, escape_id);

        let snapshot = GameSnapshot::from_game(
            &game,
            alice,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let alice_snapshot = snapshot
            .players
            .iter()
            .find(|player| player.id == alice.0)
            .expect("Alice snapshot should exist");
        let graveyard_card = alice_snapshot
            .graveyard_cards
            .iter()
            .find(|card| card.id == escape_id.0)
            .expect("own graveyard card should be visible");

        assert!(
            graveyard_card.show_in_pseudo_hand,
            "an owned native escape card should still be surfaced in Alice's pseudo-hand"
        );
        assert_eq!(
            graveyard_card.pseudo_hand_glow_kind.as_deref(),
            Some("extra")
        );
    }

    #[test]
    fn decision_snapshot_routes_controlled_player_prompt_to_controller() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardBuilder::new(CardId::from_raw(90_012), "Primeval Titan")
            .card_types(vec![CardType::Creature])
            .build();
        let card_id = game.create_object_from_card(&card, alice, Zone::Hand);
        let future_sight = CardDefinitionBuilder::new(CardId::from_raw(90_014), "Future Sight")
            .card_types(vec![CardType::Enchantment])
            .with_ability(ironsmith::ability::Ability::static_ability(
                ironsmith::static_abilities::StaticAbility::look_at_top_card_of_library(),
            ))
            .build();
        game.create_object_from_definition(&future_sight, alice, Zone::Battlefield);
        let top_card = CardBuilder::new(CardId::from_raw(90_015), "Alice's Future")
            .card_types(vec![CardType::Instant])
            .build();
        game.create_object_from_card(&top_card, alice, Zone::Library);

        game.add_player_control(
            bob,
            alice,
            PlayerControlStart::Immediate,
            PlayerControlDuration::UntilEndOfTurn,
            None,
        );

        let decision = DecisionContext::SelectObjects(SelectObjectsContext::new(
            alice,
            None,
            "Choose a card",
            vec![SelectableObject::new(card_id, "Primeval Titan")],
            1,
            Some(1),
        ));
        let snapshot = GameSnapshot::from_game(
            &game,
            bob,
            Some(&decision),
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );

        match snapshot
            .decision
            .as_ref()
            .expect("decision should be present")
        {
            DecisionView::SelectObjects {
                player, candidates, ..
            } => {
                assert_eq!(
                    *player, bob.0,
                    "the browser prompt should belong to the controlling player"
                );
                assert_eq!(candidates[0].id, card_id.0);
                assert_eq!(candidates[0].name, "Primeval Titan");
            }
            other => panic!("expected select-object decision, got {other:?}"),
        }

        let alice_in_bob_snapshot = snapshot
            .players
            .iter()
            .find(|player| player.id == alice.0)
            .expect("Alice snapshot should exist");
        assert!(alice_in_bob_snapshot.can_view_hand);
        assert_eq!(alice_in_bob_snapshot.hand_cards[0].name, "Primeval Titan");
        assert!(alice_in_bob_snapshot.can_view_library_top);
        assert_eq!(
            alice_in_bob_snapshot.library_top.as_deref(),
            Some("Alice's Future")
        );

        let alice_snapshot = GameSnapshot::from_game(
            &game,
            alice,
            Some(&decision),
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let alice_player = alice_snapshot
            .players
            .iter()
            .find(|player| player.id == alice.0)
            .expect("Alice snapshot should exist");
        assert!(alice_player.can_view_hand);
        assert_eq!(alice_player.hand_cards[0].name, "Primeval Titan");
        assert!(alice_player.can_view_library_top);
        assert_eq!(alice_player.library_top.as_deref(), Some("Alice's Future"));
        assert!(
            alice_player
                .persistent_look_cards
                .iter()
                .any(|card| card.name == "Alice's Future")
        );
    }

    #[test]
    fn controlled_player_keeps_outside_game_identity_private_from_controller() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let lesson = CardBuilder::new(CardId::from_raw(90_013), "Environmental Sciences")
            .card_types(vec![CardType::Sorcery])
            .build();
        let lesson_id = game.create_object_from_card(&lesson, alice, Zone::OutsideGame);

        game.add_player_control(
            bob,
            alice,
            PlayerControlStart::Immediate,
            PlayerControlDuration::UntilEndOfTurn,
            None,
        );

        let decision = DecisionContext::SelectObjects(SelectObjectsContext::new(
            alice,
            None,
            "Choose a Lesson you own from outside the game",
            vec![SelectableObject::new(lesson_id, "Environmental Sciences")],
            1,
            Some(1),
        ));
        let bob_snapshot = GameSnapshot::from_game(
            &game,
            bob,
            Some(&decision),
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );

        let bob_candidate = match bob_snapshot.decision.as_ref().expect("decision") {
            DecisionView::SelectObjects {
                player, candidates, ..
            } => {
                assert_eq!(*player, bob.0);
                &candidates[0]
            }
            other => panic!("expected select-object decision, got {other:?}"),
        };
        assert_eq!(bob_candidate.name, "Hidden card");
        assert_ne!(bob_candidate.id, lesson_id.0);
        assert_eq!(bob_candidate.selection_identity, "hidden_reference");
        assert_eq!(
            bob_candidate
                .hidden_ref
                .as_ref()
                .and_then(|hidden_ref| hidden_ref.zone.as_deref()),
            Some("outside_game")
        );
        assert!(
            bob_snapshot
                .players
                .iter()
                .find(|player| player.id == alice.0)
                .expect("Alice snapshot should exist")
                .sideboard_cards
                .is_empty()
        );

        let alice_snapshot = GameSnapshot::from_game(
            &game,
            alice,
            Some(&decision),
            None,
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            0,
        );
        let alice_sideboard = &alice_snapshot
            .players
            .iter()
            .find(|player| player.id == alice.0)
            .expect("Alice snapshot should exist")
            .sideboard_cards;
        assert_eq!(alice_sideboard.len(), 1);
        assert_eq!(alice_sideboard[0].name, "Environmental Sciences");
        let alice_candidate = match alice_snapshot.decision.as_ref().expect("decision") {
            DecisionView::SelectObjects { candidates, .. } => &candidates[0],
            other => panic!("expected select-object decision, got {other:?}"),
        };
        assert_eq!(alice_candidate.name, "Environmental Sciences");
        assert_eq!(alice_candidate.id, lesson_id.0);
    }

    #[test]
    fn battlefield_grouping_uses_calculated_characteristics_and_matching_attachments() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let protected_ids = std::collections::HashSet::new();
        let bears_card = test_bears_card();
        let role_def = cursed_role_token_definition();

        let unenchanted_bear = game.create_object_from_card(&bears_card, alice, Zone::Battlefield);
        let enchanted_bears: Vec<_> = (0..3)
            .map(|_| {
                let bear = game.create_object_from_card(&bears_card, alice, Zone::Battlefield);
                let role = game.create_object_from_definition(&role_def, alice, Zone::Battlefield);
                assert!(
                    game.attach_object_to_target(role, AttachmentTarget::Object(bear)),
                    "role should attach to bear"
                );
                bear
            })
            .collect();

        assert_eq!(
            game.current_power(unenchanted_bear),
            Some(2),
            "control bear should keep printed power"
        );
        assert_eq!(
            battlefield_lane_for_card_types(
                &game
                    .object(unenchanted_bear)
                    .expect("bear should exist")
                    .card_types
            ),
            BattlefieldLane::Creatures
        );
        assert!(
            enchanted_bears
                .iter()
                .all(|bear| game.current_power(*bear) == Some(1)),
            "cursed roles should set each attached bear to 1/1"
        );

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &protected_ids);
        let attached_host_ids: HashSet<_> = battlefield.iter()
            .flat_map(|permanent| permanent.attached_to_ids.iter().copied())
            .collect();
        assert_eq!(attached_host_ids, enchanted_bears.iter().map(|id| id.0).collect());
        let bear_groups: Vec<_> = battlefield
            .iter()
            .filter(|permanent| permanent.name == "Grizzly Bears")
            .collect();

        assert_eq!(
            bear_groups.len(),
            2,
            "unenchanted and cursed bears should not collapse together"
        );
        assert!(
            bear_groups
                .iter()
                .any(|group| group.count == 1 && group.power_toughness.as_deref() == Some("2/2")),
            "single unenchanted bear should stay in its own group: {bear_groups:?}"
        );
        assert!(
            bear_groups
                .iter()
                .any(|group| group.count == 3 && group.power_toughness.as_deref() == Some("1/1")),
            "matching cursed bears should group together: {bear_groups:?}"
        );
    }

    #[test]
    fn battlefield_grouping_separates_sickness_and_restores_cancelled_source() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        for creature in [true, false] {
            let mut card = test_bears_card();
            if !creature {
                card.name = "Test artifact".into();
                card.card_types = vec![CardType::Artifact];
            }
            let ids: Vec<_> = (0..4)
                .map(|_| game.create_object_from_card(&card, alice, Zone::Battlefield))
                .collect();
            for id in &ids {
                game.remove_summoning_sickness(*id);
            }
            let views = SnapshotObjectViewCache::default();
            let mut incremental = IncrementalBattlefieldGroups::default();
            incremental.update(&game, &HashSet::new(), &views);
            game.set_summoning_sick(ids[0]);
            let counts = |game: &GameState, protected: &HashSet<ObjectId>| {
                let (groups, _) = grouped_battlefield_for_player(game, alice, protected);
                let mut counts: Vec<_> = groups
                    .iter()
                    .filter(|group| group.name == card.name)
                    .map(|group| group.count)
                    .collect();
                counts.sort_unstable();
                counts
            };
            assert_eq!(counts(&game, &HashSet::new()), vec![1, 3]);
            let check_incremental =
                |game: &GameState,
                 groups: &mut IncrementalBattlefieldGroups,
                 protected: &HashSet<ObjectId>| {
                    groups.update(game, protected, &views);
                    let (full, _) = grouped_battlefield_for_player(game, alice, protected);
                    assert_eq!(
                        serde_json::to_value(groups.for_player(alice).0).unwrap(),
                        serde_json::to_value(full).unwrap()
                    );
                };
            check_incremental(&game, &mut incremental, &HashSet::new());
            game.remove_summoning_sickness(ids[0]);
            let decision =
                DecisionContext::Boolean(ironsmith::decisions::context::BooleanContext::new(
                    alice,
                    Some(ids[0]),
                    "Activate ability?",
                ));
            let protected = protected_object_ids_for_decision(Some(&decision));
            assert_eq!(counts(&game, &protected), vec![1, 3]);
            check_incremental(&game, &mut incremental, &protected);
            assert_eq!(counts(&game, &HashSet::new()), vec![4]);
            check_incremental(&game, &mut incremental, &HashSet::new());
        }
    }
    #[test]
    fn battlefield_snapshot_marks_summoning_sickness_and_active_aura() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bear = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        game.set_summoning_sick(bear);

        let role = game.create_object_from_definition(
            &cursed_role_token_definition(),
            alice,
            Zone::Battlefield,
        );
        assert!(game.attach_object_to_target(role, AttachmentTarget::Object(bear)));

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let bear_snapshot = battlefield
            .iter()
            .find(|permanent| permanent.member_ids.contains(&bear.0))
            .expect("expected Bears in battlefield snapshot");

        assert!(bear_snapshot.summoning_sick);
        assert!(bear_snapshot.has_active_aura);
    }

    #[test]
    fn battlefield_snapshot_lists_intrinsic_mana_from_basic_land_types() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let land = |id, name: &str, subtypes| {
            CardBuilder::new(CardId::from_raw(id), name)
                .card_types(vec![CardType::Land])
                .subtypes(subtypes)
                .build()
        };
        let savannah = game.create_object_from_card(
            &land(90_101, "Savannah", vec![Subtype::Forest, Subtype::Plains]),
            alice,
            Zone::Battlefield,
        );
        let wastes = game.create_object_from_card(&land(90_102, "Wastes", vec![]), alice, Zone::Battlefield);
        let bear = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        let arbor = game.create_object_from_card(
            &CardBuilder::new(CardId::from_raw(90_103), "Dryad Arbor")
                .card_types(vec![CardType::Land, CardType::Creature])
                .subtypes(vec![Subtype::Forest, Subtype::Dryad])
                .color_indicator(ironsmith::color::ColorSet::GREEN)
                .power_toughness(PowerToughness::fixed(1, 1))
                .build(),
            alice,
            Zone::Battlefield,
        );

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let intrinsic = |id: ObjectId| {
            battlefield
                .iter()
                .find(|permanent| permanent.member_ids.contains(&id.0))
                .expect("permanent in battlefield snapshot")
                .intrinsic_mana
                .clone()
        };
        assert_eq!(intrinsic(savannah), vec!["W", "G"]);
        assert!(intrinsic(wastes).is_empty());
        assert!(intrinsic(bear).is_empty());

        let snapshot = |id: ObjectId| {
            battlefield
                .iter()
                .find(|permanent| permanent.member_ids.contains(&id.0))
                .expect("permanent in battlefield snapshot")
        };
        assert_eq!(snapshot(savannah).card_types, vec!["land"]);
        assert!(snapshot(savannah).colors.is_empty());
        assert_eq!(snapshot(bear).card_types, vec!["creature"]);
        assert!(snapshot(bear).colors.is_empty());
        // A land creature is in the creature lane but still reports its land
        // type, and its color indicator makes it green.
        assert_eq!(snapshot(arbor).lane, "creatures");
        assert_eq!(snapshot(arbor).card_types, vec!["land", "creature"]);
        assert_eq!(snapshot(arbor).colors, vec!["green"]);
        assert_eq!(snapshot(arbor).intrinsic_mana, vec!["G"]);
    }

    #[test]
    fn snapshots_report_color_identity_from_cost_indicator_and_rules_text() {
        use ironsmith::color::ColorSet;
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        // A land without basic land types gets its identity from the mana
        // symbols in its rules text ("{T}: Add {U} or {R}.").
        let mut canal = CardBuilder::new(CardId::from_raw(90_111), "Spirebluff Canal")
            .card_types(vec![CardType::Land])
            .build();
        canal.rules_text_color_identity = ColorSet::BLUE.union(ColorSet::RED);
        let canal = game.create_object_from_card(&canal, alice, Zone::Battlefield);
        let wastes = game.create_object_from_card(
            &CardBuilder::new(CardId::from_raw(90_112), "Wastes")
                .card_types(vec![CardType::Land])
                .build(),
            alice,
            Zone::Battlefield,
        );
        let arbor = game.create_object_from_card(
            &CardBuilder::new(CardId::from_raw(90_113), "Dryad Arbor")
                .card_types(vec![CardType::Land, CardType::Creature])
                .subtypes(vec![Subtype::Forest, Subtype::Dryad])
                .color_indicator(ColorSet::GREEN)
                .power_toughness(PowerToughness::fixed(1, 1))
                .build(),
            alice,
            Zone::Battlefield,
        );

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let identity = |id: ObjectId| {
            battlefield
                .iter()
                .find(|permanent| permanent.member_ids.contains(&id.0))
                .expect("permanent in battlefield snapshot")
                .color_identity
                .clone()
        };
        assert_eq!(identity(canal), vec!["U", "R"]);
        assert!(identity(wastes).is_empty());
        assert_eq!(identity(arbor), vec!["G"]);

        let details = build_object_details_snapshot(&game, canal, None).expect("details");
        assert_eq!(details.color_identity, vec!["U", "R"]);
    }

    #[test]
    fn battlefield_snapshot_keeps_pt_counters_separate_from_other_modifiers() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bear = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
        game.object_mut(bear)
            .expect("bear should exist")
            .add_counters(CounterType::PlusOnePlusOne, 1);

        // Model an attached aura's continuous +2/+0 effect. The snapshot
        // should retain this modifier while excluding the separate +1/+1
        // counter from the P/T badge.
        game.effect_store
            .continuous_effects
            .add_effect(ContinuousEffect::new(
                bear,
                alice,
                EffectTarget::Specific(bear),
                Modification::ModifyPowerToughness {
                    power: 2,
                    toughness: 0,
                },
            ));

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        let bear_snapshot = battlefield
            .iter()
            .find(|permanent| permanent.member_ids.contains(&bear.0))
            .expect("expected Bears in battlefield snapshot");

        assert_eq!(bear_snapshot.power_toughness.as_deref(), Some("5/3"));
        assert_eq!(
            bear_snapshot.power_toughness_without_counters.as_deref(),
            Some("4/2")
        );
        assert!(bear_snapshot.pt_modified_by_effect);
        assert_eq!(
            bear_snapshot
                .counters
                .iter()
                .find(|counter| counter.kind == "+1/+1")
                .map(|counter| counter.amount),
            Some(1)
        );
    }

    #[test]
    fn battlefield_snapshot_highlights_buffs_and_nerfs_from_any_source() {
        let _id_counter_guard = crate::test_id_counter_guard();
        for (power, toughness, expected) in [
            (0, 0, false),
            (2, 2, true),
            (4, 4, true),
            (-1, -1, true),
            (0, -1, true),
        ] {
            let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
            let alice = PlayerId::from_index(0);
            let bear = game.create_object_from_card(&test_bears_card(), alice, Zone::Battlefield);
            game.object_mut(bear)
                .unwrap()
                .add_counters(CounterType::PlusOnePlusOne, 1);
            game.effect_store.continuous_effects.add_effect(ContinuousEffect::new(
                bear,
                alice,
                EffectTarget::Specific(bear),
                Modification::ModifyPowerToughness { power, toughness },
            ));
            let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
            let snapshot = battlefield
                .iter()
                .find(|permanent| permanent.id == bear.0)
                .unwrap();
            assert!(!snapshot.has_active_aura);
            assert_eq!(
                snapshot.pt_modified_by_effect, expected,
                "delta {power}/{toughness}"
            );
        }
    }

    #[test]
    fn battlefield_snapshot_separates_pt_counter_delta_from_card_stats() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let definition = CardDefinitionBuilder::new(
            CardId::from_raw(92_001),
            "Base P/T 0/0 Creature With +1/+1 Counter",
        )
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(0, 0))
        .build();
        let creature = game.create_object_from_definition(&definition, alice, Zone::Battlefield);
        game.object_mut(creature)
            .expect("creature should exist")
            .add_counters(CounterType::PlusOnePlusOne, 1);

        let (battlefield, _) = grouped_battlefield_for_player(
            &game,
            alice,
            &std::collections::HashSet::new(),
        );
        let snapshot = battlefield
            .iter()
            .find(|permanent| permanent.id == creature.0)
            .expect("counter creature should be in the battlefield snapshot");

        assert_eq!(snapshot.power_toughness.as_deref(), Some("1/1"));
        assert_eq!(
            snapshot.power_toughness_without_counters.as_deref(),
            Some("0/0")
        );
        assert_eq!(snapshot.counter_signature, "+1/+1:1");
        assert!(!snapshot.pt_modified_by_effect);
    }

    #[test]
    fn battlefield_grouping_splits_each_protected_legal_target() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bears_card = test_bears_card();
        let role_def = cursed_role_token_definition();
        let mut protected_ids = std::collections::HashSet::new();

        for _ in 0..3 {
            let bear = game.create_object_from_card(&bears_card, alice, Zone::Battlefield);
            let role = game.create_object_from_definition(&role_def, alice, Zone::Battlefield);
            assert!(
                game.attach_object_to_target(role, AttachmentTarget::Object(bear)),
                "role should attach to bear"
            );
            protected_ids.insert(bear);
        }

        let (battlefield, _) = grouped_battlefield_for_player(&game, alice, &protected_ids);
        let bear_groups: Vec<_> = battlefield
            .iter()
            .filter(|permanent| permanent.name == "Grizzly Bears")
            .collect();

        assert_eq!(
            bear_groups.len(),
            3,
            "every legal target should stay individually clickable"
        );
        assert!(
            bear_groups.iter().all(|group| group.count == 1),
            "protected legal targets should not be grouped: {bear_groups:?}"
        );
    }

    #[test]
    fn snapshot_object_view_cache_refreshes_tapped_state() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let protected_ids = std::collections::HashSet::new();
        let bears_card = test_bears_card();
        let bear = game.create_object_from_card(&bears_card, alice, Zone::Battlefield);
        let object_view_cache = SnapshotObjectViewCache::default();

        let (untapped_battlefield, _) = grouped_battlefield_for_player_with_cache(
            &game,
            alice,
            &protected_ids,
            &object_view_cache,
        );
        assert_eq!(
            object_view_cache.battlefield.borrow().len(),
            1,
            "first snapshot should populate one cached permanent view"
        );
        assert!(
            untapped_battlefield
                .iter()
                .any(|permanent| permanent.member_ids.contains(&bear.0) && !permanent.tapped),
            "initial cached view should show the bear as untapped: {untapped_battlefield:?}"
        );

        game.tap(bear);
        let (tapped_battlefield, _) = grouped_battlefield_for_player_with_cache(
            &game,
            alice,
            &protected_ids,
            &object_view_cache,
        );

        assert_eq!(
            object_view_cache.battlefield.borrow().len(),
            2,
            "a changed per-object key should create a fresh cached view"
        );
        assert!(
            tapped_battlefield
                .iter()
                .any(|permanent| permanent.member_ids.contains(&bear.0) && permanent.tapped),
            "second snapshot should not reuse the stale untapped view: {tapped_battlefield:?}"
        );
    }

    #[test]
    fn incremental_zone_views_retain_arrays_and_render_only_changed_raw_cards() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = test_bears_card();
        let hand: Vec<_> = (0..128)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Hand))
            .collect();
        let grave: Vec<_> = (0..128)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Graveyard))
            .collect();
        let cache = SnapshotObjectViewCache::default();
        let grants = std::cell::OnceCell::new();
        let _ = grants.set(Vec::new());
        let first_hand = cache.hand_cards(&game, alice, alice, None, 2);
        let first_grave =
            cache.zone_cards(&game, alice, alice, Zone::Graveyard, None, &grants, false);
        assert!(Arc::ptr_eq(
            &first_hand,
            &cache.hand_cards(&game, alice, alice, None, 2)
        ));
        assert!(Arc::ptr_eq(
            &first_grave,
            &cache.zone_cards(&game, alice, alice, Zone::Graveyard, None, &grants, false)
        ));
        assert_eq!(cache.hands.borrow()[&alice].rendered, 128);
        game.object_mut(hand[19]).unwrap().name = "Renamed hand card".into();
        let second_hand = cache.hand_cards(&game, alice, alice, None, 2);
        assert_eq!(cache.hands.borrow()[&alice].rendered, 129);
        assert!(Arc::ptr_eq(&first_hand[0], &second_hand[0]));
        assert_eq!(
            second_hand
                .iter()
                .find(|card| card.id == hand[19].0)
                .unwrap()
                .name,
            "Renamed hand card"
        );
        assert!(Arc::ptr_eq(
            &first_grave,
            &cache.zone_cards(&game, alice, alice, Zone::Graveyard, None, &grants, false)
        ));
        game.object_mut(grave[7]).unwrap().name = "Renamed graveyard card".into();
        let second_grave =
            cache.zone_cards(&game, alice, alice, Zone::Graveyard, None, &grants, false);
        assert_eq!(
            cache.zones.borrow()[&(alice, Zone::Graveyard)].rendered,
            129
        );
        assert!(Arc::ptr_eq(&first_grave[0], &second_grave[0]));
        let expected: Vec<_> = game.players[0]
            .graveyard
            .iter()
            .rev()
            .map(|id| {
                build_zone_card_snapshot(
                    &game,
                    alice,
                    None,
                    game.object(*id).unwrap(),
                    Zone::Graveyard,
                )
            })
            .collect();
        assert_eq!(
            serde_json::to_value(second_grave).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }

    #[test]
    fn incremental_exile_visibility_handles_grants_expiry_perspective_and_rollback() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = test_bears_card();
        let first = game.create_object_from_card(&card, alice, Zone::Exile);
        let second = game.create_object_from_card(&card, alice, Zone::Exile);
        game.set_face_down(first);
        game.set_face_down(second);
        let cache = SnapshotObjectViewCache::default();
        let grants = std::cell::OnceCell::new();
        let _ = grants.set(Vec::new());
        let hidden = cache.zone_cards(&game, alice, bob, Zone::Exile, None, &grants, false);
        assert!(
            hidden
                .iter()
                .all(|card| card.oracle_text.is_empty() && card.name == hidden_object_label())
        );
        let checkpoint = game.clone();
        game.grant_face_down_exile_view(first, bob);
        let visible = cache.zone_cards(&game, alice, bob, Zone::Exile, None, &grants, false);
        assert_eq!(
            cache.zones.borrow()[&(alice, Zone::Exile)].rendered,
            3,
            "one permission grant should re-render one card"
        );
        assert_eq!(
            visible.iter().find(|card| card.id == first.0).unwrap().name,
            "Grizzly Bears"
        );
        assert_eq!(
            visible
                .iter()
                .find(|card| card.id == second.0)
                .unwrap()
                .name,
            hidden_object_label()
        );
        let alice_view = cache.zone_cards(&game, alice, alice, Zone::Exile, None, &grants, false);
        assert!(
            alice_view
                .iter()
                .all(|card| card.name == hidden_object_label())
        );
        let view = ActiveViewedCards {
            acknowledged_by: Vec::new(),
            viewer: bob,
            subject: alice,
            zone: Zone::Exile,
            cards: vec![second],
            card_stable_ids: vec![game.object(second).unwrap().stable_id],
            public: false,
            source: None,
            description: "Temporary reveal".into(),
        };
        let both = cache.zone_cards(&game, alice, bob, Zone::Exile, Some(&view), &grants, false);
        assert!(both.iter().all(|card| card.name == "Grizzly Bears"));
        let expired = cache.zone_cards(&game, alice, bob, Zone::Exile, None, &grants, false);
        assert_eq!(
            expired
                .iter()
                .find(|card| card.id == second.0)
                .unwrap()
                .name,
            hidden_object_label()
        );
        game = checkpoint;
        let restored = cache.zone_cards(&game, alice, bob, Zone::Exile, None, &grants, false);
        assert!(
            restored
                .iter()
                .all(|card| card.name == hidden_object_label())
        );
    }

    #[test]
    fn attachment_cycles_have_finite_group_signatures() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = test_bears_card();
        let first = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let second = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.object_mut(first).unwrap().attached_to = Some(AttachmentTarget::Object(second));
        game.object_mut(second).unwrap().attached_to = Some(AttachmentTarget::Object(first));
        let signature = object_characteristic_signature(&game, game.object(first).unwrap(), true);
        assert!(signature.contains("attachment_cycle:"));
        assert!(signature.len() < 10000);
    }

    #[test]
    fn connive_keeps_zone_visibility_independent_of_the_discard() {
        use ironsmith::{DecisionMaker, EffectContext, EffectExecutor};
        let _id_counter_guard = crate::test_id_counter_guard();
        let actor = PlayerId(0);
        let opponent = PlayerId(1);
        struct Discard(ObjectId);
        impl DecisionMaker for Discard {
            fn decide_objects(&mut self, _: &GameState, _: &SelectObjectsContext) -> Vec<ObjectId> {
                vec![self.0]
            }
            fn decide_boolean(
                &mut self,
                _: &GameState,
                _: &ironsmith::decisions::context::BooleanContext,
            ) -> bool {
                true
            }
            fn decide_options(
                &mut self,
                _: &GameState,
                ctx: &ironsmith::decisions::context::SelectOptionsContext,
            ) -> Vec<usize> {
                ctx.options
                    .iter()
                    .filter(|option| option.legal)
                    .find(|option| option.description.to_lowercase().contains("library"))
                    .or_else(|| ctx.options.iter().find(|option| option.legal))
                    .map(|option| vec![option.index])
                    .unwrap_or_default()
            }
        }
        let put = |g: &mut GameState, name: &str, player, zone| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../web/ui/public/cards")
                .join(format!("{name}.json"));
            let package: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let mut card = ironsmith_runtime_catalog::artifact_materializer::materialize_artifact(
                &serde_json::from_value(package["artifacts"][0].clone()).unwrap(),
            )
            .unwrap();
            card.card.id = CardId::new();
            g.create_object_from_definition(&card, player, zone)
        };
        for (hand, top, wheel) in [
            (None, None, false),
            (Some("telepathy"), None, false),
            (None, Some("melek-izzet-paragon"), false),
            (Some("telepathy"), Some("lantern-of-insight"), false),
            (Some("revelation"), Some("future-sight"), false),
            (None, None, true),
        ] {
            let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
            if let Some(hand) = hand {
                put(&mut g, hand, opponent, Zone::Battlefield);
            }
            if let Some(top) = top {
                put(&mut g, top, actor, Zone::Battlefield);
            }
            if wheel {
                let aura = put(&mut g, "wheel-of-sun-and-moon", actor, Zone::Battlefield);
                assert!(g.attach_object_to_target(aura, AttachmentTarget::Player(actor)));
            } else {
                put(&mut g, "library-of-leng", actor, Zone::Battlefield);
            }
            let source = put(&mut g, "ledger-shredder", actor, Zone::Battlefield);
            let discarded = put(&mut g, "grizzly-bears", actor, Zone::Hand);
            put(&mut g, "mountain", actor, Zone::Hand);
            put(&mut g, "plains", actor, Zone::Library);
            put(&mut g, "island", actor, Zone::Library);
            let views = SnapshotObjectViewCache::default();
            let mut groups = IncrementalBattlefieldGroups::default();
            groups.update(&g, &HashSet::new(), &views);
            // Prime the same cached card lists the client uses before the discard.
            for viewer in [actor, opponent, PlayerId(2)] {
                let (t, h) = groups.visibility_for_player(&g, viewer, actor);
                views.persistent_look_cards(&g, actor, viewer, t, h);
            }
            let mut dm = Discard(discarded);
            ironsmith::effects::ConniveEffect::new(ChooseSpec::Source)
                .execute(&mut g, &mut EffectContext::new(source, actor, &mut dm))
                .unwrap();
            let counters = g
                .object(source)
                .unwrap()
                .counters
                .get(&CounterType::PlusOnePlusOne)
                .copied()
                .unwrap_or(0);
            assert_eq!(
                counters,
                u32::from(wheel),
                "hand={hand:?}, top={top:?}, wheel={wheel}"
            );
            let player = g.player(actor).unwrap();
            assert_eq!(player.hand.len(), 2);
            let library_top = g.object(*player.library.last().unwrap()).unwrap();
            assert_eq!(
                library_top.name.as_str(),
                if wheel { "Plains" } else { "Grizzly Bears" }
            );
            groups.update(&g, &HashSet::new(), &views);
            for viewer in [actor, opponent, PlayerId(2)] {
                let (t, h) = groups.visibility_for_player(&g, viewer, actor);
                assert_eq!((t, h), (top.is_some(), hand.is_some()));
                let cards = views.persistent_look_cards(&g, actor, viewer, t, h);
                let names: Vec<_> = cards.iter().map(|card| card.name.as_str()).collect();
                assert_eq!(names.contains(&"Mountain"), h);
                assert_eq!(names.contains(&"Island"), h);
                assert_eq!(names.contains(&"Grizzly Bears"), t);
            }
        }
    }

    #[test]
    fn incremental_visibility_matches_full_rules_through_control_and_removal() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = CardDefinitionBuilder::new(CardId::from_raw(9986), "Visibility source")
            .card_types(vec![CardType::Enchantment])
            .with_ability(ironsmith::ability::Ability::static_ability(
                ironsmith::static_abilities::StaticAbility::look_at_top_card_of_library(),
            ))
            .with_ability(ironsmith::ability::Ability::static_ability(
                ironsmith::static_abilities::StaticAbility::opponents_play_with_hands_revealed(),
            ))
            .build();
        let source = game.create_object_from_definition(&card, alice, Zone::Battlefield);
        let views = SnapshotObjectViewCache::default();
        let mut groups = IncrementalBattlefieldGroups::default();
        let compare = |game: &GameState, groups: &mut IncrementalBattlefieldGroups| {
            groups.update(game, &HashSet::new(), &views);
            for perspective in [alice, bob] {
                for player in [alice, bob] {
                    assert_eq!(
                        groups.visibility_for_player(game, perspective, player),
                        (
                            can_view_library_top(game, perspective, player),
                            hand_revealed_by_static_ability(game, player)
                        )
                    );
                }
            }
        };
        compare(&game, &mut groups);
        game.set_current_controller(source, bob).expect("finite controller fixture must refresh successfully");
        compare(&game, &mut groups);
        let checkpoint = game.clone();
        game.remove_object(source);
        compare(&game, &mut groups);
        game = checkpoint;
        compare(&game, &mut groups);
    }

    #[test]
    fn incremental_attachment_groups_match_full_rebuild_after_local_and_global_edits() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let card = test_bears_card();
        let bear = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let other = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let role = game.create_object_from_definition(
            &cursed_role_token_definition(),
            alice,
            Zone::Battlefield,
        );
        assert!(game.attach_object_to_target(role, AttachmentTarget::Object(bear)));
        let views = SnapshotObjectViewCache::default();
        let mut groups = IncrementalBattlefieldGroups::default();
        let protected = HashSet::new();
        let compare = |game: &GameState, groups: &mut IncrementalBattlefieldGroups| {
            groups.update(game, &protected, &views);
            for player in [alice, bob] {
                let (full, _) = grouped_battlefield_for_player(game, player, &protected);
                assert_eq!(
                    serde_json::to_value(groups.for_player(player).0).unwrap(),
                    serde_json::to_value(full).unwrap()
                );
            }
        };
        compare(&game, &mut groups);
        game.tap(role);
        compare(&game, &mut groups);
        assert!(game.attach_object_to_target(role, AttachmentTarget::Object(other)));
        compare(&game, &mut groups);
        game.set_current_controller(role, bob).expect("finite controller fixture must refresh successfully");
        compare(&game, &mut groups);
        game.remove_object(role);
        compare(&game, &mut groups);
    }

    #[test]
    fn battlefield_damage_updates_split_and_rejoin_groups() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = test_bears_card();
        let first = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state should refresh");
        let views = SnapshotObjectViewCache::default();
        let mut groups = IncrementalBattlefieldGroups::default();
        let protected = HashSet::new();
        groups.update(&game, &protected, &views);
        assert_eq!(groups.for_player(alice).0.len(), 1);
        game.mark_damage(first, 1);
        groups.update(&game, &protected, &views);
        let damaged = groups.for_player(alice).0;
        assert_eq!(damaged.len(), 2);
        assert_eq!(damaged.iter().find(|group| group.id == first.0).unwrap().damage, 1);
        game.set_damage_marked(first, 2);
        groups.update(&game, &protected, &views);
        assert_eq!(groups.for_player(alice).0.iter().find(|group| group.id == first.0).unwrap().damage, 2);
        game.clear_damage(first);
        groups.update(&game, &protected, &views);
        assert_eq!(groups.for_player(alice).0.len(), 1);
        assert_eq!(groups.for_player(alice).0[0].damage, 0);
        game.mark_damage(first, 1);
        groups.update(&game, &protected, &views);
        game.set_damage_marked(first, 0);
        groups.update(&game, &protected, &views);
        assert_eq!(groups.for_player(alice).0.len(), 1);
        game.mark_damage(first, 1);
        groups.update(&game, &protected, &views);
        ironsmith::turn::execute_cleanup_step(&mut game);
        groups.update(&game, &protected, &views);
        assert_eq!(groups.for_player(alice).0.len(), 1);
        assert_eq!(groups.for_player(alice).0[0].damage, 0);
    }

    #[test]
    fn phased_out_permanents_leave_their_group_and_rejoin_on_phasing_in() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = test_bears_card();
        let first = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state should refresh");
        let views = SnapshotObjectViewCache::default();
        let mut groups = IncrementalBattlefieldGroups::default();
        let protected = HashSet::new();
        groups.update(&game, &protected, &views);
        let present = groups.for_player(alice).0;
        assert_eq!(present.len(), 1);
        assert!(serde_json::to_value(&*present[0]).unwrap().get("phased_out").is_none());

        game.phase_out(first);
        groups.update(&game, &protected, &views);
        let split = groups.for_player(alice).0;
        assert_eq!(split.len(), 2, "a phased-out bear is still shown, apart from the other");
        for group in split.iter() {
            assert_eq!(group.phased_out, group.id == first.0);
        }
        let out = split.iter().find(|group| group.phased_out).unwrap();
        assert_eq!(serde_json::to_value(&**out).unwrap()["phased_out"], true);

        game.phase_in(first);
        groups.update(&game, &protected, &views);
        let rejoined = groups.for_player(alice).0;
        assert_eq!(rejoined.len(), 1);
        assert!(!rejoined[0].phased_out);
    }

    #[test]
    fn incremental_groups_reuse_unchanged_members_and_match_full_rebuild_after_rollback() {
        let _id_counter_guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = test_bears_card();
        let first = game.create_object_from_card(&card, alice, Zone::Battlefield);
        let second = game.create_object_from_card(&card, alice, Zone::Battlefield);
        game.refresh_continuous_state().expect("test continuous state should refresh");
        let protected = HashSet::from([first, second]);
        let views = SnapshotObjectViewCache::default();
        let mut groups = IncrementalBattlefieldGroups::default();
        groups.update(&game, &protected, &views);
        let original = groups.for_player(alice).0;
        let checkpoint = game.clone();
        game.mark_damage(first, 1);
        groups.update(&game, &protected, &views);
        assert!(!Arc::ptr_eq(&original, &groups.for_player(alice).0));
        assert_eq!(groups.for_player(alice).0.iter().find(|group| group.id == first.0).unwrap().damage, 1);
        groups.update(&game, &protected, &views);
        assert_eq!(groups.objects_updated, 3);
        assert_eq!(groups.groups_rebuilt, 3);
        game.tap(first);
        groups.update(&game, &protected, &views);
        assert_eq!(
            groups.objects_updated, 4,
            "one local mutation must visit one object"
        );
        assert_eq!(groups.groups_rebuilt, 4);
        let after = groups.for_player(alice).0;
        let unchanged = after.iter().find(|group| group.id == second.0).unwrap();
        assert!(Arc::ptr_eq(
            unchanged,
            original.iter().find(|group| group.id == second.0).unwrap()
        ));
        let (full, _) = grouped_battlefield_for_player(&game, alice, &protected);
        assert_eq!(
            serde_json::to_value(&after).unwrap(),
            serde_json::to_value(full).unwrap()
        );
        game = checkpoint;
        game.tap(second);
        groups.update(&game, &protected, &views);
        let (full, _) = grouped_battlefield_for_player(&game, alice, &protected);
        assert_eq!(
            serde_json::to_value(groups.for_player(alice).0).unwrap(),
            serde_json::to_value(full).unwrap()
        );
        let mut order = game.battlefield.to_vec();
        order.reverse();
        game.reorder_battlefield(&order).unwrap();
        groups.update(&game, &HashSet::new(), &views);
        let (full, _) = grouped_battlefield_for_player(&game, alice, &HashSet::new());
        assert_eq!(
            serde_json::to_value(groups.for_player(alice).0).unwrap(),
            serde_json::to_value(full).unwrap()
        );
    }

    /// A new derived revision regroups only the permanents whose rendered
    /// view changed, and the result still equals a full rebuild.
    #[test]
    fn revision_only_changes_regroup_just_the_permanents_whose_view_changed() {
        let _id_counter_guard = crate::test_id_counter_guard();
        use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let card = test_bears_card();
        let bears: Vec<_> = (0..3)
            .map(|_| game.create_object_from_card(&card, alice, Zone::Battlefield))
            .collect();
        game.refresh_continuous_state().expect("test continuous state should refresh");
        let none = HashSet::new();
        let views = SnapshotObjectViewCache::default();
        let mut groups = IncrementalBattlefieldGroups::default();
        let full = |game: &GameState| {
            serde_json::to_value(grouped_battlefield_for_player(game, alice, &HashSet::new()).0).unwrap()
        };
        groups.update(&game, &none, &views);
        assert_eq!(groups.for_player(alice).0.len(), 1);
        let before = groups.for_player(alice).0;
        let visited = groups.objects_updated;

        game.invalidate_continuous_state_public();
        game.refresh_continuous_state().expect("test continuous state should refresh");
        groups.update(&game, &none, &views);
        assert_eq!(groups.objects_updated, visited, "an unchanged view is not regrouped");
        assert!(Arc::ptr_eq(&before, &groups.for_player(alice).0));
        assert_eq!(serde_json::to_value(groups.for_player(alice).0).unwrap(), full(&game));

        game.effect_store.continuous_effects.add_effect(ContinuousEffect::new(
            bears[0],
            alice,
            EffectTarget::Specific(bears[0]),
            Modification::ModifyPowerToughness { power: 1, toughness: 1 },
        ));
        game.refresh_continuous_state().expect("test continuous state should refresh");
        groups.update(&game, &none, &views);
        assert_eq!(groups.for_player(alice).0.len(), 2, "the pumped bear leaves the group");
        assert_eq!(serde_json::to_value(groups.for_player(alice).0).unwrap(), full(&game));
    }

    #[test]
    fn battlefield_grouping_uses_current_controller_for_temporary_control_effects() {
        let _id_counter_guard = crate::test_id_counter_guard();
        use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
        use ironsmith::effect::Until;

        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let protected_ids = std::collections::HashSet::new();
        let bears_card = test_bears_card();
        let bear = game.create_object_from_card(&bears_card, bob, Zone::Battlefield);

        game.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(
                bear,
                alice,
                EffectTarget::Specific(bear),
                Modification::ChangeController(alice),
            )
            .until(Until::EndOfTurn)
            .with_expires_end_of_turn(game.turn.turn_number),
        );
        game.refresh_continuous_state().expect("test continuous state should refresh");

        assert_eq!(
            game.current_controller(bear),
            Some(alice),
            "continuous control effect should make Alice the current controller"
        );

        let (alice_battlefield, alice_total) =
            grouped_battlefield_for_player(&game, alice, &protected_ids);
        let (bob_battlefield, bob_total) =
            grouped_battlefield_for_player(&game, bob, &protected_ids);

        assert_eq!(alice_total, 1, "Alice should see the stolen bear");
        assert!(
            alice_battlefield
                .iter()
                .any(|permanent| permanent.member_ids.contains(&bear.0)),
            "Alice's battlefield snapshot should contain the stolen bear: {alice_battlefield:?}"
        );
        assert_eq!(bob_total, 0, "Bob should no longer see the stolen bear");
        assert!(
            bob_battlefield.is_empty(),
            "Bob's battlefield snapshot should not contain the stolen bear: {bob_battlefield:?}"
        );
    }

    #[test]
    fn type_line_display_compacts_all_creature_types() {
        let mut subtypes = vec![Subtype::Shapeshifter];
        for subtype in Subtype::all_creature_types() {
            if !subtypes.contains(subtype) {
                subtypes.push(*subtype);
            }
        }

        let (display, badges) = format_type_line_display_parts(
            &[],
            &[CardType::Creature],
            &subtypes,
            &[Subtype::Shapeshifter],
        );

        assert_eq!(display, "Creature - Shapeshifter");
        assert_eq!(badges, vec!["All creature types"]);
    }

    #[test]
    fn type_line_display_keeps_normal_subtypes_inline() {
        let (display, badges) = format_type_line_display_parts(
            &[],
            &[CardType::Creature],
            &[Subtype::Angel, Subtype::Advisor],
            &[Subtype::Angel],
        );

        assert_eq!(display, "Creature - Angel Advisor");
        assert!(badges.is_empty());
    }

    #[test]
    fn type_line_names_custom_subtypes_and_multiword_types() {
        let custom = ironsmith_core::custom_subtypes::CustomSubtype::new(
            "Hushbloom",
            ironsmith_core::types::SubtypeFamily::Artifact,
        )
        .unwrap();
        assert_eq!(
            format_type_line_parts(&[], &[CardType::Artifact], &[Subtype::Custom(custom)]),
            "Artifact - Hushbloom"
        );
        assert_eq!(
            format_type_line_parts(&[], &[CardType::Creature], &[Subtype::TimeLord]),
            "Creature - Time Lord"
        );
    }
}

/// The inspector greys an ability out from a yes/no affordability answer, and
/// asking the ranked planner for that answer costs exponentially more as
/// untapped mana sources accumulate. These pin both halves: the cheap existence
/// check must agree with the ranked planner, and must stay cheap.
#[cfg(test)]
mod mana_payment_preview {
    use ironsmith::costs::PaymentReason;
    use ironsmith::ids::{ObjectId, PlayerId};
    use ironsmith::mana::{ManaCost, ManaSymbol};
    use ironsmith::mana_payment::{
        ManaPaymentRequest, check_mana_payment, last_mana_payment_perf, plan_first_mana_payment,
        plan_mana_payment,
    };

    fn request(source: ObjectId, pips: Vec<Vec<ManaSymbol>>) -> ManaPaymentRequest {
        ManaPaymentRequest::new(
            PlayerId::from_index(0),
            source,
            PaymentReason::ActivateAbility,
            ManaCost::from_pips(pips),
        )
    }

    fn costs() -> Vec<(&'static str, Vec<Vec<ManaSymbol>>)> {
        vec![
            ("{1}", vec![vec![ManaSymbol::Generic(1)]]),
            ("{4}", vec![vec![ManaSymbol::Generic(4)]]),
            ("{9}", vec![vec![ManaSymbol::Generic(9)]]),
            (
                "{B}{B}",
                vec![vec![ManaSymbol::Black], vec![ManaSymbol::Black]],
            ),
            (
                "{2}{U}",
                vec![vec![ManaSymbol::Generic(2)], vec![ManaSymbol::Blue]],
            ),
            (
                "{R}{G}",
                vec![vec![ManaSymbol::Red], vec![ManaSymbol::Green]],
            ),
            ("{B/G}", vec![vec![ManaSymbol::Black, ManaSymbol::Green]]),
        ]
    }

    fn board(lands: &[&str]) -> (crate::WasmGame, ObjectId) {
        let mut wasm = crate::WasmGame::new();
        let source = wasm
            .add_card_to_zone(
                0,
                "Yawgmoth, Thran Physician".to_string(),
                "battlefield".to_string(),
                true,
            )
            .expect("source permanent");
        for land in lands {
            wasm.add_card_to_zone(0, (*land).to_string(), "battlefield".to_string(), true)
                .expect("land");
        }
        wasm.game.refresh_continuous_state().expect("test continuous state should refresh");
        (wasm, ObjectId::from_raw(source))
    }

    #[test]
    fn existence_check_agrees_with_the_ranked_planner() {
        let _guard = crate::test_id_counter_guard();
        for lands in [
            vec!["Swamp"; 8],
            vec!["Swamp", "Island", "Forest", "Mountain", "Plains", "Swamp"],
            vec!["Swamp", "Swamp", "Command Tower", "Bloodstained Mire"],
        ] {
            let (wasm, source) = board(&lands);
            for (label, pips) in costs() {
                let request = request(source, pips);
                assert_eq!(
                    plan_first_mana_payment(&wasm.game, &request).is_ok(),
                    check_mana_payment(&wasm.game, &request).is_ok(),
                    "the preview's existence check disagrees with the ranked planner \
                     on {label} over {lands:?}"
                );
            }
        }
    }

    #[test]
    fn existence_check_does_not_explode_with_untapped_sources() {
        let _guard = crate::test_id_counter_guard();
        // "{4}" over identical sources used to be the worst case: every subset
        // of four Swamps is a distinct ranked plan. Tapping a Swamp changes
        // nothing else on the board, so this is now solved as an assignment and
        // neither call searches at all.
        let (wasm, source) = board(&vec!["Swamp"; 8]);
        let request = request(source, vec![vec![ManaSymbol::Generic(4)]]);

        assert!(plan_first_mana_payment(&wasm.game, &request).is_ok());
        let ranked = last_mana_payment_perf();
        assert!(check_mana_payment(&wasm.game, &request).is_ok());
        let checked = last_mana_payment_perf();

        assert_eq!(
            ranked.searched_selections, 0,
            "tap-only Swamps should never reach the cloning search"
        );
        assert!(ranked.analytic_selections > 0);
        assert_eq!(
            ranked.visited_nodes, 0,
            "ranking a tap-only board should not expand search nodes"
        );
        // The existence check still follows a single candidate line rather than
        // measuring every source, so it keeps searching. What matters is that
        // its cost tracks the four pips, not the 70 four-Swamp subsets.
        assert!(
            checked.visited_nodes <= 8,
            "the existence check should track the pip count, not the subset \
             count, got {}",
            checked.visited_nodes
        );
    }

    #[test]
    fn existence_check_stays_cheaper_than_ranking_when_a_search_is_needed() {
        let _guard = crate::test_id_counter_guard();
        // Ancient Tomb's ability also deals damage, so it is not a pure mana
        // producer and the assignment declines it. The original guarantee still
        // has to hold on that path: answering "can this be paid" must cost far
        // less than ranking every plan.
        let (wasm, source) = board(&vec!["Ancient Tomb"; 8]);
        let request = request(source, vec![vec![ManaSymbol::Generic(9)]]);

        assert!(plan_mana_payment(&wasm.game, &request).is_ok());
        let ranked_nodes = last_mana_payment_perf().visited_nodes;
        assert!(check_mana_payment(&wasm.game, &request).is_ok());
        let check_nodes = last_mana_payment_perf().visited_nodes;

        assert!(
            ranked_nodes > 0,
            "this board is meant to exercise the search path"
        );
        assert!(
            check_nodes * 8 < ranked_nodes,
            "the preview should settle the answer in far fewer nodes than ranking \
             every plan: {check_nodes} vs {ranked_nodes}"
        );
    }
}

/// The dependency baseline only covers objects some effect can reach, so a card
/// that reaches a hidden zone has to keep working. Arcane Adaptation is the one
/// in the registry that does: "creature cards you own that aren't on the
/// battlefield" compiles to filters naming Hand and Library.
#[cfg(test)]
mod hidden_zone_continuous_effects {
    use ironsmith::ids::ObjectId;
    use ironsmith::types::Subtype;

    #[test]
    fn arcane_adaptation_types_creature_cards_in_hand_and_library() {
        let _guard = crate::test_id_counter_guard();
        let mut wasm = crate::WasmGame::new();
        let adaptation = wasm
            .add_card_to_zone(
                0,
                "Arcane Adaptation".to_string(),
                "battlefield".to_string(),
                true,
            )
            .expect("Arcane Adaptation should enter the battlefield");
        wasm.game
            .set_chosen_creature_type(ObjectId::from_raw(adaptation), Subtype::Shapeshifter);

        let placements = [
            ("hand", "hand"),
            ("library", "library"),
            ("graveyard", "graveyard"),
            ("battlefield", "battlefield"),
        ]
        .map(|(label, zone)| {
            let id = wasm
                .add_card_to_zone(0, "Grizzly Bears".to_string(), zone.to_string(), true)
                .unwrap_or_else(|_| panic!("a bear should go to the {zone}"));
            (label, ObjectId::from_raw(id))
        });
        wasm.game.refresh_continuous_state().expect("test continuous state should refresh");

        for (label, id) in placements {
            let chars = wasm
                .game
                .calculated_characteristics(id)
                .unwrap_or_else(|| panic!("characteristics for the bear in the {label}"));
            assert!(
                chars.subtypes.contains(&Subtype::Shapeshifter),
                "the bear in the {label} should be the chosen type, got {:?}",
                chars.subtypes
            );
        }
    }
}

#[cfg(test)]
mod scoped_revealed_hand_tests {
    use super::*;
    use ironsmith::ability::Ability;
    use ironsmith::cards::builders::CardDefinitionBuilder;
    use ironsmith::static_abilities::StaticAbility;
    use ironsmith::{CardId, CardType, Zone};
    #[test]
    fn pregame_and_later_hand_reveals_refresh_the_same_cached_hand() {
        let _ids = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let owner = PlayerId(0);
        let viewer = PlayerId(1);
        let def = CardDefinitionBuilder::new(CardId::new(), "Hand card")
            .card_types(vec![CardType::Artifact]).build();
        let opening = game.create_object_from_definition(&def, owner, Zone::Hand);
        let forecast = game.create_object_from_definition(&def, owner, Zone::Hand);
        let phoenix = game.create_object_from_definition(&def, owner, Zone::Hand);
        game.create_object_from_definition(&def, owner, Zone::Hand);
        let cache = SnapshotObjectViewCache::default();
        let check = |game: &GameState, mut expected: Vec<u64>| {
            let mut visible: Vec<_> = cache.hand_cards(game, owner, viewer, None, 0)
                .iter().map(|card| card.id).collect();
            let mut inspectable: Vec<_> = cache.persistent_look_cards(game, owner, viewer, false, false)
                .iter().map(|card| card.id).collect();
            expected.sort_unstable();
            visible.sort_unstable();
            inspectable.sort_unstable();
            assert_eq!(visible, expected);
            assert_eq!(inspectable, expected);
        };
        game.reveal_opening_hand_card(opening);
        check(&game, vec![opening.0]);
        game.end_opening_hand_reveals();
        check(&game, vec![]);
        game.reveal_hand_card_until_upkeep_ends(forecast);
        game.reveal_hand_card_until_owners_next_turn(phoenix, owner, true);
        check(&game, vec![forecast.0, phoenix.0]);
        game.move_object_by_effect(forecast, Zone::Exile);
        check(&game, vec![phoenix.0]);
        game.next_turn();
        check(&game, vec![phoenix.0]);
        game.next_turn();
        check(&game, vec![]);
    }

    #[test]
    fn public_hand_scopes_match_cached_and_sync_views_through_control_phase_and_leave() {
        let _ids = crate::test_id_counter_guard();
        for (scope, ability) in [
            (0, StaticAbility::controller_plays_with_hand_revealed()),
            (1, StaticAbility::players_play_with_hands_revealed()),
            (2, StaticAbility::opponents_play_with_hands_revealed()),
        ] {
            let mut game = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into(), "Dan".into()], 20);
            let [a, b, c, d] = [0, 1, 2, 3].map(PlayerId::from_index);
            game.set_teams(vec![vec![a, c], vec![b, d]]).unwrap();
            let definition = CardDefinitionBuilder::new(CardId::new(), "Public hand scope probe")
                .card_types(vec![CardType::Enchantment]).with_ability(Ability::static_ability(ability)).build();
            let host = game.create_object_from_definition(&definition, a, Zone::Battlefield);
            let views = SnapshotObjectViewCache::default(); let mut groups = IncrementalBattlefieldGroups::default();
            let check = |game: &GameState, groups: &mut IncrementalBattlefieldGroups, controller: PlayerId, active: bool| {
                groups.update(game, &HashSet::new(), &views);
                for viewer in [a, b, c, d] { for subject in [a, b, c, d] {
                    let expected = active && match scope { 0 => subject == controller, 1 => true, _ => game.are_opponents(controller, subject) };
                    let (top, hand) = groups.visibility_for_player(game, viewer, subject);
                    assert!(!top, "revealing hands grants no library information"); assert_eq!(hand, expected);
                    assert_eq!(crate::hand_revealed_by_static_ability(game, subject), expected);
                } }
            };
            check(&game, &mut groups, a, true);
            game.set_current_controller(host, b).unwrap(); check(&game, &mut groups, b, true);
            game.phase_out(host); check(&game, &mut groups, b, false);
            game.phase_in(host); check(&game, &mut groups, b, true);
            game.move_object_by_effect(host, Zone::Graveyard).unwrap(); check(&game, &mut groups, b, false);
        }
    }
}

// Frozen whole-card source evidence; authored scenarios remain UNRUN.
#[cfg(test)]
#[path = "public_revealed_hand_source_tests.rs"]
mod public_revealed_hand_source_tests;

#[cfg(test)]
mod land_type_ability_loss_surface_tests {
    use super::*;
    use ironsmith::ids::PlayerId;
    use ironsmith::zone::Zone;

    // CR 305.7: Magus of the Moon replaces Urza's Tower's printed mana
    // ability with the Mountain's intrinsic one. The frame must not keep the
    // printed line just because the ability count is unchanged.
    #[test]
    fn magus_of_the_moon_replaces_urzas_tower_printed_line() {
        let _guard = crate::test_id_counter_guard();
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let tower = ironsmith_registry_test::compile_to_runtime_definition(
            "Urza's Tower",
            "Type: Land — Urza's Power-Plant\n{T}: Add {C}. If you control an Urza's Mine and an Urza's Power-Plant, add {C}{C}{C} instead.",
            false,
        )
        .expect("tower should compile");
        let magus = ironsmith_registry_test::compile_to_runtime_definition(
            "Magus of the Moon",
            "Mana cost: {2}{R}\nType: Creature — Human Wizard\nPower/Toughness: 2/2\nNonbasic lands are Mountains.",
            false,
        )
        .expect("magus should compile");
        let tower_id = game.create_object_from_definition(&tower, alice, Zone::Battlefield);
        game.create_object_from_definition(&magus, bob, Zone::Battlefield);
        game.refresh_continuous_state().unwrap();

        let object = game.object(tower_id).unwrap();
        let current = game.calculated_characteristics(tower_id).unwrap();
        let surface = current_ability_surface_texts_for_battlefield(&game, object, Some(&current));
        assert!(
            surface.iter().all(|line| !line.contains("Urza's Mine")),
            "printed Tower line survived ability loss: {surface:?}"
        );
        assert!(
            surface.iter().any(|line| line.contains("{R}")),
            "Mountain mana ability missing: {surface:?}"
        );
    }
}

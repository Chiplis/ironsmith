// SPDX-License-Identifier: GPL-3.0-or-later
//! ComputerUtil.isETBprevented: whether a CantHappen replacement on the
//! battlefield stops a card from moving from its current zone onto the
//! battlefield (Grafdigger's Cage, Soulless Jailer, Worms of the Earth).
//! IronSmith compiles those prohibitions into the battlefield entry
//! restrictions of its effect store, so the check reads them instead of
//! the statics. A ReplaceWith such as Containment Priest's exile is not a
//! prohibition in Forge or IronSmith. See NOTICE.md.
use super::*;
use ironsmith::object::{AttachmentTarget, AuraAttachmentFilterRuntimeExt as _};

/// Whether an entry restriction of `g` matches the card `id` as it
/// currently exists in its zone.
pub(super) fn prevented(g: &GameState, id: ObjectId) -> bool {
    let restrictions = &g.effect_store.cant_effects.cant_enter_battlefield;
    if restrictions.is_empty() || g.object(id).is_none_or(|o| o.zone == Zone::Battlefield) {
        return false;
    }
    restrictions.iter().any(|r| {
        let mut ctx = ironsmith::target::FilterContext::default();
        if let Some(source) = r.source {
            ctx = ctx.with_source(source);
        }
        ironsmith_core::AuraAttachmentFilter::Object(r.filter.clone()).matches_target(
            AttachmentTarget::Object(id),
            &ctx,
            g,
        )
    })
}

/// ManifestAi and CloakAi check the face-down copy of the card (a nameless
/// colorless 2/2 creature) moving from the card's zone, so Grafdigger's
/// Cage stops every manifest from the library whatever the card is, while
/// a ban on lands entering never does.
pub(super) fn face_down(g: &GameState, id: ObjectId) -> bool {
    if g.effect_store
        .cant_effects
        .cant_enter_battlefield
        .is_empty()
    {
        return false;
    }
    let mut trial = g.clone();
    if let Some(o) = trial.object_mut(id) {
        o.apply_face_down_cast_overlay();
    }
    prevented(&trial, id)
}

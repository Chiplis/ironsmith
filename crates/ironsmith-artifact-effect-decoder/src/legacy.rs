//! Payload kinds that no longer exist as effects but can still appear in
//! artifacts baked before they were folded into another effect.

use serde_json::Value;

use super::ErasedPayload;

/// The retired `ReturnFromGraveyardToBattlefieldEffect`: a graveyard return
/// is now `MoveToZoneEffect::return_from_graveyard`.
pub(super) const GRAVEYARD_RETURN_KIND: &str = "ReturnFromGraveyardToBattlefieldEffect";

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct GraveyardReturnPayload {
    target: ironsmith_core::ChooseSpec,
    tapped: bool,
    #[serde(default)]
    as_aura: Option<ironsmith_core::ReturnAsAuraOptions>,
    #[serde(default)]
    enters_with_counters: Vec<ironsmith_core::BattlefieldEntryCounterSpec>,
    #[serde(default)]
    returning_player: Option<ironsmith_core::PlayerFilter>,
}

impl GraveyardReturnPayload {
    fn into_move(self) -> ironsmith_core::MoveToZoneEffect {
        let mut effect =
            ironsmith_core::MoveToZoneEffect::return_from_graveyard(self.target, self.tapped);
        effect.enters_with_counters = self.enters_with_counters;
        if let Some(player) = self.returning_player {
            effect = effect.with_returning_player(player);
        }
        if let Some(options) = self.as_aura {
            effect = effect.returned_as_aura(options);
        }
        effect
    }
}

pub(super) fn decode_graveyard_return(payload: Value) -> Result<ErasedPayload, String> {
    serde_json::from_value::<GraveyardReturnPayload>(payload)
        .map(|legacy| Box::new(legacy.into_move()) as ErasedPayload)
        .map_err(|error| error.to_string())
}

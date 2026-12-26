//! Source draw triggers use captured own-step facts, not the current global step.
use ironsmith::ability::AbilityKind;
use ironsmith::events::CardsDrawnEvent;
use ironsmith::triggers::{TriggerContext, TriggerEvent};
use ironsmith::{GameState, ObjectId, PlayerId, Zone};
use ironsmith_compiled_artifact::CompiledCardArtifact;
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

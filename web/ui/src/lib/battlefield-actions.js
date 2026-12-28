const PERMANENT_ACTION_KINDS = new Set(["activate_ability", "activate_mana_ability", "untap_land", "turn_face_up"]);

// Unlocking a Room's door is a special action taken on the permanent itself
// (CR 709.5e), not an activated ability.
export function isUnlockDoorAction(action) {
  return action?.kind === "special_action" && action.action_ref?.action?.kind === "unlock_room_door";
}

// Priority actions the player takes by clicking a permanent on the battlefield.
export function isPermanentAction(action) {
  return action?.object_id != null
    && (PERMANENT_ACTION_KINDS.has(action.kind) || isUnlockDoorAction(action));
}

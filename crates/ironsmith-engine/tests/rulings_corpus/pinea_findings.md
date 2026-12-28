Seize the Day 57428 untapped an opponent’s creature in their main phase but scheduled zero additional phases. The turn should continue with their combat and main phase. effects/player/additional_phases.rs checks whether the selected player is active. Check whether Seize the Day incorrectly selects its caster instead of the active player.

Search the City 57116 granted no extra turn with one card exiled and a matching land played. Added assertions for returning the matching card and sacrificing the enchantment to isolate the failing part. Removing Search in response must not grant an extra turn.

Season of the Witch 57196 and 57197 destroyed at least one of a vigilant attacker and a summoning-sick creature. Explicitly set sickness and split assertions to distinguish which is lost. The untapped creature that could attack but didn't should be destroyed.

Deadly Vanity 57513 destroyed both the only creature and a planeswalker. A mandatory choice should leave one. Requested the creature explicitly on rerun.

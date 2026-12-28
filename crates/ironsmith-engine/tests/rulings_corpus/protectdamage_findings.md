# Damage prevention

**Nine Lives (45454–45455).** Both scenarios reach nine incarnation counters after preventing damage, but the state check reports zero triggers where one is required. This occurs before the test can check removal from the stack or suppression of a duplicate. The eight-counter negative control passes. The compiled condition checks for at least nine incarnation counters. Inspect state-trigger discovery for the compiled trigger in `collect_state_triggers_for_object`. The leave-the-battlefield loss and simultaneous damage scenarios pass.

**Avacyn (4450–4454).** The damage-prevention executor requests color through an option menu in `prevent_all_damage_to_target.rs`. The harness now answers that menu as well as the color-specific decision channel.

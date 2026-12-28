### Resolving a trigger that uses the value of X

Brass Infiniscope (8295–8297) produced the delayed trigger on top of the spell. Life stayed at 20 in all three cases. It should have reached 22 for a double-X cost paid with X = 5, or 25 after X doubled to 10, including when the spell was countered. The fixture verifies the spell's stack value before resolving the trigger.

With Unbound Flourishing (71021), resolving the doubler before Hydroid Krasis's own trigger yielded 21 life, consistent with the initial X = 3. Expected 23 with X = 6. The revised fixture checks the intermediate stack value explicitly. Investigate whether resolution uses a captured X instead of reading the referenced spell's current or last known value. The two trigger paths may have different causes.

The original failure for Hydroid Krasis alone (31944) was a fixture error. Its ability shares the spell's object ID and should survive a counter. The revised check distinguishes spells from abilities.

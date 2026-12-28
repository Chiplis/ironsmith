# Jaya emblem

35058. Countering the red spell before resolving the emblem trigger left no copies on the stack. The emblem should copy the spell twice using its last known information. The live spell comparison 35062 passed. Switched both to a legal cast of an observable life-gain spell to rule out missing cast history from manual staging. Check for two copies and two life even with the original gone on rerun.

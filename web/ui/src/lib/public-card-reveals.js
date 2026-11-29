// Snapshots include public card names in disclosure order. Rewinding a game
// removes a suffix. A replay can then append a different disclosure.
export function newPublicCardReveals(previous, current) {
  let index = 0;
  while (index < previous.length && index < current.length) {
    const before = previous[index];
    const after = current[index];
    if (before.player !== after.player || before.stable_id !== after.stable_id || before.name !== after.name) break;
    index += 1;
  }
  return current.slice(index);
}

export function publicCardRevealLabel(reveal, players, ui) {
  const player = players?.find((candidate) => candidate.id === reveal.player);
  return ui("{0} revealed {1}", {
    0: player?.name ?? ui("Player {0}", { 0: reveal.player + 1 }),
    1: reveal.name,
  });
}

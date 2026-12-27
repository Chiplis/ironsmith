const EXILED = "Exiled: ";
export const isExiledValue = value => value.startsWith(EXILED);

/**
 * A permanent's public values as its small board badges. The cards it holds in
 * exile share one badge that leads with a card name, since a tile has no room
 * for the "Exiled:" label; the title keeps the full list.
 */
export function boardChosenValues(values = []) {
  const exiled = values.filter(isExiledValue);
  const badges = values
    .filter(value => !isExiledValue(value))
    .map(value => ({ value, title: value, exiled: false }));
  if (exiled.length > 0) {
    const first = exiled[0].slice(EXILED.length);
    badges.unshift({
      value: exiled.length > 1 ? `+${exiled.length - 1} ${first}` : first,
      title: exiled.join("\n"),
      exiled: true,
    });
  }
  return badges;
}

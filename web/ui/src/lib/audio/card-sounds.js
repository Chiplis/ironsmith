// Card handling. Motion starts immediately. The contact often arrives
// later, after the quieter movement of paper against the mat.
export function cardSound(mix, key) {
  const { room, hit, swell, body, random, pick } = mix;
  const speed = random(.94, 1.07);
  const edge = () => pick('slide3', 'slide5', 'slide6', 'place1');
  const cloth = () => pick('fabric0', 'fabric1', 'fabric2', 'fabric3');
  const paper = { low: 640, high: 8200 };
  if (/hovercard|rollover_card|single_card_examine/.test(key)) {
    room(445 / speed, .122, .21);
    hit(pick('slide3', 'slide5', 'page0'), 45, 1.2, 1.05 * speed, -.27, paper);
    swell('silk', 142, .32, .98 * speed, 1.6);
    hit('pack', 190, .15, .96, .46, paper);
    swell('air', 205, .106, 1.5, 1.12);
  } else if (key === 'ui_deckbuilding_card_place') {
    // A short corner release, separate from the eventual battlefield landing.
    room(380 / speed, .23, .068, 165);
    hit(pick('page0', 'slide5'), 61, .92, 1.1 * speed, .01, { low: 1500 });
    hit('chip1', 65, .31, .82, -.06);
    hit('place1', 51, .095, speed, .07);
  } else if (/card_pickup|pull_card|draw_card|return_card|card_place|^basicloc_touch$/.test(key)) {
    const pickup = key.includes('pickup');
    const draw = key.includes('draw');
    const release = /return|card_place/.test(key);
    const count = key.endsWith('multi') ? 3 : 1;
    const t = (pickup ? 176 : release ? 134 : 96) / speed;
    room((pickup ? 450 : release ? 490 : 396) / speed + (count - 1) * 75, .265, .194, 250);
    swell('silk', t - 24, .067, 1.4, 1.2);
    for (let i = 0; i < count; i++) {
      const at = t + 78 * i;
      const pitch = speed * (1 + i * .053);
      const level = 1 - i * .14;
      hit(pickup ? 'rip' : edge(), at, level, pitch * (pickup ? 1.23 : .92), .127, paper);
      hit(pick('page2', 'slide3', 'slide5'), at - 22, .35 * level, 1.06 * pitch, -.28, paper);
      hit(release ? 'place0' : 'slide7', at + 12, (release ? .68 : .28) * level, .95 * pitch, .19, { low: release ? 100 : 620 });
      if (draw || release) hit(cloth(), at - 30, release ? .24 : .135, pitch, -.17, { low: 670 });
    }
  } else if (/^basicloc_place_whoosh|^basicloc_place_flying_whoosh/.test(key)) {
    room(466 / speed, .18, .16);
    swell('silk', 173, .31, 1.6 * speed, 1.27);
    hit('slide3', 181, 1.15, .73 * speed, .17, { low: 460, high: 6800 });
    swell('air', 152, .09, 2.35 * speed, 1.22);
  } else if (key === 'combat_tap') {
    const t = 144 / speed;
    room(603 / speed, .264, .18, 358);
    hit(cloth(), t - 45, .23, .83, -.32);
    hit('leather', t, .8, .86, .02);
    hit(pick('wood0', 'wood1', 'book1'), t + 6, .56, .91, -.06, { high: 2300 });
    hit('slide7', t - 15, .28, speed, .31);
    hit('snap', t - 12, .44, .86 * speed, -.08);
    body(t - 6, 129 * speed, .47, 79, .44);
    swell('rumble', t + 59, .3, 1.27, .87);
  } else if (key === 'combat_untap') {
    const t = 171 / speed;
    room(694 / speed, .224, .187, 389);
    hit(cloth(), t - 46, .4, -.89 * speed, -.28);
    swell('air', t - 14, .34, -1.47 * speed, 1.3);
    hit('slide5', t + 16, .56, 1.08 * speed, .26, paper);
    hit('page2', t + 46, .23, 1.22 * speed, .34);
    body(t - 28, 158 * speed, .198, 67, -.23);
    swell('silk', t + 39, .16, 1.18, 1.24);
  } else {
    return false;
  }
  return true;
}

'use strict';
// Зазоры между карточками: близость, подход вплотную, скольжение
// --- перетаскивание мышью
const GAP = 14;   // между карточками всегда остаётся зазор
// две рамки [x, y, w, h] слишком близко или налезают
const near = (a, b) => a[0] < b[0] + b[2] + GAP && b[0] < a[0] + a[2] + GAP && a[1] < b[1] + b[3] + GAP && b[1] < a[1] + a[3] + GAP;
// рамки остальных карточек холста (зоны не считаются); соседи при перетаскивании не двигаются, поэтому берём один раз
const othersOf = (area, node) => [...area.querySelectorAll(':scope > .card')].filter(o => o !== node)
  .map(o => [o.offsetLeft, o.offsetTop, o.offsetWidth, o.offsetHeight]);
// ближайшая допустимая точка по пути from → to (бисекция): карточка доходит до соседа, а не залипает раньше
function approach(ok, from, to) {
  if (ok(to)) return to;
  let lo = 0, hi = 1;
  for (let i = 0; i < 9; i++) {
    const mid = (lo + hi) / 2;
    if (ok(from.map((v, k) => v + (to[k] - v) * mid))) lo = mid; else hi = mid;
  }
  return from.map((v, k) => Math.round(v + (to[k] - v) * lo));
}
// куда реально можно сдвинуться: сразу к цели, либо вдоль одной из осей — что дальше
function slide(ok, cur, target) {
  const far = p => Math.hypot(p[0] - cur[0], p[1] - cur[1]);
  return [target, [target[0], cur[1]], [cur[0], target[1]]].map(t => approach(ok, cur, t)).sort((p, q) => far(q) - far(p))[0];
}

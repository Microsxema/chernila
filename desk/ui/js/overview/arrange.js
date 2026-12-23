'use strict';
// «⊞ выровнять»: упаковка карточек и зон
async function arrange(area) {
  const space = data.space;
  const groups = data.zones.map(zone => {
    const node = area.querySelector(`[data-zone="${zone.id}"]`);
    const members = zone.folded
      ? (zone.members || []).map(id => [id, data.canvas[id] || cards().find(c => c.id === id)?.box]).filter(m => m[1])
      : inside(node).map(c => [c.dataset.card, boxOf(c)]);
    return {zone, members, tall: node.offsetHeight};
  });
  const taken = new Set(groups.flatMap(g => g.members.map(m => m[0])));
  // скрытое остаётся скрытым: выравнивание его не возвращает
  const hiddenIds = Object.keys(data.canvas).filter(id => data.canvas[id] === null);
  data.canvas = Object.fromEntries(hiddenIds.map(id => [id, null]));
  await call('arrange', {space});
  for (const id of hiddenIds) await call('place', {space, card: id, box: null});
  const list = cards().filter(c => !taken.has(c.id) && !hiddenIds.includes(c.id));
  const boxes = layout(list);
  for (const [id, box] of boxes) await call('place', {space, card: id, box});
  // зоны встают в первое свободное место сверху слева, а не под всем, что есть на холсте
  const canvasW = Math.max(720, $('#page').clientWidth || 1540);
  const placed = [...boxes.values()];
  for (const {zone, members, tall} of groups) {
    const [, , w, h0] = zone.box;
    // карточки зоны собираются слева сверху рядами, а сама зона подгоняется под содержимое
    const pad = 12, put = [];
    let cx = pad, cy = 44, rowH = 0, usedW = 0;
    for (const [id, [, , cw, ch]] of [...members].sort((p, q) => p[1][1] - q[1][1] || p[1][0] - q[1][0])) {
      if (cx > pad && cx + cw > w - pad) { cx = pad; cy += rowH + GAP; rowH = 0; }
      put.push([id, [cx, cy, cw, ch]]);
      cx += cw + GAP;
      rowH = Math.max(rowH, ch);
      usedW = Math.max(usedW, cx - GAP + pad);
    }
    const width = put.length ? Math.max(260, usedW) : w;
    const height = put.length ? Math.max(120, cy + rowH + pad) : Math.max(h0, tall);
    // кандидаты — край холста и края уже стоящих блоков плюс зазор: зона встаёт вплотную, без «лишних» 16 px сетки
    const lefts = [16, ...placed.map(r => r[0] + r[2] + GAP)].sort((a, b) => a - b);
    const tops = [16, ...placed.map(r => r[1] + r[3] + GAP)].sort((a, b) => a - b);
    let at = [16, (tops.at(-1) || 16)];
    search: for (const top of tops) {
      for (const left of lefts) {
        if (left + width <= canvasW - 16 && !placed.some(r => near([left, top, width, height], r))) { at = [left, top]; break search; }
      }
    }
    placed.push([at[0], at[1], width, height]);
    await call('update_zone', {space, zone: zone.id, box: [at[0], at[1], width, height]});
    for (const [id, [rx, ry, cw, ch]] of put) await call('place', {space, card: id, box: [at[0] + rx, at[1] + ry, cw, ch]});
  }
  await load();
  if ($('#canvas')) $('#canvas').scrollTop = 0;
}

// что можно положить на холст: панели целиком и каждая вещь отдельно

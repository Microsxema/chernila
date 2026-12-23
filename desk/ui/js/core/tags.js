'use strict';
// Теги: общий слой для всех разделов
// --- теги: общий слой для всех разделов
// нажатие на тег открывает всё, что им помечено, в любом разделе
function openTag(tag) {
  if (!data) return;
  if (page !== 'search') back = page;
  query = '#' + tag;
  index = [];
  picked = 0;
  closeModal();
  show('search');
  collect().catch(fail);
}
const tagChips = tags => (tags || []).map(t => h('button.chip.tag', {title: 'всё с этим тегом',
  onclick: e => { e.stopPropagation(); openTag(t); }}, '#' + t));
const inlineTags = text => [...new Set([...String(text).matchAll(/(?:^|\s)#([\p{L}\d_-]+)/gu)].map(m => m[1].toLowerCase()))];
let tagPool = {};   // тег -> сколько раз встретился (по последнему полному сбору из всех разделов)
// известные теги для подсказок: самые частые сверху
function knownTags() {
  const count = {...tagPool};
  if (data) {
    for (const group of [data.tasks, data.wishes, data.debts, data.zones])
      for (const item of group || []) for (const t of item.tags || []) count[t] = Math.max(count[t] || 0, 1);
  }
  return Object.entries(count).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(e => e[0]);
}
const parseTags = text => [...new Set((String(text).match(/[\p{L}\d_-]+/gu) || []).map(t => t.toLowerCase()))];
const tagText = tags => (tags || []).map(t => '#' + t).join(' ');
// ряд подсказок под полем тегов: нажатие добавляет или убирает тег; read/write — как поле хранит строку
function tagSuggest(read, write, limit = 10) {
  const row = h('div.suggest');
  const draw = () => {
    const have = parseTags(read());
    row.replaceChildren(...knownTags().slice(0, limit).map(t => h('button.chip.tag' + (have.includes(t) ? '.on' : ''), {type: 'button',
      onclick: () => { write(tagText(have.includes(t) ? have.filter(x => x !== t) : [...have, t])); draw(); }}, '#' + t)));
  };
  draw();
  return {row, draw};
}
// поле «теги» для окон: значение берётся из поля при сохранении
function tagField(initial) {
  const input = h('input', {value: tagText(initial), placeholder: 'теги: #проект #клиент', spellcheck: false});
  const hints = tagSuggest(() => input.value, value => { input.value = value; });
  input.oninput = hints.draw;
  return {node: h('div.tagfield', null, input, hints.row), get: () => parseTags(input.value)};
}

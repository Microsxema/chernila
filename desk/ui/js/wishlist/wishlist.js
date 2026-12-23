'use strict';
// Вишлист и деньги
// --- вишлист
const money = (n, cur = '₽') => n.toLocaleString('ru-RU') + ' ' + cur;
const CUR = {'₽': '₽', 'р': '₽', 'руб': '₽', '$': '$', 'usd': '$', '€': '€', 'eur': '€'};
// итог по валютам отдельно: «30 000 ₽ · 60 $»
const moneyTotals = items => {
  const by = {};
  for (const w of items) by[w.currency || '₽'] = (by[w.currency || '₽'] || 0) + w.price;
  return Object.entries(by).map(([cur, sum]) => money(Math.round(sum * 100) / 100, cur)).join(' · ') || money(0);
};
const KIND = {nintendo: 'Nintendo', game: 'Игры', thing: 'Вещи'};
const STATE = {want: 'в планах', later: 'отложено', playing: 'в процессе', done: 'пройдено', bought: 'куплено'};
function wishPage() {
  const shown = data.wishes.filter(w => wishFilter === 'all' ? w.state !== 'bought'
    : wishFilter === 'bought' ? w.state === 'bought' : w.kind === wishFilter && w.state !== 'bought');
  const total = moneyTotals(shown.filter(w => w.state === 'want'));
  const filters = {all: 'Всё', ...KIND, bought: 'Куплено'};
  return h('div.wish', null,
    h('div.filters', null, Object.entries(filters).map(([key, name]) =>
      h('button' + (key === wishFilter ? '.on' : ''), {onclick: () => { wishFilter = key; renderPage(); }}, name)),
      h('span.sum', null, `в планах на ${total}`),
      h('button', {onclick: () => addWish(null)}, '+ без картинки')),
    h('div.drop', null, 'перетащите сюда снимок игры или нажмите Ctrl+V'),
    covers(shown.filter(w => !onShelf(w))),
    shown.some(onShelf) ? [h('h4', null, 'уже на полке'), covers(shown.filter(onShelf))] : null);
}
const onShelf = w => w.state === 'playing' || w.state === 'done';
function covers(items) {
  return h('div.covers', null, items.map(w => h('div.cover.' + w.kind, {onclick: () => editWish(w)},
    w.kind === 'nintendo' ? h('div.band', null, 'NINTENDO SWITCH') : null,
    h('div.pic', null, w.image ? [
      // крохотная копия растягивается и даёт размытую подложку без дорогого фильтра; обложка — копия в 480 px
      h('img.back', {src: 'desk://thumb/32/wishlist/img/' + w.image, loading: 'lazy', decoding: 'async'}),
      h('img', {src: 'desk://thumb/480/wishlist/img/' + w.image, loading: 'lazy', decoding: 'async'}),
    ] : w.title.slice(0, 1).toUpperCase()),
    h('b', null, w.title),
    w.price ? h('span.price', null, money(w.price, w.currency)) : null,
    w.tags.length ? h('div.tags', null, ...tagChips(w.tags)) : null,
    h('span.muted', null, STATE[w.state] + (w.note ? ' · ' + w.note : '')))));
}
async function addWish(image, title, price) {
  const kind = KIND[wishFilter] ? wishFilter : 'thing';
  const item = await act('add_wish', {title: title || '', price: price || 0, kind, image});
  if (item && !title) editWish(item);
}
function editWish(wish) {
  const title = h('input', {value: wish.title === 'Без названия' ? '' : wish.title, placeholder: 'название'});
  const price = h('input', {value: wish.price || '', placeholder: '0', inputMode: 'decimal'});
  const cur = h('select', null, ['₽', '$', '€'].map(c => h('option', {value: c}, c)));
  cur.value = wish.currency || '₽';
  const select = (map, value) => {
    const node = h('select', null, Object.entries(map).map(([v, n]) => h('option', {value: v}, n)));
    node.value = value;
    return node;
  };
  const kind = select(KIND, wish.kind), state = select(STATE, wish.state);
  const link = h('input', {value: wish.link, placeholder: 'https://…'});
  const note = h('input', {value: wish.note, placeholder: 'примечание: дата выхода, условия покупки…'});
  const tags = tagField(wish.tags);
  modal(field('название', title), field('цена', h('div.row', null, price, cur)), field('раздел', kind), field('статус', state), field('теги', tags.node),
    field('ссылка', link), field('заметка', note),
    h('div.row', null,
      h('button', {onclick: () => { closeModal(); act('delete_wish', {wish: wish.id}); }}, 'удалить'),
      link.value ? h('button', {onclick: () => act('open', {url: link.value})}, 'открыть ссылку') : null,
      h('button', {onclick: closeModal}, 'отмена'),
      h('button.main', {onclick: () => {
        closeModal();
        act('update_wish', {wish: wish.id, title: title.value || 'Без названия',
          price: parseFloat(price.value.replace(',', '.').replace(/[^\d.]/g, '')) || 0, currency: cur.value, kind: kind.value, state: state.value,
          link: link.value, note: note.value, tags: tags.get()});
      }}, 'сохранить')));
  title.focus();
}

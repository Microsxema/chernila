'use strict';
// Часы и счета
// --- часы и счета
let client = '';
const sum = (value, currency) => `${Number(value.toFixed(2)).toLocaleString('ru-RU')} ${currency}`;
const hhmm = value => { const m = Math.round(value * 60); return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}`; };
const short = iso => iso.slice(8, 10) + '.' + iso.slice(5, 7);

function workView(data) {
  const active = data.running;
  if (!data.clients.some(c => c.id === client)) client = active?.client || data.clients[0]?.id || '';
  const c = data.clients.find(x => x.id === client);
  const addClient = async () => {
    const key = await run('client_add', {text: `${(draft.cname || '').trim()} ${(draft.crate || '').trim()}`.trim()});
    if (key) { client = key; clear('cname', 'crate'); desk.renderPage(); }
  };
  const list = h('div.block', null, h('h4', null, 'клиенты'),
    h('div.list', null, data.clients.map(x => button((active?.client === x.id ? '● ' : '') + x.name,
      () => { client = x.id; desk.renderPage(); }, x.id === client ? 'on' : ''))),
    h('div.form', null, input('cname', 'название клиента', addClient), input('crate', 'ставка в час: 2000 ₽', addClient)),
    button('добавить клиента', addClient, 'soft'));
  if (!c) {
    return h('div.split', null, list, h('div.block', null, h('h4', null, 'учёт часов'),
      h('p.muted', null, 'Клиентов пока нет. Введите название и ставку за час, затем запускайте таймер или записывайте часы вручную. По отработанным часам выставляются счета.')));
  }
  const start = async () => { if (await run('timer_start', {client, note: draft.note || ''})) { clear('note'); desk.renderPage(); } };
  const log = async () => { if (await run('hours_log', {client, text: draft.note || ''})) { clear('note'); desk.renderPage(); } };
  const entries = data.entries.filter(e => e.client === c.id).slice(0, 14);
  const bills = data.invoices.filter(i => i.client === c.id).slice(0, 8);
  return h('div.split', null, list, h('div.block', null,
    h('div.row', null, h('b', null, c.name), ...tagChips([c.tag]),
      h('span.grow.muted', null, sum(c.rate, c.currency) + '/ч'),
      c.used ? null : sure('убрать', 'точно убрать?', () => run('client_remove', {client: c.id}))),
    h('div.row', null,
      h('span', null, `этот месяц ${hhmm(c.month_hours)} · ${sum(c.month_sum, c.currency)}`),
      h('span.muted', null, `без счёта ${hhmm(c.open_hours)} · ${sum(c.open_sum, c.currency)}`),
      h('span.muted', null, `ожидает оплаты ${sum(c.waiting, c.currency)}`)),
    h('div.form', null, input('note', 'над чем работа #тег   ·   задним числом: 1.5 встреча', start),
      active?.client === c.id ? button(`■ стоп  ${active.spent}`, () => run('timer_stop'), 'main') : button('▶ начать', start, 'main'),
      button('+ часы', log, 'soft'),
      button('выставить счёт', () => run('invoice', {client: c.id}, 'Счёт сохранён'), 'soft')),
    entries.length ? h('h4', null, 'часы') : null,
    entries.map(e => h('div.line', null, h('div.row', null, h('span.muted', null, short(e.start)), h('b', null, e.spent),
      h('span.grow', null, e.note || 'работа'),
      h('span.muted', null, !e.end ? 'идёт' : e.invoice ? 'в счёте' : ''),
      e.invoice ? null : sure('×', 'стереть?', () => run('entry_remove', {id: e.id}))))),
    bills.length ? h('h4', null, 'счета') : null,
    bills.map(i => h('div.line', null, h('div.row', null, h('span.muted', null, short(i.date)),
      h('b', null, sum(i.sum, i.currency)),
      h('span.grow.muted', null, `${i.hours} ч · ` + (i.paid ? `оплачен ${short(i.paid)}` : 'ожидает оплаты')),
      button('открыть', () => run('invoice_open', {id: i.id})),
      i.paid ? null : button('оплачен', () => run('invoice_paid', {id: i.id}), 'main'),
      i.paid ? null : sure('отменить', 'точно отменить?', () => run('invoice_cancel', {id: i.id})))))));
}

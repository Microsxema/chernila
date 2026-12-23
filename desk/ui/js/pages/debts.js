'use strict';
// Долги
// --- долги
const fmt = (value, currency) => `${Number(value.toFixed(2)).toLocaleString('ru-RU')} ${currency}`;
const panels = new Map();   // какая панель открыта у долга: pay | more | edit
function debtsView(items) {
  const add = async direction => {
    const done = await run('add_debt', {who: draft.dwho || '', amount: draft.damount || '', direction, note: draft.dnote || '', due: draft.ddue || '', tags: draft.dtags || ''});
    if (done) { clear('dwho', 'damount', 'dnote', 'ddue', 'dtags'); desk.renderPage(); }
  };
  const today = new Date().toISOString().slice(0, 10);
  const isLate = d => d.due && d.left > 0 && d.due < today;
  const open = items.filter(d => d.left > 0).sort((a, b) => (isLate(b) - isLate(a)) || b.left - a.left), closed = items.filter(d => d.left <= 0);
  const totals = direction => {
    const by = {};
    open.filter(d => d.direction === direction).forEach(d => { by[d.currency] = (by[d.currency] || 0) + d.left; });
    return Object.entries(by).map(([c, v]) => fmt(v, c)).join(' · ') || '—';
  };
  const row = d => {
    const mode = panels.get(d.id);
    const setMode = next => {
      panels.delete(d.id);
      if (next && next !== mode) panels.set(d.id, next);
      clear(...['pay', 'more', 'ew', 'ea', 'en', 'ed', 'et'].map(k => k + d.id));
      if (next === 'edit' && next !== mode) { draft['ew' + d.id] = d.who; draft['ea' + d.id] = `${d.amount} ${d.currency}`; draft['en' + d.id] = d.note; draft['ed' + d.id] = d.due; draft['et' + d.id] = tagText(d.tags); }
      desk.renderPage();
    };
    const finish = ok => { if (ok) setMode(null); };
    const pay = () => run('pay_debt', {debt: d.id, amount: draft['pay' + d.id] || ''}).then(finish);
    const more = () => run('more_debt', {debt: d.id, amount: draft['more' + d.id] || ''}).then(finish);
    const save = () => run('edit_debt', {debt: d.id, who: draft['ew' + d.id], amount: draft['ea' + d.id], note: draft['en' + d.id], due: draft['ed' + d.id], tags: draft['et' + d.id] || ''}).then(finish);
    const panel = {
      pay: () => h('div.form.dform', null, input('pay' + d.id, `сколько вернули (осталось ${fmt(d.left, d.currency)})`, pay),
        button('внести возврат', pay, 'main'), button('закрыть полностью', () => run('pay_debt', {debt: d.id, amount: String(d.left)}).then(finish), 'soft')),
      more: () => h('div.form.dform', null, input('more' + d.id, d.direction === 'out' ? 'сколько занял ещё' : 'сколько дал ещё', more), button('записать', more, 'main')),
      edit: () => h('div.form.dform', null, input('ew' + d.id, 'с кем', save), input('ea' + d.id, 'вся сумма долга', save), input('en' + d.id, 'примечание', save),
        input('ed' + d.id, 'вернуть до: 2027-01-31', save), tagInput('et' + d.id, save), button('сохранить', save, 'main'))
    }[mode];
    const late = isLate(d);
    const meta = [d.note, 'с ' + short(d.date), (d.more || []).length ? 'добавлено: ' + d.more.map(m => fmt(m.amount, d.currency) + ' ' + short(m.date)).join(', ') : '',
      d.due ? (late ? 'срок вышел ' : 'вернуть до ') + short(d.due) : ''].filter(Boolean).join(' · ');
    const tab = (key, text) => button(text, () => setMode(key), mode === key ? 'on' : '');
    return h('div.line.debt', null,
      h('div.row', null, h('b', null, d.who), ...tagChips(d.tags), h('span.grow.muted', null, meta),
        h('b', {style: late ? 'color: var(--red)' : ''}, fmt(d.left, d.currency)),
        h('span.muted', null, d.paid.length ? `из ${fmt(d.amount, d.currency)}` : '')),
      d.paid.length ? h('div.meter', null, h('i', {style: `width: ${Math.min(100, Math.round(100 * (d.amount - d.left) / d.amount))}%`})) : null,
      h('div.acts', null, d.left > 0 ? [tab('pay', 'вернули часть'), tab('more', d.direction === 'out' ? 'занял ещё' : 'дал ещё')] : h('span.muted', null, 'возвращён'),
        tab('edit', 'изменить'), h('span.grow'), sure('удалить', 'точно удалить?', () => run('delete_debt', {debt: d.id}))),
      panel ? panel() : null);
  };
  const group = (title, direction) => {
    const list = open.filter(d => d.direction === direction);
    return h('div.block', null, h('h4', null, title), list.length ? list.map(row) : h('p.muted', null, 'Нет записей.'));
  };
  const sum = (title, direction) => h('div.sum', null, h('span.muted', null, title), h('b', null, totals(direction)));
  return h('div.block', null,
    h('div.sums', null, sum('Я должен', 'out'), sum('Мне должны', 'in')),
    h('div.newdebt', null,
      h('div.form', null, input('dwho', 'с кем: имя или организация', () => add('out')), input('damount', 'сумма: 5000 ₽ или 30 $', () => add('out'))),
      h('div.form', null, input('dnote', 'примечание', () => add('out')), input('ddue', 'вернуть до: 2027-01-31', () => add('out')),
        button('я должен', () => add('out'), 'main'), button('мне должны', () => add('in'), 'alt')),
      h('div.form', null, tagInput('dtags', () => add('out')))),
    group('Я должен', 'out'), group('Мне должны', 'in'),
    closed.length ? h('h4', null, 'возвращённые') : null, closed.map(row));
}

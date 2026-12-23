'use strict';
// Сроки и часы, срочное
// --- сроки и часы
const pad = n => String(n).padStart(2, '0');
const dayKey = d => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
function dueText(due) {
  if (!due) return ['', false];
  const [day, time] = due.split('T');
  const now = new Date();
  const tomorrow = new Date(now.getTime() + 86400000);
  let text = day === dayKey(now) ? 'сегодня' : day === dayKey(tomorrow) ? 'завтра'
    : day.slice(8, 10) + '.' + day.slice(5, 7);
  if (time) text += ' ' + time;
  return [text, day <= dayKey(now)];
}
function tick() {
  const now = new Date();
  const time = `${pad(now.getHours())}:${pad(now.getMinutes())}`;
  const date = now.toLocaleDateString('ru-RU', {weekday: 'long', day: 'numeric', month: 'long'});
  $('#time').textContent = $('#quiet-time').textContent = time;
  $('#date').textContent = $('#quiet-date').textContent = date;
  if (data) renderUrgent();
}
let alerts = [];
const snoozed = new Map();
async function refreshAlerts() {
  try { alerts = await call('signals'); } catch (error) { return fail(error); }
  if (data) renderUrgent();
}
const ALERT_PAGE = {task: 'tasks', tunnel: 'servers', timer: 'work', bill: 'work', unit: 'system', temp: 'system',
  battery: 'system', disk: 'system'};
function renderUrgent() {
  const shown = alerts.filter(a => (snoozed.get(a.key) || 0) < Date.now());
  $('#urgent').replaceChildren(...shown.slice(0, 2).map(a => {
    const node = document.createElement('button');
    node.className = a.level === 2 ? 'late' : '';
    node.textContent = a.kind === 'task' ? `${a.why}: ${a.title}` : a.title;
    node.title = a.why;
    node.onclick = () => openAlert(a);
    return node;
  }), ...(shown.length > 2 ? [h('button', {onclick: () => modal(h('label', null, 'сигналы'),
    h('div.found', null, shown.map(a => h('button', {onclick: () => openAlert(a)},
      h('span', null, a.title), h('span.muted', null, a.why)))))}, `ещё ${shown.length - 2}`)] : []));
  $('#quiet-urgent').textContent = shown.length ? shown[0].title : '';
}
function openAlert(a) {
  modal(h('p', null, h('b', null, a.title)), h('p.muted', null, a.why), h('div.row', null,
    h('button', {onclick: () => { snoozed.set(a.key, Date.now() + 3600000); closeModal(); renderUrgent(); }}, 'отложить на час'),
    a.kind === 'task' ? h('button', {onclick: async () => {
      closeModal();
      try { await call('update_task', {space: a.data.space, task: a.data.id, column: 'done'}); await load(); }
      catch (error) { fail(error); }
      refreshAlerts();
    }}, 'выполнено') : null,
    h('button.main', {onclick: async () => {
      closeModal();
      if (a.kind === 'task') await load(a.data.space);
      show(ALERT_PAGE[a.kind] || 'system');
    }}, 'открыть')));
}

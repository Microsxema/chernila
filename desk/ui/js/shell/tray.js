'use strict';
// Трей уведомлений
// --- трей уведомлений
let tray = [], trayOpen = false, readUntil = Number(localStorage.getItem('tray-read') || 0);
async function refreshTray() {
  try { tray = (await call('notifications')).items; } catch (error) { return; }
  const unread = tray.filter(i => i.n > readUntil).length;
  $('#bell').textContent = unread ? `уведомления · ${unread}` : 'уведомления';
  $('#bell').classList.toggle('new', unread > 0);
  if (trayOpen) drawTray();
}
const when = iso => {
  if (!iso) return 'раньше';
  const d = new Date(iso), today = dayKey(new Date()) === dayKey(d);
  return (today ? '' : d.toLocaleDateString('ru-RU', {day: 'numeric', month: 'short'}) + ', ') + d.toLocaleTimeString('ru-RU', {hour: '2-digit', minute: '2-digit'});
};
function drawTray() {
  const panel = $('#tray');
  if (!panel) return;
  panel.replaceChildren(
    h('div.row.tray-head', null, h('h3', null, 'Уведомления'),
      h('button.soft', {disabled: !tray.length, onclick: () => call('notifications_clear').then(refreshTray).catch(fail)}, 'очистить всё'),
      h('button.soft', {title: 'закрыть · Esc', onclick: closeTray}, '×')),
    h('div.tray-list', null, tray.length ? tray.map(item => h('div.note' + (item.n > traySeen ? '.new' : ''), null,
      h('div.row', null, h('span.muted.grow', null, item.app || 'система'), h('span.muted', null, when(item.time)),
        h('button', {title: 'убрать', onclick: () => call('notification_remove', {n: item.n}).then(refreshTray).catch(fail)}, '×')),
      h('b', null, item.summary), item.body ? h('span.muted.body', null, item.body) : null))
      : h('p.muted', null, 'Нет уведомлений.')));
}
let traySeen = 0;
function closeTray() { trayOpen = false; document.body.classList.remove('tray-open'); $('#bell').classList.remove('open'); $('#tray')?.remove(); $('#tray-shade')?.remove(); }
function openTray() {
  if (trayOpen) return closeTray();
  trayOpen = true;
  document.body.classList.add('tray-open'); $('#bell').classList.add('open');
  traySeen = readUntil;
  const shade = h('div', {id: 'tray-shade', onclick: closeTray});
  document.body.append(shade, h('div', {id: 'tray'}));
  drawTray();
  readUntil = Math.max(0, ...tray.map(i => i.n));
  localStorage.setItem('tray-read', String(readUntil));
  refreshTray();
}

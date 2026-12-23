'use strict';
// Настройки: поведение
function behaviorSettings() {
  if (!prefs) call('settings').then(found => { prefs = found; if (page === 'settings') renderPage(); }).catch(fail);
  if (!switches) call('controls').then(found => { switches = found.toggles; if (page === 'settings') renderPage(); }).catch(fail);
  if (!prefs) return h('p.muted', null, 'Чтение…');
  const set = async (key, value) => {
    try { await call('set_setting', {key, value}); prefs[key] = value; renderPage(); }
    catch (error) { fail(error); }
  };
  const check = (on, change) => {
    const box = h('input', {type: 'checkbox', checked: on});
    box.onchange = () => change(box.checked);
    return box;
  };
  const line = (title, what, control) => h('div.line', null,
    h('div.row', null, h('b.grow', null, title), control), what ? h('span.muted', null, what) : null);
  const system = ['Авто-яркость', 'Не беспокоить', 'Не засыпать'].map(name => switches?.find(t => t.name === name)).filter(Boolean);
  return h('div.scroll', null, h('div.two', null,
    h('div.block.look', null, h('h4', null, 'стол'),
      line('Размер интерфейса', 'крупнее или мельче всё на столе', h('div.row', null, prefs.zooms.map(z =>
        h('button' + (z === prefs.zoom ? '.main' : '.soft'), {onclick: () => set('zoom', z)}, Math.round(z * 100) + '%')))),
      line('Всплывающие уведомления', 'просроченные задачи, батарея, диск', check(prefs.notify, on => set('notify', on)))),
    h('div.block', null, h('h4', null, 'система'),
      system.map(t => line(t.name, '', check(t.on, on => { t.on = on; call('control_toggle', {name: t.name, on}).catch(fail); }))),
      switches ? null : h('p.muted', null, 'Чтение…'))));
}

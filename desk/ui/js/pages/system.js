'use strict';
// Система: процессы и переключатели
// --- система: процессы и переключатели
let order = 'cpu', armed = '';
const size = v => v >= 2 ** 30 ? (v / 2 ** 30).toFixed(1) + ' ГБ' : Math.round(v / 2 ** 20) + ' МБ';

function processView(data) {
  const meter = (name, share, text) => {
    const bar = h('i');
    bar.style.width = Math.min(100, share * 100) + '%';
    return h('div', null, h('div.row', null, h('span.grow', null, name), h('span.muted', null, text)), h('div.meter', null, bar));
  };
  const groups = [...data.groups].sort((a, b) => b[order] - a[order]).slice(0, 22);
  return h('div.block', null,
    meter('процессор', data.cpu / 100, Math.round(data.cpu) + '%'),
    meter('память', data.used / data.total, `${size(data.used)} / ${size(data.total)}`),
    h('div.row', null,
      button('по процессору', () => { order = 'cpu'; desk.renderPage(); }, order === 'cpu' ? 'main' : 'soft'),
      button('по памяти', () => { order = 'memory'; desk.renderPage(); }, order === 'memory' ? 'main' : 'soft'),
      h('span.grow'), button('btop', () => run('monitor'), 'soft')),
    groups.map(g => h('div.proc', null, h('span', null, g.name + (g.count > 1 ? `  ×${g.count}` : '')),
      h('span.num', null, g.cpu.toFixed(1) + '%'), h('span.num', null, size(g.memory)),
      g.keep ? h('span') : button(armed === g.name ? 'завершить?' : '×', () => {
        if (armed !== g.name) {
          armed = g.name;
          desk.renderPage();
          setTimeout(() => { armed = ''; }, 4000);
          return;
        }
        armed = '';
        run('end_process', {name: g.name});
      }))));
}

function controlsView(data) {
  return h('div.block', null, h('h4', null, 'переключатели'),
    data.toggles.map(t => {
      const box = h('input', {type: 'checkbox', checked: t.on});
      box.onchange = () => { t.on = box.checked; call('control_toggle', {name: t.name, on: box.checked}).catch(fail); };
      return h('div.row', null, h('span.grow', null, t.name), box);
    }),
    data.sliders.filter(s => s.value !== null).map(s => {
      const label = h('span.muted', null, s.value + '%');
      const range = h('input', {type: 'range', min: s.low, max: 100, value: s.value});
      range.oninput = () => {
        s.value = Number(range.value);
        label.textContent = range.value + '%';
        call('control_slide', {name: s.name, value: s.value}).catch(fail);
      };
      return h('div', null, h('div.row', null, h('span.grow', null, s.name), label), range);
    }),
    h('h4', null, data.music[0] || 'ничего не воспроизводится'),
    data.music[1] ? h('span.muted', null, data.music[1]) : null,
    h('div.row', null, [['⏮', 'previous'], ['⏯', 'play-pause'], ['⏭', 'next']]
      .map(([sign, action]) => button(sign, () => call('media', {action}).catch(fail), 'soft'))),
    data.launchers.length ? h('h4', null, 'запустить') : null,
    h('div.row', null, data.launchers.map(name => button(name, () => run('launch', {name}), 'soft'))));
}

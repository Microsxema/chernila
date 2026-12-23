'use strict';
// Календарь по щелчку на часах
// --- календарь: щелчок по часам
function calendar(year, month, chosen) {
  const first = new Date(year, month, 1);
  const days = new Date(year, month + 1, 0).getDate();
  const due = data.tasks.filter(t => t.due && t.column !== 'done');
  const cells = ['пн', 'вт', 'ср', 'чт', 'пт', 'сб', 'вс'].map(d => h('span.muted', null, d));
  for (let i = 0; i < (first.getDay() + 6) % 7; i++) cells.push(h('span'));
  for (let day = 1; day <= days; day++) {
    const key = dayKey(new Date(year, month, day));
    cells.push(h('button' + (key === chosen ? '.main' : key === dayKey(new Date()) ? '.today' : ''),
      {onclick: () => calendar(year, month, key)}, String(day),
      due.some(t => t.due.startsWith(key)) ? h('i', null, '•') : null));
  }
  const step = by => () => { const d = new Date(year, month + by, 1); calendar(d.getFullYear(), d.getMonth(), chosen); };
  const input = h('input', {placeholder: 'Задача на выбранную дату (время необязательно, например 18:00)'});
  modal(h('div.month', null, h('button', {onclick: step(-1)}, '‹'),
      h('b', null, first.toLocaleDateString('ru-RU', {month: 'long', year: 'numeric'})),
      h('button', {onclick: step(1)}, '›')),
    h('div.grid', null, cells),
    h('div', null, due.filter(t => t.due.startsWith(chosen)).map(t => h('p', null, `${t.title} `,
      h('span.muted', null, t.due.split('T')[1] || '')))),
    input, h('div.row', null, h('button', {onclick: closeModal}, 'закрыть'),
      h('button.main', {onclick: async () => {
        if (!input.value.trim()) return;
        try {
          const task = await call('add_task', inSpace({text: input.value}));
          await call('update_task', inSpace({task: task.id,
            due: chosen + (task.due.includes('T') ? 'T' + task.due.split('T')[1] : '')}));
          await load();
          calendar(year, month, chosen);
        } catch (error) { fail(error); }
      }}, 'записать')));
  input.focus();
}

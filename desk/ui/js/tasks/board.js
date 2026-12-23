'use strict';
// Доска задач и карточка задачи
// --- дела
// задачи таскаются всегда; сами колонки меняются только в режиме правки
let editingColumns = false;
function board(editing) {
  const edit = editing === true, space = data.space, columns = data.columns;
  const save = next => act('set_columns', {space, columns: next});
  const swap = (i, j) => { const next = [...columns]; [next[i], next[j]] = [next[j], next[i]]; save(next); };
  const header = (column, i, count) => {
    if (!edit) return h('h4', null, `${column.name} · ${count}`);
    const name = h('input', {value: column.name, spellcheck: false});
    name.onchange = () => save(columns.map(c => c.id === column.id ? {...c, name: name.value} : c));
    name.onkeydown = e => { if (e.key === 'Enter') name.blur(); };
    const drop = h('button.drop-column', {title: `удалить колонку, задачи перейдут в первую`}, '×');
    drop.onclick = () => {
      if (drop.textContent === 'убрать?') return save(columns.filter(c => c.id !== column.id));
      drop.textContent = 'убрать?';
      setTimeout(() => { drop.textContent = '×'; }, 3000);
    };
    return h('div.row.column-head', null, name,
      h('button', {title: 'левее', disabled: i === 0, onclick: () => swap(i, i - 1)}, '←'),
      h('button', {title: 'правее', disabled: i === columns.length - 1, onclick: () => swap(i, i + 1)}, '→'),
      column.id === 'done' ? h('span.muted', {title: 'колонка завершённых задач: удалить нельзя'}, '✓') : drop);
  };
  return h('div.board', null, columns.map((column, i) => {
    const items = data.tasks.filter(t => t.column === column.id)
      .sort((a, b) => (a.due || '9').localeCompare(b.due || '9'));
    return h('div.column.' + column.id, {'data-column': column.id}, header(column, i, items.length), items.map(taskCard));
  }));
}
function tasksPage() {
  return h('div.tasks-page', null,
    h('div.row.board-bar', null,
      h('span.grow.muted', null, editingColumns ? 'правка колонок: переименовать, переставить, добавить, убрать' : ''),
      editingColumns ? h('button.soft', {onclick: () => act('set_columns',
        {space: data.space, columns: [...data.columns, {name: 'новая'}]})}, '+ колонка') : null,
      h('button' + (editingColumns ? '.main' : '.soft'), {onclick: () => { editingColumns = !editingColumns; renderPage(); }},
        editingColumns ? '✓ закончить правку' : '✎ колонки')),
    board(editingColumns));
}
function taskCard(task) {
  const [due, hot] = dueText(task.due);
  const node = h('div.task', {'data-id': task.id}, h('b', null, task.title),
    h('small' + (hot && task.column !== 'done' ? '.hot' : ''), null, due, ...tagChips(task.tags)));
  node.onpointerdown = event => {
    let ghost = null, over = null;
    const rect = node.getBoundingClientRect();
    drag(node, event, (dx, dy, e) => {
      if (!ghost) {
        ghost = node.cloneNode(true);
        ghost.classList.add('ghost');
        ghost.style.width = rect.width + 'px';
        document.body.append(ghost);
      }
      ghost.style.left = rect.left + dx + 'px';
      ghost.style.top = rect.top + dy + 'px';
      if (over) over.classList.remove('over');
      over = document.elementFromPoint(e.clientX, e.clientY)?.closest('.column') || null;
      if (over) over.classList.add('over');
    }, moved => {
      if (ghost) ghost.remove();
      if (over) over.classList.remove('over');
      if (!moved) editTask(task);
      else if (over && over.dataset.column !== task.column) {
        act('update_task', inSpace({task: task.id, column: over.dataset.column}));
      }
    });
  };
  return node;
}

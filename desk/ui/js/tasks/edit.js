'use strict';
// Окно правки задачи
function editTask(task) {
  const title = h('input', {value: task.title});
  const due = h('input', {type: 'text', value: task.due.replace('T', ' '), placeholder: '2026-12-31 18:00'});
  const column = h('select', null, data.columns.map(c => h('option', {value: c.id}, c.name)));
  column.value = task.column;
  const space = data.space;
  const tags = tagField(task.tags);
  modal(field('задача', title), field('срок', due), field('где', column), field('теги', tags.node),
    h('div.row', null, ['claude', 'codex'].map(who => h('button', {onclick: () => {
      closeModal();
      act('ask', {who, space, task: task.id});
    }}, 'отдать ' + who))),
    h('div.row', null,
      h('button', {onclick: e => {
        // удаление только со второго нажатия
        const button = e.currentTarget;
        if (button.textContent === 'удалить?') { closeModal(); act('delete_task', {space, task: task.id}); return; }
        button.textContent = 'удалить?';
        setTimeout(() => { button.textContent = 'удалить'; }, 3000);
      }}, 'удалить'),
      h('button', {onclick: closeModal}, 'отмена'),
      h('button.main', {onclick: () => {
        closeModal();
        act('update_task', {space, task: task.id, title: title.value, column: column.value,
          due: due.value.trim().replace(' ', 'T'), tags: tags.get()});
      }}, 'сохранить')));
  title.focus();
}

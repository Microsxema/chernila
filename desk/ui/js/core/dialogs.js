'use strict';
// Окна поверх страницы
// --- окна
function modal(...content) {
  const box = h('div.box', null, ...content);
  $('#modal').replaceChildren(box);
  $('#modal').hidden = false;
  return box;
}
const closeModal = () => { $('#modal').hidden = true; $('#modal').replaceChildren(); };
const field = (label, node) => [h('label', null, label), node];

'use strict';
// Перетаскивание мышью
function drag(handle, event, move, end) {
  if (event.button !== 0 || event.target.closest('button')) return;
  const start = {x: event.clientX, y: event.clientY};
  let moved = false;
  dragging = true;
  // пока тянем, браузер ничего не выделяет (ни текст, ни целые зоны)
  const noSelect = e => e.preventDefault();
  document.addEventListener('selectstart', noSelect);
  document.body.classList.add('moving');
  window.getSelection()?.removeAllRanges();
  const onMove = e => {
    const dx = e.clientX - start.x, dy = e.clientY - start.y;
    if (!moved && Math.hypot(dx, dy) < 5) return;
    moved = true;
    window.getSelection()?.removeAllRanges();
    move(dx, dy, e);
  };
  const onUp = e => {
    document.removeEventListener('selectstart', noSelect);
    document.body.classList.remove('moving');
    window.getSelection()?.removeAllRanges();
    window.removeEventListener('pointermove', onMove);
    window.removeEventListener('pointerup', onUp);
    window.removeEventListener('pointercancel', onUp);
    dragging = false;
    end(moved, e);
  };
  window.addEventListener('pointermove', onMove);
  window.addEventListener('pointerup', onUp);
  window.addEventListener('pointercancel', onUp);
}

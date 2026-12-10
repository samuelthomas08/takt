// Das einzige JavaScript von Takt. Die App hört nur auf das, was in ihrer Oberfläche geschieht.
// Zwei Dinge kämen deshalb nie bei ihr an und werden hier weitergereicht. Das dritte kann nur die Seite selbst.

// Tasten, wenn kein Feld und kein Knopf den Fokus hat: Kürzel wie T, W oder Strg K.
addEventListener('keydown', (event) => {
  const app = document.getElementById('main').firstElementChild;
  if (event.target !== document.body || !app) return;
  if (!app.dispatchEvent(new KeyboardEvent('keydown', event))) event.preventDefault();
});

// Die Maus beim Ziehen eines Blocks, sobald sie das Fenster verlässt oder dort losgelassen wird.
for (const type of ['pointermove', 'pointerup']) {
  addEventListener(type, (event) => {
    const drag = document.querySelector('[data-drag]');
    if (drag && !drag.contains(event.target)) drag.dispatchEvent(new PointerEvent(type, event));
  });
}

// Ein Ticketfenster oder Dialog nimmt den Fokus. Schließt es, kehrt der Fokus dorthin zurück, wo er vorher war.
let before = null;
new MutationObserver((changes) => {
  const layer = (node) => node.nodeType === Node.ELEMENT_NODE && node.matches('[role=dialog]');
  for (const { addedNodes, removedNodes } of changes) {
    if ([...removedNodes].some(layer) && document.activeElement === document.body && before?.isConnected) {
      before.focus({ preventScroll: true });
    }
    if ([...addedNodes].some(layer)) before = document.activeElement;
  }
}).observe(document.getElementById('main'), { childList: true, subtree: true });

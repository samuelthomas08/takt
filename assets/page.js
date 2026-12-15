// Das einzige JavaScript von Takt. Die App hört nur auf das, was in ihrer Oberfläche geschieht.
// Zwei Dinge kämen deshalb nie bei ihr an und werden hier weitergereicht. Die anderen kann nur die Seite selbst.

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

// Zoomt der Kalender, gleitet sein Blatt auf die neue Höhe. Stehen bleibt dabei, worauf die Maus zeigt, bei Tasten und
// Knöpfen die Mitte des Fensters. Dafür rollt das Blatt in jedem Bild mit, aus der App käme das zu spät.
let aim = null;

// Solange die App eine Drehung des Mausrads verarbeitet, steht die Seite still. Sie bekommt deshalb nur die zum Zoomen,
// und was in einem Bild zusammenkommt, in einem. Das Rollen ohne Strg macht der Browser allein.
let turned = null;
addEventListener(
  'wheel',
  (event) => {
    const frame = document.querySelector('[data-sheet]')?.parentElement;
    if (!event.isTrusted || !frame?.contains(event.target)) return;
    event.stopPropagation();
    aim = event.ctrlKey ? event.clientY : null;
    if (!event.ctrlKey) return;
    event.preventDefault();
    if (turned === null) {
      setTimeout(() => {
        const deltaY = turned;
        turned = null;
        frame.dispatchEvent(new WheelEvent('wheel', { deltaY, ctrlKey: true, bubbles: true, cancelable: true }));
      }, 16);
    }
    // Gemessen wird in Punkten, in Zeilen oder in Seiten. Eine einzelne Raste zählt nie mehr als anderthalb.
    const by = event.deltaY * [1, 33, 300][event.deltaMode];
    turned += Math.max(-150, Math.min(150, by));
  },
  { capture: true, passive: false },
);
addEventListener('pointerdown', () => (aim = null), true);
addEventListener('keydown', (event) => event.key !== 'Control' && (aim = null), true);
let glide = 0;
new MutationObserver((changes) => {
  const sheet = changes.find(({ target }) => target.matches('[data-sheet]'))?.target;
  if (!sheet) return;
  // In diesem Moment beginnt der Übergang erst, alles liegt noch da, wo es vorher war.
  const frame = sheet.parentElement;
  const box = frame.getBoundingClientRect();
  const at = aim ?? box.top + box.height / 2;
  const [first, last] = ['0', '1440'].map((hour) => sheet.querySelector(`[data-hour="${hour}"]`));
  const place = () => [first, last].map((line) => line.getBoundingClientRect().top);
  const [from, to] = place();
  const share = (at - from) / (to - from);
  cancelAnimationFrame(glide);
  const follow = () => {
    const [from, to] = place();
    frame.scrollTop += from + share * (to - from) - at;
    if (sheet.getAnimations().length) glide = requestAnimationFrame(follow);
  };
  if (sheet.getAnimations().length) glide = requestAnimationFrame(follow);
}).observe(document.getElementById('main'), { attributes: true, attributeFilter: ['style'], subtree: true });

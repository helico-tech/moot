// Tabs, Copy, live examples and reference search. Without it the content is still on the page.
const still = matchMedia('(prefers-reduced-motion: reduce)');
const wait = ms => new Promise(r => setTimeout(r, ms));
const pause = { react: 700, tool: 850, post: 1100, reply: 1100, ask: 900, frame: 1300 };

function showAll(figure) {
  figure.run = null;
  figure.classList.remove('playing');
  figure.querySelector('[data-play]').textContent = 'Play again';
}
async function play(figure, ended) {
  const run = figure.run = {}, here = () => figure.run === run;
  const steps = [...figure.querySelectorAll('.step')].sort((a, b) => a.dataset.i - b.dataset.i);
  figure.querySelectorAll('.on, .pressed').forEach(e => e.classList.remove('on', 'pressed'));
  figure.classList.add('playing');
  figure.querySelector('[data-play]').textContent = 'Show all';
  await wait(350);
  for (const step of steps) {
    if (!here()) return;
    const typed = step.querySelector('[data-type]'), allow = step.querySelector('[data-allow]');
    step.classList.add('on');
    if (typed) { await type(typed, here); await wait(450); } else await wait(pause[step.classList[1]] ?? 850);
    if (allow && here()) { allow.classList.add('pressed'); await wait(800); }
  }
  if (here()) { showAll(figure); ended(); }
}
// The rest of the text is there but cannot be seen, so that nothing moves.
async function type(place, here) {
  const text = place.textContent, pace = Math.min(28, 1500 / text.length), start = performance.now();
  const coloured = [...place.childNodes], shown = document.createElement('span'), rest = document.createElement('span');
  rest.className = 'rest';
  place.replaceChildren(shown, rest);
  for (let n = 1; n < text.length && here(); n = Math.floor((performance.now() - start) / pace)) {
    shown.textContent = text.slice(0, n); rest.textContent = text.slice(n);
    await new Promise(requestAnimationFrame);
  }
  place.replaceChildren(...coloured);
}
function pick(button) {
  const box = button.closest('[data-tabs]');
  for (const b of box.querySelectorAll('[data-tab]')) b.setAttribute('aria-pressed', b === button);
  for (const p of box.querySelectorAll('[data-panel]')) p.hidden = p.dataset.panel !== button.dataset.tab;
}
// On the front page the next example follows, until somebody picks one.
function next(figure) {
  const box = figure.closest('.live [data-tabs]'), panel = figure.closest('[data-panel]');
  const button = box?.querySelector(`[data-tab="${Number(panel.dataset.panel) + 1}"]`);
  if (button) setTimeout(() => { if (!box.dataset.picked) pick(button); }, 2600);
}

document.addEventListener('click', async e => {
  const button = e.target.closest('button');
  if (!button) return;
  const box = button.closest('[data-tabs]'), d = button.dataset;
  if (d.tab) { box.dataset.picked = 1; pick(button); }
  if ('play' in d) {
    const figure = button.closest('.scene');
    if (box) box.dataset.picked = 1;
    if (figure.classList.contains('playing')) showAll(figure); else play(figure, () => {});
  }
  if ('copy' in d) {
    try { await navigator.clipboard.writeText(button.parentElement.querySelector('code').textContent); button.textContent = 'Copied'; }
    catch { button.textContent = 'Select and copy'; }
    setTimeout(() => { button.textContent = 'Copy'; }, 1600);
  }
});
const search = document.querySelector('[data-api-search]');
if (search) {
  const input = search.querySelector('input'), status = search.querySelector('[role=status]');
  const groups = [...document.querySelectorAll('[data-api-group]')].map(group => [group, [...group.querySelectorAll('[data-operation]')]]);
  let load;
  input.addEventListener('input', async () => {
    try {
      const { default: index } = await (load ??= import('/api/search.js'));
      const terms = input.value.toLowerCase().trim().split(/\s+/).filter(Boolean);
      let count = 0;
      for (const [group, items] of groups) {
        let shown = 0;
        for (const item of items) {
          const text = `${item.textContent} ${index[item.dataset.operation]}`.toLowerCase();
          item.hidden = !terms.every(word => text.includes(word));
          if (!item.hidden) shown++;
        }
        group.hidden = !shown;
        count += shown;
      }
      status.textContent = !terms.length ? '' : count === 0 ? 'No matching operations.' : count === 1 ? '1 operation' : `${count} operations`;
    } catch { status.textContent = 'Search is unavailable. Use the list below.'; }
  });
}
// Each example plays once, when more than half of it can be seen. Never by itself for who asked for less motion.
if (!still.matches) {
  const seen = new IntersectionObserver(all => {
    for (const e of all) if (e.isIntersecting) { seen.unobserve(e.target); play(e.target, () => next(e.target)); }
  }, { threshold: 0.55 });
  for (const figure of document.querySelectorAll('.scene')) seen.observe(figure);
}

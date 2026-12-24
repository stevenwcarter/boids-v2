// Tests for the DOM-free half of web/builder.html, run against the page's own
// parameter table. No dependencies: `node --test tests/builder_logic.test.mjs`.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const page = readFileSync(new URL('../web/builder.html', import.meta.url), 'utf8');

function scriptBlock(id) {
  const marker = `id="${id}">`;
  const start = page.indexOf(marker);
  assert.notEqual(start, -1, `builder.html has no ${id} block`);
  const end = page.indexOf('</script>', start);
  assert.notEqual(end, -1, `the ${id} block is not closed`);
  return page.slice(start + marker.length, end);
}

const L = new Function(`${scriptBlock('builder-logic')}\nreturn BuilderLogic;`)();
const rows = L.parseTable(scriptBlock('param-table'));
const row = (key) => rows.find((r) => r.key === key);
const normalise = (key, raw) => L.normalise(row(key), raw);
const stateWith = (changes) => ({ ...L.defaults(rows), ...changes });

test('parseTable reads all 19 rows', () => {
  assert.equal(rows.length, 19);
  assert.deepEqual(row('boids'), {
    key: 'boids',
    kind: 'int',
    def: '1500',
    min: 100,
    max: 10000,
    step: 100,
    floor: 1,
    ceil: 100000,
    group: 'Flock',
    label: 'Boids',
    hint: 'Number of boids to simulate',
  });
  assert.equal(row('seed').def, '');
  assert.equal(row('edge-margin').ceil, 359);
});

test('defaults gives an empty query', () => {
  assert.equal(L.toQuery(rows, L.defaults(rows)), '');
});

test('normalise accepts and canonicalises numbers', () => {
  assert.equal(normalise('boids', '3000'), '3000');
  assert.equal(normalise('cohesion-weight', ' 0.90 '), '0.9');
  assert.equal(normalise('separation-weight', '-1'), '-1');
});

test('normalise keeps values beyond the slider range', () => {
  assert.equal(normalise('boids', '20000'), '20000');
});

test('normalise rejects bad numbers', () => {
  for (const [key, raw] of [
    ['boids', ''],
    ['boids', 'abc'],
    ['boids', '1e999'],
    ['boids', '1500.5'],
    ['boids', '0'],
    ['perception-radius', '0'],
    ['edge-margin', '360'],
    ['max-speed', 'NaN'],
    ['palette-steps', '0'],
    ['boid-size', '0'],
    ['tick-hz', '0'],
  ]) {
    assert.equal(normalise(key, raw), null, `${key}=${raw}`);
  }
});

test('normalise rejects numbers too large for the sim to hold', () => {
  // usize is 32 bits on wasm; the float fields are f32. Every int row in the
  // table has a lower ceil, so the usize guard needs a row without one.
  const uncapped = { ...row('boids'), ceil: null };
  assert.equal(L.normalise(uncapped, '4294967295'), '4294967295');
  assert.equal(L.normalise(uncapped, '4294967296'), null);
  assert.equal(normalise('max-speed', '1e39'), null);
  assert.equal(normalise('separation-weight', '-1e39'), null);
});

test('normalise caps boids and palette-steps', () => {
  assert.equal(normalise('boids', '100000'), '100000');
  assert.equal(normalise('boids', '100001'), null);
  assert.equal(normalise('palette-steps', '4096'), '4096');
  assert.equal(normalise('palette-steps', '4097'), null);
});

test('normalise caps tick-hz', () => {
  // Far larger rates pass the sim's validation but panic Bevy's fixed clock.
  assert.equal(normalise('tick-hz', '1000'), '1000');
  assert.equal(normalise('tick-hz', '1001'), null);
});

test('normalise colour', () => {
  assert.equal(normalise('background', '#0B0E14'), '0b0e14');
  assert.equal(normalise('background', 'ff8800'), 'ff8800');
  assert.equal(normalise('background', '0x0B0E14'), '0b0e14');
  assert.equal(normalise('background', '0Xff8800'), 'ff8800');
  for (const raw of ['fff', 'gggggg', '#ff88001', '0xfff', '#0xff8800']) {
    assert.equal(normalise('background', raw), null, raw);
  }
});

test('normalise bool', () => {
  assert.equal(normalise('vsync', 'true'), 'true');
  assert.equal(normalise('vsync', 'false'), 'false');
  for (const raw of ['1', 'TRUE', '']) {
    assert.equal(normalise('vsync', raw), null, raw);
  }
});

test('normalise seed', () => {
  // The last one is 2^53 + 1, which a round trip through Number would change.
  for (const raw of ['', '42', '9007199254740993']) {
    assert.equal(normalise('seed', raw), raw);
  }
  for (const raw of ['12345678901234567890', '-1', '12a', '1.5']) {
    assert.equal(normalise('seed', raw), null, raw);
  }
});

test('couple: raising separation drags perception up', () => {
  const state = L.couple(stateWith({ 'separation-radius': '60' }), 'separation-radius');
  assert.equal(state['perception-radius'], '60');
  assert.equal(state['separation-radius'], '60');
});

test('couple: lowering perception drags separation down', () => {
  const state = L.couple(stateWith({ 'perception-radius': '20' }), 'perception-radius');
  assert.equal(state['perception-radius'], '20');
  assert.equal(state['separation-radius'], '20');
});

test('couple: raising min-speed drags max-speed up', () => {
  const state = L.couple(stateWith({ 'min-speed': '300' }), 'min-speed');
  assert.equal(state['min-speed'], '300');
  assert.equal(state['max-speed'], '300');
});

test('couple: lowering max-speed drags min-speed down', () => {
  const state = L.couple(stateWith({ 'max-speed': '50' }), 'max-speed');
  assert.equal(state['max-speed'], '50');
  assert.equal(state['min-speed'], '50');
});

test('couple: touching an unrelated row keeps perception and max-speed', () => {
  const radii = L.couple(stateWith({ 'separation-radius': '100' }), 'boids');
  assert.equal(radii['separation-radius'], '45');
  assert.equal(radii['perception-radius'], '45');
  const speeds = L.couple(stateWith({ 'min-speed': '500' }), 'boids');
  assert.equal(speeds['min-speed'], '220');
  assert.equal(speeds['max-speed'], '220');
});

test('couple leaves a valid state alone and does not mutate its input', () => {
  assert.deepEqual(L.couple(L.defaults(rows), null), L.defaults(rows));

  const input = stateWith({ 'separation-radius': '60' });
  const before = { ...input };
  assert.notDeepEqual(L.couple(input, 'separation-radius'), before);
  assert.deepEqual(input, before);
});

test('toQuery emits only changed keys in table order', () => {
  const state = stateWith({ 'cohesion-weight': '0.9', boids: '3000' });
  assert.equal(L.toQuery(rows, state), 'boids=3000&cohesion-weight=0.9');
});

test('toQuery treats numerically equal values as unchanged', () => {
  assert.equal(L.toQuery(rows, stateWith({ 'separation-weight': '2.0' })), '');
});

test('toQuery formats colour, bool and seed', () => {
  const state = stateWith({ background: 'ff8800', vsync: 'false', seed: '42' });
  assert.equal(L.toQuery(rows, state), 'background=ff8800&vsync=false&seed=42');
});

test('fromQuery applies valid values and drops the rest', () => {
  const state = L.fromQuery(
    rows,
    '?boids=3000&boids=banana&nonsense=1&width=800&cohesion-weight=0.9',
  );
  // Whole-state equality also proves no key beyond the table's 19 got in.
  assert.deepEqual(state, stateWith({ boids: '3000', 'cohesion-weight': '0.9' }));
  assert.equal(Object.keys(state).length, 19);
});

test('fromQuery takes the last valid occurrence', () => {
  assert.equal(L.fromQuery(rows, '?boids=3000&boids=4000').boids, '4000');
});

test('fromQuery repairs an inverted pair', () => {
  const radii = L.fromQuery(rows, '?separation-radius=100&perception-radius=45');
  assert.equal(radii['separation-radius'], '45');
  assert.equal(radii['perception-radius'], '45');
  const speeds = L.fromQuery(rows, '?min-speed=500');
  assert.equal(speeds['min-speed'], '220');
  assert.equal(speeds['max-speed'], '220');
});

test('fromQuery round-trips toQuery', () => {
  const state = stateWith({
    boids: '3000',
    'cohesion-weight': '0.9',
    background: 'ff8800',
    vsync: 'false',
    seed: '9007199254740993',
  });
  assert.deepEqual(L.fromQuery(rows, `?${L.toQuery(rows, state)}`), state);
});

test('simUrl keeps the directory', () => {
  const defaults = L.defaults(rows);
  const demo = 'https://h/demo/builder.html?boids=9';
  assert.equal(L.simUrl(demo, rows, defaults), 'https://h/demo/');
  assert.equal(
    L.simUrl(demo, rows, stateWith({ boids: '3000' })),
    'https://h/demo/?boids=3000',
  );
  assert.equal(
    L.simUrl('http://localhost:8080/builder.html', rows, defaults),
    'http://localhost:8080/',
  );
});

// Checks the built WebAssembly engine and both encoders.
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { renderAll } from '../docs/engine.js';
import { mp3, wav } from '../docs/encode.js';

const module = new WebAssembly.Module(readFileSync(new URL('../docs/engine.wasm', import.meta.url)));
const rate = 44100;
const tone = Float32Array.from({ length: rate * 4 }, (_, i) => 0.4 * Math.sin((2 * Math.PI * 440 * (i >> 1)) / rate));
const base = { speed: 1, follow: true, bass: 0, hz: 100, drive: 0 };
const seconds = (a) => a.length / 2 / rate;

for (const speed of [0.25, 1, 1.25, 4]) {
  for (const follow of [true, false]) {
    const out = renderAll(module, tone, rate, { ...base, speed, follow });
    assert.ok(Math.abs(seconds(out) - 2 / speed) < 0.1, `speed ${speed}: ${seconds(out)}s`);
  }
}
const loud = renderAll(module, tone, rate, { ...base, bass: 40, drive: 30 });
assert.ok(loud.every((x) => Number.isFinite(x) && Math.abs(x) <= 0.981));
assert.equal(wav(loud, rate).length, 44 + loud.length * 3);
assert.equal(mp3(loud, rate)[0], 0xff);
console.log('engine and encoders ok');

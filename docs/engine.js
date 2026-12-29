// Thin wrapper over engine.wasm, shared by playback and export.
export class Engine {
  constructor(module, samples, rate) {
    this.wasm = new WebAssembly.Instance(module, {}).exports;
    const frames = samples.length / 2;
    const ptr = this.wasm.m_alloc(frames) >>> 0;
    new Float32Array(this.wasm.memory.buffer, ptr, samples.length).set(samples);
    this.handle = this.wasm.m_new(ptr, frames, rate);
  }
  set(s) {
    this.wasm.m_set(this.handle, s.speed, s.follow ? 1 : 0, s.bass, s.hz, s.drive);
  }
  seek(frame) { this.wasm.m_seek(this.handle, frame); }
  // Next block of interleaved stereo, or null when the song has ended.
  block() {
    const length = this.wasm.m_block(this.handle);
    if (!length) return null;
    return new Float32Array(this.wasm.memory.buffer, this.wasm.m_ptr(this.handle) >>> 0, length);
  }
  get position() { return this.wasm.m_position(this.handle) >>> 0; }
  get latency() { return this.wasm.m_latency(this.handle) >>> 0; }
}

export function renderAll(module, samples, rate, settings, progress = () => {}) {
  const engine = new Engine(module, samples, rate);
  engine.set(settings);
  engine.seek(0);
  const blocks = [];
  let total = 0;
  for (let b = engine.block(); b; b = engine.block()) {
    blocks.push(b.slice());
    total += b.length;
    if (blocks.length % 64 === 0) progress(engine.position / (samples.length / 2));
  }
  const out = new Float32Array(total);
  let at = 0;
  for (const b of blocks) { out.set(b, at); at += b.length; }
  return out.subarray(Math.min(engine.latency * 2, total));
}

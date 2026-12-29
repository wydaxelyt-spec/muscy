import { Engine } from './engine.js';

class Muscy extends AudioWorkletProcessor {
  constructor() {
    super();
    this.playing = false;
    this.block = null;
    this.at = 0;
    this.ticks = 0;
    this.port.onmessage = ({ data }) => {
      if (data.load) {
        this.engine = new Engine(data.load.module, data.load.samples, sampleRate);
        this.engine.set(data.load.settings);
        this.engine.seek(0);
      }
      if (data.settings) this.engine.set(data.settings);
      if (data.seek !== undefined) {
        this.engine.seek(data.seek);
        this.block = null;
      }
      if (data.playing !== undefined) this.playing = data.playing;
      if (data.close) this.closed = true;
    };
  }

  process(_, outputs) {
    const [left, right] = outputs[0];
    if (!this.playing || !this.engine) return !this.closed;
    for (let i = 0; i < left.length; i++) {
      if (!this.block || this.at >= this.block.length) {
        const next = this.engine.block();
        if (!next) {
          this.playing = false;
          this.engine.seek(0);
          this.block = null;
          this.port.postMessage({ ended: true });
          break;
        }
        this.block = next.slice();
        this.at = 0;
      }
      left[i] = this.block[this.at++];
      right[i] = this.block[this.at++];
    }
    if (++this.ticks % 8 === 0 && this.playing) this.port.postMessage({ position: this.engine.position });
    return !this.closed;
  }
}

registerProcessor('muscy', Muscy);

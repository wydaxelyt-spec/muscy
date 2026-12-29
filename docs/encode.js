import { Mp3Encoder } from './lame.js';

export const MP3_RATES = [8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000];

const pcm16 = (x) => Math.max(-32768, Math.min(32767, Math.round(x * 32767)));

export function wav(audio, rate) {
  const view = new DataView(new ArrayBuffer(44 + audio.length * 3));
  const text = (at, s) => [...s].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, 'RIFF');
  view.setUint32(4, 36 + audio.length * 3, true);
  text(8, 'WAVEfmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 2, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 6, true);
  view.setUint16(32, 6, true);
  view.setUint16(34, 24, true);
  text(36, 'data');
  view.setUint32(40, audio.length * 3, true);
  for (let i = 0, at = 44; i < audio.length; i++, at += 3) {
    const v = Math.round(Math.max(-1, Math.min(1, audio[i])) * 8388607);
    view.setUint8(at, v & 255);
    view.setUint8(at + 1, (v >> 8) & 255);
    view.setUint8(at + 2, (v >> 16) & 255);
  }
  return new Uint8Array(view.buffer);
}

export function mp3(audio, rate, progress = () => {}) {
  if (!MP3_RATES.includes(rate)) throw new Error(`MP3 can't store ${rate} Hz audio. Use WAV.`);
  const encoder = new Mp3Encoder(2, rate, 320);
  const parts = [];
  const left = new Int16Array(1152);
  const right = new Int16Array(1152);
  const frames = audio.length / 2;
  for (let start = 0; start < frames; start += 1152) {
    const n = Math.min(1152, frames - start);
    for (let i = 0; i < n; i++) {
      left[i] = pcm16(audio[(start + i) * 2]);
      right[i] = pcm16(audio[(start + i) * 2 + 1]);
    }
    parts.push(encoder.encodeBuffer(left.subarray(0, n), right.subarray(0, n)).slice());
    if (parts.length % 200 === 0) progress(start / frames);
  }
  parts.push(encoder.flush().slice());
  const out = new Uint8Array(parts.reduce((sum, p) => sum + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

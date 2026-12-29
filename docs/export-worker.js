import { renderAll } from './engine.js';
import { mp3, wav } from './encode.js';

onmessage = ({ data: { module, samples, rate, settings, format } }) => {
  try {
    const audio = renderAll(module, samples, rate, settings, (p) => postMessage({ progress: p * 0.6 }));
    const bytes = format === 'mp3'
      ? mp3(audio, rate, (p) => postMessage({ progress: 0.6 + p * 0.4 }))
      : wav(audio, rate);
    postMessage({ bytes }, [bytes.buffer]);
  } catch (e) {
    postMessage({ error: e.message || 'Export failed' });
  }
};

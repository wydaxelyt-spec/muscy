const $ = (id) => document.getElementById(id);
const MAX_SECONDS = 15 * 60;
// name, speed, bass, distortion, pitch follows speed (null: leave as is)
const PRESETS = [
  ['Original', 1, 0, 0, null],
  ['Sped up', 1.25, 0, 0, true],
  ['Nightcore', 1.35, 0, 0, true],
  ['Slowed', 0.85, 0, 0, true],
  ['Bass boost', 1, 9, 0, null],
  ['Blown out', 1, 12, 6, null],
];

let context, module, node, analyser, song;
let playing = false, position = 0, loads = 0, exporting = false, toastTimer;

// The speed slider works in octaves so that 1x sits in the middle.
const settings = () => ({
  speed: Math.round(2 ** $('speed').value * 100) / 100,
  follow: $('follow').checked,
  bass: +$('bass').value,
  hz: +$('hz').value,
  drive: +$('drive').value,
});

function toast(message, error = false) {
  $('toast').textContent = message;
  $('toast').className = error ? 'show error' : 'show';
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($('toast').className = ''), error ? 6000 : 3500);
}

const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

async function setup() {
  if (context) return;
  const created = new AudioContext({ sampleRate: 44100 });
  const response = await fetch('engine.wasm');
  if (!response.ok) throw new Error("Couldn't load the audio engine");
  module = await WebAssembly.compile(await response.arrayBuffer());
  await created.audioWorklet.addModule('worklet.js');
  analyser = new AnalyserNode(created, { fftSize: 2048, smoothingTimeConstant: 0.7 });
  analyser.connect(created.destination);
  context = created;
}

async function load(file) {
  if (!file) return;
  const id = ++loads;
  $('drop-title').textContent = 'Loading song...';
  toast('Loading song...');
  try {
    await setup();
    let audio;
    try {
      audio = await context.decodeAudioData(await file.arrayBuffer());
    } catch {
      throw new Error("This browser can't read that file");
    }
    if (id !== loads) return;
    if (audio.duration > MAX_SECONDS) throw new Error('Songs up to 15 minutes only');
    const left = audio.getChannelData(0);
    const right = audio.getChannelData(Math.min(1, audio.numberOfChannels - 1));
    const samples = new Float32Array(audio.length * 2);
    for (let i = 0; i < audio.length; i++) {
      samples[i * 2] = left[i];
      samples[i * 2 + 1] = right[i];
    }
    const peaks = Array.from({ length: 150 }, (_, i) => {
      const per = Math.floor(audio.length / 150);
      let max = 0;
      for (let j = i * per; j < (i + 1) * per; j++) max = Math.max(max, Math.abs(left[j]));
      return max;
    });
    const top = Math.max(...peaks, 0.01);

    node?.port.postMessage({ close: true, playing: false });
    node?.disconnect();
    node = new AudioWorkletNode(context, 'muscy', { numberOfInputs: 0, outputChannelCount: [2] });
    node.port.onmessage = ({ data }) => {
      if (data.position !== undefined) position = data.position;
      if (data.ended) { setPlaying(false); position = 0; }
    };
    node.onprocessorerror = () => toast('The audio engine stopped. Reload the page.', true);
    node.connect(analyser);
    node.port.postMessage({ load: { module, samples, settings: settings() } });

    song = { name: file.name.replace(/\.[^.]+$/, ''), samples, frames: audio.length, peaks: peaks.map((p) => p / top) };
    position = 0;
    setPlaying(false);
    $('name').textContent = song.name;
    $('drop').hidden = true;
    $('editor').hidden = false;
    $('open').hidden = false;
    $('toast').className = '';
    update();
  } catch (e) {
    toast(e.message, true);
  } finally {
    if (id === loads) $('drop-title').textContent = 'Drop a song here';
  }
}

function setPlaying(on) {
  playing = on;
  $('play').classList.toggle('on', on);
  $('play').ariaLabel = on ? 'Pause' : 'Play';
  $('logo').classList.toggle('on', on);
  node?.port.postMessage({ playing: on });
}

async function toggle() {
  if (!song) return;
  if (!playing) await context.resume();
  setPlaying(!playing);
}

function seek(fraction) {
  position = Math.round(Math.min(1, Math.max(0, fraction)) * song.frames);
  node.port.postMessage({ seek: position });
}

function update() {
  const s = settings();
  const show = { speed: `${s.speed.toFixed(2)}x`, bass: `+${s.bass.toFixed(1)} dB`, hz: `${s.hz} Hz`, drive: `+${s.drive.toFixed(1)} dB` };
  for (const [id, text] of Object.entries(show)) $(id).previousElementSibling.textContent = text;
  const semitones = 12 * Math.log2(s.speed);
  $('pitch').textContent = s.follow ? `Pitch ${semitones >= 0 ? '+' : ''}${semitones.toFixed(1)} semitones` : 'Pitch stays original';
  [...$('presets').children].forEach((button, i) => {
    const [, speed, bass, drive, follow] = PRESETS[i];
    button.classList.toggle('on', s.speed === speed && s.bass === bass && s.drive === drive && (follow === null || follow === s.follow));
  });
  if (song) {
    const seconds = song.frames / context.sampleRate;
    $('lengths').textContent = `Original ${clock(seconds)}  |  New length ${clock(seconds / s.speed)}`;
  }
  node?.port.postMessage({ settings: s });
}

// Presets glide the sliders into place.
let glide = 0;
function applyPreset([, speed, bass, drive, follow]) {
  if (follow !== null) $('follow').checked = follow;
  const targets = { speed: Math.log2(speed), bass, drive };
  const from = Object.fromEntries(Object.keys(targets).map((id) => [id, +$(id).value]));
  const start = performance.now();
  cancelAnimationFrame(glide);
  const step = (now) => {
    const t = Math.min(1, Math.max(0, (now - start) / 300));
    const eased = 1 - (1 - t) ** 3;
    for (const id in targets) {
      // Fractional while moving; exact at the end.
      $(id).step = t < 1 ? 'any' : id === 'speed' ? '0.001' : '0.5';
      $(id).value = from[id] + (targets[id] - from[id]) * eased;
    }
    update();
    if (t < 1) glide = requestAnimationFrame(step);
  };
  glide = requestAnimationFrame(step);
}

function exportSong(format) {
  if (!song || exporting) return;
  exporting = true;
  const button = $('mp3');
  const busy = (on) => { $('mp3').disabled = $('wav').disabled = on; };
  busy(true);
  const s = settings();
  const tags = [s.speed > 1 && 'sped up', s.speed < 1 && 'slowed', s.bass > 0 && 'bass boosted', s.drive > 0 && 'distorted'].filter(Boolean);
  const filename = `${song.name} (${tags.join(', ') || 'muscy'}).${format}`;
  const worker = new Worker('export-worker.js', { type: 'module' });
  const finish = (message, error) => {
    worker.terminate();
    exporting = false;
    busy(false);
    button.textContent = 'Export MP3';
    button.style.removeProperty('--done');
    toast(message, error);
  };
  worker.onerror = () => finish('Export failed', true);
  worker.onmessage = ({ data }) => {
    if (data.progress !== undefined) {
      button.textContent = `Exporting... ${Math.round(data.progress * 100)}%`;
      button.style.setProperty('--done', `${data.progress * 100}%`);
    } else if (data.error) {
      finish(data.error, true);
    } else {
      const link = document.createElement('a');
      link.href = URL.createObjectURL(new Blob([data.bytes], { type: format === 'mp3' ? 'audio/mpeg' : 'audio/wav' }));
      link.download = filename;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 60000);
      finish(`Saved ${filename}`);
    }
  };
  worker.postMessage({ module, samples: song.samples, rate: context.sampleRate, settings: s, format });
}

// Drawing
const analyserData = new Uint8Array(1024);
const bars = new Array(28).fill(0);
function canvas(id) {
  const c = $(id);
  const ratio = devicePixelRatio || 1;
  const w = c.clientWidth, h = c.clientHeight;
  if (c.width !== Math.round(w * ratio)) { c.width = Math.round(w * ratio); c.height = Math.round(h * ratio); }
  const g = c.getContext('2d');
  g.setTransform(ratio, 0, 0, ratio, 0, 0);
  g.clearRect(0, 0, w, h);
  return [g, w, h];
}
const color = (t) => `rgb(${139 + 116 * t}, ${108 - 3 * t}, ${255 - 75 * t})`;

function draw() {
  requestAnimationFrame(draw);
  if (!song) return;
  const played = position / song.frames;
  const [g, w, h] = canvas('wave');
  const step = w / song.peaks.length;
  song.peaks.forEach((peak, i) => {
    const at = i / song.peaks.length;
    const size = Math.max(2, peak * h);
    g.fillStyle = at < played ? color(at) : '#34304a';
    g.fillRect(i * step, (h - size) / 2, step * 0.65, size);
  });
  g.fillStyle = 'white';
  g.fillRect(Math.min(w - 2, played * w), 0, 2, h);
  $('wave').setAttribute('aria-valuenow', Math.round(played * 100));

  const [s, sw, sh] = canvas('spectrum');
  analyser.getByteFrequencyData(analyserData);
  bars.forEach((level, i) => {
    const hz = 40 * 300 ** (i / (bars.length - 1));
    const bin = Math.min(1023, Math.round((hz / context.sampleRate) * 2048));
    bars[i] += ((playing ? analyserData[bin] / 255 : 0) - level) * 0.3;
    const size = 3 + bars[i] * (sh - 3);
    s.fillStyle = color(i / bars.length);
    s.fillRect((i * sw) / bars.length + 1, sh - size, sw / bars.length - 2, size);
  });
  const speed = settings().speed;
  $('time').textContent = `${clock(position / context.sampleRate / speed)} / ${clock(song.frames / context.sampleRate / speed)}`;
}
requestAnimationFrame(draw);

// Events
for (const preset of PRESETS) {
  const button = document.createElement('button');
  button.textContent = preset[0];
  button.onclick = () => applyPreset(preset);
  $('presets').append(button);
}
for (const id of ['speed', 'follow', 'bass', 'hz', 'drive']) {
  $(id).oninput = () => { cancelAnimationFrame(glide); update(); };
  if (id !== 'follow') $(id).ondblclick = () => { $(id).value = $(id).defaultValue; update(); };
}
$('drop').onclick = $('open').onclick = () => $('file').click();
$('file').onchange = () => { load($('file').files[0]); $('file').value = ''; };
$('play').onclick = toggle;
$('mp3').onclick = () => exportSong('mp3');
$('wav').onclick = () => exportSong('wav');
$('wave').onpointerup = (e) => seek(e.offsetX / $('wave').clientWidth);
$('wave').onkeydown = (e) => {
  const move = { ArrowLeft: -0.02, ArrowRight: 0.02 }[e.key];
  if (move) seek(position / song.frames + move);
};
addEventListener('keydown', (e) => {
  if (e.code === 'Space' && song && !e.target.closest('button, input')) { e.preventDefault(); toggle(); }
});
addEventListener('dragover', (e) => { e.preventDefault(); $('drop').classList.add('over'); });
addEventListener('dragleave', () => $('drop').classList.remove('over'));
addEventListener('drop', (e) => {
  e.preventDefault();
  $('drop').classList.remove('over');
  load(e.dataTransfer.files[0]);
});
update();

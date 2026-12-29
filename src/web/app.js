// trackpad frontend. Thin view over the Rust engine (same code in the
// simulator and in the Windows shell): pointer input goes to /api/pointer,
// all zone, preview and shape logic runs on the server.

const MODE = new URLSearchParams(location.search).get('mode') || 'app';
// One id per window so pointer sequence numbers are scoped to this window.
const CLIENT_ID = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;

// Mirror of the pad geometry in src/zones.rs (used for drawing only).
const ZONES = {
  topStrip: [0, 0, 1, 0.16],
  extremeLeft: [0, 0.16, 0.035, 0.84],
  extremeRight: [0.965, 0.16, 0.035, 0.84],
  bottom: [0.035, 0.84, 0.93, 0.16],
  brightness: [0.70, 0.16, 0.14, 0.68],
  volume: [0.84, 0.16, 0.125, 0.68],
  middle: [0.035, 0.16, 0.665, 0.68],
};
const ZONE_KIND = { topStrip: 'bar', extremeLeft: 'edge', extremeRight: 'edge', bottom: 'timeline', brightness: 'lane', volume: 'lane', middle: 'pad' };

const EVENT_LABELS = {
  tap: 'Tap / click',
  dragUp: 'Drag up',
  dragDown: 'Drag down',
  swipeUp: 'Swipe up',
  swipeDown: 'Swipe down',
  drag: 'Drag left / right',
  dragHorizontal: 'Drag sideways',
  shape: 'Shape drawn',
};
const ZONE_INFO = {
  middle: ['Middle', 'Draw a shape, tap to play / pause, or hold still then drag sideways to seek.'],
  topStrip: ['Top strip · option bar', 'Quick actions. Pick them in the Option bar tab.'],
  extremeLeft: ['Extreme left', 'Previous track (reverse). Swipe down on the edge to seek back.'],
  extremeRight: ['Extreme right', 'Skip to the next track. Swipe down on the edge to seek forward.'],
  volume: ['Right side · outer lane', 'Drag up or down for volume. Tap to mute.'],
  brightness: ['Right side · inner lane', 'Drag up or down for brightness.'],
  bottom: ['Bottom edge · timeline', 'Drag left or right to scrub. Tap to play or pause.'],
};
const SPECIAL_LABELS = { scrub: 'Timeline scrub (continuous)', shape: 'Recognise drawn shape', optionBar: 'Option bar buttons' };

const TEMPLATE_POINTS = {
  circle: Array.from({ length: 41 }, (_, i) => { const a = (i / 40) * Math.PI * 2; return { x: Math.cos(a) * 0.5, y: Math.sin(a) * 0.5 }; }),
  square: [{ x: -0.5, y: -0.5 }, { x: 0.5, y: -0.5 }, { x: 0.5, y: 0.5 }, { x: -0.5, y: 0.5 }, { x: -0.5, y: -0.48 }],
  triangle: [{ x: 0, y: -0.5 }, { x: 0.5, y: 0.42 }, { x: -0.5, y: 0.42 }, { x: 0, y: -0.48 }],
  vline: [{ x: 0, y: -0.5 }, { x: 0, y: 0.5 }],
  hline: [{ x: -0.5, y: 0 }, { x: 0.5, y: 0 }],
  check: [{ x: -0.45, y: 0.05 }, { x: -0.12, y: 0.4 }, { x: 0.5, y: -0.45 }],
  zigzag: [{ x: -0.5, y: 0.25 }, { x: -0.25, y: -0.3 }, { x: 0, y: 0.25 }, { x: 0.25, y: -0.3 }, { x: 0.5, y: 0.25 }],
  c: [{ x: 0.35, y: -0.35 }, { x: 0.05, y: -0.45 }, { x: -0.3, y: -0.25 }, { x: -0.45, y: 0.05 }, { x: -0.3, y: 0.35 }, { x: 0.05, y: 0.45 }, { x: 0.35, y: 0.35 }],
};

const $ = (id) => document.getElementById(id);
const pad = $('pad');
const padLayer = $('pad-layer');
const taskbar = $('taskbar');
const optbar = $('optbar');
const middleHint = $('middleHint');
const middleSub = $('middleSub');
const previewBadge = $('previewBadge');
const toast = $('toast');
const strokeLine = $('strokeLine');

let state = null;
let configData = null; // { config, catalogue, zones, templates, configRev, configPath }
let activeTab = 'zones';
let pointerDepth = 0;
let pollBusy = false;
let activePointer = null;
let lastPadPoint = null;
let lastPadEventAt = 0;
let holdHeartbeat = null;
let pendingMove = null;
let drainRunning = false;
let pointerChain = Promise.resolve();
let pointerBusy = 0;
let pointerSeq = 0;
let lastPointerSeqApplied = 0;
let lastMsgSeq = 0;
let lastActionSeq = 0;
let toastTimer = null;
let saveTimer = null;
let saving = false;

// ------------------------------------------------------------------ utils

function fmtTime(ms) {
  const total = Math.max(0, Math.floor((ms || 0) / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}` : `${m}:${String(s).padStart(2, '0')}`;
}

function esc(value) {
  return String(value ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

function shortPath(path) {
  if (!path) return '';
  const parts = String(path).split(/[\\/]/);
  const file = parts.pop();
  const dir = parts.pop() || '';
  return `${dir}${dir ? '/' : ''}${file}`;
}

async function api(path, options = {}) {
  const res = await fetch(path, { headers: { 'Content-Type': 'application/json' }, ...options });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Request failed (${res.status})`);
  return data;
}

function actionInfo(id) {
  return configData?.catalogue?.find((a) => a.id === id) || null;
}
function actionLabel(id) {
  if (SPECIAL_LABELS[id]) return SPECIAL_LABELS[id];
  return actionInfo(id)?.label || id;
}
function actionIcon(id) {
  return actionInfo(id)?.icon || id.slice(0, 4).toUpperCase();
}

// --------------------------------------------------------------- layout

function layout() {
  document.body.className = `mode-${MODE}`;
  if (MODE === 'app') {
    const stage = $('stage');
    stage.appendChild(padLayer);
    stage.appendChild(taskbar);
  } else {
    document.body.appendChild(padLayer);
    document.body.appendChild(taskbar);
  }
  if (MODE === 'toolbar') {
    padLayer.style.display = 'none';
  } else if (MODE === 'overlay') {
    taskbar.style.display = 'none';
  }
}

// -------------------------------------------------------------- zone svg

function buildZones() {
  const svg = $('zone-svg');
  const ns = 'http://www.w3.org/2000/svg';
  // Paint order: middle first, then the strips, so the strips sit on top.
  const order = ['middle', 'topStrip', 'bottom', 'brightness', 'volume', 'extremeLeft', 'extremeRight'];
  for (const zone of order) {
    const [x, y, w, h] = ZONES[zone];
    const rect = document.createElementNS(ns, 'rect');
    rect.setAttribute('x', x);
    rect.setAttribute('y', y);
    rect.setAttribute('width', w);
    rect.setAttribute('height', h);
    rect.setAttribute('class', 'zone-rect');
    rect.setAttribute('data-zone', zone);
    rect.setAttribute('data-kind', ZONE_KIND[zone]);
    svg.appendChild(rect);
  }
}

// ---------------------------------------------------------------- state

async function poll() {
  if (pollBusy || pointerDepth > 0) return;
  pollBusy = true;
  try {
    const fresh = await api('/api/state');
    if (pointerDepth === 0) applyState(fresh);
  } catch {
    /* server went away: keep the last state */
  } finally {
    pollBusy = false;
  }
}

function updateClock() {
  const el = $('trayClock');
  if (!el) return;
  const now = new Date();
  el.textContent = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
}

function applyState(s) {
  if (!s) return;
  // Drop snapshots from older pointer requests so late replies never undo newer state.
  const ps = s.pointerSeq || 0;
  if (ps < lastPointerSeqApplied) return;
  lastPointerSeqApplied = ps;
  state = s;
  const alt = !!s.alt;
  pad.classList.toggle('alt', alt);
  pad.dataset.zone = s.zone || '';
  document.body.classList.toggle('alt-on', alt);

  // Zone highlight
  document.querySelectorAll('.zone-rect').forEach((r) => {
    const on = r.dataset.zone === s.zone;
    r.classList.toggle('active', on);
    if (on) r.setAttribute('data-drift', s.preview?.kind === 'shape' ? 'shape' : '');
  });

  // Middle hint
  middleSub.textContent = alt
    ? 'Draw a saved shape · tap = play / pause · hold, then drag sideways = seek'
    : 'Volume, brightness, timeline and your shapes on one pad';

  // Track values (preview overrides live values while dragging)
  const t = s.track || {};
  const pv = s.preview;
  const volShown = pv && pv.kind === 'volume' ? pv.value : t.volume;
  const briShown = pv && pv.kind === 'brightness' ? pv.value : t.brightness;
  const posShown = pv && pv.kind === 'seek' ? pv.value : t.positionMs;
  const dur = t.durationMs || 1;

  $('hudTitle').textContent = t.title || (s.simulated ? 'Simulated system' : 'No media session');
  $('hudArtist').textContent = t.artist || (s.simulated ? 'simulator' : 'Use the media keys to start playback');
  $('hudPos').textContent = fmtTime(posShown);
  $('hudDur').textContent = fmtTime(t.durationMs);
  $('hudProgress').style.width = `${Math.min(100, Math.max(0, (posShown / dur) * 100))}%`;
  $('barVol').style.width = `${Math.min(100, Math.max(0, volShown || 0))}%`;
  $('barBri').style.width = `${Math.min(100, Math.max(0, briShown || 0))}%`;
  $('valVol').textContent = t.muted && !(pv && pv.kind === 'volume') ? 'MUTE' : `${Math.round(volShown || 0)}%`;
  $('valBri').textContent = `${Math.round(briShown || 0)}%`;
  $('meterVolume').classList.toggle('preview', pv?.kind === 'volume');
  $('meterBrightness').classList.toggle('preview', pv?.kind === 'brightness');

  // Preview badge
  if (pv && pv.text && alt) {
    previewBadge.hidden = false;
    previewBadge.dataset.kind = pv.kind;
    previewBadge.textContent = pv.text;
  } else {
    previewBadge.hidden = true;
  }

  // Drawn stroke
  const pts = (s.stroke || []).map((p) => `${p.x.toFixed(4)},${p.y.toFixed(4)}`).join(' ');
  strokeLine.setAttribute('points', pts);

  // Toast on new message
  if (s.message && s.message.seq && s.message.seq !== lastMsgSeq) {
    lastMsgSeq = s.message.seq;
    showToast(s.message.text);
  }
  if (s.lastAction && s.lastAction.seq !== lastActionSeq) lastActionSeq = s.lastAction.seq;

  // Taskbar
  $('trayVol').textContent = t.muted ? 'VOL MUTE' : `VOL ${Math.round(t.volume || 0)}%`;
  $('trayVol').classList.toggle('warn', !!t.muted);
  $('trayBri').textContent = `BRI ${Math.round(t.brightness || 0)}%`;
  $('trayPlay').textContent = t.playing ? 'PLAY' : 'PAUSE';
  $('trayPlay').classList.toggle('paused', !t.playing);
  const tbAlt = $('tbAlt');
  tbAlt.classList.toggle('on', alt);
  tbAlt.textContent = alt ? 'ALT LAYER ON' : 'ALT layer';
  $('altChip').classList.toggle('on', alt);

  // Badge
  const badge = $('adapterBadge');
  badge.textContent = s.simulated ? 'simulator' : 'windows';
  badge.title = s.configPath || '';
}

function showToast(text) {
  if (!text) return;
  toast.hidden = false;
  toast.textContent = text;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { toast.hidden = true; }, 2600);
}

// ------------------------------------------------------------- alt layer

async function setAlt(down) {
  try {
    const fresh = await api('/api/alt', { method: 'POST', body: JSON.stringify({ down: !!down }) });
    applyState(fresh);
  } catch {
    /* ignore */
  }
}

function toggleAlt() {
  setAlt(!(state && state.alt));
}

function bindKeys() {
  const isAlt = (e) => e.key === 'Alt' || e.code === 'AltLeft' || e.code === 'AltRight';
  window.addEventListener('keydown', (e) => {
    if (isAlt(e)) {
      if (e.getModifierState && e.getModifierState('AltGraph')) return;
      e.preventDefault();
      if (!e.repeat) setAlt(true);
    } else if (e.key === 'Escape' && state?.alt) {
      setAlt(false);
    }
  }, true);
  window.addEventListener('keyup', (e) => {
    if (isAlt(e)) {
      e.preventDefault();
      setAlt(false);
    }
  }, true);
  window.addEventListener('blur', () => { if (state?.alt) setAlt(false); });
}

// -------------------------------------------------------------- pointers

function padPoint(e) {
  const r = pad.getBoundingClientRect();
  return { x: e.clientX - r.left, y: e.clientY - r.top, width: r.width, height: r.height, t: Math.round(e.timeStamp || performance.now()) };
}

// Pointer requests go through one ordered queue: down, coalesced moves, up.
// The sequence number protects the engine and the view from late replies.
function enqueuePointer(phase, p) {
  const seq = ++pointerSeq;
  pointerBusy++;
  pointerChain = pointerChain.then(async () => {
    pointerDepth++;
    try {
      const fresh = await api('/api/pointer', { method: 'POST', body: JSON.stringify({ phase, ...p, seq, client: CLIENT_ID }) });
      applyState(fresh);
    } catch {
      /* ignore transient errors */
    } finally {
      pointerDepth--;
      pointerBusy--;
    }
  });
  return pointerChain;
}

async function drainMoves() {
  if (drainRunning) return;
  drainRunning = true;
  try {
    while (pendingMove) {
      const p = pendingMove;
      pendingMove = null;
      await enqueuePointer('move', p);
    }
  } finally {
    drainRunning = false;
  }
}

function bindPad() {
  pad.addEventListener('pointerdown', (e) => {
    if (!state?.alt) return;
    if (e.target.closest('button')) return;
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    activePointer = e.pointerId;
    lastPadPoint = padPoint(e);
    lastPadEventAt = performance.now();
    pendingMove = null;
    try { pad.setPointerCapture(e.pointerId); } catch { /* ignore */ }
    enqueuePointer('down', lastPadPoint);
    // While the pointer rests still in the middle zone, send a small heartbeat
    // so the engine can detect the hold-then-drag seek gesture. No heartbeat is
    // sent while the pointer is moving, so a fast stroke is never read as a hold.
    clearInterval(holdHeartbeat);
    holdHeartbeat = setInterval(() => {
      if (activePointer === null || !lastPadPoint) return;
      if (performance.now() - lastPadEventAt < 110) return;
      pendingMove = { ...lastPadPoint, t: Math.round(performance.now()) };
      drainMoves();
    }, 80);
  });

  pad.addEventListener('pointermove', (e) => {
    if (activePointer !== e.pointerId) return;
    e.preventDefault();
    lastPadPoint = padPoint(e);
    lastPadEventAt = performance.now();
    pendingMove = lastPadPoint;
    drainMoves();
  });

  const finish = async (e, phase) => {
    if (activePointer !== e.pointerId) return;
    activePointer = null;
    clearInterval(holdHeartbeat);
    try { pad.releasePointerCapture(e.pointerId); } catch { /* ignore */ }
    lastPadPoint = padPoint(e);
    // Wait for queued moves so "up" sees the final stroke.
    const started = Date.now();
    while ((pointerBusy > 0 || pendingMove || drainRunning) && Date.now() - started < 4000) {
      await new Promise((resolve) => setTimeout(resolve, 8));
    }
    await enqueuePointer(phase, lastPadPoint);
  };
  pad.addEventListener('pointerup', (e) => finish(e, 'up'));
  pad.addEventListener('pointercancel', (e) => finish(e, 'cancel'));
  pad.addEventListener('contextmenu', (e) => e.preventDefault());
}

// ------------------------------------------------------------- option bar

function renderOptbar() {
  const items = configData?.config?.optionBar || [];
  optbar.innerHTML = '';
  if (!items.length) {
    const empty = document.createElement('span');
    empty.className = 'opt-empty';
    empty.textContent = 'Option bar is empty. Add items in the Option bar tab.';
    optbar.appendChild(empty);
    return;
  }
  for (const item of items) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'opt-btn';
    btn.title = `${item.label} — ${actionLabel(item.action)}${item.param ? ` (${item.param})` : ''}`;
    btn.dataset.action = item.action;
    btn.innerHTML = `<span class="ic">${esc(item.icon || actionIcon(item.action))}</span><span class="lb">${esc(item.label)}</span>`;
    btn.addEventListener('click', async (e) => {
      e.stopPropagation();
      btn.blur();
      if (!state?.alt) {
        showToast('Hold Alt first, then pick an option.');
        return;
      }
      try {
        const fresh = await api('/api/action', { method: 'POST', body: JSON.stringify({ action: item.action, param: item.param || '' }) });
        applyState(fresh);
      } catch (err) {
        showToast(err.message);
      }
    });
    optbar.appendChild(btn);
  }
}

// ----------------------------------------------------------------- config

async function loadConfig() {
  configData = await api('/api/config');
  renderOptbar();
  renderTabs();
  renderPanel();
  setSaveState(`Loaded ${shortPath(configData.configPath)}`);
}

function setSaveState(text, isError = false) {
  const el = $('saveState');
  if (!el) return;
  el.textContent = text || '';
  el.style.color = isError ? 'var(--bad)' : '';
}

function queueSave() {
  setSaveState('Saving…');
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveConfig, 180);
}

async function saveConfig() {
  if (!configData) return;
  if (saving) { queueSave(); return; }
  saving = true;
  try {
    const resp = await api('/api/config', { method: 'PUT', body: JSON.stringify(configData.config) });
    // Keep the local config object: edits made while this save was in flight
    // must not be replaced by the older snapshot the server validated.
    configData.configRev = resp.configRev;
    configData.configPath = resp.configPath;
    renderOptbar();
    if (state) applyState(state);
    setSaveState(`Saved to ${shortPath(resp.configPath)}`);
  } catch (err) {
    setSaveState(`Not saved: ${err.message}`, true);
  } finally {
    saving = false;
  }
}

// ------------------------------------------------------------------ tabs

const TABS = [
  { id: 'zones', label: 'Zones' },
  { id: 'optionbar', label: 'Option bar' },
  { id: 'shapes', label: 'Shapes' },
  { id: 'general', label: 'General' },
];

function renderTabs() {
  const tabs = $('tabs');
  tabs.innerHTML = '';
  for (const tab of TABS) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = `tab${activeTab === tab.id ? ' active' : ''}`;
    b.textContent = tab.label;
    b.setAttribute('role', 'tab');
    b.dataset.tab = tab.id;
    b.addEventListener('click', () => {
      activeTab = tab.id;
      renderTabs();
      renderPanel();
    });
    tabs.appendChild(b);
  }
}

function renderPanel() {
  const body = $('panelBody');
  if (!configData) { body.innerHTML = '<p class="hint">Loading config…</p>'; return; }
  if (activeTab === 'zones') renderZonesTab(body);
  else if (activeTab === 'optionbar') renderOptionBarTab(body);
  else if (activeTab === 'shapes') renderShapesTab(body);
  else renderGeneralTab(body);
}

function actionSelect(selected, options = {}) {
  const list = configData.catalogue.map((a) => `<option value="${a.id}"${a.id === selected ? ' selected' : ''}>${esc(a.label)}</option>`);
  for (const extra of options.specials || []) {
    list.push(`<option value="${extra}"${extra === selected ? ' selected' : ''}>${esc(SPECIAL_LABELS[extra] || extra)}</option>`);
  }
  if (selected && !configData.catalogue.some((a) => a.id === selected) && !(options.specials || []).includes(selected)) {
    list.push(`<option value="${esc(selected)}" selected>${esc(SPECIAL_LABELS[selected] || selected)}</option>`);
  }
  return `<select data-role="${options.role || 'action'}">${list.join('')}</select>`;
}

function paramInput(action, value, placeholder = '') {
  const info = actionInfo(action);
  if (!info?.needsParam) return '';
  return `<input type="text" data-role="param" value="${esc(value || '')}" placeholder="${esc(info.paramPlaceholder || placeholder)}" aria-label="${esc(info.paramLabel || 'Parameter')}">`;
}

// ---- Zones tab

function renderZonesTab(body) {
  const cfg = configData.config;
  const zoneNames = Object.keys(cfg.zones);
  let html = `<div class="sec"><h3 class="sec-title">Zone actions</h3>
    <p class="sec-note">Choose what each event in each pad zone does. Changes save to the config file at once.</p>`;
  for (const zone of configData.zones) {
    const events = cfg.zones[zone];
    if (!events) continue;
    const [title, desc] = ZONE_INFO[zone] || [zone, ''];
    html += `<div class="zone-card" data-zone="${zone}">
      <div class="zone-head"><b>${esc(title)}</b><span>${esc(desc)}</span></div>`;
    for (const [event, value] of Object.entries(events)) {
      const specials = [];
      if (event === 'drag' || event === 'dragHorizontal') specials.push('scrub');
      if (event === 'shape') specials.push('shape');
      if (zone === 'topStrip' && event === 'tap') specials.push('optionBar');
      html += `<div class="row">
        <label>${esc(EVENT_LABELS[event] || event)}</label>
        ${actionSelect(value, { specials })}
      </div>`;
      void specials;
    }
    html += '</div>';
  }
  html += '</div>';
  body.innerHTML = html;
  body.querySelectorAll('.zone-card').forEach((card) => {
    const zone = card.dataset.zone;
    card.querySelectorAll('.row').forEach((row) => {
      const event = row.querySelector('select').dataset.event;
      void event;
    });
  });
  // Bind selects to their event keys in order.
  for (const zone of configData.zones) {
    const events = cfg.zones[zone];
    if (!events) continue;
    const card = body.querySelector(`.zone-card[data-zone="${zone}"]`);
    if (!card) continue;
    const selects = card.querySelectorAll('select');
    Object.keys(events).forEach((event, idx) => {
      const sel = selects[idx];
      if (!sel) return;
      sel.addEventListener('change', () => {
        cfg.zones[zone][event] = sel.value;
        queueSave();
      });
    });
  }
}

// ---- Option bar tab

function renderOptionBarTab(body) {
  const cfg = configData.config;
  let html = `<div class="sec"><h3 class="sec-title">Top strip options</h3>
    <p class="sec-note">These buttons sit in the top strip of the pad while Alt is held. Use the arrows to change the order.</p>`;
  if (!cfg.optionBar.length) html += '<p class="hint">No options yet. Add one below.</p>';
  cfg.optionBar.forEach((item, i) => {
    html += `<div class="item" data-idx="${i}">
      <div class="item-top">
        <input type="text" class="grow" data-role="label" value="${esc(item.label)}" placeholder="Label" aria-label="Label">
        <input type="text" style="width:74px" data-role="icon" value="${esc(item.icon)}" placeholder="Icon" aria-label="Icon code">
        <button class="icon-btn" data-role="up" title="Move up"${i === 0 ? ' disabled' : ''}>↑</button>
        <button class="icon-btn" data-role="down" title="Move down"${i === cfg.optionBar.length - 1 ? ' disabled' : ''}>↓</button>
        <button class="icon-btn danger" data-role="remove" title="Remove">✕</button>
      </div>
      <div class="row">
        <label>Action</label>
        ${actionSelect(item.action)}
      </div>
      <div class="row row-wide" data-param-row${actionInfo(item.action)?.needsParam ? '' : ' hidden'}>
        <label data-param-label>${esc(actionInfo(item.action)?.paramLabel || 'Parameter')}</label>
        <input type="text" data-role="param" value="${esc(item.param || '')}" placeholder="${esc(actionInfo(item.action)?.paramPlaceholder || '')}">
      </div>
    </div>`;
  });
  html += `<div class="btn-row">
      <button class="btn" data-role="add" type="button">+ Add option</button>
    </div></div>`;
  body.innerHTML = html;

  body.querySelectorAll('.item').forEach((el) => {
    const i = Number(el.dataset.idx);
    const item = cfg.optionBar[i];
    const actionSel = el.querySelector('select');
    const paramRow = el.querySelector('[data-param-row]');
    const paramLabel = el.querySelector('[data-param-label]');
    const paramEl = el.querySelector('[data-role="param"]');

    actionSel.addEventListener('change', () => {
      item.action = actionSel.value;
      const info = actionInfo(item.action);
      paramRow.hidden = !info?.needsParam;
      paramLabel.textContent = info?.paramLabel || 'Parameter';
      if (paramEl) paramEl.placeholder = info?.paramPlaceholder || '';
      queueSave();
    });
    el.querySelector('[data-role="label"]').addEventListener('change', (e) => { item.label = e.target.value; queueSave(); });
    el.querySelector('[data-role="icon"]').addEventListener('change', (e) => { item.icon = e.target.value; queueSave(); });
    paramEl?.addEventListener('change', (e) => { item.param = e.target.value; queueSave(); });
    el.querySelector('[data-role="up"]').addEventListener('click', () => {
      if (i > 0) { [cfg.optionBar[i - 1], cfg.optionBar[i]] = [cfg.optionBar[i], cfg.optionBar[i - 1]]; queueSave(); renderPanel(); }
    });
    el.querySelector('[data-role="down"]').addEventListener('click', () => {
      if (i < cfg.optionBar.length - 1) { [cfg.optionBar[i + 1], cfg.optionBar[i]] = [cfg.optionBar[i], cfg.optionBar[i + 1]]; queueSave(); renderPanel(); }
    });
    el.querySelector('[data-role="remove"]').addEventListener('click', () => {
      cfg.optionBar.splice(i, 1);
      queueSave();
      renderPanel();
    });
  });

  body.querySelector('[data-role="add"]').addEventListener('click', () => {
    const info = configData.catalogue[0];
    cfg.optionBar.push({
      id: `opt-${Date.now().toString(36)}`,
      label: 'Play / Pause',
      icon: 'PLAY',
      action: 'mediaPlayPause',
      param: '',
    });
    void info;
    queueSave();
    renderPanel();
  });
}

// ---- Shapes tab

function shapePointsForPreview(shape) {
  if (shape.template && TEMPLATE_POINTS[shape.template]) return TEMPLATE_POINTS[shape.template];
  const pts = shape.points || [];
  if (pts.length < 2) return [];
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  for (const p of pts) { minX = Math.min(minX, p.x); maxX = Math.max(maxX, p.x); minY = Math.min(minY, p.y); maxY = Math.max(maxY, p.y); }
  const cx = (minX + maxX) / 2, cy = (minY + maxY) / 2;
  const scale = Math.max(maxX - minX, maxY - minY, 1e-6);
  return pts.map((p) => ({ x: (p.x - cx) / scale, y: (p.y - cy) / scale }));
}

function previewSvg(shape) {
  const pts = shapePointsForPreview(shape).map((p) => `${(50 + p.x * 84).toFixed(1)},${(35 + p.y * 50).toFixed(1)}`).join(' ');
  return `<svg class="shape-preview" viewBox="0 0 100 70" aria-hidden="true"><polyline points="${pts}"></polyline></svg>`;
}

function renderShapesTab(body) {
  const cfg = configData.config;
  const templates = configData.templates || [];
  let html = `<div class="sec"><h3 class="sec-title">Draw a shape, bind an action</h3>
    <p class="sec-note">While Alt is held, draw the shape in the middle of the pad. A quick stroke that matches a bound shape runs its action.</p>
    <div class="recorder-wrap">
      <svg class="recorder" id="recorder" viewBox="0 0 300 180" preserveAspectRatio="none" aria-label="Draw a shape to record">
        <polyline id="recLine" points=""></polyline>
      </svg>
      <div class="btn-row" style="margin-bottom:8px">
        <input type="text" id="recName" placeholder="Shape name (for example: star)" style="flex:1; min-width:130px">
        <button class="btn" id="recClear" type="button">Clear</button>
      </div>
      <div class="row">
        <label>Action</label>
        <span id="recActionHost">${actionSelect('mediaPlayPause')}</span>
      </div>
      <div class="row row-wide" id="recParamRow" hidden>
        <label id="recParamLabel">Parameter</label>
        <input type="text" id="recParam" placeholder="">
      </div>
      <div class="rec-result" id="recResult">Draw a shape above, then save it with an action.</div>
      <div class="btn-row" style="margin-top:8px">
        <button class="btn primary" id="recSave" type="button" disabled>Save as new shape</button>
        <span class="hint">Or add a built-in shape:</span>
      </div>
      <div class="tpl-chips">${templates.map((t) => `<button class="chip" type="button" data-tpl="${t}">+ ${t}</button>`).join('')}</div>
    </div>
    <h3 class="sec-title">Saved shapes (${cfg.shapes.length})</h3>`;

  if (!cfg.shapes.length) html += '<p class="hint">No shapes yet. Record one above.</p>';

  cfg.shapes.forEach((shape, i) => {
    const info = actionInfo(shape.action);
    html += `<div class="item" data-idx="${i}">
      <div class="shape-row">
        ${previewSvg(shape)}
        <div>
          <div class="item-top">
            <input type="text" class="grow" data-role="name" value="${esc(shape.name)}" aria-label="Shape name">
            <button class="icon-btn danger" data-role="remove" title="Delete shape">✕</button>
          </div>
          <div class="row" style="margin-top:0">
            <label>Action</label>
            ${actionSelect(shape.action)}
          </div>
          <label class="check" style="margin-top:7px">
            <input type="checkbox" data-role="enabled"${shape.enabled ? ' checked' : ''}> Enabled
          </label>
        </div>
      </div>
      <div class="row row-wide" data-param-row${info?.needsParam ? '' : ' hidden'}>
        <label data-param-label>${esc(info?.paramLabel || 'Parameter')}</label>
        <input type="text" data-role="param" value="${esc(shape.param || '')}" placeholder="${esc(info?.paramPlaceholder || '')}">
      </div>
    </div>`;
  });
  html += '</div>';
  body.innerHTML = html;

  // Saved shape rows
  body.querySelectorAll('.item').forEach((el) => {
    const i = Number(el.dataset.idx);
    const shape = cfg.shapes[i];
    const actionSel = el.querySelector('select');
    const paramRow = el.querySelector('[data-param-row]');
    const paramLabel = el.querySelector('[data-param-label]');
    const paramEl = el.querySelector('[data-role="param"]');
    el.querySelector('[data-role="name"]').addEventListener('change', (e) => { shape.name = e.target.value; queueSave(); });
    el.querySelector('[data-role="enabled"]').addEventListener('change', (e) => { shape.enabled = e.target.checked; queueSave(); });
    actionSel.addEventListener('change', () => {
      shape.action = actionSel.value;
      const info = actionInfo(shape.action);
      paramRow.hidden = !info?.needsParam;
      paramLabel.textContent = info?.paramLabel || 'Parameter';
      if (paramEl) paramEl.placeholder = info?.paramPlaceholder || '';
      queueSave();
    });
    paramEl?.addEventListener('change', (e) => { shape.param = e.target.value; queueSave(); });
    el.querySelector('[data-role="remove"]').addEventListener('click', () => {
      cfg.shapes.splice(i, 1);
      queueSave();
      renderPanel();
    });
  });

  // Built-in template chips
  body.querySelectorAll('.chip[data-tpl]').forEach((chip) => {
    chip.addEventListener('click', () => {
      const tpl = chip.dataset.tpl;
      const name = tpl.charAt(0).toUpperCase() + tpl.slice(1);
      cfg.shapes.push({
        id: `shape-${tpl}-${Date.now().toString(36)}`,
        name,
        template: tpl,
        points: null,
        action: 'mediaPlayPause',
        param: '',
        enabled: true,
      });
      queueSave();
      renderPanel();
    });
  });

  // Recorder
  const recorder = $('recorder');
  const recLine = $('recLine');
  const recResult = $('recResult');
  const recSave = $('recSave');
  const recName = $('recName');
  const recActionSel = $('recActionHost').querySelector('select');
  const recParamRow = $('recParamRow');
  const recParam = $('recParam');
  const recParamLabel = $('recParamLabel');
  let stroke = [];
  let drawing = false;
  let recPointer = null;

  const syncRecParam = () => {
    const info = actionInfo(recActionSel.value);
    recParamRow.hidden = !info?.needsParam;
    recParamLabel.textContent = info?.paramLabel || 'Parameter';
    recParam.placeholder = info?.paramPlaceholder || '';
  };
  recActionSel.addEventListener('change', syncRecParam);
  syncRecParam();

  const setStroke = (pts) => {
    stroke = pts;
    recLine.setAttribute('points', pts.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' '));
    recSave.disabled = pts.length < 4;
  };
  const recPoint = (e) => {
    const r = recorder.getBoundingClientRect();
    return {
      x: ((e.clientX - r.left) / r.width) * 300,
      y: ((e.clientY - r.top) / r.height) * 180,
    };
  };
  recorder.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    drawing = true;
    recPointer = e.pointerId;
    try { recorder.setPointerCapture(e.pointerId); } catch { /* ignore */ }
    setStroke([recPoint(e)]);
    recResult.textContent = 'Drawing…';
    recResult.className = 'rec-result';
  });
  recorder.addEventListener('pointermove', (e) => {
    if (!drawing || e.pointerId !== recPointer) return;
    const p = recPoint(e);
    const last = stroke[stroke.length - 1];
    if (!last || Math.hypot(p.x - last.x, p.y - last.y) >= 1.5) {
      setStroke([...stroke, p]);
    }
  });
  const recEnd = async (e, cancelled) => {
    if (!drawing || e.pointerId !== recPointer) return;
    drawing = false;
    try { recorder.releasePointerCapture(e.pointerId); } catch { /* ignore */ }
    if (cancelled || stroke.length < 4) {
      if (cancelled) { setStroke([]); recResult.textContent = 'Draw a shape above, then save it with an action.'; }
      return;
    }
    try {
      const res = await api('/api/shapes/recognise', { method: 'POST', body: JSON.stringify({ points: stroke }) });
      if (res.match) {
        recResult.textContent = `Closest saved shape: ${res.match.name} (distance ${res.match.distance.toFixed(3)}). Give it a name and action, or save it as a new custom shape.`;
        recResult.className = 'rec-result ok';
        if (!recName.value.trim()) recName.value = `${res.match.name} custom`;
        recActionSel.value = res.match.action;
        syncRecParam();
      } else {
        recResult.textContent = 'New custom shape. It matches no saved shape yet.';
        recResult.className = 'rec-result err';
        if (!recName.value.trim()) recName.value = 'Custom shape';
      }
    } catch (err) {
      recResult.textContent = `Could not test the stroke: ${err.message}`;
    }
  };
  recorder.addEventListener('pointerup', (e) => recEnd(e, false));
  recorder.addEventListener('pointercancel', (e) => recEnd(e, true));
  $('recClear').addEventListener('click', () => {
    setStroke([]);
    recName.value = '';
    recResult.textContent = 'Draw a shape above, then save it with an action.';
    recResult.className = 'rec-result';
  });
  recSave.addEventListener('click', () => {
    if (stroke.length < 4) return;
    // Keep the saved stroke compact.
    const maxPoints = 200;
    let pts = stroke;
    if (pts.length > maxPoints) {
      const stride = pts.length / maxPoints;
      pts = Array.from({ length: maxPoints }, (_, i) => pts[Math.floor(i * stride)]);
    }
    pts = pts.map((p) => ({ x: Math.round(p.x * 100) / 100, y: Math.round(p.y * 100) / 100 }));
    cfg.shapes.push({
      id: `shape-custom-${Date.now().toString(36)}`,
      name: recName.value.trim() || 'Custom shape',
      template: null,
      points: pts,
      action: recActionSel.value,
      param: recParam.value || '',
      enabled: true,
    });
    queueSave();
    renderPanel();
    showToast(`Shape "${recName.value.trim() || 'Custom shape'}" saved.`);
  });
  setStroke([]);
}

// ---- General tab

function renderGeneralTab(body) {
  const cfg = configData.config;
  const s = cfg.sensitivity;
  body.innerHTML = `<div class="sec">
      <h3 class="sec-title">Sensitivity</h3>
      <p class="sec-note">How far a drag must go. Volume and brightness are percent change for a full-height drag in the lane.</p>
      <div class="row"><label for="sensVol">Volume per full height</label><input type="number" id="sensVol" min="10" max="400" step="5" value="${s.volumePerHeight}"></div>
      <div class="row"><label for="sensBri">Brightness per full height</label><input type="number" id="sensBri" min="10" max="400" step="5" value="${s.brightnessPerHeight}"></div>
      <div class="row"><label for="sensSeek">Timeline ms per full width</label><input type="number" id="sensSeek" min="5000" max="600000" step="5000" value="${s.seekPerWidthMs}"></div>
      <div class="row"><label for="sensTap">Tap max movement (px)</label><input type="number" id="sensTap" min="4" max="48" step="1" value="${s.tapMaxPx}"></div>
    </div>
    <div class="sec">
      <h3 class="sec-title">Config file</h3>
      <p class="sec-note">All mappings (zones, option bar, shapes) live in one JSON file.</p>
      <div class="mono">${esc(configData.configPath || '')}</div>
      <div class="mono">revision ${esc(configData.configRev)}</div>
      <div class="btn-row" style="margin-top:10px">
        <button class="btn" id="cfgExport" type="button">Export JSON</button>
        <label class="btn" for="cfgImport" style="display:inline-flex; align-items:center; cursor:pointer">Import JSON</label>
        <input type="file" id="cfgImport" accept="application/json,.json" hidden>
        <button class="btn" id="cfgReset" type="button">Reset to defaults</button>
      </div>
      <p class="hint" style="margin-top:8px">Import validates the file and writes it to the config file. Reset restores the defaults from the project config.</p>
    </div>`;

  const bindNumber = (id, key, min, max, integer = false) => {
    $(id).addEventListener('change', (e) => {
      let v = Number(e.target.value);
      if (!Number.isFinite(v)) v = s[key];
      v = Math.min(max, Math.max(min, v));
      if (integer) v = Math.round(v);
      e.target.value = v;
      s[key] = v;
      queueSave();
    });
  };
  bindNumber('sensVol', 'volumePerHeight', 10, 400);
  bindNumber('sensBri', 'brightnessPerHeight', 10, 400);
  bindNumber('sensSeek', 'seekPerWidthMs', 5000, 600000);
  bindNumber('sensTap', 'tapMaxPx', 4, 48);

  $('cfgExport').addEventListener('click', () => {
    const blob = new Blob([JSON.stringify(cfg, null, 2)], { type: 'application/json' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = 'trackpad.config.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    setSaveState('Exported JSON');
  });

  $('cfgImport').addEventListener('change', async (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      const parsed = JSON.parse(text);
      // Import uses the same validated save path as the settings screen.
      const resp = await api('/api/config', { method: 'PUT', body: JSON.stringify(parsed) });
      configData.config = resp.config;
      configData.configRev = resp.configRev;
      renderOptbar();
      renderTabs();
      renderPanel();
      if (state) applyState(state);
      setSaveState(`Saved to ${shortPath(resp.configPath)}`);
    } catch (err) {
      setSaveState(`Import failed: ${err.message}`, true);
    } finally {
      e.target.value = '';
    }
  });

  $('cfgReset').addEventListener('click', async () => {
    try {
      const resp = await api('/api/reset', { method: 'POST', body: '{}' });
      configData.config = resp.config;
      configData.configRev = resp.configRev;
      renderOptbar();
      renderTabs();
      renderPanel();
      if (state) applyState(state);
      setSaveState('Reset to defaults');
    } catch (err) {
      setSaveState(`Reset failed: ${err.message}`, true);
    }
  });
}

// ---------------------------------------------------------------- taskbar

function bindTaskbar() {
  $('tbAlt').addEventListener('click', (e) => { e.currentTarget.blur(); toggleAlt(); });
  $('altChip').addEventListener('click', (e) => { e.stopPropagation(); toggleAlt(); });
  $('startBtn').addEventListener('click', () => {});
  $('gearBtn').addEventListener('click', () => {
    if (MODE === 'toolbar') {
      try { window.__TAURI__?.core?.invoke('open_settings'); } catch { /* not in the desktop shell */ }
      return;
    }
    activeTab = 'general';
    renderTabs();
    renderPanel();
    $('panel').scrollIntoView({ behavior: 'smooth', block: 'start' });
  });
}

// ------------------------------------------------------------------ boot

async function boot() {
  layout();
  buildZones();
  bindKeys();
  bindPad();
  bindTaskbar();
  updateClock();
  window.addEventListener('resize', () => { if (state) applyState(state); });
  try {
    state = await api('/api/state');
    applyState(state);
    await loadConfig();
  } catch (err) {
    setSaveState(`Start failed: ${err.message}`, true);
  }
  setInterval(poll, 160);
  setInterval(updateClock, 1000);
  // Small debug hook used by tests and preview checks.
  window.__trackpad = {
    getState: () => state,
    getConfig: () => configData,
    setTab: (tab) => { activeTab = tab; renderTabs(); renderPanel(); },
    setAlt,
    poll,
  };
}

boot();

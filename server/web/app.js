import {capture, render, secureLink} from './video.js';

const ui = Object.fromEntries([...document.querySelectorAll('[id]')].map(element => [element.id, element]));
const system = matchMedia('(prefers-color-scheme: dark)');
try { ui.theme.value = localStorage.getItem('theme') || 'auto'; }
catch { ui.theme.value = 'auto'; }
function theme() {
  document.documentElement.dataset.theme = ui.theme.value === 'auto' ? (system.matches ? 'dark' : 'light') : ui.theme.value;
}
system.onchange = theme;
ui.theme.onchange = () => {
  theme();
  try { localStorage.setItem('theme', ui.theme.value); }
  catch { ui.notice.textContent = '浏览器无法保存主题。'; }
};
theme();
ui.node.textContent = location.host;
const base64 = sodium.base64_variants.ORIGINAL;
let host = false, current;
const roomId = /^\/room\/(\d{9})\/?$/.exec(location.pathname)?.[1] || '';
if (roomId) {
  ui.code.value = roomId;
  ui.hint.textContent = '已识别房间链接，正在准备请求观看。';
}

function roomUrl(id) {
  return new URL(`/room/${id}`, location.origin).href;
}

function mode(sharing) {
  host = sharing;
  ui.watch.setAttribute('aria-pressed', String(!host));
  ui.share.setAttribute('aria-pressed', String(host));
  ui.label.htmlFor = host ? 'token' : 'code';
  ui.label.textContent = host ? '分享令牌' : '分享 ID';
  ui.code.hidden = ui.code.disabled = host;
  ui.token.hidden = ui.token.disabled = !host;
  ui.token.value = '';
  if (!host && roomId) ui.code.value = roomId;
  ui.hint.textContent = host ? '验证后可选择屏幕、窗口或标签页。默认逐人批准。' : roomId ? '已识别房间链接，正在准备请求观看。' : '无需登录。输入对方的 9 位分享 ID，等待对方同意。';
  ui.submit.textContent = host ? '验证分享权限' : '请求观看';
  ui.notice.textContent = '';
  (host ? ui.token : ui.code).focus();
}
ui.watch.onclick = () => mode(false);
ui.share.onclick = () => mode(true);
ui.code.oninput = () => ui.code.setCustomValidity('');
ui.full.hidden = !(document.fullscreenEnabled || ui.viewer.requestFullscreen || matchMedia('(pointer: coarse)').matches);
ui.full.onclick = async () => {
  if (document.fullscreenElement) {
    await document.exitFullscreen();
    screen.orientation?.unlock?.();
    return;
  }
  try {
    if (ui.viewer.requestFullscreen) {
      try { await ui.viewer.requestFullscreen({navigationUI: 'hide'}); }
      catch { await ui.viewer.requestFullscreen(); }
    }
    try { await screen.orientation?.lock?.('landscape'); } catch { ui.notice.textContent = '浏览器未提供自动横屏，请旋转手机后继续观看。'; }
  } catch { ui.notice.textContent = '当前浏览器无法进入全屏，请使用浏览器菜单进入全屏。'; }
};
document.onfullscreenchange = () => {
  ui.full.textContent = document.fullscreenElement ? '退出全屏' : '横屏全屏';
  if (!document.fullscreenElement) screen.orientation?.unlock?.();
};
async function copyText(value, button, fallback) {
  try {
    await navigator.clipboard.writeText(value);
    button.textContent = '已复制';
  } catch { ui.notice.textContent = fallback; }
}
ui.copy.onclick = () => copyText(ui.id.textContent.replaceAll(' ', ''), ui.copy, '请手动选中并复制分享 ID。');
ui.copyLink.onclick = () => copyText(ui.link.textContent, ui.copyLink, '请手动选中并复制房间链接。');

function state(title, detail, action = '') {
  ui.entry.hidden = ui.modes.hidden = true;
  ui.session.hidden = false;
  ui.state.textContent = title;
  ui.detail.textContent = detail;
  ui.notice.textContent = '';
  for (const id of ['picker', 'selection', 'invite', 'inviteLink', 'pause']) ui[id].hidden = action !== id;
  ui.begin.hidden = action !== 'selection';
  ui.stop.textContent = current.started ? '停止分享' : '取消';
  ui.stop.classList.toggle('danger', !!current.started);
}
function finish(reason = '') {
  const session = current;
  if (!session) return;
  current = null;
  clearInterval(session.timer);
  for (const peer of session.peers.values()) removePeer(session, peer);
  ui.controls.hidden = ui.audience.hidden = true;
  session.ws.close();
  session.link?.close();
  if (session.pair) sodium.memzero(session.pair.privateKey);
  session.videos.forEach(release);
  session.loading.forEach(release);
  ui.previews.replaceChildren();
  if (document.fullscreenElement) document.exitFullscreen();
  ui.home.hidden = ui.entry.hidden = ui.modes.hidden = false;
  ui.session.hidden = ui.viewer.hidden = true;
  ui.token.value = ui.source.textContent = ui.id.textContent = ui.link.textContent = '';
  ui.notice.textContent = reason;
}
for (const option of ui.quality.options) ui.shareQuality.add(new Option(option.text));
for (const option of ui.fps.options) ui.shareFps.add(new Option(option.text));
for (let n = 1; n <= 8; n++) ui.capacity.add(new Option(`${n} 人`, n));

function restoreSettings() {
  ui.shareQuality.selectedIndex = ui.shareQuality.length - 1;
  ui.shareFps.selectedIndex = ui.shareFps.length - 1;
  ui.capacity.value = '1';
  ui.automatic.checked = false;
  try {
    const saved = JSON.parse(localStorage.getItem('shareSettings'));
    if (!saved) return;
    const {quality, fps, capacity, automatic} = saved;
    const hasOption = (select, value) => [...select.options].some(option => option.value === value);
    if (!hasOption(ui.shareQuality, quality) || !hasOption(ui.shareFps, fps) ||
        !hasOption(ui.capacity, capacity) || typeof automatic !== 'boolean') {
      ui.notice.textContent = '分享设置格式有误，已恢复默认值。';
      return;
    }
    ui.shareQuality.value = quality;
    ui.shareFps.value = fps;
    ui.capacity.value = capacity;
    ui.automatic.checked = automatic;
  } catch { ui.notice.textContent = '无法读取分享设置，已恢复默认值。'; }
}

function settings() {
  const room = current;
  ui.policy.textContent = ui.automatic.checked ? '知道房间号的人可直接观看。下次分享会继续自动同意。' : '每个请求需在 30 秒内批准，等待期间占用名额。';
  const quality = ui.shareQuality.selectedIndex, rate = ui.shareFps.selectedIndex;
  if (quality !== room.quality || rate !== room.rate) {
    room.quality = quality;
    room.rate = rate;
    for (const peer of room.peers.values()) peer.link?.refresh();
  }
  updatePeople(room);
}
for (const control of [ui.shareQuality, ui.shareFps, ui.capacity, ui.automatic]) {
  control.onchange = () => {
    settings();
    try {
      localStorage.setItem('shareSettings', JSON.stringify({
        quality: ui.shareQuality.value, fps: ui.shareFps.value,
        capacity: ui.capacity.value, automatic: ui.automatic.checked
      }));
    } catch { ui.notice.textContent = '设置已应用，但浏览器无法保存。请检查网站存储权限。'; }
  };
}
function updatePeople(room) {
  const now = performance.now();
  let watching = 0;
  for (const peer of room.peers.values()) {
    if (peer.joined === undefined) continue;
    watching++;
    const seconds = Math.floor((now - peer.joined) / 1000);
    const duration = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60].map(n => String(n).padStart(2, '0')).join(':');
    const sample = peer.sample && now - peer.sample.time < 4000 ? peer.sample : null;
    const sent = peer.sent && now - peer.sent.time < 2000 ? peer.sent : null;
    const metrics = sample ?? sent;
    const size = metrics ? `${metrics.width}×${metrics.height}` : '测量中';
    const fps = metrics?.fps === undefined || metrics.fps === 65535 ? '测量中' : `${metrics.fps} FPS`;
    const rtt = sample && sample.rtt !== 65535 ? `${sample.rtt} ms` : '—';
    const video = room.paused ? '已暂停' : metrics ? `${sample ? '观看' : '发送'} ${size} · ${fps}` : '正在测量';
    peer.metrics.textContent = `${video} · 延迟 ${rtt} · 观看 ${duration}`;
  }
  const pending = room.peers.size - watching;
  ui.count.textContent = `正在观看 ${watching} / ${ui.capacity.value}` + (pending ? ` · ${pending} 人等待中` : '');
  for (const option of ui.capacity.options) option.disabled = Number(option.value) < room.peers.size;
}
function removePeer(room, peer, error) {
  if (!room.peers.delete(peer.ticket)) return;
  clearTimeout(peer.timer);
  peer.ws?.close();
  peer.link?.close();
  if (peer.pair) sodium.memzero(peer.pair.privateKey);
  peer.row.remove();
  if (error) ui.notice.textContent = `观看者 ${peer.id} · ${error}`;
  updatePeople(room);
}
function invite(room, ticket, address) {
  if (room.peers.has(ticket)) return;
  if (room.peers.size >= Number(ui.capacity.value)) return room.ws.send(`full ${ticket}`);
  const row = document.createElement('li');
  const label = document.createElement('span');
  const metrics = document.createElement('small');
  const peer = {ticket, id: ++room.serial, row, metrics};
  room.peers.set(ticket, peer);
  label.textContent = `观看者 ${peer.id} · ${address}`;
  label.append(metrics);
  function button(title, action, style) {
    const button = document.createElement('button');
    button.textContent = title;
    button.className = style;
    button.onclick = action;
    return button;
  }
  function deny() {
    if (!room.peers.has(ticket) || peer.ws) return;
    room.ws.send(`deny ${ticket}`);
    removePeer(room, peer);
  }
  function allow() {
    if (!room.peers.has(ticket) || peer.ws) return;
    clearTimeout(peer.timer);
    const fail = reason => removePeer(room, peer, reason);
    row.replaceChildren(label, button('断开连接', () => removePeer(room, peer), 'danger'));
    metrics.textContent = '正在连接…';
    const ws = peer.ws = new WebSocket(room.ws.url);
    ws.binaryType = 'arraybuffer';
    const pair = peer.pair = sodium.crypto_kx_keypair();
    ws.onopen = () => {
      if (room.peers.has(ticket)) ws.send(`attach ${room.id} ${ticket} ${sodium.to_base64(pair.publicKey, base64)}`);
    };
    ws.onmessage = ({data}) => {
      if (!room.peers.has(ticket)) return;
      try {
        if (typeof data !== 'string') return peer.link.receive(new Uint8Array(data));
        const [kind, session, key] = data.split(' ');
        if (kind !== 'ready' || session !== ticket || peer.link) return fail('连接失败');
        peer.link = secureLink(ws, true, pair, sodium.from_base64(session, base64), sodium.from_base64(key, base64), send => {
          peer.joined = performance.now();
          updatePeople(room);
          return capture(room.videos, send, fail, ws, room, peer);
        });
      } catch { fail('会话验证或视频处理失败'); }
    };
    ws.onclose = () => fail(peer.joined === undefined ? '连接已取消或超时' : '');
  }
  ui.people.prepend(row);
  if (ui.automatic.checked) allow();
  else {
    metrics.textContent = '请求观看 · 30 秒后过期';
    row.append(label, button('拒绝', deny, ''), button('允许观看', allow, 'primary'));
    peer.timer = setTimeout(deny, 30000);
  }
  updatePeople(room);
}
ui.stop.onclick = ui.exit.onclick = () => finish();
window.addEventListener('pagehide', () => finish());
ui.pause.onclick = () => {
  const room = current;
  room.paused = !room.paused;
  for (const peer of room.peers.values()) peer.link?.refresh();
  for (const video of room.videos) video.srcObject.getVideoTracks()[0].enabled = !room.paused;
  ui.state.textContent = room.paused ? '分享已暂停' : '正在分享';
  ui.pause.textContent = room.paused ? '继续分享' : '暂停分享';
  updatePeople(room);
};
function release(video) {
  for (const track of video.srcObject.getTracks()) {
    track.onended = null;
    track.stop();
  }
  video.srcObject = null;
}

function surface(video) {
  const kind = video.srcObject.getVideoTracks()[0].getSettings().displaySurface;
  return {monitor: '屏幕', window: '窗口', browser: '标签页'}[kind] || '画面';
}

function removeSource(session, video) {
  if (current !== session) return;
  if (session.started) return finish('一项共享已停止，本次分享已结束。');
  const index = session.videos.indexOf(video);
  if (index < 0) return;
  session.videos.splice(index, 1);
  release(video);
  previews(session);
}

function previews(session) {
  const count = session.videos.length;
  ui.source.textContent = count ? `已选 ${count} 项 · 按添加顺序编号` : '';
  ui.begin.disabled = !count || session.loading.length > 0;
  ui.add.textContent = count ? '继续添加屏幕' : '添加屏幕';
  ui.addAll.hidden = count > 0 || typeof navigator.mediaDevices.getAllScreensMedia !== 'function';
  ui.previews.replaceChildren(...session.videos.map((video, index) => {
    const row = document.createElement('li');
    const label = document.createElement('span');
    label.textContent = `${surface(video)} ${index + 1}`;
    const size = document.createElement('small');
    video.onresize = () => { size.textContent = `${video.videoWidth} × ${video.videoHeight}`; };
    video.onresize();
    label.append(size);
    const remove = document.createElement('button');
    remove.textContent = '移除';
    remove.setAttribute('aria-label', `移除${label.firstChild.textContent}`);
    remove.onclick = () => removeSource(session, video);
    row.append(video, label, remove);
    return row;
  }));
}

function begin() {
  const session = current;
  if (session.started || !session.videos.length || session.loading.length) return;
  session.started = true;
  ui.source.textContent = `分享范围 · ${session.videos.map((v, i) => `${surface(v)} ${i + 1}`).join('、')}`;
  state('正在生成分享 ID', '对方获准后才会收到画面。');
  session.ws.send('room');
}

function busy(value) {
  for (const button of [ui.pick, ui.multi, ui.add, ui.addAll]) button.disabled = value;
  ui.begin.disabled = value || !current.videos.length;
}

async function pick(mode) {
  const session = current;
  ui.notice.textContent = '';
  busy(true);
  try {
    const devices = navigator.mediaDevices;
    const picked = mode === 'all' ? await devices.getAllScreensMedia() : [await devices.getDisplayMedia({
      video: {frameRate: {ideal: 144, max: 144}, ...(mode === 'add' && {displaySurface: 'monitor'})}, audio: false
    })];
    const streams = Array.isArray(picked) ? picked : picked.getVideoTracks().map(track => new MediaStream([track]));
    if (session !== current) {
      streams.forEach(stream => stream.getTracks().forEach(track => track.stop()));
      return;
    }
    session.loading = streams.map(stream => {
      const video = document.createElement('video');
      video.muted = video.playsInline = true;
      video.srcObject = stream;
      return video;
    });
    if (!streams.length || session.videos.length + streams.length > 64) {
      ui.notice.textContent = streams.length ? '一次最多分享 64 项。' : '未获取到屏幕，请逐个添加。';
      return;
    }
    await Promise.all(session.loading.map(video => video.play()));
    if (session !== current) return;
    for (const video of session.loading) {
      const track = video.srcObject.getVideoTracks()[0];
      if (track.readyState !== 'live' || !video.videoWidth || !video.videoHeight) throw Error('采集已结束');
      track.onended = () => removeSource(session, video);
    }
    session.videos.push(...session.loading);
    session.loading = [];
    if (mode === 'single') begin();
    else previews(session);
  } catch (error) {
    if (session !== current) return;
    ui.notice.textContent = mode === 'all' ? '无法批量获取屏幕，请逐个添加。' :
      error.name === 'NotAllowedError' ? '已取消本次选择，可重新添加。' : '无法采集，请检查浏览器和系统的屏幕录制权限。';
  } finally {
    if (session === current) {
      session.loading.forEach(release);
      session.loading = [];
      busy(false);
    }
  }
}
ui.pick.onclick = () => pick('single');
ui.multi.onclick = () => {
  state('选择多个屏幕', '每次在浏览器中选择一块屏幕。添加想分享的全部屏幕后，再生成一个分享 ID。', 'selection');
  previews(current);
};
ui.add.onclick = () => pick('add');
ui.addAll.onclick = () => pick('all');
ui.begin.onclick = begin;

function signal(session, message) {
  const [kind, value, key] = message.split(' ');
  switch (kind) {
    case 'error': return finish(message.slice(6));
    case 'authorized':
      state('分享权限已验证', '请在 10 分钟内选择分享内容。对方获准后才会收到画面。', 'picker');
      restoreSettings();
      ui.controls.hidden = false;
      settings();
      busy(false);
      return;
    case 'waiting': {
      const id = value;
      ui.id.textContent = id.match(/.{3}/g).join(' ');
      ui.link.textContent = roomUrl(id);
      ui.copy.textContent = '复制 ID';
      ui.copyLink.textContent = '复制链接';
      state('正在分享', '发送房间链接或分享 ID，邀请对方观看。', 'invite');
      session.id = id;
      ui.pause.textContent = '暂停分享';
      ui.pause.hidden = ui.audience.hidden = ui.inviteLink.hidden = false;
      session.timer = setInterval(() => updatePeople(session), 1000);
      updatePeople(session);
      return;
    }
    case 'request': return invite(session, value, key);
    case 'ready': {
      const fail = reason => { if (current === session) finish(reason); };
      session.link = secureLink(session.ws, false, session.pair, sodium.from_base64(value, base64), sodium.from_base64(key, base64), send => {
        ui.home.hidden = true;
        ui.viewer.hidden = ui.overlay.hidden = false;
        ui.videoStatus.textContent = '正在接收画面…';
        ui.retry.hidden = true;
        return render(ui, send, fail);
      });
      return;
    }
    default: finish('无法识别服务器响应。');
  }
}
ui.entry.onsubmit = event => {
  event.preventDefault();
  const id = ui.code.value.replace(/\s/g, '');
  if (!host && !/^\d{9}$/.test(id)) {
    ui.code.setCustomValidity('请输入 9 位数字');
    ui.code.reportValidity();
    return;
  }
  if (!isSecureContext) {
    ui.notice.textContent = '请使用 HTTPS 打开本页，本地测试可使用 localhost。';
    return;
  }
  if (host ? !window.VideoEncoder || !navigator.mediaDevices?.getDisplayMedia : !window.VideoDecoder) {
    ui.notice.textContent = '当前浏览器缺少所需的视频功能，请使用新版桌面 Chrome 或 Edge。';
    return;
  }
  const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
  ws.binaryType = 'arraybuffer';
  const pair = host ? null : sodium.crypto_kx_keypair();
  const session = current = {ws, pair, peers: new Map(), serial: 0, paused: false, videos: [], loading: []};
  state(host ? '正在验证分享权限' : '已请求观看', host ? '正在连接服务器…' : '等待对方允许观看…');
  ws.onopen = () => {
    if (current !== session) return;
    ws.send(host ? `share ${ui.token.value}` : `view ${id} ${sodium.to_base64(pair.publicKey, base64)}`);
    ui.token.value = '';
  };
  ws.onmessage = ({data}) => {
    if (current !== session) return;
    try {
      if (typeof data === 'string') signal(session, data);
      else session.link.receive(new Uint8Array(data));
    } catch (error) {
      console.error(error);
      finish('会话验证或视频处理失败，请重新连接。');
    }
  };
  ws.onclose = () => {
    if (current === session) finish(session.link ? '会话已结束。' : '连接已关闭或超时，请重新发起。');
  };
};
sodium.ready.then(() => {
  ui.submit.disabled = false;
  if (roomId && !host && !current) ui.entry.requestSubmit();
}).catch(() => {
  ui.notice.textContent = '加密组件加载失败，请刷新页面。';
});

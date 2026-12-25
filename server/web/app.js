import {capture, delayLevel, render, secureLink} from './video.js';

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
  catch { notice().textContent = '浏览器无法保存主题。'; }
};
theme();
ui.node.textContent = location.host;
const base64 = sodium.base64_variants.ORIGINAL;
let host = false, current;
function notice() { return current ? ui.sessionNotice : ui.notice; }
function groupId(value) { return value.replace(/\D/g, '').slice(0, 9).replace(/(\d{3})(?=\d)/g, '$1 '); }
let toastTimer;
function toast(message, duration = 3000) {
  clearTimeout(toastTimer);
  (document.fullscreenElement || document.body).append(ui.toast);
  ui.toast.textContent = message;
  ui.toast.hidden = false;
  toastTimer = setTimeout(() => { ui.toast.hidden = true; }, duration);
}
const roomId = /^\/room\/(\d{9})\/?$/.exec(location.pathname)?.[1] || '';
if (roomId) {
  ui.code.value = groupId(roomId);
  ui.hint.textContent = '已识别房间链接，正在准备请求观看。';
}

function roomUrl(id) {
  return new URL(`/room/${id}`, location.origin).href;
}

function mode(sharing) {
  host = sharing;
  ui.watch.setAttribute('aria-pressed', String(!host));
  ui.share.setAttribute('aria-pressed', String(host));
  ui.title.textContent = host ? '验证分享权限' : '输入分享 ID';
  ui.privacy.textContent = host ? '仅分享画面，键盘和鼠标由你操作。' : '无需登录。画面经端到端加密，服务器只转发密文。仅供观看。';
  ui.label.htmlFor = host ? 'token' : 'code';
  ui.label.textContent = host ? '分享令牌' : '分享 ID';
  ui.code.hidden = ui.code.disabled = host;
  ui.token.hidden = ui.token.disabled = !host;
  ui.token.value = '';
  if (!host && roomId) ui.code.value = groupId(roomId);
  ui.hint.textContent = host ? '验证后可选择屏幕、窗口或标签页。默认逐人批准。' : roomId ? '已识别房间链接，正在准备请求观看。' : '输入对方发来的 9 位数字，对方允许后即可观看。';
  ui.submit.textContent = host ? '验证分享权限' : '请求观看';
  notice().textContent = '';
  (host ? ui.token : ui.code).focus();
}
ui.watch.onclick = () => {
  if (current) finish();
  mode(false);
};
ui.share.onclick = () => { if (!current) mode(true); };
ui.code.oninput = event => {
  let offset = groupId(ui.code.value.slice(0, ui.code.selectionStart)).length;
  if (event.inputType === 'deleteContentForward' && (offset === 3 || offset === 7)) offset++;
  ui.code.value = groupId(ui.code.value);
  ui.code.setSelectionRange(offset, offset);
  ui.notice.textContent = '';
};
ui.token.oninput = () => { ui.notice.textContent = ''; };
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
    try { await screen.orientation?.lock?.('landscape'); } catch { if (matchMedia('(orientation: portrait)').matches) toast('请旋转手机后继续观看。'); }
  } catch { toast('当前浏览器无法进入全屏，请使用浏览器菜单进入全屏。'); }
};
document.onfullscreenchange = () => {
  ui.full.title = ui.full.ariaLabel = ui.full.querySelector('span').textContent = document.fullscreenElement ? '退出全屏' : '横屏全屏';
  if (!document.fullscreenElement) screen.orientation?.unlock?.();
};
async function copyText(value, name) {
  try {
    await navigator.clipboard.writeText(value);
    toast(`已复制${name}`, 1000);
  } catch { notice().textContent = `请手动选中并复制${name}。`; }
}
ui.copy.onclick = () => copyText(current.id, '分享 ID');
ui.copyLink.onclick = ui.inviteCopy.onclick = () => copyText(ui.link.textContent, '网页链接');

function state(title, detail, action = '') {
  const live = action === 'invite';
  const setup = action === 'picker' || action === 'selection';
  ui.entry.hidden = true;
  ui.modes.hidden = !setup;
  ui.session.hidden = false;
  ui.session.classList.toggle('sharing', live);
  ui.progress.hidden = live;
  ui.spinner.hidden = setup;
  ui.steps.hidden = host;
  ui.state.textContent = title;
  ui.detail.textContent = detail;
  ui.sessionNotice.textContent = '';
  ui.picker.hidden = action !== 'picker';
  ui.selection.hidden = ui.begin.hidden = action !== 'selection';
  ui.invite.hidden = ui.inviteLink.hidden = ui.pause.hidden = ui.audience.hidden = ui.live.hidden = !live;
  ui.stop.querySelector('span').textContent = current.started ? '停止分享' : '取消';
  ui.stop.classList.toggle('danger', !!current.started);
}
function progress(step) {
  [...ui.steps.children].forEach((item, i) => {
    item.className = `row tight ${i < step ? 'done' : i === step ? 'current' : ''}`;
  });
  ui.steps.firstElementChild.textContent = step ? '已连接节点' : '连接节点';
  ui.state.textContent = ['正在连接节点', '等待分享者允许', '协商加密通道'][step];
  ui.detail.textContent = step === 1 ? '对方允许后将自动显示画面。' : location.host;
  clearInterval(current.timer);
  if (step === 1) {
    const start = performance.now();
    const tick = () => countdown(ui.steps, start);
    tick();
    current.timer = setInterval(tick, 1000);
  }
}
function countdown(row, start) {
  const seconds = Math.max(0, 30 - Math.floor((performance.now() - start) / 1000));
  row.querySelector('.ring').style.setProperty('--p', seconds / 30);
  row.querySelector('.remaining, #remaining').textContent = `${seconds} 秒`;
}
function sharingStatus(room) {
  const paused = room.paused;
  ui.liveText.textContent = paused ? '分享已暂停' : '正在分享';
  ui.live.className = paused ? 'chip warn' : 'chip ok';
  ui.pause.querySelector('span').textContent = paused ? '继续分享' : '暂停分享';
  ui.pause.querySelector('use').setAttribute('href', paused ? '#i-play' : '#i-pause');
  ui.pause.classList.toggle('primary', paused);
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
  ui.session.hidden = ui.viewer.hidden = ui.live.hidden = ui.toast.hidden = true;
  ui.session.classList.remove('sharing');
  ui.viewer.classList.remove('paused');
  (host ? ui.token : ui.code).focus();
  ui.token.value = ui.source.textContent = ui.id.textContent = ui.link.textContent = '';
  notice().textContent = reason;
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
      notice().textContent = '分享设置格式有误，已恢复默认值。';
      return;
    }
    ui.shareQuality.value = quality;
    ui.shareFps.value = fps;
    ui.capacity.value = capacity;
    ui.automatic.checked = automatic;
  } catch { notice().textContent = '无法读取分享设置，已恢复默认值。'; }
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
    } catch { notice().textContent = '设置已应用，但浏览器无法保存。请检查网站存储权限。'; }
  };
}
function element(tag, className, text = '') {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = text;
  return node;
}
function updatePeople(room) {
  const now = performance.now();
  let watching = 0;
  for (const peer of room.peers.values()) {
    if (!peer.ws) countdown(peer.row, peer.created);
    if (peer.joined === undefined) continue;
    watching++;
    const seconds = Math.floor((now - peer.joined) / 1000);
    const duration = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
      .slice(seconds >= 3600 ? 0 : 1).map(n => String(n).padStart(2, '0')).join(':');
    const sample = peer.sample && now - peer.sample.time < 4000 ? peer.sample : null;
    const sent = peer.sent && now - peer.sent.time < 2000 ? peer.sent : null;
    const metrics = sample ?? sent;
    const size = metrics ? `${metrics.width} × ${metrics.height}` : '—';
    const fps = metrics?.fps === undefined || metrics.fps === 65535 ? '测量中' : `${metrics.fps} FPS`;
    const rtt = sample && sample.rtt !== 65535 ? sample.rtt : undefined;
    peer.status.textContent = room.paused ? '已暂停' : sample ? '观看' : '发送';
    peer.status.className = room.paused ? 'chip warn' : 'chip ok';
    peer.subtitle.textContent = `中转 · ${peer.codec || '准备编码'}`;
    peer.metrics.hidden = room.paused;
    const values = [size, fps, rtt === undefined ? '测量中' : `${rtt} ms`, duration];
    peer.metrics.querySelectorAll('b').forEach((item, i) => {
      item.textContent = values[i];
      if (i === 2) item.dataset.delay = delayLevel(rtt);
    });
  }
  const pending = room.peers.size - watching;
  const count = `正在观看 ${watching} / ${ui.capacity.value}` + (pending ? ` · ${pending} 人等待中` : '');
  if (ui.count.textContent !== count) ui.count.textContent = count;
  ui.empty.hidden = room.peers.size > 0;
  for (const option of ui.capacity.options) option.disabled = Number(option.value) < room.peers.size;
}

function removePeer(room, peer, error) {
  if (!room.peers.delete(peer.ticket)) return;
  clearTimeout(peer.timer);
  peer.ws?.close();
  peer.link?.close();
  if (peer.pair) sodium.memzero(peer.pair.privateKey);
  peer.row.remove();
  if (error) notice().textContent = `观看者 ${peer.id} · ${error}`;
  updatePeople(room);
}
function invite(room, ticket, address) {
  if (room.peers.has(ticket)) return;
  if (room.peers.size >= Number(ui.capacity.value)) return room.ws.send(`full ${ticket}`);
  const row = element('li', 'aud-card pending');
  const head = element('div', 'aud-head');
  const label = element('div', 'grow');
  const subtitle = element('small', '', '请求观看');
  const status = element('span', 'chip');
  const metrics = element('div', 'metrics');
  const peer = {ticket, id: ++room.serial, row, metrics, status, subtitle, created: performance.now()};
  room.peers.set(ticket, peer);
  label.append(element('b', '', `观看者 ${peer.id} · ${address}`), subtitle);
  head.append(element('span', 'avatar', peer.id), label);
  row.append(head);
  for (const name of ['分辨率', '帧率', '往返延迟', '观看时长']) {
    const metric = element('div', 'metric');
    metric.append(element('b', '', '—'), element('span', '', name));
    metrics.append(metric);
  }
  function button(title, action, style) {
    const button = document.createElement('button');
    button.textContent = title;
    button.className = `btn sm ${style}`;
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
    row.classList.remove('pending');
    head.replaceChildren(head.firstElementChild, label, status, button('断开连接', () => removePeer(room, peer), 'danger-quiet'));
    status.textContent = '连接中';
    subtitle.textContent = '协商加密通道';
    metrics.hidden = true;
    row.replaceChildren(head, metrics);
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
  ui.people.scrollTop = 0;
  if (ui.automatic.checked) allow();
  else {
    head.append(element('span', 'ring'), element('span', 'remaining small strong'));
    const actions = element('div', 'actions row');
    actions.append(button('拒绝', deny, ''), button('允许观看', allow, 'primary'));
    row.append(actions);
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
  sharingStatus(room);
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
    remove.className = 'btn sm';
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
  ui.source.textContent = `仅供观看 · 分享范围 · ${session.videos.map((v, i) => `${surface(v)} ${i + 1}`).join('、')}`;
  state('正在生成分享 ID', '对方获准后才会收到画面。');
  session.ws.send('room');
}

function busy(value) {
  for (const button of [ui.pick, ui.multi, ui.add, ui.addAll]) button.disabled = value;
  ui.begin.disabled = value || !current.videos.length;
}

async function pick(mode) {
  const session = current;
  notice().textContent = '';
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
      notice().textContent = streams.length ? '一次最多分享 64 项。' : '未获取到屏幕，请逐个添加。';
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
    notice().textContent = mode === 'all' ? '无法批量获取屏幕，请逐个添加。' :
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
      state('选择要分享的内容', '令牌已验证，10 分钟内有效。仅采集画面，不采集声音。', 'picker');
      restoreSettings();
      ui.controls.hidden = false;
      settings();
      busy(false);
      return;
    case 'waiting': {
      const id = value;
      ui.id.textContent = id.match(/.{3}/g).join(' ');
      ui.link.textContent = roomUrl(id);
      state('正在分享', '', 'invite');
      session.id = id;
      sharingStatus(session);
      session.timer = setInterval(() => updatePeople(session), 1000);
      updatePeople(session);
      return;
    }
    case 'request': return invite(session, value, key);
    case 'ready': {
      progress(2);
      const fail = reason => { if (current === session) finish(reason); };
      session.link = secureLink(session.ws, false, session.pair, sodium.from_base64(value, base64), sodium.from_base64(key, base64), send => {
        ui.home.hidden = true;
        ui.viewer.hidden = ui.overlay.hidden = false;
        ui.videoStatus.textContent = '正在接收画面…';
        ui.retry.hidden = true;
        ui.exit.focus({preventScroll: true});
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
    ui.notice.textContent = '请输入 9 位数字';
    ui.code.focus();
    return;
  }
  if (host && !ui.token.value) {
    ui.notice.textContent = '请输入分享令牌';
    ui.token.focus();
    return;
  }
  if (!isSecureContext) {
    notice().textContent = '请使用 HTTPS 打开本页，本地测试可使用 localhost。';
    return;
  }
  if (host ? !window.VideoEncoder || !navigator.mediaDevices?.getDisplayMedia : !window.VideoDecoder) {
    notice().textContent = '当前浏览器缺少所需的视频功能，请使用新版桌面 Chrome 或 Edge。';
    return;
  }
  const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
  ws.binaryType = 'arraybuffer';
  const pair = host ? null : sodium.crypto_kx_keypair();
  const session = current = {ws, pair, peers: new Map(), serial: 0, paused: false, videos: [], loading: []};
  state(host ? '正在验证分享权限' : '已请求观看', host ? '正在连接服务器…' : '等待对方允许观看…');
  if (!host) progress(0);
  ws.onopen = () => {
    if (current !== session) return;
    if (!host) progress(1);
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
  notice().textContent = '加密组件加载失败，请刷新页面。';
});

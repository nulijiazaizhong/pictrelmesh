import {capture, render, secureLink} from './video.js';

const ui = Object.fromEntries([...document.querySelectorAll('[id]')].map(element => [element.id, element]));
const system = matchMedia('(prefers-color-scheme: dark)');
ui.theme.value = localStorage.getItem('theme') || 'auto';
function theme() {
  document.documentElement.dataset.theme = ui.theme.value === 'auto' ? (system.matches ? 'dark' : 'light') : ui.theme.value;
}
system.onchange = theme;
ui.theme.onchange = () => { localStorage.setItem('theme', ui.theme.value); theme(); };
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
  ui.hint.textContent = host ? '验证后可选择屏幕、窗口或标签页。每次观看都需要你同意。' : roomId ? '已识别房间链接，正在准备请求观看。' : '无需登录。输入对方的 9 位分享 ID，等待对方同意。';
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
  for (const id of ['picker', 'selection', 'invite', 'inviteLink', 'allow', 'pause']) ui[id].hidden = action !== id;
  ui.begin.hidden = action !== 'selection';
  ui.stop.textContent = action === 'allow' ? '拒绝' : current.started ? '停止分享' : '取消';
  ui.stop.classList.toggle('danger', !!current.started);
  if (action === 'allow') ui.stop.focus();
}
function finish(reason = '') {
  const session = current;
  if (!session) return;
  current = null;
  session.ws.close();
  session.link?.close();
  sodium.memzero(session.pair.privateKey);
  session.videos.forEach(release);
  session.loading.forEach(release);
  ui.previews.replaceChildren();
  if (document.fullscreenElement) document.exitFullscreen();
  ui.home.hidden = ui.entry.hidden = ui.modes.hidden = false;
  ui.session.hidden = ui.viewer.hidden = true;
  ui.token.value = ui.source.textContent = ui.id.textContent = ui.link.textContent = '';
  ui.notice.textContent = reason;
}
ui.stop.onclick = () => {
  if (!ui.allow.hidden) current.ws.send('deny');
  finish();
};
ui.exit.onclick = () => finish();
window.addEventListener('pagehide', () => finish());
ui.allow.onclick = () => {
  current.ws.send('allow');
  state('正在连接', '正在验证本次会话…');
};
ui.pause.onclick = () => {
  const paused = current.link.toggle();
  ui.state.textContent = paused ? '分享已暂停' : '正在分享';
  ui.pause.textContent = paused ? '继续分享' : '暂停分享';
  ui.detail.textContent = paused ? '对方看到暂停提示。' : '已连接一位观看者，画面通过当前节点中转。';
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
  session.ws.send(`start ${session.publicKey}`);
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
      video: {frameRate: {ideal: 60, max: 144}, ...(mode === 'add' && {displaySurface: 'monitor'})}, audio: false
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
      busy(false);
      return;
    case 'waiting': {
      const id = value;
      ui.id.textContent = id.match(/.{3}/g).join(' ');
      ui.link.textContent = roomUrl(id);
      ui.copy.textContent = '复制 ID';
      ui.copyLink.textContent = '复制链接';
      state('等待观看请求', '将房间链接发给对方。打开链接后会自动发起观看请求。', 'invite');
      ui.inviteLink.hidden = false;
      return;
    }
    case 'request':
      state('允许对方观看吗？', `请求来源 ${value}。请与对方核对后，在 30 秒内决定。`, 'allow');
      return;
    case 'ready': {
      const fail = reason => { if (current === session) finish(reason); };
      session.link = secureLink(session.ws, host, session.pair, sodium.from_base64(value, base64), sodium.from_base64(key, base64), send => {
        if (host) {
          state('正在分享', '已连接一位观看者，画面通过当前节点中转。', 'pause');
          ui.pause.textContent = '暂停分享';
          return capture(session.videos, send, fail, session.ws);
        }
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
  const pair = sodium.crypto_kx_keypair();
  const session = current = {ws, pair, videos: [], loading: [], publicKey: sodium.to_base64(pair.publicKey, base64)};
  state(host ? '正在验证分享权限' : '已请求观看', host ? '正在连接服务器…' : '等待对方允许观看…');
  ws.onopen = () => {
    if (current !== session) return;
    ws.send(host ? `share ${ui.token.value}` : `view ${id} ${session.publicKey}`);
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

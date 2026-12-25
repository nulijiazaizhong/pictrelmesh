const rates = [15, 24, 30, 60, 90, 120, 144];
const heights = [540, 720, 1080, 1440, 2160];
const bitrates = [900000, 2000000, 5000000, 9000000, 18000000];
const ping = 255;
const reportTag = 'PMSTAT01';
const jpegFlag = 0x80;
const bytes = new TextEncoder();
const text = new TextDecoder();
const number = data => new DataView(data.buffer, data.byteOffset).getBigUint64(1, true);
const join = (a, b) => {
  const out = new Uint8Array(a.length + b.length);
  out.set(a);
  out.set(b, a.length);
  return out;
};
function header(type, value, size = 9) {
  const data = new Uint8Array(size);
  data[0] = type;
  new DataView(data.buffer).setBigUint64(1, value, true);
  return data;
}
function nonce(counter) {
  const n = new Uint8Array(24);
  new DataView(n.buffer).setBigUint64(0, counter, true);
  n[8] = 1;
  return n;
}

export function secureLink(ws, host, pair, session, peer, start) {
  const kx = host ? sodium.crypto_kx_server_session_keys : sodium.crypto_kx_client_session_keys;
  const keys = kx(pair.publicKey, pair.privateKey, peer);
  sodium.memzero(pair.privateKey);
  const proof = join(session, [3, 1]);
  const random = sodium.randombytes_buf(24);
  ws.send(join(random, sodium.crypto_secretbox_easy(proof, random, keys.sharedTx)));
  let sent = 0n, received = 0n, stream;
  function send(data) {
    if (ws.readyState === WebSocket.OPEN) ws.send(sodium.crypto_secretbox_easy(data, nonce(++sent), keys.sharedTx));
  }
  return {
    receive(packet) {
      if (!stream) {
        const reply = sodium.crypto_secretbox_open_easy(packet.subarray(24), packet.subarray(0, 24), keys.sharedRx);
        if (!sodium.memcmp(reply, proof)) throw Error('会话验证失败');
        stream = start(send);
        return;
      }
      const data = sodium.crypto_secretbox_open_easy(packet, nonce(++received), keys.sharedRx);
      if (data.length < 9) throw Error('画面数据不完整');
      stream.receive(data);
    },
    refresh() { stream?.refresh(); },
    close() {
      stream?.close();
      sodium.memzero(keys.sharedRx);
      sodium.memzero(keys.sharedTx);
    }
  };
}

function arrange(videos) {
  let best;
  for (let columns = videos.length; columns >= 1; columns--) {
    let x = 0, y = 0, width = 0, height = 0;
    const tiles = videos.map((video, i) => {
      if (i % columns === 0) {
        x = 0;
        y = height;
      }
      const tile = {video, x, y, w: video.videoWidth, h: video.videoHeight};
      x += tile.w;
      width = Math.max(width, x);
      height = Math.max(height, y + tile.h);
      return tile;
    });
    const size = Math.max(width * 9 / 16, height);
    if (!best || size < best.size) best = {tiles, width, height, size};
  }
  return best;
}

function layoutPacket(tiles, request) {
  const layout = tiles.map(({x, y, w, h}, i) =>
    `${i + 1} ${x} ${y} ${w} ${h} ${i === 0 ? 1 : 0} DISPLAY${i + 1}\n`).join('');
  const payload = bytes.encode(layout);
  if (payload.length > 4096) throw Error('屏幕列表超出协议限制');
  return join([ping, ...bytes.encode('PMSCRN01'), ...request.subarray(1)], payload);
}

export function capture(videos, send, fail, ws, room, viewer) {
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d', { alpha: false });
  if (!ctx) throw Error('无法创建采集画布');
  const pending = new Map();
  let encoder, epoch, blank = false, config, next = 0, frames = 0;
  let software = false, unavailable = false, generation = 0, encodeTimer;
  let layout = arrange(videos), screen = 0, announced;
  function sendFrame(packet) {
    send(packet);
    if (room.paused || ws.readyState !== WebSocket.OPEN) return;
    const now = performance.now();
    const {width, height} = canvas;
    const sent = viewer.sent;
    if (!sent || sent.width !== width || sent.height !== height || now - sent.time >= 2000) {
      viewer.sent = {width, height, frames: 0, start: now, time: now};
      return;
    }
    sent.time = now;
    sent.frames++;
    if (now - sent.start >= 1000) {
      sent.fps = Math.round(sent.frames * 1000 / (now - sent.start));
      sent.start = now;
      sent.frames = 0;
    }
  }
  function reset() {
    viewer.sent = viewer.sample = null;
    generation++;
    clearTimeout(encodeTimer);
    if (encoder && encoder.state !== 'closed') encoder.close();
    for (const request of pending.values()) send(request);
    pending.clear();
    encoder = null;
    blank = false;
    next = frames = 0;
  }
  function retryEncoder() {
    reset();
    if (room.paused && software) {
      blank = true;
      return;
    }
    unavailable = software;
    software = true;
  }
  function setup(width, height, preset, fps) {
    const blocks = Math.ceil(width / 16) * Math.ceil(height / 16);
    const timebase = blocks * fps > 2073600 ? 60 : fps;
    const level = blocks <= 8704 && blocks * timebase <= 522240 ? '2a' : '34';
    const active = generation;
    encoder = new VideoEncoder({
      output(chunk) {
        if (generation !== active || !pending.has(chunk.timestamp)) return;
        // Real-time encoders can skip inputs. Retire skipped pulls without losing reference frames.
        for (const [stamp, request] of pending) {
          pending.delete(stamp);
          if (stamp === chunk.timestamp) {
            const packet = new Uint8Array(9 + chunk.byteLength);
            packet.set(request);
            chunk.copyTo(packet.subarray(9));
            sendFrame(packet);
            clearTimeout(encodeTimer);
            if (pending.size) encodeTimer = setTimeout(retryEncoder, 1200);
            break;
          }
          send(request);
        }
      },
      error: () => { if (generation === active) retryEncoder(); }
    });
    encoder.configure({ codec: `avc1.4200${level}`, width, height, framerate: timebase,
      hardwareAcceleration: software ? 'prefer-software' : 'prefer-hardware',
      bitrate: Math.round(bitrates[preset] * Math.max(1, Math.sqrt(fps / 30)) * timebase / fps),
      latencyMode: 'realtime', avc: { format: 'annexb' } });
  }
  async function snapshot(stamp) {
    const active = generation;
    try {
      const blob = await new Promise(resolve => canvas.toBlob(resolve, 'image/jpeg', 0.74));
      const data = new Uint8Array(await blob.arrayBuffer());
      if (generation !== active) return;
      sendFrame(join(pending.get(stamp), data));
      pending.delete(stamp);
    } catch {
      if (generation === active) fail('兼容模式生成画面失败，请重新选择分享内容。');
    }
  }
  return {
    receive(data) {
      if (data.length === 17 && data[0] === ping && text.decode(data.subarray(1,9)) === reportTag) {
        const report = new DataView(data.buffer, data.byteOffset);
        const [width, height, fps, rtt] = [9, 11, 13, 15].map(i => report.getUint16(i, true));
        if (width && height && width <= 3840 && height <= 2160) {
          viewer.sample = {width, height, fps, rtt, time: performance.now()};
        }
        return;
      }
      const paused = room.paused;
      if (data.length !== 9 && data.length !== 10) throw Error('无效观看请求');
      if (data[0] === ping) return send(data);
      const jpeg = !!(data[0] & jpegFlag);
      viewer.codec = jpeg ? 'JPEG 兼容模式' : software ? 'WebCodecs · 优先软编码' : 'WebCodecs · 优先硬编码';
      const requested = data[0] & 15, rate = rates[(data[0] & 127) >> 4];
      if (!heights[requested] || !rate) throw Error('无效画质');
      const preset = Math.min(requested, room.quality);
      const fps = Math.min(rate, rates[room.rate], jpeg ? 10 : 144);
      const height = jpeg ? Math.min(720, heights[preset]) : heights[preset];
      const request = data.slice(0, 9);
      const selected = data[9] || 0;
      if (selected > videos.length || (epoch === number(data) && (selected !== screen || config !== data[0]))) throw Error('无效观看请求');
      const resized = !paused && layout.tiles.some(({video, w, h}) => video.videoWidth && video.videoHeight &&
        (video.videoWidth !== w || video.videoHeight !== h));
      if (epoch !== number(data) || resized) {
        reset();
        epoch = number(data);
        announced = undefined;
        screen = selected;
        config = data[0];
        unavailable = false;
        if (resized) layout = arrange(videos);
        send(new Uint8Array([ping, ...bytes.encode(reportTag)]));
        if (videos.length > 1) send(layoutPacket(layout.tiles, request));
        if (!jpeg) send(join([ping, ...bytes.encode('PMJPEG01')], request.subarray(1)));
      }
      if (announced !== rates[room.rate]) {
        announced = rates[room.rate];
        send(new Uint8Array([ping, ...bytes.encode('PMFPS001'), ...request.subarray(1), announced]));
      }
      const now = performance.now();
      if (!paused && frames === 0 && !pending.size) {
        for (const video of videos) {
          if (video.paused) video.play().catch(() => {
            if (video.srcObject) fail('浏览器已暂停采集，请返回分享页重新选择屏幕。');
          });
        }
      }
      if (unavailable || pending.size >= (jpeg ? 1 : 3) || blank || now < next - 300 / fps || ws.bufferedAmount > 512 * 1024) return send(request);
      const focus = layout.tiles[screen - 1];
      const w = focus ? focus.w : layout.width, h = focus ? focus.h : layout.height;
      if (!paused && (focus ? focus.video.readyState < 2 : layout.tiles.some(t => t.video.readyState < 2))) return send(request);
      const scale = Math.min(1, height / h, height * 16 / (9 * w));
      // Some hardware encoders reject a 64 × 64 pause frame.
      const width = paused ? 320 : Math.max(2, 2 * Math.floor(w * scale / 2));
      const rows = paused ? 180 : Math.max(2, 2 * Math.floor(h * scale / 2));
      if (width !== canvas.width || rows !== canvas.height) {
        reset();
        canvas.width = width;
        canvas.height = rows;
      }
      if (paused) {
        blank = true;
        ctx.clearRect(0, 0, width, rows);
        send(join([ping, ...bytes.encode('PMPAUSE1')], request.subarray(1)));
        if (jpeg) return send(request);
      } else if (focus || videos.length === 1) {
        ctx.drawImage((focus || layout.tiles[0]).video, 0, 0, width, rows);
      } else {
        ctx.clearRect(0, 0, width, rows);
        for (const tile of layout.tiles) {
          ctx.drawImage(tile.video, tile.x * width / w, tile.y * rows / h, tile.w * width / w, tile.h * rows / h);
        }
      }
      const period = 1000 / fps;
      next = Math.max(next, now - (fps > 60 ? period : period * 0.3)) + period;
      const stamp = Math.round(now * 1000);
      pending.set(stamp, request);
      if (jpeg) return snapshot(stamp);
      if (pending.size === 1) encodeTimer = setTimeout(retryEncoder, 1200);
      const frame = new VideoFrame(canvas, { timestamp: stamp });
      try {
        if (!encoder) setup(width, rows, preset, fps);
        encoder.encode(frame, { keyFrame: frames++ % (fps * 3) === 0 });
        if (paused) {
          const active = generation;
          encoder.flush().catch(() => { if (generation === active) retryEncoder(); });
        }
      } catch { retryEncoder(); }
      finally { frame.close(); }
    },
    refresh: reset,
    close: reset
  };
}

function isKeyFrame(data) {
  for (let i = 2; i + 1 < data.length; i++) {
    if (data[i] === 1 && data[i - 1] === 0 && data[i - 2] === 0) {
      const type = data[i + 1] & 31;
      if (type === 5 || type === 1) return type === 5;
    }
  }
  return false;
}

export function delayLevel(ms) {
  return ms === undefined ? '' : ms < 80 ? 'good' : ms <= 180 ? 'slow' : 'high';
}

export function render(ui, send, fail) {
  const {canvas, overlay, quality, fps, display} = ui;
  const ctx = canvas.getContext('2d', { alpha: false });
  if (!ctx) throw Error('无法创建观看画布');
  let epoch = 0n, request, clock, decoder, layout = '', waiting = 0, blank = false;
  let frames = 0, last = performance.now(), rtt, baseline, rate, hostFps, firstFrame = true;
  let software = false, jpeg = false, supportsJpeg = false, paused = false, drawing = false;
  let videoBytes = 0, pausedAt;
  let deadline, attempts = 0, stage, reporting = false;

  function stopDecoder() {
    if (decoder && decoder.state !== 'closed') decoder.close();
    decoder = null;
    drawing = false;
  }
  function show(message, retry = false) {
    ui.videoStatus.textContent = message;
    ui.retry.hidden = !retry;
    overlay.hidden = false;
  }
  function recover(reason) {
    if (paused || !clock) return;
    if (attempts >= 2 || jpeg) {
      clearTimeout(clock);
      clock = null;
      stopDecoder();
      show(`${reason}。请确认分享端仍在采集，或切换画质后重试。`, true);
      return;
    }
    attempts++;
    if (supportsJpeg && (attempts === 2 || software)) {
      jpeg = true;
      show(`${reason}，正在切换到兼容模式…`);
    } else {
      software = attempts === 1;
      if (quality.selectedIndex > 1) quality.selectedIndex = 1;
      if (fps.selectedIndex > 2) fps.selectedIndex = 2;
      show(`${reason}，正在重新请求关键帧…`);
    }
    start();
  }
  function paint(frame, w, h) {
    if (w > 3840 || h > 2160 || !w || !h) return fail('画面尺寸超限');
    if (canvas.width !== w || canvas.height !== h) {
      firstFrame = true;
      canvas.width = w;
      canvas.height = h;
    }
    ctx.drawImage(frame, 0, 0);
    overlay.hidden = true;
    const now = performance.now();
    if (firstFrame) {
      firstFrame = false;
      last = now;
      videoBytes = 0;
      frames = 0;
      reportFrameRate(65535);
    } else {
      frames++;
      if (now - last >= 1000) sample();
    }
    attempts = 0;
    stage = '未收到新画面';
    deadline = performance.now() + 6000;
  }
  async function drawJpeg(data) {
    if (drawing) return;
    const active = epoch;
    drawing = true;
    let bitmap;
    try {
      bitmap = await createImageBitmap(new Blob([data], {type: 'image/jpeg'}));
      if (epoch === active && !paused && clock) paint(bitmap, bitmap.width, bitmap.height);
    } catch {
      if (epoch === active) recover('兼容画面绘制失败');
    } finally {
      bitmap?.close();
      if (epoch === active) drawing = false;
    }
  }
  function decode(frame) {
    if (jpeg) return drawJpeg(frame);
    const key = isKeyFrame(frame);
    if (!decoder && !key) return recover('缺少视频关键帧');
    try {
      if (!decoder) {
        const active = new VideoDecoder({
          output(image) {
            try {
              if (decoder === active && !paused) paint(image, image.displayWidth, image.displayHeight);
            } catch { recover('浏览器绘制失败'); }
            finally { image.close(); }
          },
          error() { if (decoder === active) recover('H.264 解码失败'); }
        });
        decoder = active;
        decoder.configure({codec: quality.selectedIndex > 2 ? 'avc1.420034' : 'avc1.42002a',
          hardwareAcceleration: software ? 'prefer-software' : 'no-preference', optimizeForLatency: true});
      }
      decoder.decode(new EncodedVideoChunk({ type: key ? 'key' : 'delta',
        timestamp: Math.round(performance.now() * 1000), data: frame }));
    } catch { recover('H.264 解码失败'); }
  }
  function start() {
    clearTimeout(clock);
    stopDecoder();
    waiting = 0;
    firstFrame = true;
    blank = false;
    stage = '尚未收到视频数据';
    deadline = performance.now() + (attempts ? 4500 : 3000);
    hostFps = undefined;
    ui.cap.hidden = true;
    const screen = Number(display.value);
    const preset = (fps.selectedIndex << 4) | quality.selectedIndex;
    request = header(jpeg ? preset | jpegFlag : preset, ++epoch, screen ? 10 : 9);
    if (screen) request[9] = screen;
    schedule(jpeg ? 10 : rates[fps.selectedIndex]);
    pull();
  }
  function schedule(target) {
    clearTimeout(clock);
    rate = target;
    const period = 1000 / rate;
    let due = performance.now() + period;
    function tick() {
      const now = performance.now();
      due = Math.max(due + period, now + period / 2);
      clock = setTimeout(tick, Math.round(due - now));
      pull();
    }
    clock = setTimeout(tick, Math.round(period));
  }
  function select() {
    attempts = 0;
    if (!clock) {
      software = jpeg = false;
      show('正在重新接收画面…');
    }
    start();
  }
  function pull() {
    if (!clock) return;
    const base = Math.min(250, baseline ?? 0);
    const windowSize = Math.ceil(rate * base / 1000) + (rtt > base + 20 ? 0 : 2);
    const limit = jpeg ? 2 : Math.max(2, Math.min(38, windowSize));
    if (waiting < limit && !drawing && (!decoder || decoder.decodeQueueSize < (canvas.width ? 3 : 8))) {
      send(request);
      waiting++;
    }
  }
  function reportFrameRate(measured) {
    if (!reporting || !canvas.width || paused) return;
    const report = new Uint8Array(17);
    report.set([ping, ...bytes.encode(reportTag)]);
    const view = new DataView(report.buffer);
    [canvas.width, canvas.height, measured, rtt ?? 65535].forEach((value, i) => view.setUint16(9 + 2 * i, value, true));
    send(report);
  }
  function sample() {
    const now = performance.now();
    if (now - last < 500) return;
    send(header(ping, BigInt(Math.round(now * 1000))));
    if (paused) {
      const seconds = Math.floor((now - pausedAt) / 1000);
      ui.pausedFor.textContent = `已等待 ${Math.floor(seconds / 60)} 分 ${seconds % 60} 秒`;
      return;
    }
    if (clock && !document.hidden && now >= deadline) recover(stage);
    const measured = Math.round(frames * 1000 / (now - last)) || 0;
    if (!firstFrame) reportFrameRate(measured);
    ui.latency.textContent = rtt === undefined ? '测量中' : `${rtt} ms`;
    ui.latency.dataset.delay = delayLevel(rtt);
    ui.resolution.textContent = canvas.width ? `${canvas.width} × ${canvas.height}` : '—';
    ui.measured.textContent = firstFrame ? '测量中' : `${measured} FPS`;
    ui.bitrate.textContent = firstFrame ? '—' : `${(videoBytes * 8 / (now - last) / 1000).toFixed(2)} Mbps`;
    ui.decoder.textContent = jpeg ? 'JPEG 兼容' : software ? '优先软解' : 'WebCodecs';
    const capped = !jpeg && hostFps < rates[fps.selectedIndex];
    ui.cap.hidden = !capped && !jpeg && !software;
    ui.cap.textContent = [jpeg ? '兼容模式' : software ? '优先软解' : '', capped ? `分享端上限 ${hostFps} FPS` : ''].filter(Boolean).join(' · ');
    videoBytes = 0;
    frames = 0;
    last = now;
  }
  function screens(value) {
    if (layout === value) return;
    layout = value;
    display.replaceChildren(new Option('全部屏幕', '0'));
    for (const line of layout.trim().split('\n')) {
      const [id, , , width, height, primary] = line.split(' ');
      if (/^\d+$/.test(id)) display.add(new Option(`屏幕 ${id}${primary === '1' ? '（主屏）' : ''} ${width}×${height}`, id));
    }
    display.hidden = paused || !layout;
    if (request.length === 10) select();
  }
  quality.onchange = fps.onchange = display.onchange = ui.retry.onclick = select;
  display.replaceChildren();
  display.hidden = true;
  canvas.width = 0;
  select();
  ui.watchState.textContent = '正在观看';
  ui.latency.textContent = '测量中';
  ui.latency.dataset.delay = '';
  ui.resolution.textContent = ui.measured.textContent = ui.bitrate.textContent = ui.decoder.textContent = '—';
  send(header(ping, BigInt(Math.round(performance.now() * 1000))));
  const meter = setInterval(sample, 1000);
  return {
    receive(data) {
      if (data[0] === ping) {
        if (data.length === 9 && text.decode(data.subarray(1)) === reportTag) reporting = true;
        else if (data.length === 9) {
          rtt = Math.ceil(performance.now() - Number(number(data)) / 1000);
          baseline = Math.min(baseline ?? rtt, rtt);
        } else if (data.length >= 17 && data.length <= 4113 && number(data.subarray(8)) === epoch) {
          const tag = text.decode(data.subarray(1, 9));
          if (tag === 'PMFPS001' && data.length === 18 && rates.includes(data[17])) {
            hostFps = data[17];
            const target = Math.min(rates[fps.selectedIndex], hostFps);
            if (clock && !jpeg && target !== rate) schedule(target);
          }
          if (tag === 'PMJPEG01') supportsJpeg = typeof createImageBitmap === 'function';
          if (tag === 'PMSCRN01') screens(text.decode(data.subarray(17)));
          if (tag === 'PMPAUSE1' && clock) {
            stopDecoder();
            canvas.width = 0;
            if (!paused) {
              pausedAt = performance.now();
              ui.pausedFor.textContent = '已暂停';
              ui.watchState.textContent = '画面已暂停';
              ui.viewer.classList.add('paused');
            }
            paused = true;
            blank = !jpeg;
            show('对方已暂停分享');
            display.hidden = true;
          }
        }
        return;
      }
      if (!clock || number(data) !== epoch) return;
      if (data[0] !== request[0] || !waiting) throw Error('无效的视频响应');
      waiting--;
      if (data.length === 9) return;
      if (blank) {
        blank = false;
        return;
      }
      if (paused) {
        paused = false;
        firstFrame = true;
        ui.watchState.textContent = '正在观看';
        ui.viewer.classList.remove('paused');
        deadline = performance.now() + 3000;
        show('正在恢复画面…');
      }
      display.hidden = !layout;
      stage = jpeg ? '兼容画面未显示' : '已收到视频，解码器未输出画面';
      videoBytes += data.length - 9;
      decode(data.subarray(9));
    },
    close() {
      clearTimeout(clock);
      clock = null;
      clearInterval(meter);
      quality.onchange = fps.onchange = display.onchange = ui.retry.onclick = null;
      stopDecoder();
      canvas.width = 0;
    }
  };
}

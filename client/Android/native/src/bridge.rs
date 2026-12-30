use crate::session::{self, Command, Event, EventReceiver};
use jni::{
    errors::{Result, ThrowRuntimeExAndDefault},
    objects::{JByteBuffer, JClass, JString},
    sys::{jboolean, jint, jlong, jstring},
    EnvUnowned,
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::Duration,
};
use tokio::{runtime::Runtime, sync::mpsc, time::timeout};

struct Viewer {
    commands: mpsc::Sender<Command>,
    events: Mutex<EventReceiver>,
    controls: session::Controls,
    error: Mutex<String>,
    task: tokio::task::JoinHandle<anyhow::Result<()>>,
}
static RUNTIME: LazyLock<std::io::Result<Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
});
static SESSIONS: LazyLock<Mutex<HashMap<jlong, Arc<Viewer>>>> = LazyLock::new(Default::default);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn get(id: jlong) -> Option<Arc<Viewer>> {
    SESSIONS.lock().ok()?.get(&id).cloned()
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeStart<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    origin: JString<'a>,
    id: JString<'a>,
    host: JString<'a>,
    key: JString<'a>,
) -> jlong {
    raw.with_env(|env| -> Result<jlong> {
        let Ok(runtime) = &*RUNTIME else { return Ok(0) };
        let origin = origin.try_to_string(env)?;
        let room = id.try_to_string(env)?;
        let (commands, rx) = mpsc::channel(4);
        let (tx, events) = session::events(3);
        let host = host.try_to_string(env)?;
        let key = key.try_to_string(env)?;
        let task = runtime.spawn(async move {
            if host.is_empty() && key.is_empty() {
                session::run(&origin, &room, rx, tx).await
            } else {
                session::run_node(&host, &key, &room, rx, tx).await
            }
        });
        let handle = NEXT.fetch_add(1, Ordering::Relaxed);
        SESSIONS.lock().unwrap().insert(
            handle,
            Arc::new(Viewer {
                commands,
                controls: events.controls(),
                events: Mutex::new(events),
                error: Mutex::default(),
                task,
            }),
        );
        Ok(handle)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn copy_frame(frame: &[u8], target: &mut [u8]) -> jint {
    if frame.len() > target.len() {
        return -5;
    }
    target[..frame.len()].copy_from_slice(frame);
    frame.len() as jint
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeNext<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
    buffer: JByteBuffer<'a>,
    ms: jint,
) -> jlong {
    raw.with_env(|env| -> Result<jlong> {
        let Some(viewer) = get(id) else { return Ok(-4) };
        let mut rx = viewer.events.lock().unwrap();
        let event = RUNTIME.as_ref().unwrap().block_on(async {
            timeout(Duration::from_millis(ms.clamp(0, 50) as u64), rx.recv()).await
        });
        Ok(match event {
            Err(_) => 0,
            Ok(None | Some(Event::Ended)) => -4,
            Ok(Some(Event::Waiting)) => -1,
            Ok(Some(Event::Negotiating)) => -2,
            Ok(Some(Event::Blank)) => -3,
            Ok(Some(Event::Layout)) => -6,
            Ok(Some(Event::Disconnected(reason))) => {
                *viewer.error.lock().unwrap() = reason;
                -7
            }
            Ok(Some(Event::Error(reason))) => {
                *viewer.error.lock().unwrap() = reason;
                -5
            }
            Ok(Some(event)) => {
                let (trial, frame) = match event {
                    Event::Frame(frame) => (0, frame),
                    Event::TrialFrame(trial, frame) => (trial, frame),
                    _ => return Ok(-4),
                };
                let capacity = env.get_direct_buffer_capacity(&buffer)?;
                let address = env.get_direct_buffer_address(&buffer)?;
                // The single decode worker owns the direct buffer until this call returns.
                let target = unsafe { std::slice::from_raw_parts_mut(address, capacity) };
                let Some(payload) = target.len().checked_sub(8) else {
                    return Ok(-5);
                };
                let (target, timing) = target.split_at_mut(payload);
                let size = copy_frame(frame.as_slice(), target);
                timing.copy_from_slice(&frame.age_us().unwrap_or(u64::MAX).to_le_bytes());
                if size < 0 {
                    *viewer.error.lock().unwrap() = "画面超过接收缓冲区".into();
                }
                (jlong::from(trial) << 32) | jlong::from(size)
            }
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeNetwork<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
) -> jstring {
    raw.with_env(|env| -> Result<jstring> {
        let text = get(id).map_or_else(|| "0 0 0 -1 -1 0".into(), |v| v.controls.network());
        Ok(env.new_string(text)?.into_raw())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeRoute(
    _: EnvUnowned,
    _: JClass,
    id: jlong,
    mode: jint,
) -> jboolean {
    get(id).is_some_and(|v| !v.commands.is_closed() && v.controls.route(mode)) as jboolean
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeSwitchNode<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
    index: jint,
    host: JString<'a>,
    key: JString<'a>,
) -> jboolean {
    raw.with_env(|env| -> Result<jboolean> {
        let Some(v) = get(id) else { return Ok(false) };
        Ok((!v.commands.is_closed()
            && v.controls
                .switch_node(index, &host.try_to_string(env)?, &key.try_to_string(env)?))
            as jboolean)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeDecoded(
    _: EnvUnowned,
    _: JClass,
    id: jlong,
    trial: jlong,
    ok: jboolean,
) {
    if let Some(v) = get(id) {
        v.controls.decoded(trial, ok);
    }
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeConfigure(
    _: EnvUnowned,
    _: JClass,
    id: jlong,
    quality: jint,
    fps: jint,
    screen: jint,
) -> jboolean {
    get(id).is_some_and(|viewer| {
        !viewer.commands.is_closed() && viewer.controls.configure(quality, fps, screen)
    }) as jboolean
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeReport(
    _: EnvUnowned,
    _: JClass,
    id: jlong,
    width: jint,
    height: jint,
    fps: jint,
) {
    if let Some(viewer) = get(id) {
        viewer.controls.report(width, height, fps);
    }
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeStatus<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
) -> jstring {
    raw.with_env(|env| -> Result<jstring> {
        let text = get(id).map_or_else(|| "-1 -1 0 0".into(), |viewer| viewer.controls.status());
        Ok(env.new_string(text)?.into_raw())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeCommand(
    _: EnvUnowned,
    _: JClass,
    id: jlong,
    code: jint,
) {
    let Some(viewer) = get(id) else { return };
    let command = match code {
        1 => Command::Suspend,
        2 => Command::Resume,
        3 => Command::Refresh,
        4 => Command::Stop,
        _ => return,
    };
    if let Ok(runtime) = &*RUNTIME {
        runtime.block_on(session::dispatch(&viewer.commands, command));
    }
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeClose(
    _: EnvUnowned,
    _: JClass,
    id: jlong,
) {
    if let Ok(mut sessions) = SESSIONS.lock() {
        if let Some(viewer) = sessions.remove(&id) {
            viewer.task.abort();
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_local_nativebridge_NativeSession_nativeError<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    id: jlong,
) -> jstring {
    raw.with_env(|env| -> Result<jstring> {
        let reason = get(id)
            .map(|v| v.error.lock().unwrap().clone())
            .unwrap_or_default();
        Ok(env.new_string(reason)?.into_raw())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buffer_too_small() {
        let mut target = [7; 3];
        assert_eq!(copy_frame(&[0; 4], &mut target), -5);
        assert_eq!(target, [7; 3]);
        assert_eq!(copy_frame(&[9, 8], &mut target), 2);
        assert_eq!(target, [9, 8, 7]);
    }
}

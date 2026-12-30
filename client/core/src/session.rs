use crate::{room::Admission, video, App};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{stream::FuturesUnordered, StreamExt};
use mesh_protocol::{message, transport::Endpoint, Kind, Msg, Public};
use std::time::{Duration, Instant};
use tokio::time::timeout;

async fn serve(ep: &Endpoint, app: &App, symmetric: bool) -> Result<()> {
    let (udp, mut reg) = ep.registration().await?;
    reg.room = true;
    let mut sessions = FuturesUnordered::new();
    let mut registered = false;
    let mut legacy = false;
    let mut last = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(3));
    loop {
        tokio::select! {
            _=tick.tick()=>{
                if last.elapsed()>=Duration::from_secs(9) {
                    ensure!(!sessions.is_empty(),"注册失败，请检查服务器公钥和 UDP 端口");
                    app.show("sharing offline");
                }
                ep.register(&udp,&mut reg).await?;
            }
            result=sessions.next(), if !sessions.is_empty()=>{
                if let Some(Err(error))=result { eprintln!("观看连接结束：{error}"); }
            }
            result=ep.receive(&udp)=>{
                let msg=result?;
                if msg.share_id!=reg.share_id {continue;}
                if msg.has_register_peer_response() && msg.challenge==reg.challenge {
                    last=Instant::now();
                    registered=true;
                    legacy = !msg.room;
                    reg.set_register_peer(Default::default());
                    app.show(&format!("sharing {}",reg.share_id));
                } else if registered && msg.has_punch_hole() && msg.session.len()==24 {
                    if legacy {
                        app.show("sharing legacy");
                        return invited(ep,app,symmetric,msg).await;
                    }
                    if sessions.len() < 32 { sessions.push(invited(ep,app,symmetric,msg)); }
                }
            }
        }
    }
}

pub async fn run(app: &App, server: &str, key: &str, id: &str) -> Result<()> {
    let (hostname, port) = match server.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().context("端口格式错误")?),
        None => (server, 21116),
    };
    let pk = Public::from_slice(&STANDARD.decode(key).context("公钥格式错误")?)
        .context("公钥长度错误")?;
    let ep = Endpoint::resolve(hostname, port, pk).await?;
    let host = id.is_empty();
    let symmetric = ep.symmetric().await;
    if host {
        return serve(&ep, app, symmetric).await;
    }
    ensure!(
        id.len() == 9 && id.bytes().all(|b| b.is_ascii_digit()),
        "请输入 9 位分享 ID"
    );
    let mut req = message(Kind::PunchHoleRequest(Default::default()));
    req.mut_punch_hole_request().id = id.to_owned();
    app.show("asking");
    connect(&ep, app, req, symmetric, None).await
}

async fn invited(ep: &Endpoint, app: &App, symmetric: bool, invite: Msg) -> Result<()> {
    let mut req = message(Kind::PunchHoleSent(Default::default()));
    req.session = invite.session;
    let admission = app
        .room
        .lock()
        .unwrap()
        .admit(invite.public_endpoint, &req.session);
    let Admission::Seat(id, decision, stop) = admission else {
        if matches!(admission, Admission::Duplicate) {
            return Ok(());
        }
        req.full = true;
        return ep.reject(req).await;
    };
    let approved = matches!(
        timeout(Duration::from_secs(30), decision).await,
        Ok(Ok(true))
    );
    let result = if approved {
        tokio::select! {
            biased;
            _=stop=>Ok(()),
            result=connect(ep,app,req,symmetric,Some(id))=>result,
        }
    } else {
        ep.reject(req).await
    };
    app.room.lock().unwrap().remove(id);
    result
}

async fn connect(
    ep: &Endpoint,
    app: &App,
    req: Msg,
    symmetric: bool,
    viewer: Option<u32>,
) -> Result<()> {
    let host = viewer.is_some();
    let (paths, keys) = ep
        .connect(req, symmetric, host, async {}, async {
            if !host {
                app.show("connecting");
            }
        })
        .await?;
    let links = video::Links::new(paths, keys, host);
    if let Some(id) = viewer {
        video::capture(links, app, id).await
    } else {
        video::render(links, app).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use mesh_protocol::{media, transport::verify};
    use sodiumoxide::crypto::kx;

    #[tokio::test]
    #[ignore = "requires the local Docker server and an unlocked Windows desktop"]
    async fn direct_unavailable_falls_back_to_relay() -> Result<()> {
        sodiumoxide::init().unwrap();
        let server = "127.0.0.1:21116";
        let key = std::env::var("MESH_TEST_PUBLIC_KEY")?;
        let app = App::default();
        *app.display.lock().unwrap() = Some(crate::gdi::primary());
        let viewer = async {
            let ep = Endpoint::resolve(
                "127.0.0.1",
                21116,
                Public::from_slice(&STANDARD.decode(&key)?).unwrap(),
            )
            .await?;
            let id = loop {
                if let Some(id) = app.status.lock().unwrap().strip_prefix("sharing ") {
                    break id.to_string();
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            };
            let (public, secret) = kx::gen_keypair();
            let mut req = message(Kind::PunchHoleRequest(Default::default()));
            req.mut_punch_hole_request().id = id;
            req.media_key = public.0.to_vec();
            req.local_endpoint = "127.0.0.1:12345".into();
            let approve = async {
                loop {
                    if app.room.lock().unwrap().snapshot().contains("request") {
                        app.room.lock().unwrap().act(1, 1);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            };
            let (answer, ()) = tokio::join!(ep.negotiate(req), approve);
            let answer = answer?;
            ensure!(!answer.force_relay && !answer.local_endpoint.is_empty());
            let keys = media::client_keys(&public, &secret, &answer.media_key)?;
            let mut w = ep.relay(&answer.session).await?;
            verify(&mut w, &keys, &answer.session, 1).await?;
            let watcher = App::default();
            let links = video::Links::new([None, Some(w)], keys, false);
            tokio::select! {
                result=video::render(links,&watcher)=>{result?; bail!("viewer stopped");},
                _=async {while watcher.frame.lock().unwrap().is_none(){tokio::time::sleep(Duration::from_millis(25)).await;}}=>{}
            }
            assert!(app.room.lock().unwrap().snapshot().contains(" relay "));
            Ok::<_, anyhow::Error>(())
        };
        tokio::select! {
            result=run(&app,server,&key,"")=> {result?;bail!("host stopped");},
            result=timeout(Duration::from_secs(15),viewer)=>result?,
        }
    }
}

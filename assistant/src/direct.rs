//! The owner's computers reach each other straight, over iroh. Its relay helps two of them find each other and open a
//! way through their routers, and carries the traffic itself when no such way opens. The tunnel stays the second way.
//! A computer's identity is made from its web key, so one that holds another's code knows whom to call without being
//! told anything more. Only computers paired now are let in, and each stream carries one request to the same page the
//! tunnel shows, sealed the same way.
use crate::{
    flow::App,
    home::{self, Take},
    log::{brief, note},
    phone::Key,
};
use anyhow::{Context, Result, anyhow, bail};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes};
use hyper_util::rt::TokioIo;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey, Watcher,
    endpoint::{Connection, ConnectionError, QuicTransportConfig, VarInt, WeakConnectionHandle, presets},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

pub const ALPN: &[u8] = b"rsp/1";
/// Connecting gives up after this, and after a failure the next try waits.
const CONNECT: Duration = Duration::from_secs(8);
const PAUSE: Duration = Duration::from_secs(15);
const PER_PEER: usize = 4;
const ALL: usize = 16;
const STREAMS: u32 = 64;
/// The same as over the tunnel.
const MOST: usize = 16_000_000;

/// Which way the computers try first. Only tests use another than `Real`.
#[derive(Clone, Copy)]
pub enum Way {
    /// Only the tunnel.
    #[cfg_attr(not(test), allow(dead_code))]
    Off,
    /// iroh's relays and address lookup.
    Real,
    /// No relay and no lookup: 127.0.0.1, with addresses kept in this process.
    #[cfg(test)]
    Local,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The identity of the computer with this web key. Made with a label of its own, so it never is the web key itself.
pub fn secret(key: &Key) -> SecretKey {
    let mut h = Sha256::new();
    h.update(b"rsp-direct-v1|");
    h.update(key.0);
    SecretKey::from_bytes(&h.finalize().into())
}

pub fn id_of(key: &Key) -> EndpointId {
    secret(key).public()
}

fn shut(c: &Connection) {
    c.close(VarInt::from_u32(1), b"");
}

/// Closed by the other side before it read any stream: what was written there was never heard.
const REFUSED: u32 = 2;

fn refused(c: &Connection) -> bool {
    matches!(c.close_reason(), Some(ConnectionError::ApplicationClosed(f)) if f.error_code == VarInt::from_u32(REFUSED))
}

/// What a question over this way came to. Only `Before` may go another way: nothing of it left this computer.
pub enum Fail {
    Before,
    After(anyhow::Error),
}

#[derive(Default)]
struct Gate {
    peers: HashSet<EndpointId>,
    served: Vec<(EndpointId, WeakConnectionHandle)>,
}

/// The connection to one paired computer, and when connecting last failed.
#[derive(Default)]
struct Call {
    conn: Mutex<Option<Connection>>,
    failed: Mutex<Option<Instant>>,
    one: tokio::sync::Mutex<()>,
}

impl Call {
    fn live(&self, id: EndpointId) -> Option<Connection> {
        lock(&self.conn).as_ref().filter(|c| c.close_reason().is_none() && c.remote_id() == id).cloned()
    }
}

pub struct Direct {
    way: Way,
    /// Bound only while there are paired computers.
    bound: Mutex<Option<Endpoint>>,
    /// Held while binding, with when binding last failed.
    binding: tokio::sync::Mutex<Option<Instant>>,
    gate: Mutex<Gate>,
    calls: Mutex<HashMap<String, Arc<Call>>>,
    streams: Arc<Semaphore>,
}

impl Direct {
    pub fn new(way: Way) -> Self {
        Self { way, bound: Default::default(), binding: Default::default(), gate: Default::default(), calls: Default::default(), streams: Arc::new(Semaphore::new(STREAMS as usize)) }
    }

    fn endpoint(&self) -> Option<Endpoint> {
        lock(&self.bound).clone()
    }

    /// Bound, and reachable from outside when it uses iroh's relays.
    pub fn online(&self) -> bool {
        let Some(ep) = self.endpoint() else { return false };
        match self.way {
            Way::Real => ep.home_relay_status().get().iter().any(|s| s.is_connected()),
            _ => true,
        }
    }

    /// Lets in only these computers, by device id and identity. Whatever else is open is closed at once.
    pub fn gate(&self, peers: &[(String, EndpointId)]) {
        {
            let mut g = lock(&self.gate);
            g.peers = peers.iter().map(|p| p.1).collect();
            let Gate { peers: now, served } = &mut *g;
            served.retain(|(id, w)| {
                let Some(c) = w.upgrade() else { return false };
                if !now.contains(id) {
                    shut(&c);
                    return false;
                }
                c.close_reason().is_none()
            });
        }
        lock(&self.calls).retain(|dev, call| {
            let id = peers.iter().find(|p| p.0 == *dev).map(|p| p.1);
            // Its code changed, so its identity did.
            if let Some(c) = lock(&call.conn).take_if(|c| Some(c.remote_id()) != id) {
                shut(&c);
            }
            id.is_some()
        });
    }

    fn admit(&self, c: &Connection) -> bool {
        let id = c.remote_id();
        let mut g = lock(&self.gate);
        if !g.peers.contains(&id) {
            return false;
        }
        g.served.retain(|(_, w)| w.upgrade().is_some_and(|c| c.close_reason().is_none()));
        if g.served.iter().filter(|x| x.0 == id).count() >= PER_PEER {
            return false;
        }
        g.served.push((id, c.weak_handle()));
        true
    }

    /// Ends every connection, served or called.
    pub fn cut(&self) {
        let served = std::mem::take(&mut lock(&self.gate).served);
        for (_, w) in served {
            if let Some(c) = w.upgrade() {
                shut(&c);
            }
        }
        let calls = std::mem::take(&mut *lock(&self.calls));
        for call in calls.into_values() {
            if let Some(c) = lock(&call.conn).take() {
                shut(&c);
            }
        }
    }

    /// Asked for by a forced look: a computer that failed a moment ago is tried again.
    pub fn retry_now(&self) {
        for call in lock(&self.calls).values() {
            *lock(&call.failed) = None;
        }
    }

    /// Bound with the identity of the web key while there are paired computers, closed when there are none.
    pub async fn keep(self: &Arc<Self>, app: &Arc<App>, peers: &[(String, EndpointId)]) {
        if matches!(self.way, Way::Off) {
            return;
        }
        self.gate(peers);
        let want = if peers.is_empty() { None } else { app.web.key().map(|k| secret(&k)) };
        let mut failed = self.binding.lock().await;
        if self.endpoint().map(|e| e.id()) == want.as_ref().map(SecretKey::public) {
            return;
        }
        let old = lock(&self.bound).take();
        if let Some(old) = old {
            self.cut();
            forget(old.id());
            tokio::spawn(async move { old.close().await });
        }
        let Some(sk) = want else { return };
        let last: Option<Instant> = *failed;
        if last.is_some_and(|f| f.elapsed() < Duration::from_secs(60)) {
            return;
        }
        match bind(self.way, sk).await {
            Ok(Some(ep)) => {
                *failed = None;
                tokio::spawn(serve(Arc::downgrade(self), Arc::downgrade(app), ep.clone()));
                *lock(&self.bound) = Some(ep);
            }
            Ok(None) => {}
            Err(e) => {
                *failed = Some(Instant::now());
                note(format!("nối thẳng: {}", brief(&e)));
            }
        }
    }

    /// The connection to a paired computer, made when there is none. Questions at the same time share one try.
    async fn conn(&self, peer: &str, id: EndpointId) -> Result<Connection> {
        let ep = self.endpoint().context("chưa mở đường nối thẳng")?;
        let call = lock(&self.calls).entry(peer.into()).or_default().clone();
        if let Some(c) = call.live(id) {
            return Ok(c);
        }
        let _one = call.one.lock().await;
        if let Some(c) = call.live(id) {
            return Ok(c);
        }
        let last: Option<Instant> = *lock(&call.failed);
        if last.is_some_and(|f| f.elapsed() < PAUSE) {
            bail!("vừa nối thẳng không được");
        }
        let mut to = EndpointAddr::new(id);
        if let Some(a) = local_addr(self.way, id) {
            to = to.with_ip_addr(a);
        }
        let got = tokio::time::timeout(CONNECT, ep.connect(to, ALPN)).await;
        let Ok(Ok(c)) = got else {
            *lock(&call.failed) = Some(Instant::now());
            bail!("không nối thẳng được");
        };
        *lock(&call.failed) = None;
        *lock(&call.conn) = Some(c.clone());
        Ok(c)
    }

    /// One request on a stream of its own, within `wait`. Returns the status, the body and the kind of path.
    pub async fn post(&self, peer: &str, id: EndpointId, path: &str, body: String, wait: Duration) -> Result<(u16, Bytes, &'static str), Fail> {
        let until = tokio::time::Instant::now() + wait;
        let Ok(Ok(conn)) = tokio::time::timeout(CONNECT.min(wait), self.conn(peer, id)).await else { return Err(Fail::Before) };
        let Ok(req) = Request::post(path).header("host", "rsp").body(Full::new(Bytes::from(body))) else { return Err(Fail::Before) };
        // A stream that is only opened tells the other side nothing yet.
        let Ok(Ok((send, recv))) = tokio::time::timeout_at(until, conn.open_bi()).await else { return Err(Fail::Before) };
        let Ok((mut tx, link)) = hyper::client::conn::http1::handshake(TokioIo::new(tokio::io::join(recv, send))).await else { return Err(Fail::Before) };
        tokio::spawn(link);
        let way = way(&conn);
        let asked = async {
            let r = tx.send_request(req).await?;
            let status = r.status().as_u16();
            let got = Limited::new(r.into_body(), MOST).collect().await.map_err(|_| anyhow!("trả lời quá dài"))?.to_bytes();
            anyhow::Ok((status, got))
        };
        // From here on it may have got there.
        match tokio::time::timeout_at(until, asked).await {
            Ok(Ok((status, got))) => Ok((status, got, way)),
            Ok(Err(_)) if refused(&conn) => {
                if let Some(call) = lock(&self.calls).get(peer) {
                    *lock(&call.failed) = Some(Instant::now());
                }
                Err(Fail::Before)
            }
            Ok(Err(_)) => Err(Fail::After(anyhow!("mất nối giữa chừng"))),
            Err(_) => Err(Fail::After(anyhow!("trả lời chậm quá"))),
        }
    }
}

/// "direct" when the path in use goes from address to address, "relay" when iroh's relay carries it.
pub fn way(c: &Connection) -> &'static str {
    let paths = c.paths();
    let ip = paths.iter().find(|p| p.is_selected()).is_some_and(|p| p.is_ip());
    if ip { "direct" } else { "relay" }
}

pub(crate) async fn bind(way: Way, secret: SecretKey) -> Result<Option<Endpoint>> {
    let quic = QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(STREAMS))
        // A computer that went to sleep or lost its power is noticed soon, not only when a question ran out of time.
        .keep_alive_interval(Duration::from_secs(4))
        .max_idle_timeout(Some(VarInt::from_u32(12_000).into()))
        .build();
    let b = match way {
        Way::Off => return Ok(None),
        Way::Real => Endpoint::builder(presets::N0),
        #[cfg(test)]
        Way::Local => Endpoint::builder(presets::Minimal)
            .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .map_err(|e| anyhow!("{e}"))?,
    };
    let ep = b.secret_key(secret).alpns(vec![ALPN.to_vec()]).transport_config(quic).bind().await.map_err(|e| anyhow!("không mở được: {e}"))?;
    noted(way, &ep);
    Ok(Some(ep))
}

/// Orders that come this way are taken like the page's own.
fn take(app: &Arc<App>) -> Take {
    let a = Arc::downgrade(app);
    Arc::new(move |v| {
        if let Some(a) = a.upgrade() {
            tokio::spawn(async move {
                if let Err(e) = a.on_phone(v).await {
                    note(format!("lệnh từ máy khác: {}", brief(&e)));
                }
            });
        }
    })
}

async fn serve(d: Weak<Direct>, app: Weak<App>, ep: Endpoint) {
    let all = Arc::new(Semaphore::new(ALL));
    while let Some(incoming) = ep.accept().await {
        let Some(here) = d.upgrade() else { break };
        let Ok(slot) = all.clone().try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            let Ok(Ok(c)) = tokio::time::timeout(CONNECT, incoming.into_future()).await else { return };
            // A stranger, or a computer that was let go: closed before anything of it is read.
            if !here.admit(&c) {
                c.close(VarInt::from_u32(REFUSED), b"");
                return;
            }
            while let Ok((send, recv)) = c.accept_bi().await {
                let Ok(s) = here.streams.clone().acquire_owned().await else { break };
                let Some(app) = app.upgrade() else { break };
                tokio::spawn(async move {
                    let take = take(&app);
                    home::serve_one(tokio::io::join(recv, send), app, take, true).await;
                    drop(s);
                });
            }
            drop(slot);
        });
    }
}

/// Keeps the direct way in step with the paired computers and the web key.
pub async fn run(app: Arc<App>) -> Result<()> {
    loop {
        crate::twins::keep_direct(&app).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

// ---- addresses given by hand, for tests ----

#[cfg(test)]
static BOOK: std::sync::LazyLock<Mutex<HashMap<EndpointId, std::net::SocketAddr>>> = std::sync::LazyLock::new(Default::default);

#[cfg(test)]
fn noted(way: Way, ep: &Endpoint) {
    if let (Way::Local, Some(a)) = (way, ep.bound_sockets().into_iter().next()) {
        lock(&BOOK).insert(ep.id(), a);
    }
}

#[cfg(test)]
fn forget(id: EndpointId) {
    lock(&BOOK).remove(&id);
}

#[cfg(test)]
fn local_addr(way: Way, id: EndpointId) -> Option<std::net::SocketAddr> {
    if matches!(way, Way::Local) { lock(&BOOK).get(&id).copied() } else { None }
}

#[cfg(test)]
pub fn addr_of(id: EndpointId) -> Option<std::net::SocketAddr> {
    lock(&BOOK).get(&id).copied()
}

#[cfg(not(test))]
fn noted(_: Way, _: &Endpoint) {}

#[cfg(not(test))]
fn forget(_: EndpointId) {}

#[cfg(not(test))]
fn local_addr(_: Way, _: EndpointId) -> Option<std::net::SocketAddr> {
    None
}

#[cfg(test)]
impl Direct {
    pub fn id(&self) -> Option<EndpointId> {
        self.endpoint().map(|e| e.id())
    }

    /// Open connections served here for that computer.
    pub fn served_from(&self, id: EndpointId) -> usize {
        let g = lock(&self.gate);
        g.served.iter().filter(|(x, w)| *x == id && w.upgrade().is_some_and(|c| c.close_reason().is_none())).count()
    }

    /// The connection this computer keeps to a paired one, if any.
    pub fn called(&self, peer: &str) -> Option<Connection> {
        let call = lock(&self.calls).get(peer).cloned()?;
        lock(&call.conn).clone()
    }

    /// A raw stream to a paired computer, for what a page would never send.
    pub async fn stream(&self, peer: &str, key: &Key) -> Result<(iroh::endpoint::SendStream, iroh::endpoint::RecvStream)> {
        let c = self.conn(peer, id_of(key)).await?;
        c.open_bi().await.map_err(|e| anyhow!("{e}"))
    }
}

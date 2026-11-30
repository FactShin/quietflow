//! The local API and the private transcription server.
//!
//! Local API (Settings → Integrations; off until turned on): plain HTTP on 127.0.0.1 with a token
//! (`Authorization: Bearer <token>` or `?token=`), accepted from this computer only:
//!   GET  /status                  state, paused, services, meeting
//!   POST /start /stop /toggle /cancel
//!   GET  /history?limit=20&q=…    dictations (newest first)       GET /latest
//!   POST /transcribe?format=text|srt|vtt|json&cleanup=1   (body: an audio file)
//!   POST /cleanup {"text": …}     GET /models
//!   GET  /events                  live events (Server-Sent Events): recording started, dictations…
//!   POST /v1/audio/transcriptions OpenAI-compatible (multipart "file")
//!
//! Private transcription server (also off until turned on): other computers running QuietFlow
//! pair once with a 6-digit code shown here (valid 10 minutes, one use, cancelled after 5 wrong
//! tries). Pairing is a password-authenticated key exchange (SPAKE2) with the code as the
//! password, so someone listening on the network, or passing the messages along, learns neither
//! the code nor the token:
//!   POST /qf/pair/start   {"msg": the asking computer's exchange message}
//!                         → {"msg": this computer's exchange message, "sid": session id}
//!   POST /qf/pair/finish  {"sid", "proof": sealed {"name"}}   (proves the asker knew the code)
//!                         → {"sealed": sealed {"token", "name"}}
//! The proof and the token are sealed with two keys made from the exchanged key.
//!
//! After pairing the token never travels. A request names its sender with a key id (a hash of
//! the token) in the `X-QF-Key-Id` header, its body is sealed with a key made from the token, and
//! the reply is sealed with a second such key and tied to that one request:
//!   POST /qf/transcribe {"wav", "language", "hint", "translate"}   POST /qf/models {}
//!   POST /qf/model {"model"}                                       POST /qf/hello {}
//! "Sealed" is 12 random bytes followed by ChaCha20-Poly1305 output. A token sent as it is from
//! another computer is refused. Paired computers are listed with when they were last seen and
//! can be removed; they may switch this computer's model.
//!
//! The server listens on 127.0.0.1 alone unless sharing with other computers is on and lockdown
//! is off. Who is asking is decided from the first lines of a request, before its body is read.

use crate::controller::{ApiCmd, Cmd, Live, Phase, ToastKind};
use crate::store::{now, PairedDevice, ServiceCfg, Settings, Store};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type CmdTarget = Arc<Mutex<Sender<Cmd>>>;

// Notes for this computer's logs. Tests leave the logs alone.
#[cfg(not(test))]
use crate::system::{access as log_access, log as log_event};
#[cfg(test)]
fn log_access(_client: &str, _what: &str) {}
#[cfg(test)]
fn log_event(_msg: &str) {}

/// Sent with every refusal, so the other side can tell this version from an earlier one.
const PROTOCOL: u64 = 2;
/// The request line and headers together.
const HEAD_MAX: u64 = 16 * 1024;
/// The longest body from a known sender (a recording).
const BODY_MAX: usize = 64 * 1_048_576;
/// The longest body from a sender not known yet: pairing messages are tiny.
const PAIR_BODY_MAX: usize = 4096;

const NO_RANDOM: &str = "This computer couldn't make a secure random number, so nothing was created. Restart QuietFlow and try again.";
const WRONG_CODE: &str = "That pairing code isn't right. Check it on the other computer and try again.";
const NO_CODE: &str = "The other computer has no pairing code to use right now (the last one was used, cancelled, or ran out). Make a new one there, then try again.";
const TOO_MANY_TRIES: &str = "Too many wrong pairing codes were tried, so that code was cancelled. Make a new one on the other computer.";
const PAIR_DAMAGED: &str = "The pairing messages didn't arrive whole. Try again.";
const PAIR_INTERRUPTED: &str = "Pairing was interrupted. Try again.";
const NOT_PROVEN: &str = "The computer at that address couldn't show that it knows the pairing code. Check the address and try again.";
const NOT_SHARING: &str = "That computer isn't sharing its speech engine. Turn it on there in Settings → Integrations.";
const NOT_PAIRED: &str = "These two computers aren't paired any more. Pair them again in Settings → Speech.";
const WRONG_PAIRING: &str = "That request couldn't be read with this pairing. Unpair, then pair the two computers again.";
const BAD_ANSWER: &str = "The other computer's answer couldn't be read with this pairing. Unpair, then pair the two computers again.";
const UPDATE_BOTH: &str = "Both computers need the newest version of QuietFlow. Update QuietFlow on both, then try again.";
const NOT_QUIETFLOW: &str = "The other computer didn't answer like the newest QuietFlow. Check the address, and update QuietFlow on both computers.";
const PAIR_FIRST: &str = "Only paired computers can use this. Pair first in QuietFlow → Settings → Speech.";
const NO_TOKEN: &str = "Missing or wrong token. Find it in QuietFlow → Settings → Integrations.";
const TOO_BIG: &str = "That is too much to send at once.";

// ---------------------------------------------------------------- random numbers

/// Random bytes from the system. A failure is passed on, never replaced with zeros.
fn random(buf: &mut [u8]) -> Result<(), String> {
    #[cfg(test)]
    {
        if tests::RANDOM_FAILS.with(|f| f.get()) {
            return Err(NO_RANDOM.into());
        }
    }
    getrandom::getrandom(buf).map_err(|_| NO_RANDOM.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|x| format!("{x:02x}")).collect()
}

/// A new secret token for a paired computer.
fn new_token() -> Result<String, String> {
    let mut b = [0u8; 24];
    random(&mut b)?;
    Ok(hex(&b))
}

/// Six random digits, each code equally likely.
fn random_code() -> Result<String, String> {
    loop {
        let mut b = [0u8; 4];
        random(&mut b)?;
        let n = u32::from_le_bytes(b);
        // The few values above the last whole million are skipped, so no code comes up more often.
        if n < 4_294_000_000 {
            return Ok(format!("{:06}", n % 1_000_000));
        }
    }
}

/// The system's random numbers in the form the key exchange asks for. It remembers a failure,
/// so the caller can stop instead of going on with numbers that aren't random.
struct SystemRandom {
    failed: bool,
}

impl rand_core::RngCore for SystemRandom {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        if random(dest).is_err() {
            self.failed = true;
        }
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        match std::num::NonZeroU32::new(rand_core::Error::CUSTOM_START) {
            Some(code) if self.failed => Err(code.into()),
            _ => Ok(()),
        }
    }
}

impl rand_core::CryptoRng for SystemRandom {}

// ---------------------------------------------------------------- sealing

type Key = [u8; 32];
const NONCE: usize = 12;
const TAG: usize = 16;

/// A key for one purpose made from a secret: SHA-256 of the purpose and the secret.
fn derive(purpose: &str, secret: &[u8]) -> Key {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(purpose.as_bytes());
    h.update(secret);
    let mut k = [0u8; 32];
    k.copy_from_slice(&h.finalize());
    k
}

/// What a paired computer sends instead of its token: a hash of the token, which is no secret.
fn key_id(token: &str) -> String {
    hex(&derive("quietflow-id-v1:", token.as_bytes())[..8])
}

/// The key a paired computer seals its requests with.
fn request_key(token: &str) -> Key {
    derive("quietflow-request-v2:", token.as_bytes())
}

/// The key the replies to a paired computer are sealed with.
fn reply_key(token: &str) -> Key {
    derive("quietflow-reply-v2:", token.as_bytes())
}

/// A request is sealed for one route, so it can't be replayed to another.
fn request_context(path: &str) -> Vec<u8> {
    format!("request {path}").into_bytes()
}

/// A reply is sealed for one request (by that request's random bytes), so an earlier reply
/// can't be passed off as the answer to a later request.
fn reply_context(path: &str, request: &[u8]) -> Vec<u8> {
    let mut c = format!("reply {path} ").into_bytes();
    c.extend_from_slice(&request[..NONCE.min(request.len())]);
    c
}

/// Encrypt: 12 random bytes, then the encrypted text with its check. `context` isn't sent, but
/// opening fails unless the same context is given.
fn seal(key: &Key, context: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{ChaCha20Poly1305, Nonce};
    let mut n = [0u8; NONCE];
    random(&mut n)?;
    let c = ChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(key));
    let sealed = c.encrypt(Nonce::from_slice(&n), Payload { msg: plain, aad: context }).map_err(|_| "Couldn't encrypt the message.".to_string())?;
    let mut out = n.to_vec();
    out.extend(sealed);
    Ok(out)
}

/// Decrypt what `seal` made. Nothing comes back if the key or the context is another one, or if
/// a single bit was changed on the way.
fn open(key: &Key, context: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{ChaCha20Poly1305, Nonce};
    if data.len() < NONCE + TAG {
        return None;
    }
    let c = ChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(key));
    c.decrypt(Nonce::from_slice(&data[..NONCE]), Payload { msg: &data[NONCE..], aad: context }).ok()
}

/// Compare two secrets without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// A token that can be trusted to be secret: not empty, and not the row of zeros that a random
/// source which failed without notice would have left behind.
fn sound(token: &str) -> bool {
    token.bytes().any(|b| b != b'0')
}

// ---------------------------------------------------------------- pairing

pub const PAIRING_MINUTES: u64 = 10;
/// Wrong codes allowed before the code is cancelled.
const PAIRING_TRIES: u32 = 5;
/// Key exchanges that may wait for their proof at once; the oldest makes room for a new one.
const PAIRING_WAITING: usize = 8;
/// The names the two sides go by in the key exchange.
const PAIR_ASKER: &[u8] = b"quietflow-pair-asker";
const PAIR_SHARER: &[u8] = b"quietflow-pair-sharer";

/// The pairing code on show, and the pairing attempts made with it.
struct Pairing {
    code: String,
    until: Instant,
    /// Wrong codes tried so far.
    failed: u32,
    /// Key exchanges waiting for their proof: (session id, exchanged key).
    waiting: Vec<(String, Key)>,
}

impl Pairing {
    fn new(code: String) -> Self {
        Pairing { code, until: Instant::now() + Duration::from_secs(PAIRING_MINUTES * 60), failed: 0, waiting: Vec::new() }
    }
}

static PAIRING: Mutex<Option<Pairing>> = Mutex::new(None);

/// A new 6-digit pairing code, valid for 10 minutes. It replaces the one before.
pub fn new_pairing_code() -> Result<String, String> {
    let code = random_code()?;
    *PAIRING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pairing::new(code.clone()));
    Ok(code)
}

/// The current code and the seconds it has left.
pub fn pairing_code() -> Option<(String, u64)> {
    let g = PAIRING.lock().ok()?;
    let p = g.as_ref()?;
    let left = p.until.checked_duration_since(Instant::now())?;
    Some((p.code.clone(), left.as_secs()))
}

/// The code while it can still be used; one past its time is dropped.
fn usable(slot: &mut Option<Pairing>) -> Option<&mut Pairing> {
    if slot.as_ref().is_some_and(|p| Instant::now() >= p.until) {
        *slot = None;
    }
    slot.as_mut()
}

fn confirm_key(shared: &[u8]) -> Key {
    derive("quietflow-pair-confirm-v1:", shared)
}

fn token_key(shared: &[u8]) -> Key {
    derive("quietflow-pair-token-v1:", shared)
}

fn from_b64(v: &serde_json::Value) -> Option<Vec<u8>> {
    B64.decode(v.as_str()?).ok()
}

/// Pairing on the sharing computer, step 1: answer the asking computer's exchange message and
/// keep the key the exchange gives. Nothing in the answer tells whether the asker's code was right.
fn pair_start(slot: &mut Option<Pairing>, body: &[u8]) -> Result<serde_json::Value, String> {
    let p = usable(slot).ok_or(NO_CODE)?;
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let theirs = from_b64(&v["msg"]).ok_or(PAIR_DAMAGED)?;
    let mut rng = SystemRandom { failed: false };
    let (state, ours) = Spake2::<Ed25519Group>::start_b_with_rng(&Password::new(p.code.as_bytes()), &Identity::new(PAIR_ASKER), &Identity::new(PAIR_SHARER), &mut rng);
    if rng.failed {
        return Err(NO_RANDOM.into());
    }
    let shared = state.finish(&theirs).map_err(|_| PAIR_DAMAGED)?;
    let sid = hex(&derive("quietflow-pair-session-v1:", &[theirs.as_slice(), ours.as_slice()].concat())[..16]);
    if p.waiting.len() >= PAIRING_WAITING {
        p.waiting.remove(0);
    }
    p.waiting.push((sid.clone(), derive("quietflow-pair-shared-v1:", &shared)));
    Ok(serde_json::json!({"msg": B64.encode(ours), "sid": sid, "protocol": PROTOCOL}))
}

/// Pairing on the sharing computer, step 2: the asker proves it holds the same key, which it
/// can only if it knew the code. Only then is its token made and sent back sealed with that
/// key; the caller saves the returned computer. A wrong proof counts as a wrong code, and the
/// fifth cancels the code.
fn pair_finish(slot: &mut Option<Pairing>, body: &[u8], ip: &str) -> Result<(PairedDevice, serde_json::Value), String> {
    let p = usable(slot).ok_or(NO_CODE)?;
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let asked = v["sid"].as_str().unwrap_or("");
    let i = p.waiting.iter().position(|(sid, _)| sid == asked).ok_or(PAIR_INTERRUPTED)?;
    let (sid, shared) = p.waiting.remove(i);
    let proof = from_b64(&v["proof"]).unwrap_or_default();
    let Some(plain) = open(&confirm_key(&shared), sid.as_bytes(), &proof) else {
        p.failed += 1;
        if p.failed >= PAIRING_TRIES {
            *slot = None;
            return Err(TOO_MANY_TRIES.into());
        }
        return Err(WRONG_CODE.into());
    };
    let who: serde_json::Value = serde_json::from_slice(&plain).unwrap_or_default();
    let name: String = who["name"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(60).collect();
    let name = if name.trim().is_empty() { "Another computer".to_string() } else { name };
    // The token and its sealed copy are made first: if either fails, nothing is saved and the code stays.
    let token = new_token()?;
    let reply = serde_json::json!({"token": token, "name": computer_name()});
    let sealed = seal(&token_key(&shared), sid.as_bytes(), reply.to_string().as_bytes())?;
    *slot = None; // one use
    let device = PairedDevice { name, token, added: now(), last_seen: now(), last_ip: ip.to_string(), requests: 0 };
    Ok((device, serde_json::json!({"sealed": B64.encode(sealed)})))
}

/// Pairing on the asking computer, step 1: its exchange message for the code that was typed in.
fn pair_hello(code: &str) -> Result<(Spake2<Ed25519Group>, serde_json::Value), String> {
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut rng = SystemRandom { failed: false };
    let (state, msg) = Spake2::<Ed25519Group>::start_a_with_rng(&Password::new(digits.as_bytes()), &Identity::new(PAIR_ASKER), &Identity::new(PAIR_SHARER), &mut rng);
    if rng.failed {
        return Err(NO_RANDOM.into());
    }
    Ok((state, serde_json::json!({"msg": B64.encode(msg)})))
}

/// Step 2: finish the exchange with the sharing computer's answer, and prove we hold the key.
/// Gives the session id, the exchanged key, and the message to send.
fn pair_proof(state: Spake2<Ed25519Group>, answer: &serde_json::Value, name: &str) -> Result<(String, Key, serde_json::Value), String> {
    let theirs = from_b64(&answer["msg"]).ok_or(NOT_QUIETFLOW)?;
    let sid = answer["sid"].as_str().ok_or(NOT_QUIETFLOW)?.to_string();
    let shared = derive("quietflow-pair-shared-v1:", &state.finish(&theirs).map_err(|_| PAIR_DAMAGED)?);
    let proof = seal(&confirm_key(&shared), sid.as_bytes(), serde_json::json!({"name": name}).to_string().as_bytes())?;
    let msg = serde_json::json!({"sid": sid, "proof": B64.encode(proof)});
    Ok((sid, shared, msg))
}

/// Step 3: open the sealed token. Only a computer that knew the code can have sealed it.
/// Gives the sharing computer's name and our token.
fn pair_token(sid: &str, shared: &Key, answer: &serde_json::Value) -> Result<(String, String), String> {
    let sealed = from_b64(&answer["sealed"]).ok_or(PAIR_DAMAGED)?;
    let plain = open(&token_key(shared), sid.as_bytes(), &sealed).ok_or(NOT_PROVEN)?;
    let v: serde_json::Value = serde_json::from_slice(&plain).unwrap_or_default();
    let token = v["token"].as_str().filter(|t| !t.is_empty()).ok_or(PAIR_DAMAGED)?.to_string();
    Ok((v["name"].as_str().unwrap_or("the other computer").to_string(), token))
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "This computer".into())
}

/// This computer's address on the network (for "connect from another computer").
pub fn local_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?; // no packet is sent; this only picks the outgoing interface
    s.local_addr().ok().map(|a| a.ip())
}

// ---------------------------------------------------------------- server

static GENERATION: AtomicU64 = AtomicU64::new(0);
static RUNNING_ON: Mutex<Option<(u16, bool)>> = Mutex::new(None);

/// Which address the server listens on now: Some((port, lan)).
pub fn running() -> Option<(u16, bool)> {
    *RUNNING_ON.lock().unwrap()
}

/// Where the server should listen: nowhere (None), or the port and whether other computers may
/// connect. They may only while sharing is on and lockdown is off.
fn wanted(st: &Settings) -> Option<(u16, bool)> {
    let lan = st.lan_server && !st.lockdown;
    (st.api_on || lan).then_some((st.api_port, lan))
}

/// This computer's own address alone, or every address when other computers may connect.
fn listen_addr(port: u16, lan: bool) -> SocketAddr {
    SocketAddr::from((if lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST }, port))
}

/// Watch the settings and (re)start the server when the API or the transcription server is
/// switched on, off, or moved to another port.
///
/// A change is noticed within about two seconds. The old listener is then closed and, if a
/// server is still wanted, a new one opens on the new address: 127.0.0.1 alone, or every address
/// while sharing is on and lockdown is off. A connection that reaches the old listener after the
/// change is dropped unanswered, and a request already being handled checks the settings again
/// itself, so once sharing is switched off no other computer gets an answer.
pub fn spawn(store: Arc<Mutex<Store>>, live: Arc<Mutex<Live>>, tx: CmdTarget) {
    std::thread::spawn(move || {
        let mut worker: Option<std::thread::JoinHandle<()>> = None;
        loop {
            let st = store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
            let want = wanted(&st);
            let have = *RUNNING_ON.lock().unwrap();
            if want != have {
                GENERATION.fetch_add(1, Ordering::SeqCst);
                if let Some((port, _)) = have {
                    // Wake the old accept loop so it notices it should stop, and give it a moment to
                    // close its listener before the new one opens.
                    let _ = TcpStream::connect_timeout(&listen_addr(port, false), Duration::from_millis(300));
                    if let Some(w) = worker.take() {
                        let until = Instant::now() + Duration::from_secs(1);
                        while !w.is_finished() && Instant::now() < until {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    }
                }
                *RUNNING_ON.lock().unwrap() = None;
                if let Some((port, lan)) = want {
                    let addr = listen_addr(port, lan);
                    match TcpListener::bind(addr) {
                        Ok(l) => {
                            *RUNNING_ON.lock().unwrap() = Some((port, lan));
                            let gen = GENERATION.load(Ordering::SeqCst);
                            let (s2, l2, t2) = (store.clone(), live.clone(), tx.clone());
                            worker = Some(std::thread::spawn(move || accept_loop(l, gen, s2, l2, t2)));
                            crate::system::log(&format!("API listening on {addr}"));
                        }
                        Err(e) => {
                            crate::system::log(&format!("API couldn't listen on {addr}: {e}"));
                            std::thread::sleep(Duration::from_secs(8));
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// Requests from other computers being handled right now, and the most allowed at once.
static LAN_BUSY: AtomicUsize = AtomicUsize::new(0);
const LAN_BUSY_MAX: usize = 8;

/// A place among the requests from other computers; it frees itself when the request ends.
struct LanPlace;

impl LanPlace {
    fn take() -> Option<LanPlace> {
        if LAN_BUSY.fetch_add(1, Ordering::SeqCst) >= LAN_BUSY_MAX {
            LAN_BUSY.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(LanPlace)
    }
}

impl Drop for LanPlace {
    fn drop(&mut self) {
        LAN_BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

fn accept_loop(l: TcpListener, gen: u64, store: Arc<Mutex<Store>>, live: Arc<Mutex<Live>>, tx: CmdTarget) {
    for s in l.incoming() {
        if GENERATION.load(Ordering::SeqCst) != gen {
            break;
        }
        let Ok(s) = s else { continue };
        // Other computers share a few places, so they can't keep this one busy without end.
        let local = s.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false);
        let place = if local { None } else { LanPlace::take() };
        if !local && place.is_none() {
            continue;
        }
        let (s2, l2, t2) = (store.clone(), live.clone(), tx.clone());
        std::thread::spawn(move || {
            let _place = place;
            let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
            handle(s, &s2, &l2, &t2);
        });
    }
}

/// The first lines of a request: everything but the body.
struct Head {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn token(&self) -> Option<String> {
        self.header("authorization").and_then(|a| a.strip_prefix("Bearer ").map(|t| t.trim().to_string())).or_else(|| self.param("token").map(String::from))
    }
    /// How long the sender says the body is.
    fn body_len(&self) -> usize {
        self.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0)
    }
}

/// Read the request line and headers. The caller limits how much `r` will give, so a sender
/// can't make this read without end; a request cut off before its empty line is dropped.
fn read_head(r: &mut impl BufRead) -> Option<Head> {
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 {
            return None;
        }
        if h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_lowercase(), v.trim().to_string()));
        }
        if headers.len() > 64 {
            return None;
        }
    }
    let (path, q) = target.split_once('?').unwrap_or((&target, ""));
    let query = q
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (k.to_string(), v.replace('+', " "))
        })
        .collect();
    Some(Head { method, path: path.to_string(), query, headers })
}

/// Read a body of `len` bytes as it arrives: memory grows with what was really sent, not with
/// what was announced.
fn read_body(r: &mut impl Read, len: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    Read::take(r, len as u64).read_to_end(&mut body).ok()?;
    (body.len() == len).then_some(body)
}

/// Who a request comes from, as far as its first lines tell.
enum Caller {
    /// A computer that wants to pair. It has nothing but the code, which it still has to prove.
    Pairing,
    /// A paired computer, named by its key id. Its body must still open with its key.
    Paired(PairedDevice),
    /// A program on this computer that has the local API token.
    Local,
}

impl Caller {
    /// The longest body this caller may send.
    fn body_max(&self) -> usize {
        match self {
            Caller::Pairing => PAIR_BODY_MAX,
            Caller::Paired(_) | Caller::Local => BODY_MAX,
        }
    }
}

/// Decide who is asking from the first lines of the request alone. `local` says the request
/// came from this computer itself.
fn caller(head: &Head, local: bool, st: &Settings) -> Result<Caller, (u16, &'static str)> {
    let sharing = st.lan_server && !st.lockdown;
    // The earlier way of pairing sent the token back unprotected.
    if head.path == "/qf/pair" {
        return Err((400, UPDATE_BOTH));
    }
    if head.method == "POST" && (head.path == "/qf/pair/start" || head.path == "/qf/pair/finish") {
        return if sharing { Ok(Caller::Pairing) } else { Err((401, NOT_SHARING)) };
    }
    if let Some(id) = head.header("x-qf-key-id") {
        if !sharing {
            return Err((401, NOT_SHARING));
        }
        return st.paired.iter().find(|d| sound(&d.token) && key_id(&d.token) == id).cloned().map(Caller::Paired).ok_or((401, NOT_PAIRED));
    }
    let token = head.token().unwrap_or_default();
    if !local {
        // Between computers a token would travel unprotected, so it is never accepted from one.
        return Err((401, if token.is_empty() { PAIR_FIRST } else { UPDATE_BOTH }));
    }
    if st.api_on && sound(&st.api_token) && same(token.as_bytes(), st.api_token.as_bytes()) {
        Ok(Caller::Local)
    } else {
        Err((401, NO_TOKEN))
    }
}

/// Who is asking and how long a body they will send, settled before any of that body is read.
fn admit(head: &Head, local: bool, st: &Settings) -> Result<(Caller, usize), (u16, &'static str)> {
    let who = caller(head, local, st)?;
    let len = head.body_len();
    if len > who.body_max() {
        return Err((400, TOO_BIG));
    }
    Ok((who, len))
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &[u8]) {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    let head = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn json(s: &mut TcpStream, code: u16, v: serde_json::Value) {
    respond(s, code, "application/json", v.to_string().as_bytes());
}

/// A refusal, marked with this version so the other side can tell it from an earlier one's.
fn refuse(s: &mut TcpStream, code: u16, why: &str) {
    json(s, code, serde_json::json!({"error": why, "protocol": PROTOCOL}));
}

fn phase_name(p: &Phase) -> &'static str {
    match p {
        Phase::Idle => "idle",
        Phase::Recording { .. } => "recording",
        Phase::Processing { .. } => "processing",
        Phase::Done { .. } => "done",
        Phase::Failed { .. } => "failed",
    }
}

fn send(tx: &CmdTarget, c: Cmd) {
    let _ = tx.lock().unwrap().send(c);
}

fn handle(mut s: TcpStream, store: &Arc<Mutex<Store>>, live: &Arc<Mutex<Live>>, tx: &CmdTarget) {
    let peer = s.peer_addr().map(|a| a.ip()).ok();
    let local = peer.map(|p| p.is_loopback()).unwrap_or(false);
    let Ok(input) = s.try_clone() else { return };
    // The first lines are read under a small limit, the body only once the sender is known.
    let mut r = BufReader::new(input.take(HEAD_MAX));
    let Some(head) = read_head(&mut r) else { return };
    let st = store.lock().unwrap_or_else(|e| e.into_inner()).settings.clone();
    let client = peer.map(|p| p.to_string()).unwrap_or_default();
    // The access log is written once the sender has shown who it is; until then nothing is looked up for it.
    let note = || log_access(&format!("api {client}"), &format!("{} {}", head.method, head.path));

    let (who, len) = match admit(&head, local, &st) {
        Ok(x) => x,
        Err((code, why)) => {
            refuse(&mut s, code, why);
            // A short body that is already on its way is taken off the line, so the refusal isn't
            // lost with the connection. Nothing of it is kept.
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            r.get_mut().set_limit(PAIR_BODY_MAX as u64);
            let _ = std::io::copy(&mut Read::take(&mut r, head.body_len().min(PAIR_BODY_MAX) as u64), &mut std::io::sink());
            return;
        }
    };
    r.get_mut().set_limit(len as u64);
    let Some(body) = read_body(&mut r, len) else { return };

    let d = match who {
        Caller::Local => None,
        Caller::Paired(d) => Some(d),
        Caller::Pairing => {
            let answer = {
                let mut slot = PAIRING.lock().unwrap_or_else(|e| e.into_inner());
                if head.path == "/qf/pair/start" {
                    pair_start(&mut slot, &body).map(|v| (None, v))
                } else {
                    pair_finish(&mut slot, &body, &client).map(|(d, v)| (Some(d), v))
                }
            };
            return match answer {
                Ok((device, v)) => {
                    if let Some(device) = device {
                        note();
                        live.lock().unwrap_or_else(|e| e.into_inner()).toast(ToastKind::Good, format!("{} is now paired with this computer.", device.name));
                        let mut sto = store.lock().unwrap_or_else(|e| e.into_inner());
                        sto.settings.paired.push(device);
                        sto.save();
                    }
                    json(&mut s, 200, v)
                }
                Err(why) => {
                    // Only a wrong try is noted, and a code allows few of them: the log can't be filled this way.
                    if why == WRONG_CODE || why == TOO_MANY_TRIES {
                        log_event(&format!("Pairing from {client} was refused: wrong code"));
                    }
                    if why == TOO_MANY_TRIES {
                        live.lock().unwrap_or_else(|e| e.into_inner()).toast(ToastKind::Bad, "The pairing code was cancelled after 5 wrong tries. Make a new one if you still want to pair.");
                    }
                    refuse(&mut s, 401, &why)
                }
            };
        }
    };
    // A paired computer: its body opens with its key or it gets nothing, and the answer is sealed.
    if let Some(d) = d {
        let answer = answer_sealed(&d.token, &head.path, &body, |msg| {
            note();
            seen(store, &d.token, &client);
            paired_work(&head.path, &msg, &st, store)
        });
        return match answer {
            Ok(sealed) => respond(&mut s, 200, "application/octet-stream", &sealed),
            Err((code, why)) => refuse(&mut s, code, &why),
        };
    }
    // The local API, for programs on this computer.
    note();
    match (head.method.as_str(), head.path.as_str()) {
        ("GET", "/status") => {
            let l = live.lock().unwrap();
            let secs = match &l.phase {
                Phase::Recording { since, .. } => since.elapsed().as_secs_f32(),
                _ => 0.0,
            };
            json(
                &mut s,
                200,
                serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "state": phase_name(&l.phase),
                    "recording_seconds": secs,
                    "paused": st.paused,
                    "speech": st.speech.preset,
                    "cleanup": st.cleanup.preset,
                    "meeting": crate::meetings::is_recording(),
                }),
            )
        }
        ("POST", "/start") => {
            send(tx, Cmd::Api(ApiCmd::Start));
            json(&mut s, 200, serde_json::json!({"ok": true}))
        }
        ("POST", "/stop") => {
            send(tx, Cmd::Api(ApiCmd::Stop));
            json(&mut s, 200, serde_json::json!({"ok": true}))
        }
        ("POST", "/toggle") => {
            send(tx, Cmd::Api(ApiCmd::Toggle));
            json(&mut s, 200, serde_json::json!({"ok": true}))
        }
        ("POST", "/cancel") => {
            send(tx, Cmd::Api(ApiCmd::Cancel));
            json(&mut s, 200, serde_json::json!({"ok": true}))
        }
        ("GET", "/history") | ("GET", "/latest") => {
            let limit = if head.path == "/latest" { 1 } else { head.param("limit").and_then(|v| v.parse().ok()).unwrap_or(20usize).min(500) };
            let q = head.param("q").map(|x| x.to_lowercase());
            let h = store.lock().unwrap().history.clone();
            let items: Vec<serde_json::Value> = h
                .iter()
                .filter(|e| !e.dismissed && !e.failed)
                .filter(|e| q.as_ref().map(|q| e.text.to_lowercase().contains(q)).unwrap_or(true))
                .take(limit)
                .map(|e| serde_json::json!({"time": e.ts, "app": e.app, "text": e.text, "raw": e.raw, "words": e.words, "mode": e.mode}))
                .collect();
            json(&mut s, 200, serde_json::json!(items))
        }
        ("POST", "/transcribe") => {
            let format = head.param("format").unwrap_or("text").to_string();
            match transcribe_body(&body, &st, &format, head.param("cleanup") == Some("1")) {
                Ok(t) if format == "text" => json(&mut s, 200, serde_json::json!({"text": t})),
                Ok(t) => respond(&mut s, 200, "text/plain; charset=utf-8", t.as_bytes()),
                Err(e) => json(&mut s, 400, serde_json::json!({"error": e})),
            }
        }
        ("POST", "/cleanup") => {
            let v: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let text = v["text"].as_str().unwrap_or("");
            let sys = crate::prompt::system(&st.level, crate::store::DEFAULT_TONE, &[], &[], "");
            match crate::providers::chat(&st.cleanup, &sys, &crate::prompt::user(text), &st.speed) {
                Ok(t) => json(&mut s, 200, serde_json::json!({"text": crate::prompt::tidy(&t)})),
                Err(e) => json(&mut s, 400, serde_json::json!({"error": e})),
            }
        }
        ("GET", "/models") => {
            let speech = crate::providers::list_models(&st.speech, true).unwrap_or_default();
            let ai = crate::providers::list_models(&st.cleanup, false).unwrap_or_default();
            json(&mut s, 200, serde_json::json!({"speech": speech.iter().map(|m| &m.0).collect::<Vec<_>>(), "cleanup": ai.iter().map(|m| &m.0).collect::<Vec<_>>()}))
        }
        ("GET", "/events") => events(&mut s, live),
        ("POST", "/v1/audio/transcriptions") => {
            let wav = multipart_file(head.header("content-type"), &body).unwrap_or_default();
            match transcribe_body(&wav, &st, "text", false) {
                Ok(t) => json(&mut s, 200, serde_json::json!({"text": t})),
                Err(e) => json(&mut s, 400, serde_json::json!({"error": {"message": e}})),
            }
        }
        ("GET", "/qf/hello") => json(&mut s, 200, hello()),
        ("GET", "/qf/models") => json(&mut s, 200, speech_models(&st)),
        ("POST", "/qf/model") => {
            let v: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            match set_speech_model(v["model"].as_str().unwrap_or(""), &st, store) {
                Ok(v) => json(&mut s, 200, v),
                Err(e) => json(&mut s, 400, serde_json::json!({"error": e})),
            }
        }
        _ => json(&mut s, 404, serde_json::json!({"error": "No such route"})),
    }
}

/// A request from a paired computer: open it with that computer's key, do the work, and seal
/// the answer for that one request. A body that doesn't open gets no work done.
fn answer_sealed(token: &str, path: &str, body: &[u8], work: impl FnOnce(serde_json::Value) -> serde_json::Value) -> Result<Vec<u8>, (u16, String)> {
    let plain = open(&request_key(token), &request_context(path), body).ok_or((401, WRONG_PAIRING.to_string()))?;
    let reply = work(serde_json::from_slice(&plain).unwrap_or_default());
    seal(&reply_key(token), &reply_context(path, body), reply.to_string().as_bytes()).map_err(|e| (500, e))
}

/// What a paired computer may ask for.
fn paired_work(path: &str, msg: &serde_json::Value, st: &Settings, store: &Arc<Mutex<Store>>) -> serde_json::Value {
    match path {
        "/qf/transcribe" => match transcribe_recording(msg, st) {
            Ok(t) => serde_json::json!({"text": t}),
            Err(e) => serde_json::json!({"error": e}),
        },
        "/qf/hello" => hello(),
        "/qf/models" => speech_models(st),
        "/qf/model" => set_speech_model(msg["model"].as_str().unwrap_or(""), st, store).unwrap_or_else(|e| serde_json::json!({"error": e})),
        _ => serde_json::json!({"error": "No such route"}),
    }
}

/// A paired computer's recording → text, with this computer's speech engine.
fn transcribe_recording(v: &serde_json::Value, st: &Settings) -> Result<String, String> {
    let wav = B64.decode(v["wav"].as_str().unwrap_or("")).unwrap_or_default();
    let mut host = st.clone();
    host.language = v["language"].as_str().unwrap_or("").to_string();
    host.translate_english = v["translate"].as_bool().unwrap_or(false);
    let hint = v["hint"].as_str().unwrap_or("");
    let (pcm, rate) = crate::audio::read_wav_bytes(&wav)?;
    let pcm = crate::audio::resample_16k(&pcm, rate);
    let dict: Vec<String> = hint.split(", ").filter(|x| !x.is_empty()).map(String::from).collect();
    crate::controller::recognise(&host, &dict, &pcm).map(|r| r.0)
}

fn hello() -> serde_json::Value {
    serde_json::json!({"name": computer_name(), "version": env!("CARGO_PKG_VERSION")})
}

/// The speech models on this computer, and the one in use.
fn speech_models(st: &Settings) -> serde_json::Value {
    let installed: Vec<String> = crate::local_whisper::MODELS
        .iter()
        .filter(|m| crate::local_whisper::model_installed(m.file))
        .map(|m| m.file.to_string())
        .chain(crate::local_whisper::discover().into_iter().map(|d| d.0))
        .collect();
    serde_json::json!({"models": installed, "current": st.speech.model, "engine": st.speech.preset})
}

/// Switch this computer's speech model to another one it has.
fn set_speech_model(model: &str, st: &Settings, store: &Arc<Mutex<Store>>) -> Result<serde_json::Value, String> {
    if st.speech.preset != "local_whisper" || !crate::local_whisper::model_installed(model) {
        return Err("That model isn't on this computer.".into());
    }
    let mut sto = store.lock().unwrap_or_else(|e| e.into_inner());
    sto.settings.speech.model = model.to_string();
    sto.save();
    Ok(serde_json::json!({"ok": true, "current": model}))
}

fn seen(store: &Arc<Mutex<Store>>, token: &str, ip: &str) {
    let mut sto = store.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = sto.settings.paired.iter_mut().find(|d| d.token == token) {
        d.last_seen = now();
        d.last_ip = ip.to_string();
        d.requests += 1;
    }
    sto.save();
}

/// Live events (Server-Sent Events) until the client disconnects.
fn events(s: &mut TcpStream, live: &Arc<Mutex<Live>>) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\nretry: 2000\n\n";
    if s.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut last = live.lock().unwrap().event_seq;
    let mut last_phase = String::new();
    let mut beat = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let (items, phase) = {
            let l = live.lock().unwrap();
            let items: Vec<(u64, String)> = l.events.iter().filter(|(n, _)| *n > last).cloned().collect();
            (items, phase_name(&l.phase).to_string())
        };
        let mut out = String::new();
        if phase != last_phase {
            out.push_str(&format!("event: state\ndata: {{\"state\":\"{phase}\"}}\n\n"));
            last_phase = phase;
        }
        for (n, data) in items {
            out.push_str(&format!("id: {n}\ndata: {data}\n\n"));
            last = n;
        }
        if beat.elapsed() > Duration::from_secs(15) {
            out.push_str(": keep-alive\n\n");
            beat = Instant::now();
        }
        if !out.is_empty() && (s.write_all(out.as_bytes()).is_err() || s.flush().is_err()) {
            break;
        }
    }
}

/// The "file" part of a multipart upload.
fn multipart_file(content_type: Option<&str>, body: &[u8]) -> Option<Vec<u8>> {
    let boundary = content_type?.split("boundary=").nth(1)?.trim_matches('"');
    let sep = format!("--{boundary}");
    let find = |hay: &[u8], needle: &[u8], from: usize| -> Option<usize> { hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from) };
    let mut pos = 0;
    while let Some(start) = find(body, sep.as_bytes(), pos) {
        let head_start = start + sep.len();
        let head_end = find(body, b"\r\n\r\n", head_start)?;
        let head = String::from_utf8_lossy(&body[head_start..head_end]).to_lowercase();
        let data_start = head_end + 4;
        let next = find(body, sep.as_bytes(), data_start).unwrap_or(body.len());
        if head.contains("name=\"file\"") {
            let end = next.saturating_sub(2).max(data_start);
            return Some(body[data_start..end].to_vec());
        }
        pos = next;
    }
    None
}

/// An uploaded audio file → text (or captions).
fn transcribe_body(bytes: &[u8], st: &Settings, format: &str, cleanup: bool) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("Send an audio file as the request body.".into());
    }
    let tmp = crate::cli::temp_path("upload");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    let is_wav = bytes.starts_with(b"RIFF");
    let path = if is_wav { tmp.with_extension("wav") } else { tmp.clone() };
    if is_wav {
        let _ = std::fs::rename(&tmp, &path);
    }
    let result = if format != "text" && crate::local_whisper::program_path().is_some() {
        let o = crate::local_whisper::Opts { language: st.language.clone(), model: st.speech.model.clone(), ..Default::default() };
        crate::local_whisper::transcribe_file(&path, &o, format)
    } else {
        let wav = crate::local_whisper::to_wav(&path)?;
        let (pcm, rate) = crate::audio::read_wav(&wav)?;
        let _ = std::fs::remove_file(&wav);
        let dict = crate::store::Store::load().dictionary;
        crate::controller::recognise(st, &dict, &crate::audio::resample_16k(&pcm, rate)).map(|r| r.0)
    };
    let _ = std::fs::remove_file(&path);
    let text = result?;
    if cleanup && format == "text" && st.cleanup.preset != "off" {
        let sys = crate::prompt::system(&st.level, crate::store::DEFAULT_TONE, &[], &[], "");
        if let Ok(t) = crate::providers::chat(&st.cleanup, &sys, &crate::prompt::user(&text), &st.speed) {
            return Ok(crate::prompt::tidy(&t));
        }
    }
    Ok(text)
}

// ---------------------------------------------------------------- the client side (this computer uses another)

fn agent(seconds: u64) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(seconds)).build()
}

fn base(cfg: &ServiceCfg) -> String {
    let b = cfg.base_url.trim().trim_end_matches('/');
    if b.starts_with("http") {
        b.to_string()
    } else {
        format!("http://{b}")
    }
}

/// The reason given in a refusal. One without this version's mark comes from an earlier
/// QuietFlow, or from something else at that address.
fn refusal(r: ureq::Response, fallback: &str) -> String {
    let v: serde_json::Value = r.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if v["protocol"].as_u64().unwrap_or(0) < PROTOCOL {
        return NOT_QUIETFLOW.into();
    }
    v["error"].as_str().unwrap_or(fallback).to_string()
}

/// Pair with another computer: its address (host:port) and the code it shows. Returns its name and our token.
pub fn pair(address: &str, code: &str) -> Result<(String, String), String> {
    let cfg = ServiceCfg { base_url: address.to_string(), ..Default::default() };
    let post = |path: &str, msg: serde_json::Value| -> Result<serde_json::Value, String> {
        let r = agent(30).post(&format!("{}{path}", base(&cfg))).send_json(msg).map_err(|e| match e {
            ureq::Error::Status(_, r) => refusal(r, "Pairing was refused."),
            other => format!("Couldn't reach {address}: {other}"),
        })?;
        r.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or_else(|| NOT_QUIETFLOW.to_string())
    };
    let (state, hello) = pair_hello(code)?;
    let answer = post("/qf/pair/start", hello)?;
    let (sid, shared, proof) = pair_proof(state, &answer, &computer_name())?;
    let answer = post("/qf/pair/finish", proof)?;
    pair_token(&sid, &shared, &answer)
}

/// Why a request to the paired computer failed, in words for the person.
enum Failed {
    /// It said no, or the request or its answer couldn't be made or read.
    Refused(String),
    /// It couldn't be reached at all.
    Unreachable(String),
    /// The connection gave out part-way.
    Dropped(String),
}

/// Seal a request for the paired computer.
fn sealed_request(token: &str, path: &str, msg: &serde_json::Value) -> Result<Vec<u8>, String> {
    seal(&request_key(token), &request_context(path), msg.to_string().as_bytes())
}

/// Open the paired computer's reply to the request we sent.
fn sealed_reply(token: &str, path: &str, request: &[u8], reply: &[u8]) -> Result<serde_json::Value, String> {
    let plain = open(&reply_key(token), &reply_context(path, request), reply).ok_or(BAD_ANSWER)?;
    serde_json::from_slice(&plain).map_err(|_| BAD_ANSWER.to_string())
}

fn sealed_once(cfg: &ServiceCfg, path: &str, msg: &serde_json::Value, seconds: u64) -> Result<serde_json::Value, Failed> {
    let token = cfg.api_key.trim();
    let body = sealed_request(token, path, msg).map_err(Failed::Refused)?;
    let resp = agent(seconds)
        .post(&format!("{}{path}", base(cfg)))
        .set("X-QF-Key-Id", &key_id(token))
        .set("Content-Type", "application/octet-stream")
        .send_bytes(&body)
        .map_err(|e| match e {
            ureq::Error::Status(_, r) => Failed::Refused(match refusal(r, "It refused the request.") {
                why if why == NOT_QUIETFLOW => why,
                why => format!("The other computer: {why}"),
            }),
            ureq::Error::Transport(t) if matches!(t.kind(), ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Dns) => Failed::Unreachable(t.to_string()),
            other => Failed::Dropped(other.to_string()),
        })?;
    let mut buf = Vec::new();
    resp.into_reader().take(BODY_MAX as u64).read_to_end(&mut buf).map_err(|e| Failed::Dropped(e.to_string()))?;
    let v = sealed_reply(token, path, &body, &buf).map_err(Failed::Refused)?;
    match v["error"].as_str() {
        Some(e) => Err(Failed::Refused(format!("The other computer: {e}"))),
        None => Ok(v),
    }
}

/// One sealed request to the paired computer, and its sealed answer.
fn sealed_call(cfg: &ServiceCfg, path: &str, msg: &serde_json::Value) -> Result<serde_json::Value, String> {
    if cfg.api_key.trim().is_empty() {
        return Err("Pair with the other computer first (Settings → Speech).".into());
    }
    match sealed_once(cfg, path, msg, 120) {
        Ok(v) => Ok(v),
        Err(Failed::Refused(why)) => Err(why),
        Err(Failed::Unreachable(e)) => Err(format!("The other computer didn't answer: {e}")),
        // A refusal can arrive while a long recording is still being sent, and is then lost with
        // the connection. A short request finds out what the reason was.
        Err(Failed::Dropped(e)) => match sealed_once(cfg, "/qf/hello", &serde_json::json!({}), 10) {
            Err(Failed::Refused(why)) => Err(why),
            _ => Err(format!("The other computer didn't answer: {e}")),
        },
    }
}

pub fn remote_transcribe(cfg: &ServiceCfg, wav: &[u8], o: &crate::providers::SpeechOpts) -> Result<String, String> {
    let msg = serde_json::json!({
        "wav": B64.encode(wav),
        "language": o.language,
        "hint": o.hint,
        "translate": o.translate,
    });
    let v = sealed_call(cfg, "/qf/transcribe", &msg)?;
    Ok(v["text"].as_str().unwrap_or("").to_string())
}

pub fn remote_models(cfg: &ServiceCfg) -> Result<Vec<String>, String> {
    let v = sealed_call(cfg, "/qf/models", &serde_json::json!({}))?;
    Ok(v["models"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect())
}

/// Switch the other computer's speech model (remote management of the host's models).
pub fn remote_set_model(cfg: &ServiceCfg, model: &str) -> Result<(), String> {
    sealed_call(cfg, "/qf/model", &serde_json::json!({"model": model})).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::Cursor;

    thread_local! {
        /// Makes `random` fail on this thread, to check that nothing is made without it.
        pub(super) static RANDOM_FAILS: Cell<bool> = const { Cell::new(false) };
    }

    /// While this lives, the random source fails.
    struct NoRandom;

    impl NoRandom {
        fn start() -> NoRandom {
            RANDOM_FAILS.with(|f| f.set(true));
            NoRandom
        }
    }

    impl Drop for NoRandom {
        fn drop(&mut self) {
            RANDOM_FAILS.with(|f| f.set(false));
        }
    }

    fn showing(code: &str) -> Option<Pairing> {
        Some(Pairing::new(code.to_string()))
    }

    /// A whole pairing attempt by a computer that types `typed`: the computer the sharing side
    /// would save, the (name, token) the asking side ends up with, and everything that travelled.
    fn attempt(slot: &mut Option<Pairing>, typed: &str) -> Result<(PairedDevice, (String, String), String), String> {
        let (state, hello) = pair_hello(typed)?;
        let answer = pair_start(slot, hello.to_string().as_bytes())?;
        let (sid, shared, proof) = pair_proof(state, &answer, "Laptop")?;
        let (device, sealed) = pair_finish(slot, proof.to_string().as_bytes(), "192.168.1.7")?;
        let got = pair_token(&sid, &shared, &sealed)?;
        Ok((device, got, format!("{hello}{answer}{proof}{sealed}")))
    }

    fn head(method: &str, target: &str, headers: &[(&str, &str)]) -> Head {
        let mut text = format!("{method} {target} HTTP/1.1\r\n");
        for (k, v) in headers {
            text += &format!("{k}: {v}\r\n");
        }
        text += "\r\n";
        read_head(&mut Cursor::new(text.into_bytes())).unwrap()
    }

    fn sharing_with(token: &str) -> Settings {
        let device = PairedDevice { name: "Laptop".into(), token: token.into(), ..Default::default() };
        Settings { lan_server: true, api_on: true, api_token: "local-api-token".into(), paired: vec![device], ..Default::default() }
    }

    #[test]
    fn pairing_with_the_right_code_gives_both_sides_the_same_token() {
        let mut slot = showing("123456");
        let (device, (_, token), wire) = attempt(&mut slot, " 123 456 ").unwrap();
        assert_eq!(device.token, token);
        assert_eq!(token.len(), 48);
        assert_eq!(device.name, "Laptop");
        assert_eq!(device.last_ip, "192.168.1.7");
        // Neither the token nor anything it is made into travelled unprotected.
        assert!(!wire.contains(&token));
        assert!(!wire.contains(&key_id(&token)));
        // The code works once.
        assert!(slot.is_none());
        assert_eq!(attempt(&mut slot, "123456").unwrap_err(), NO_CODE);
    }

    #[test]
    fn a_wrong_code_gives_no_computer_and_no_token() {
        let mut slot = showing("123456");
        let (state, hello) = pair_hello("654321").unwrap();
        let answer = pair_start(&mut slot, hello.to_string().as_bytes()).unwrap();
        let (_, shared, proof) = pair_proof(state, &answer, "Stranger").unwrap();
        // The two sides ended up with different keys.
        assert_ne!(slot.as_ref().unwrap().waiting[0].1, shared);
        // No computer to save and no token, sealed or not, comes back.
        assert_eq!(pair_finish(&mut slot, proof.to_string().as_bytes(), "10.0.0.9").unwrap_err(), WRONG_CODE);
        // It counted as one wrong try, and that exchange can't be tried again.
        assert_eq!(slot.as_ref().unwrap().failed, 1);
        assert!(slot.as_ref().unwrap().waiting.is_empty());
        assert_eq!(pair_finish(&mut slot, proof.to_string().as_bytes(), "10.0.0.9").unwrap_err(), PAIR_INTERRUPTED);
        assert_eq!(slot.as_ref().unwrap().failed, 1);
        // A proof that is missing or isn't one counts the same.
        let (_, hello) = pair_hello("123456").unwrap();
        let answer = pair_start(&mut slot, hello.to_string().as_bytes()).unwrap();
        let empty = serde_json::json!({"sid": answer["sid"], "proof": ""});
        assert_eq!(pair_finish(&mut slot, empty.to_string().as_bytes(), "10.0.0.9").unwrap_err(), WRONG_CODE);
        assert_eq!(slot.as_ref().unwrap().failed, 2);
        // The right code still works afterwards.
        assert!(attempt(&mut slot, "123456").is_ok());
    }

    #[test]
    fn a_computer_that_does_not_know_the_code_cannot_pass_as_the_sharing_one() {
        // The asking computer has the right code; the one answering only guesses.
        let mut guesser = showing("000000");
        let (state, hello) = pair_hello("123456").unwrap();
        let answer = pair_start(&mut guesser, hello.to_string().as_bytes()).unwrap();
        let (sid, shared, proof) = pair_proof(state, &answer, "Laptop").unwrap();
        // It can't read the proof…
        let its_key = guesser.as_ref().unwrap().waiting[0].1;
        assert_ne!(its_key, shared);
        assert!(open(&confirm_key(&its_key), sid.as_bytes(), &from_b64(&proof["proof"]).unwrap()).is_none());
        // …and a token it seals with its own key is turned down.
        let forged = seal(&token_key(&its_key), sid.as_bytes(), br#"{"token":"made-up","name":"Desk"}"#).unwrap();
        assert_eq!(pair_token(&sid, &shared, &serde_json::json!({"sealed": B64.encode(forged)})).unwrap_err(), NOT_PROVEN);
    }

    #[test]
    fn five_wrong_codes_cancel_the_code() {
        let mut slot = showing("123456");
        for tries in 1..=4 {
            assert_eq!(attempt(&mut slot, "111111").unwrap_err(), WRONG_CODE);
            assert_eq!(slot.as_ref().unwrap().failed, tries);
        }
        assert_eq!(attempt(&mut slot, "111111").unwrap_err(), TOO_MANY_TRIES);
        assert!(slot.is_none());
        // Even the right code is no use now.
        assert_eq!(attempt(&mut slot, "123456").unwrap_err(), NO_CODE);

        // Four wrong tries leave the code usable.
        let mut slot = showing("123456");
        for _ in 0..4 {
            assert!(attempt(&mut slot, "222222").is_err());
        }
        assert!(attempt(&mut slot, "123456").is_ok());
    }

    #[test]
    fn exchanges_that_never_finish_are_not_wrong_tries_and_stay_few() {
        let mut slot = showing("123456");
        for _ in 0..PAIRING_WAITING + 5 {
            let (_, hello) = pair_hello("999999").unwrap();
            pair_start(&mut slot, hello.to_string().as_bytes()).unwrap();
        }
        assert_eq!(slot.as_ref().unwrap().waiting.len(), PAIRING_WAITING);
        assert_eq!(slot.as_ref().unwrap().failed, 0);
        // Messages that aren't an exchange message are turned away.
        assert_eq!(pair_start(&mut slot, br#"{"msg":"AAAA"}"#).unwrap_err(), PAIR_DAMAGED);
        assert_eq!(pair_start(&mut slot, b"not json").unwrap_err(), PAIR_DAMAGED);
    }

    #[test]
    fn a_code_past_its_time_is_refused() {
        let mut slot = showing("123456");
        slot.as_mut().unwrap().until = Instant::now();
        assert_eq!(attempt(&mut slot, "123456").unwrap_err(), NO_CODE);
        assert!(slot.is_none());
    }

    /// The one test that uses the pairing code on show and real connections (on this computer
    /// only): the sharing side answers with `handle`, the asking side is the code the app uses.
    #[test]
    fn two_computers_pair_and_talk_over_a_connection() {
        let settings = Settings { lan_server: true, ..Default::default() };
        // A locked store is never written to disk.
        let store = Arc::new(Mutex::new(Store { locked: true, settings, ..Default::default() }));
        let live = Arc::new(Mutex::new(Live::default()));
        let (tx, _rx) = std::sync::mpsc::channel();
        let tx: CmdTarget = Arc::new(Mutex::new(tx));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (s2, l2) = (store.clone(), live.clone());
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let (s3, l3, t3) = (s2.clone(), l2.clone(), tx.clone());
                std::thread::spawn(move || {
                    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
                    handle(s, &s3, &l3, &t3);
                });
            }
        });
        let paired = || store.lock().unwrap().settings.paired.clone();
        let other = |code: &str| if code == "000000" { "111111" } else { "000000" };

        // The code on show.
        let code = new_pairing_code().unwrap();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
        let (shown, left) = pairing_code().unwrap();
        assert_eq!(shown, code);
        assert!(left <= PAIRING_MINUTES * 60);

        // A wrong code pairs nothing; the right one then does, once.
        assert_eq!(pair(&address, other(&code)).unwrap_err(), WRONG_CODE);
        assert!(paired().is_empty());
        let (name, token) = pair(&address, &code).unwrap();
        assert_eq!(name, computer_name());
        assert_eq!(paired().len(), 1);
        assert_eq!(paired()[0].token, token);
        assert_eq!(paired()[0].name, computer_name());
        assert!(pairing_code().is_none());
        assert_eq!(pair(&address, &code).unwrap_err(), NO_CODE);

        // Sealed requests, a short one and one far longer than a pairing message.
        let cfg = ServiceCfg { base_url: address.clone(), api_key: token.clone(), ..Default::default() };
        assert_eq!(sealed_call(&cfg, "/qf/hello", &serde_json::json!({})).unwrap()["name"], computer_name());
        let long = serde_json::json!({"filler": "x".repeat(2_000_000)});
        assert_eq!(sealed_call(&cfg, "/qf/hello", &long).unwrap()["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(sealed_call(&cfg, "/qf/nothing", &serde_json::json!({})).unwrap_err(), "The other computer: No such route");
        assert_eq!(paired()[0].requests, 3);

        // A computer that isn't paired is told so, also when it was in the middle of a long request.
        let stranger = ServiceCfg { api_key: new_token().unwrap(), ..cfg.clone() };
        let not_paired = format!("The other computer: {NOT_PAIRED}");
        assert_eq!(sealed_call(&stranger, "/qf/hello", &serde_json::json!({})).unwrap_err(), not_paired);
        assert_eq!(sealed_call(&stranger, "/qf/transcribe", &long).unwrap_err(), not_paired);
        assert_eq!(paired()[0].requests, 3);

        // The earlier way of pairing (the code sent as it is) gets the advice to update.
        let earlier = agent(10).post(&format!("http://{address}/qf/pair")).send_json(serde_json::json!({"code": code, "name": "Earlier"}));
        let Err(ureq::Error::Status(400, r)) = earlier else { panic!("the earlier pairing wasn't refused") };
        assert_eq!(r.into_json::<serde_json::Value>().unwrap()["error"], UPDATE_BOTH);
        assert_eq!(paired().len(), 1);

        // The local API still answers a program on this computer that has its token, and no other.
        {
            let mut sto = store.lock().unwrap();
            sto.settings.api_on = true;
            sto.settings.api_token = "local-api-token".into();
        }
        let status = |token: &str| agent(10).get(&format!("http://{address}/status")).set("Authorization", &format!("Bearer {token}")).call();
        assert_eq!(status("local-api-token").unwrap().into_json::<serde_json::Value>().unwrap()["version"], env!("CARGO_PKG_VERSION"));
        for wrong in ["wrong", token.as_str()] {
            let Err(ureq::Error::Status(401, r)) = status(wrong) else { panic!("a wrong token was accepted") };
            assert_eq!(r.into_json::<serde_json::Value>().unwrap()["error"], NO_TOKEN);
        }

        // Five wrong codes cancel a new code, and the person sharing is told.
        let code = new_pairing_code().unwrap();
        for _ in 0..4 {
            assert_eq!(pair(&address, other(&code)).unwrap_err(), WRONG_CODE);
        }
        assert_eq!(pair(&address, other(&code)).unwrap_err(), TOO_MANY_TRIES);
        assert!(pairing_code().is_none());
        assert_eq!(pair(&address, &code).unwrap_err(), NO_CODE);
        assert!(live.lock().unwrap().toasts.iter().any(|t| t.text.contains("cancelled after 5 wrong tries")));
        assert_eq!(paired().len(), 1);

        // Sharing switched off: the paired computer gets no answer either.
        store.lock().unwrap().settings.lan_server = false;
        assert_eq!(sealed_call(&cfg, "/qf/hello", &serde_json::json!({})).unwrap_err(), format!("The other computer: {NOT_SHARING}"));
    }

    #[test]
    fn nothing_secret_is_made_when_the_random_source_fails() {
        // An exchange that got as far as the proof while random numbers still worked.
        let mut slot = showing("123456");
        let (state, hello) = pair_hello("123456").unwrap();
        let answer = pair_start(&mut slot, hello.to_string().as_bytes()).unwrap();
        let (_, _, proof) = pair_proof(state, &answer, "Laptop").unwrap();
        let request = sealed_request("token", "/qf/hello", &serde_json::json!({})).unwrap();

        let off = NoRandom::start();
        assert_eq!(new_pairing_code().unwrap_err(), NO_RANDOM);
        assert_eq!(random_code().unwrap_err(), NO_RANDOM);
        assert_eq!(new_token().unwrap_err(), NO_RANDOM);
        assert_eq!(seal(&[7u8; 32], b"", b"hello").unwrap_err(), NO_RANDOM);
        assert_eq!(sealed_request("token", "/qf/hello", &serde_json::json!({})).unwrap_err(), NO_RANDOM);
        assert_eq!(pair_hello("123456").err().unwrap(), NO_RANDOM);
        let mut other = showing("123456");
        assert_eq!(pair_start(&mut other, hello.to_string().as_bytes()).unwrap_err(), NO_RANDOM);
        assert!(other.as_ref().unwrap().waiting.is_empty());
        // A right proof, but no token can be made: no computer is saved and the code stays.
        assert_eq!(pair_finish(&mut slot, proof.to_string().as_bytes(), "192.168.1.7").unwrap_err(), NO_RANDOM);
        assert_eq!(slot.as_ref().unwrap().failed, 0);
        // A request that opens gets no answer rather than one sealed without random bytes.
        assert_eq!(answer_sealed("token", "/qf/hello", &request, |v| v).unwrap_err(), (500, NO_RANDOM.to_string()));
        drop(off);
        assert!(attempt(&mut slot, "123456").is_ok());
    }

    #[test]
    fn a_sealed_request_and_its_reply_round_trip() {
        let token = new_token().unwrap();
        let msg = serde_json::json!({"wav": "UklGRg==", "language": "en"});
        let request = sealed_request(&token, "/qf/transcribe", &msg).unwrap();
        // What travels holds neither the token nor the text.
        assert!(!String::from_utf8_lossy(&request).contains("UklGRg"));
        let mut got = serde_json::Value::Null;
        let reply = answer_sealed(&token, "/qf/transcribe", &request, |v| {
            got = v;
            serde_json::json!({"text": "hello there"})
        })
        .unwrap();
        assert_eq!(got, msg);
        assert!(!String::from_utf8_lossy(&reply).contains("hello there"));
        assert_eq!(sealed_reply(&token, "/qf/transcribe", &request, &reply).unwrap()["text"], "hello there");
        // The key id names the token without giving it away.
        assert_eq!(key_id(&token).len(), 16);
        assert!(!token.contains(&key_id(&token)));
        assert_eq!(key_id(&token), key_id(&token));
        assert_ne!(key_id(&token), key_id("another token"));
    }

    #[test]
    fn a_changed_or_wrong_key_body_is_rejected() {
        let (token, other) = (new_token().unwrap(), new_token().unwrap());
        let request = sealed_request(&token, "/qf/model", &serde_json::json!({"model": "small"})).unwrap();
        let refused = |token: &str, path: &str, body: &[u8]| {
            let mut worked = false;
            let r = answer_sealed(token, path, body, |_| {
                worked = true;
                serde_json::json!({})
            });
            assert!(!worked, "no work may be done for a body that doesn't open");
            r.unwrap_err()
        };
        // Sealed with another computer's key.
        assert_eq!(refused(&other, "/qf/model", &request), (401, WRONG_PAIRING.to_string()));
        // One bit changed anywhere: the random bytes, the text, the check.
        for at in [0, NONCE, request.len() - 1] {
            let mut changed = request.clone();
            changed[at] ^= 1;
            assert_eq!(refused(&token, "/qf/model", &changed).0, 401);
        }
        // Cut short, empty, or sent to another route.
        assert_eq!(refused(&token, "/qf/model", &request[..request.len() - 1]).0, 401);
        assert_eq!(refused(&token, "/qf/model", b"").0, 401);
        assert_eq!(refused(&token, "/qf/transcribe", &request).0, 401);
        // A request is not accepted as a reply, nor the token itself as a body.
        assert!(sealed_reply(&token, "/qf/model", &request, &request).is_err());
        assert_eq!(refused(&token, "/qf/model", token.as_bytes()).0, 401);

        // Replies: one for another request, a changed one, or one sealed with another key.
        let reply = answer_sealed(&token, "/qf/model", &request, |_| serde_json::json!({"ok": true})).unwrap();
        assert!(sealed_reply(&token, "/qf/model", &request, &reply).is_ok());
        let later = sealed_request(&token, "/qf/model", &serde_json::json!({"model": "small"})).unwrap();
        assert!(sealed_reply(&token, "/qf/model", &later, &reply).is_err());
        let mut changed = reply.clone();
        changed[NONCE + 2] ^= 0x80;
        assert!(sealed_reply(&token, "/qf/model", &request, &changed).is_err());
        assert!(sealed_reply(&other, "/qf/model", &request, &reply).is_err());
    }

    #[test]
    fn a_token_from_another_computer_is_refused() {
        let st = sharing_with("paired-token");
        let (far, near) = (false, true);
        // A paired computer's token, or the local API's, sent as it is from elsewhere.
        for token in ["paired-token", "local-api-token"] {
            let bearer = format!("Bearer {token}");
            for h in [head("POST", "/qf/transcribe", &[("Authorization", &bearer)]), head("GET", "/status", &[("Authorization", &bearer)]), head("GET", &format!("/status?token={token}"), &[])] {
                let Err((code, why)) = caller(&h, far, &st) else { panic!("accepted") };
                assert_eq!((code, why), (401, UPDATE_BOTH));
                assert!(why.contains("Both computers need the newest version"));
            }
        }
        // The earlier way of pairing, and a request with nothing at all.
        assert!(matches!(caller(&head("POST", "/qf/pair", &[]), far, &st), Err((400, UPDATE_BOTH))));
        assert!(matches!(caller(&head("GET", "/status", &[]), far, &st), Err((401, PAIR_FIRST))));

        // On this computer the local API token still works; a paired computer's token doesn't.
        assert!(matches!(caller(&head("GET", "/status", &[("Authorization", "Bearer local-api-token")]), near, &st), Ok(Caller::Local)));
        assert!(matches!(caller(&head("GET", "/status?token=local-api-token", &[]), near, &st), Ok(Caller::Local)));
        assert!(matches!(caller(&head("GET", "/status", &[("Authorization", "Bearer paired-token")]), near, &st), Err((401, NO_TOKEN))));
        assert!(matches!(caller(&head("GET", "/status", &[("Authorization", "Bearer ")]), near, &st), Err((401, NO_TOKEN))));
        let api_off = Settings { api_on: false, ..st.clone() };
        assert!(matches!(caller(&head("GET", "/status", &[("Authorization", "Bearer local-api-token")]), near, &api_off), Err((401, NO_TOKEN))));

        // A paired computer is known by its key id, from anywhere, while sharing is on.
        let id = key_id("paired-token");
        assert!(matches!(caller(&head("POST", "/qf/transcribe", &[("X-QF-Key-Id", &id)]), far, &st), Ok(Caller::Paired(d)) if d.token == "paired-token"));
        assert!(matches!(caller(&head("POST", "/qf/transcribe", &[("X-QF-Key-Id", "0123456789abcdef")]), far, &st), Err((401, NOT_PAIRED))));
        assert!(matches!(caller(&head("POST", "/qf/pair/start", &[]), far, &st), Ok(Caller::Pairing)));
        for off in [Settings { lan_server: false, ..st.clone() }, Settings { lockdown: true, ..st.clone() }] {
            assert!(matches!(caller(&head("POST", "/qf/transcribe", &[("X-QF-Key-Id", &id)]), far, &off), Err((401, NOT_SHARING))));
            assert!(matches!(caller(&head("POST", "/qf/pair/start", &[]), far, &off), Err((401, NOT_SHARING))));
        }
        // A token that was wiped, or is all zeros, opens nothing.
        let zeros = "0".repeat(48);
        for unsound in ["", zeros.as_str()] {
            let st = Settings { api_token: unsound.into(), ..sharing_with(unsound) };
            assert!(matches!(caller(&head("POST", "/qf/hello", &[("X-QF-Key-Id", &key_id(unsound))]), far, &st), Err((401, NOT_PAIRED))));
            assert!(matches!(caller(&head("GET", "/status", &[("Authorization", &format!("Bearer {unsound}"))]), near, &st), Err((401, NO_TOKEN))));
        }
    }

    #[test]
    fn the_body_allowed_is_settled_before_any_of_it_is_read() {
        let st = sharing_with("paired-token");
        let id = key_id("paired-token");
        let big = (BODY_MAX).to_string();
        let too_big = (BODY_MAX + 1).to_string();
        // A sender not known yet may send a pairing message and no more.
        assert!(matches!(admit(&head("POST", "/qf/pair/start", &[("Content-Length", "300")]), false, &st), Ok((Caller::Pairing, 300))));
        assert!(matches!(admit(&head("POST", "/qf/pair/finish", &[("Content-Length", "4097")]), false, &st), Err((400, TOO_BIG))));
        // Unknown senders are turned away whatever length they announce.
        assert!(matches!(admit(&head("POST", "/qf/transcribe", &[("Content-Length", &big)]), false, &st), Err((401, PAIR_FIRST))));
        assert!(matches!(admit(&head("POST", "/qf/transcribe", &[("Content-Length", &big), ("X-QF-Key-Id", "0123456789abcdef")]), false, &st), Err((401, NOT_PAIRED))));
        assert!(matches!(admit(&head("POST", "/transcribe", &[("Content-Length", &big), ("Authorization", "Bearer wrong")]), true, &st), Err((401, NO_TOKEN))));
        // Known senders may send a recording, up to the limit.
        assert!(matches!(admit(&head("POST", "/qf/transcribe", &[("Content-Length", &big), ("X-QF-Key-Id", &id)]), false, &st), Ok((Caller::Paired(_), BODY_MAX))));
        assert!(matches!(admit(&head("POST", "/qf/transcribe", &[("Content-Length", &too_big), ("X-QF-Key-Id", &id)]), false, &st), Err((400, TOO_BIG))));
        assert!(matches!(admit(&head("POST", "/transcribe", &[("Content-Length", &big), ("Authorization", "Bearer local-api-token")]), true, &st), Ok((Caller::Local, BODY_MAX))));

        // The first lines are read under a limit; a request cut off before its empty line is dropped.
        let long = format!("GET /status HTTP/1.1\r\nX-Filler: {}\r\n\r\n", "a".repeat(HEAD_MAX as usize));
        assert!(read_head(&mut BufReader::new(Cursor::new(long.into_bytes()).take(HEAD_MAX))).is_none());
        assert!(read_head(&mut Cursor::new(b"GET /status HTTP/1.1\r\nHost: x\r\n".to_vec())).is_none());
        // The body is exactly what was announced: no more is read, and less is not accepted.
        let mut r = Cursor::new(b"abcdef".to_vec());
        assert_eq!(read_body(&mut r, 4).unwrap(), b"abcd");
        assert_eq!(r.position(), 4);
        assert!(read_body(&mut Cursor::new(b"ab".to_vec()), 4).is_none());
    }

    #[test]
    fn other_computers_can_connect_only_while_sharing_is_on() {
        let off = Settings::default();
        assert_eq!(wanted(&off), None);
        let api = Settings { api_on: true, ..Settings::default() };
        assert_eq!(wanted(&api), Some((api.api_port, false)));
        let sharing = Settings { lan_server: true, ..Settings::default() };
        assert_eq!(wanted(&sharing), Some((sharing.api_port, true)));
        // Lockdown wins over sharing.
        assert_eq!(wanted(&Settings { lockdown: true, ..sharing.clone() }), None);
        assert_eq!(wanted(&Settings { lockdown: true, api_on: true, ..sharing }), Some((api.api_port, false)));
        assert!(listen_addr(47811, false).ip().is_loopback());
        assert!(listen_addr(47811, true).ip().is_unspecified());
    }

    #[test]
    fn secrets_are_compared_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
        assert!(!same(b"", b"a"));
    }

    #[test]
    fn reads_a_multipart_file() {
        let body = b"--XX\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-1\r\n--XX\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n--XX--\r\n".to_vec();
        assert_eq!(multipart_file(Some("multipart/form-data; boundary=XX"), &body).unwrap(), b"RIFFdata");
    }
}

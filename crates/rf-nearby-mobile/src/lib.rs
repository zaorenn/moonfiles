//! Ay Köprüsü on the phone: the same Ferry core as MoonFiles (`rf-nearby`: mDNS, QUIC, pinned certificates, pairing with a
//! six-digit code) behind four calls that carry JSON, so the app's side is a few lines in any language:
//!
//! * `start(state_dir, name, inbox, os)`: `""` or the reason it could not start;
//! * `call(json)`: one request (`{"do":"pair","peer":"…"}`), answered at once (`{"ok":true,…}` / `{"ok":false,"error":"…"}`);
//! * `next(timeout_ms)`: the next event (`{"ev":"code","peer":"…","code":"123456"}`) or nothing when none came in that time;
//! * `stop()`.
//!
//! The Android app calls them through JNI (`jni.rs`); iOS will through C. Nothing is kept here but the running core and the
//! events not taken yet (at most [`QUEUE`]; the oldest progress reports go first when the app is not reading).

mod c;
mod jni;

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rf_nearby::{BridgeMsg, Config, LinkKind, Nearby, NearbyListener, NetStatus, Offer, Peer, RemoteEvent, SpeedResult, TransferResult, Visibility};
use serde_json::{Value, json};

/// Events kept for the app at most.
pub const QUEUE: usize = 512;

#[derive(Default)]
struct Events {
    list: Mutex<VecDeque<Value>>,
    ready: Condvar,
}

impl Events {
    fn push(&self, v: Value) {
        let mut l = self.list.lock().unwrap_or_else(|e| e.into_inner());
        if l.len() >= QUEUE {
            // a progress report is the one that may be lost: a newer one says more
            match l.iter().position(|e| e["ev"] == "progress") {
                Some(i) => {
                    l.remove(i);
                }
                None => {
                    l.pop_front();
                }
            }
        }
        l.push_back(v);
        self.ready.notify_one();
    }

    fn next(&self, timeout: Duration) -> Option<Value> {
        let end = Instant::now() + timeout;
        let mut l = self.list.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(v) = l.pop_front() {
                return Some(v);
            }
            let left = end.checked_duration_since(Instant::now())?;
            l = self.ready.wait_timeout(l, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

fn peer_json(p: &Peer) -> Value {
    json!({ "id": p.id, "name": p.name, "os": p.os, "trusted": p.trusted, "rtt": p.rtt_ms, "bps": p.estimate_bps })
}

fn offer_json(ev: &str, o: &Offer) -> Value {
    json!({ "ev": ev, "offer": o.id, "transfer": o.transfer, "from": o.from_id, "name": o.from_name, "os": o.from_os,
            "trusted": o.trusted, "names": o.names, "files": o.file_count, "bytes": o.total_bytes })
}

struct Listener(Arc<Events>);

impl NearbyListener for Listener {
    fn peers_changed(&self, peers: Vec<Peer>) {
        self.0.push(json!({ "ev": "peers", "peers": peers.iter().map(peer_json).collect::<Vec<_>>() }));
    }
    fn offer(&self, offer: Offer) {
        self.0.push(offer_json("offer", &offer));
    }
    fn receiving(&self, offer: Offer) {
        self.0.push(offer_json("receiving", &offer));
    }
    fn progress(&self, transfer: u64, done: u64, total: u64) {
        self.0.push(json!({ "ev": "progress", "transfer": transfer, "done": done, "total": total }));
    }
    fn finished(&self, transfer: u64, r: TransferResult) {
        self.0.push(json!({ "ev": "finished", "transfer": transfer, "ok": r.ok, "cancelled": r.cancelled, "error": r.error, "paths": r.paths }));
    }
    fn pairing_code(&self, peer: String, code: String) {
        self.0.push(json!({ "ev": "code", "peer": peer, "code": code }));
    }
    fn paired(&self, peer: String, ok: bool) {
        self.0.push(json!({ "ev": "paired", "peer": peer, "ok": ok }));
    }
    fn visibility_changed(&self, v: Visibility) {
        self.0.push(json!({ "ev": "visibility", "is": vis_word(v) }));
    }
    fn speed_measured(&self, peer: String, r: SpeedResult) {
        self.0.push(json!({ "ev": "speed", "peer": peer, "ok": r.ok, "up": r.up_bps, "down": r.down_bps, "rtt": r.rtt_ms }));
    }
    fn status(&self, s: NetStatus) {
        let v = match s {
            NetStatus::Ready => json!({ "ev": "status", "ready": true }),
            NetStatus::DiscoveryUnavailable { reason } => json!({ "ev": "status", "ready": false, "reason": reason }),
        };
        self.0.push(v);
    }
    fn bridge(&self, peer: String, name: String, msg: BridgeMsg) {
        self.0.push(json!({ "ev": "bridge", "peer": peer, "name": name, "msg": msg }));
    }
    fn remote(&self, peer: String, event: RemoteEvent) {
        self.0.push(json!({ "ev": "remote", "peer": peer, "event": event }));
    }
    fn remote_over(&self, peer: String, error: Option<String>) {
        self.0.push(json!({ "ev": "remote_over", "peer": peer, "error": error }));
    }
    fn bridge_sent(&self, id: u64, peer: String, error: Option<String>) {
        self.0.push(json!({ "ev": "bridge_sent", "id": id, "peer": peer, "error": error }));
    }
}

fn vis_word(v: Visibility) -> &'static str {
    match v {
        Visibility::Off => "off",
        Visibility::Trusted => "trusted",
        Visibility::Everyone => "everyone",
    }
}

/// One running core with its events.
pub struct Core {
    nearby: Arc<Nearby>,
    events: Arc<Events>,
}

impl Core {
    pub fn start(config: Config) -> Result<Core, String> {
        let events = Arc::new(Events::default());
        let nearby = Nearby::start(config, Arc::new(Listener(events.clone()))).map_err(|e| e.to_string())?;
        Ok(Core { nearby, events })
    }

    /// The next event, or `None` when none came within `timeout`.
    pub fn next(&self, timeout: Duration) -> Option<Value> {
        self.events.next(timeout)
    }

    /// One request; the answer is `{"ok":true,…}` or `{"ok":false,"error":"…"}`.
    pub fn call(&self, req: &Value) -> Value {
        match self.answer(req) {
            Ok(Value::Object(mut m)) => {
                m.insert("ok".into(), true.into());
                Value::Object(m)
            }
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        }
    }

    fn answer(&self, req: &Value) -> Result<Value, String> {
        let s = |k: &str| req.get(k).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("\"{k}\" is missing"));
        let n = |k: &str| req.get(k).and_then(Value::as_u64).ok_or_else(|| format!("\"{k}\" is missing"));
        let nb = &self.nearby;
        let e = |e: rf_nearby::NearbyError| e.to_string();
        Ok(match req.get("do").and_then(Value::as_str).unwrap_or_default() {
            "me" => json!({ "id": nb.id(), "fingerprint": nb.fingerprint(), "port": nb.port(), "visibility": vis_word(nb.visibility()) }),
            "peers" => json!({ "peers": nb.peers().iter().map(peer_json).collect::<Vec<_>>() }),
            "trusted" => json!({ "peers": nb.trusted().iter().map(peer_json).collect::<Vec<_>>() }),
            "refresh" => {
                nb.refresh();
                Value::Null
            }
            "visibility" => {
                nb.set_visibility(match s("is")?.as_str() {
                    "off" => Visibility::Off,
                    "everyone" => Visibility::Everyone,
                    _ => Visibility::Trusted,
                });
                Value::Null
            }
            "link" => {
                let kind = match s("kind")?.as_str() {
                    "wifi" => LinkKind::Wifi,
                    "ethernet" => LinkKind::Ethernet,
                    "other" => LinkKind::Other,
                    _ => LinkKind::Unknown,
                };
                nb.set_link(kind, req.get("mbps").and_then(Value::as_u64).unwrap_or(0) as u32);
                Value::Null
            }
            "pair" => match req.get("address").and_then(Value::as_str) {
                Some(a) => nb.pair_with_address(a.into(), s("peer")?).map(|_| Value::Null).map_err(e)?,
                None => nb.pair(s("peer")?).map(|_| Value::Null).map_err(e)?,
            },
            "confirm" => {
                nb.confirm_pairing(s("peer")?, req.get("yes").and_then(Value::as_bool).unwrap_or(false));
                Value::Null
            }
            "forget" => nb.forget(s("peer")?).map(|_| Value::Null).map_err(e)?,
            "send" => {
                let paths: Vec<String> = req.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect()).unwrap_or_default();
                if paths.is_empty() {
                    return Err("nothing to send".into());
                }
                let id = match req.get("address").and_then(Value::as_str) {
                    Some(a) => nb.send_to_address(a.into(), paths).map_err(e)?,
                    None => nb.send(s("peer")?, paths).map_err(e)?,
                };
                json!({ "transfer": id })
            }
            "accept" => {
                nb.accept(n("offer")?, s("dir")?);
                Value::Null
            }
            "reject" => {
                nb.reject(n("offer")?);
                Value::Null
            }
            "cancel" => {
                nb.cancel(n("transfer")?);
                Value::Null
            }
            "bridge" => {
                let msg: BridgeMsg = serde_json::from_value(req.get("msg").cloned().unwrap_or_default()).map_err(|e| format!("not a word: {e}"))?;
                let id = match req.get("address").and_then(Value::as_str) {
                    Some(a) => nb.bridge_to_address(a.into(), s("peer")?, msg).map_err(e)?,
                    None => nb.bridge(s("peer")?, msg).map_err(e)?,
                };
                json!({ "id": id })
            }
            // the phone as a touchpad and keyboard: one connection, opened by the first event
            "remote" => {
                let event: RemoteEvent = serde_json::from_value(req.get("event").cloned().unwrap_or_default()).map_err(|e| format!("not an event: {e}"))?;
                nb.remote(s("peer")?, event).map(|_| Value::Null).map_err(e)?
            }
            "remote_close" => {
                nb.remote_close(&s("peer")?);
                Value::Null
            }
            // whether paired devices may move this one's pointer and type on it (a computer's side)
            "allow_remote" => {
                nb.set_remote(req.get("is").and_then(Value::as_bool).unwrap_or(false));
                Value::Null
            }
            // "I am here" to every paired device (the network changed, or the app came to the front)
            "hello" => {
                nb.hello_all();
                Value::Null
            }
            "speed" => json!({ "id": nb.measure_speed(s("peer")?).map_err(e)? }),
            other => return Err(format!("no request \"{other}\"")),
        })
    }

    pub fn stop(&self) {
        self.nearby.stop();
    }
}

/// What the PC's QR code carries: `foolmoon://pair?a=<address>&id=<device id>&n=<name>`. The phone's camera opens the app with it;
/// the app asks to pair with that address (and the six digits are compared on both screens as always). Pure.
pub fn pair_link(link: &str) -> Option<(String, String, String)> {
    let q = link.strip_prefix("foolmoon://pair?")?;
    let (mut a, mut id, mut n) = (None, None, String::new());
    for part in q.split('&') {
        let (k, v) = part.split_once('=')?;
        let v = unescape(v)?;
        match k {
            "a" => a = Some(v),
            "id" => id = Some(v),
            "n" => n = v,
            _ => {}
        }
    }
    let a = a?;
    // an address in the user's own network and a port, nothing else: the code, or a link on a web page, could be anybody's
    if !at_home(a.parse::<std::net::SocketAddr>().ok()?.ip()) {
        return None;
    }
    let id = id.filter(|i| !i.is_empty() && i.len() <= 128 && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))?;
    Some((a, id, n.chars().take(64).collect()))
}

/// An address no one outside can have: a home network's, a cable's between two devices, or a private network's of the user's own. Pure.
fn at_home(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v) => v.is_private() || v.is_link_local() || (v.octets()[0] == 100 && v.octets()[1] & 0xc0 == 64),
        std::net::IpAddr::V6(v) => v.segments()[0] & 0xfe00 == 0xfc00 || v.segments()[0] & 0xffc0 == 0xfe80,
    }
}

/// The text of a QR code in a picture given as brightness, a byte a pixel and `stride` bytes a row. Pure.
pub fn read_qr(luma: &[u8], width: usize, height: usize, stride: usize) -> Option<String> {
    // (the last row may be without its padding)
    if stride < width || luma.len() < stride.checked_mul(height.checked_sub(1)?)?.checked_add(width)? {
        return None;
    }
    let mut picture = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| luma[y * stride + x]);
    picture.detect_grids().iter().find_map(|g| g.decode().ok().map(|(_, text)| text))
}

fn unescape(v: &str) -> Option<String> {
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                out.push(u8::from_str_radix(v.get(i + 1..i + 3)?, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(dir: &std::path::Path, name: &str, os: &str) -> Config {
        Config {
            name: name.into(),
            os: os.into(),
            state_dir: dir.join("state").to_string_lossy().into_owned(),
            inbox: dir.join("inbox").to_string_lossy().into_owned(),
            auto_accept_trusted: false,
            port: 0,
            discovery: false,
            everyone_minutes: 0,
            local_only: true,
        }
    }

    fn wait(core: &Core, ev: &str) -> Value {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Some(v) = core.next(Duration::from_millis(200))
                && v["ev"] == ev
            {
                return v;
            }
        }
        panic!("no \"{ev}\" event");
    }

    #[test]
    fn a_phone_pairs_by_the_six_digits_and_then_its_battery_reaches_the_pc() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let pc = Core::start(config(a.path(), "PC", "windows")).unwrap();
        let phone = Core::start(config(b.path(), "Pixel", "android")).unwrap();
        pc.call(&json!({ "do": "visibility", "is": "everyone" }));
        let me = pc.call(&json!({ "do": "me" }));
        let address = format!("127.0.0.1:{}", me["port"]);
        let pc_id = me["id"].as_str().unwrap().to_string();

        // before pairing a word is not taken
        let r = phone.call(&json!({ "do": "bridge", "peer": pc_id, "address": address, "msg": { "type": "battery", "percent": 50, "charging": false } }));
        assert_eq!(r["ok"], true, "{r}");
        let sent = wait(&phone, "bridge_sent");
        assert!(sent["error"].is_string(), "{sent}");

        assert_eq!(phone.call(&json!({ "do": "pair", "peer": pc_id, "address": address }))["ok"], true);
        let on_phone = wait(&phone, "code");
        let on_pc = wait(&pc, "code");
        assert_eq!(on_phone["code"], on_pc["code"], "both screens show the same six digits");
        assert_eq!(on_phone["code"].as_str().unwrap().len(), 6);
        pc.call(&json!({ "do": "confirm", "peer": on_pc["peer"], "yes": true }));
        phone.call(&json!({ "do": "confirm", "peer": pc_id, "yes": true }));
        assert_eq!(wait(&phone, "paired")["ok"], true);

        phone.call(&json!({ "do": "bridge", "peer": pc_id, "address": address, "msg": { "type": "battery", "percent": 64, "charging": true } }));
        let heard = wait(&pc, "bridge");
        assert_eq!(heard["name"], "Pixel");
        assert_eq!(heard["msg"], json!({ "type": "battery", "percent": 64, "charging": true }));
        assert_eq!(phone.call(&json!({ "do": "fly" }))["ok"], false);
        pc.stop();
        phone.stop();
    }

    #[test]
    fn the_pcs_code_is_read_from_a_camera_picture() {
        let link = "foolmoon://pair?a=192.168.1.20%3A5555&id=abcdef0123456789&n=Masa%20%C3%BCst%C3%BC";
        let code = qrcode::QrCode::new(link.as_bytes()).unwrap();
        let (n, colors) = (code.width(), code.to_colors());
        // four pixels a module, off the middle of a grey picture whose rows are padded, as a camera's are
        let (w, h, stride, m) = (640usize, 480usize, 704usize, 6usize);
        let mut luma = vec![150u8; stride * h];
        for y in 0..n * m + 48 {
            for x in 0..n * m + 48 {
                let (cx, cy) = (x.wrapping_sub(24) / m, y.wrapping_sub(24) / m);
                let dark = x >= 24 && y >= 24 && cx < n && cy < n && colors[cy * n + cx] == qrcode::Color::Dark;
                luma[(y + 60) * stride + x + 170] = if dark { 40 } else { 225 };
            }
        }
        assert_eq!(read_qr(&luma, w, h, stride).as_deref(), Some(link));
        assert_eq!(read_qr(&vec![128; stride * h], w, h, stride), None);
        assert_eq!(read_qr(&[0; 10], w, h, stride), None, "a picture cut short is no picture");
    }

    #[test]
    fn a_qr_link_gives_an_address_and_an_id_and_nothing_else() {
        assert_eq!(
            pair_link("foolmoon://pair?a=192.168.1.20%3A51234&id=abc-12&n=%C3%96zer+PC"),
            Some(("192.168.1.20:51234".into(), "abc-12".into(), "Özer PC".into()))
        );
        assert_eq!(pair_link("foolmoon://pair?a=evil.example.com:443&id=x"), None, "a name, not an address");
        assert_eq!(pair_link("foolmoon://pair?a=10.0.0.2:1&id=a/b"), None);
        for far in ["8.8.8.8:443", "%5B2606:4700::1%5D:443", "172.32.0.1:1", "127.0.0.1:1", "%5B::ffff:8.8.8.8%5D:1"] {
            assert_eq!(pair_link(&format!("foolmoon://pair?a={far}&id=x")), None, "{far} is not in the user's own network");
        }
        for near in ["10.0.0.2:1", "172.16.3.4:1", "169.254.1.2:1", "100.100.1.1:1", "%5Bfe80::1%5D:1", "%5Bfd00::1%5D:1"] {
            assert!(pair_link(&format!("foolmoon://pair?a={near}&id=x")).is_some(), "{near}");
        }
        assert_eq!(pair_link("https://pair?a=10.0.0.2:1&id=a"), None);
    }

    #[test]
    fn a_full_queue_loses_a_progress_report_first() {
        let e = Events::default();
        e.push(json!({ "ev": "code" }));
        for i in 0..QUEUE {
            e.push(json!({ "ev": "progress", "done": i }));
        }
        assert_eq!(e.next(Duration::ZERO).unwrap()["ev"], "code");
        assert_eq!(e.next(Duration::ZERO).unwrap()["done"], 1);
    }
}

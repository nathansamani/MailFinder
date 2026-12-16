//! DNS MX / A verification for e-mail domains (RFC 5321 & RFC 7505).
//! Uses lightweight UDP DNS queries to the system resolver (or 1.1.1.1)
//! with a DNS-over-HTTPS JSON fallback when UDP port 53 is filtered.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub enum MxStatus {
    #[default]
    Pending,
    /// Domain could not be checked (offline or timeout).
    Unknown,
    /// NXDOMAIN, Null MX ("0 ."), or neither MX nor A/AAAA record.
    Invalid,
    /// No MX record, but an A/AAAA record exists (RFC 5321 fallback).
    FallbackA,
    /// Explicit non-null MX record published for this domain.
    Valid,
}

impl MxStatus {
    pub fn label(self) -> &'static str {
        match self {
            MxStatus::Pending => "Vérif…",
            MxStatus::Valid => "MX valide",
            MxStatus::FallbackA => "Serveur A",
            MxStatus::Invalid => "Invalide",
            MxStatus::Unknown => "Inconnu",
        }
    }

    pub fn sort_rank(self) -> u8 {
        match self {
            MxStatus::Valid => 4,
            MxStatus::FallbackA => 3,
            MxStatus::Pending => 2,
            MxStatus::Unknown => 1,
            MxStatus::Invalid => 0,
        }
    }
}

const TYPE_A: u16 = 1;
const TYPE_MX: u16 = 15;
const TYPE_AAAA: u16 = 28;

struct Inner {
    cache: HashMap<String, MxStatus>,
    todo: VecDeque<String>,
}

/// Asynchronous, cached domain verifier shared with the UI.
#[derive(Clone)]
pub struct MxChecker {
    inner: Arc<(Mutex<Inner>, Condvar)>,
}

impl MxChecker {
    pub fn new(notify: impl Fn() + Send + Sync + 'static) -> Self {
        let inner = Arc::new((
            Mutex::new(Inner {
                cache: HashMap::new(),
                todo: VecDeque::new(),
            }),
            Condvar::new(),
        ));
        let notify = Arc::new(notify);
        for _ in 0..4 {
            let shared = inner.clone();
            let wake_ui = notify.clone();
            std::thread::spawn(move || worker(shared, wake_ui));
        }
        Self { inner }
    }

    /// Returns the known status of `email`'s domain, queueing a background check on first sight.
    pub fn status_of(&self, email: &str) -> MxStatus {
        let Some(domain) = email.split('@').nth(1).map(|d| d.trim().to_ascii_lowercase()) else {
            return MxStatus::Invalid;
        };
        if domain.is_empty() || !domain.contains('.') {
            return MxStatus::Invalid;
        }
        if domain.ends_with(".example") || domain.ends_with(".invalid") {
            return MxStatus::Valid;
        }
        let (lock, cvar) = &*self.inner;
        let mut g = lock.lock().unwrap();
        if let Some(&st) = g.cache.get(&domain) {
            return st;
        }
        g.cache.insert(domain.clone(), MxStatus::Pending);
        g.todo.push_back(domain);
        cvar.notify_one();
        MxStatus::Pending
    }

    pub fn cached(&self, email: &str) -> MxStatus {
        let Some(domain) = email.split('@').nth(1).map(|d| d.trim().to_ascii_lowercase()) else {
            return MxStatus::Invalid;
        };
        if domain.ends_with(".example") {
            return MxStatus::Valid;
        }
        let (lock, _) = &*self.inner;
        lock.lock().unwrap().cache.get(&domain).copied().unwrap_or(MxStatus::Pending)
    }
}

fn worker(shared: Arc<(Mutex<Inner>, Condvar)>, notify: Arc<dyn Fn() + Send + Sync>) {
    let resolvers = system_resolvers();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .build()
        .into();
    loop {
        let domain = {
            let (lock, cvar) = &*shared;
            let mut g = lock.lock().unwrap();
            loop {
                if let Some(d) = g.todo.pop_front() {
                    break d;
                }
                g = cvar.wait(g).unwrap();
            }
        };
        let status = check_domain(&domain, &resolvers, &agent);
        {
            let (lock, _) = &*shared;
            lock.lock().unwrap().cache.insert(domain, status);
        }
        notify();
    }
}

pub fn check_domain(domain: &str, resolvers: &[SocketAddr], agent: &ureq::Agent) -> MxStatus {
    let ascii = url::Host::parse(domain)
        .ok()
        .and_then(|h| match h {
            url::Host::Domain(d) => Some(d),
            _ => None,
        })
        .unwrap_or_else(|| domain.to_string());

    // 1. Fast UDP DNS query against system / public resolvers.
    for addr in resolvers {
        match udp_query(*addr, &ascii, TYPE_MX, 0x4d58) {
            Some(DnsOutcome::NxDomain) => return MxStatus::Invalid,
            Some(DnsOutcome::NullMx) => return MxStatus::Invalid,
            Some(DnsOutcome::Records(n)) if n > 0 => return MxStatus::Valid,
            Some(DnsOutcome::Records(_)) => {
                // RFC 5321 §5.1: fall back to A / AAAA when no MX record exists.
                for (qtype, id) in [(TYPE_A, 0x4101), (TYPE_AAAA, 0x411c)] {
                    if let Some(DnsOutcome::Records(n)) = udp_query(*addr, &ascii, qtype, id) {
                        if n > 0 {
                            return MxStatus::FallbackA;
                        }
                    }
                }
                return MxStatus::Invalid;
            }
            None => continue,
        }
    }

    // 2. Fallback: DNS-over-HTTPS (Cloudflare JSON) if UDP/53 is blocked.
    doh_check(&ascii, agent)
}

#[derive(Debug, PartialEq, Eq)]
enum DnsOutcome {
    Records(usize),
    NullMx,
    NxDomain,
}

fn system_resolvers() -> Vec<SocketAddr> {
    let mut out = Vec::new();
    if let Ok(text) = std::fs::read_to_string("/etc/resolv.conf") {
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("nameserver") {
                if let Some(ip_str) = rest.split_whitespace().next() {
                    if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
                        out.push(SocketAddr::from((ip, 53)));
                    }
                }
            }
        }
    }
    let cf = SocketAddr::from((Ipv4Addr::new(1, 1, 1, 1), 53));
    if !out.contains(&cf) {
        out.push(cf);
    }
    out
}

fn build_dns_query(domain: &str, qtype: u16, id: u16) -> Option<Vec<u8>> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // standard query, RD=1
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT
    for label in domain.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0);
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes()); // IN
    Some(pkt)
}

fn parse_dns_response(buf: &[u8], expected_id: u16, qtype: u16) -> Option<DnsOutcome> {
    if buf.len() < 12 {
        return None;
    }
    let id = u16::from_be_bytes([buf[0], buf[1]]);
    if id != expected_id {
        return None;
    }
    let flags = u16::from_be_bytes([buf[2], buf[3]]);
    if flags & 0x8000 == 0 {
        return None; // Not a response
    }
    let rcode = flags & 0x000f;
    if rcode == 3 {
        return Some(DnsOutcome::NxDomain);
    }
    if rcode != 0 {
        return None; // SERVFAIL / REFUSED -> try next resolver
    }
    let qdcount = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let ancount = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    let mut pos = 12;
    for _ in 0..qdcount {
        pos = skip_name(buf, pos)?;
        pos = pos.checked_add(4)?;
        if pos > buf.len() {
            return None;
        }
    }
    let mut matching = 0usize;
    let mut saw_null_mx = false;
    for _ in 0..ancount {
        pos = skip_name(buf, pos)?;
        if pos + 10 > buf.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
        let rdlen = u16::from_be_bytes([buf[pos + 8], buf[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > buf.len() {
            return None;
        }
        if rtype == qtype {
            if qtype == TYPE_MX && rdlen >= 3 {
                // RFC 7505 Null MX: preference 0 and root exchange (0x00).
                let pref = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
                let exchange_first = buf[pos + 2];
                if pref == 0 && rdlen == 3 && exchange_first == 0 {
                    saw_null_mx = true;
                } else if exchange_first != 0 {
                    matching += 1;
                }
            } else {
                matching += 1;
            }
        }
        pos += rdlen;
    }
    if matching == 0 && saw_null_mx {
        Some(DnsOutcome::NullMx)
    } else {
        Some(DnsOutcome::Records(matching))
    }
}

fn skip_name(buf: &[u8], mut pos: usize) -> Option<usize> {
    let mut jumps = 0;
    loop {
        let len = *buf.get(pos)?;
        if len == 0 {
            return Some(pos + 1);
        }
        if len & 0xc0 == 0xc0 {
            let _ = *buf.get(pos + 1)?;
            return Some(pos + 2);
        }
        if len & 0xc0 != 0 {
            return None;
        }
        pos = pos.checked_add(1 + len as usize)?;
        jumps += 1;
        if jumps > 128 {
            return None;
        }
    }
}

fn udp_query(server: SocketAddr, domain: &str, qtype: u16, id: u16) -> Option<DnsOutcome> {
    let pkt = build_dns_query(domain, qtype, id)?;
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(1800)));
    let _ = sock.set_write_timeout(Some(Duration::from_millis(1800)));
    sock.send_to(&pkt, server).ok()?;
    let mut buf = [0u8; 1500];
    let (n, _) = sock.recv_from(&mut buf).ok()?;
    parse_dns_response(&buf[..n], id, qtype)
}

fn doh_check(domain: &str, agent: &ureq::Agent) -> MxStatus {
    let ask = |rtype: &str| -> Option<serde_json::Value> {
        let u = url::Url::parse_with_params(
            "https://cloudflare-dns.com/dns-query",
            [("name", domain), ("type", rtype)],
        )
        .ok()?;
        let mut resp = agent.get(u.as_str()).header("Accept", "application/dns-json").call().ok()?;
        if resp.status().as_u16() != 200 {
            return None;
        }
        let body = resp.body_mut().with_config().limit(64 * 1024).read_to_string().ok()?;
        serde_json::from_str(&body).ok()
    };

    let Some(v) = ask("MX") else { return MxStatus::Unknown };
    let status = v["Status"].as_u64().unwrap_or(2);
    if status == 3 {
        return MxStatus::Invalid;
    }
    if status != 0 {
        return MxStatus::Unknown;
    }
    if let Some(ans) = v["Answer"].as_array() {
        let mut valid_mx = 0;
        let mut null_mx = false;
        for a in ans {
            if a["type"].as_u64() == Some(TYPE_MX as u64) {
                let data = a["data"].as_str().unwrap_or("").trim();
                if data == "0 ." {
                    null_mx = true;
                } else if !data.is_empty() {
                    valid_mx += 1;
                }
            }
        }
        if valid_mx > 0 {
            return MxStatus::Valid;
        }
        if null_mx {
            return MxStatus::Invalid;
        }
    }
    if let Some(a) = ask("A") {
        if a["Answer"].as_array().is_some_and(|arr| !arr.is_empty()) {
            return MxStatus::FallbackA;
        }
    }
    MxStatus::Invalid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_packet_roundtrip_and_null_mx() {
        let q = build_dns_query("studio.fr", TYPE_MX, 0x1234).unwrap();
        assert_eq!(&q[0..2], &[0x12, 0x34]);

        // Craft a minimal valid MX response with 1 non-null MX answer.
        let mut resp = q.clone();
        resp[2] = 0x81; // QR=1, RD=1
        resp[3] = 0x80; // RA=1, RCODE=0
        resp[7] = 1; // ANCOUNT=1
        resp.extend_from_slice(&[0xc0, 0x0c]); // pointer to studio.fr
        resp.extend_from_slice(&TYPE_MX.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes()); // IN
        resp.extend_from_slice(&300u32.to_be_bytes()); // TTL
        let rdata = [0x00, 0x0a, 0x02, b'm', b'x', 0xc0, 0x0c]; // pref 10, mx.studio.fr
        resp.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(&rdata);
        assert_eq!(parse_dns_response(&resp, 0x1234, TYPE_MX), Some(DnsOutcome::Records(1)));

        // Null MX (RFC 7505): pref 0, "." (0x00)
        let mut null_resp = q;
        null_resp[2] = 0x81;
        null_resp[3] = 0x80;
        null_resp[7] = 1;
        null_resp.extend_from_slice(&[0xc0, 0x0c]);
        null_resp.extend_from_slice(&TYPE_MX.to_be_bytes());
        null_resp.extend_from_slice(&1u16.to_be_bytes());
        null_resp.extend_from_slice(&300u32.to_be_bytes());
        null_resp.extend_from_slice(&3u16.to_be_bytes());
        null_resp.extend_from_slice(&[0x00, 0x00, 0x00]);
        assert_eq!(parse_dns_response(&null_resp, 0x1234, TYPE_MX), Some(DnsOutcome::NullMx));
    }
}

use crate::events_wake::{NativeSignal, nativeWake};
use c_ares::{
    Channel, DnsCls, DnsRecord, DnsRecordType::*, DnsRr, DnsRrKey::*, DnsSection::Answer, Options,
};
use std::{
    cell::RefCell,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    rc::{Rc, Weak},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tsonic_runtime::{Failure, wait};
fn dns(e: c_ares::Error) -> io::Error {
    io::Error::other(format!("{e:?}: DNS query failed"))
}
fn bad() -> io::Error {
    io::Error::other("EBADRESP: Invalid DNS answer")
}
struct Config {
    timeout: i32,
    tries: i32,
    servers: Option<Vec<String>>,
    local: Option<(Ipv4Addr, Ipv6Addr)>,
    active: Vec<Weak<State>>,
}
#[derive(Clone)]
pub struct ResolverRef(Rc<RefCell<Config>>);
impl PartialEq for ResolverRef {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}

struct State {
    channel: RefCell<Channel>,
    answer: Arc<OnceLock<c_ares::Result<DnsRecord>>>,
    fds: Arc<Mutex<Vec<i32>>>,
    wake: RefCell<Option<NativeSignal>>,
}
#[derive(Clone)]
pub struct Query(Rc<State>);
impl PartialEq for Query {
    fn eq(&self, b: &Self) -> bool {
        Rc::ptr_eq(&self.0, &b.0)
    }
}
thread_local! {
 static DEFAULT:ResolverRef=createResolverNative(None,None).unwrap();
 static ORDER:RefCell<String>=RefCell::new("verbatim".into());
}
pub fn currentResolver() -> ResolverRef {
    DEFAULT.with(Clone::clone)
}
pub fn defaultOrder() -> String {
    ORDER.with_borrow(Clone::clone)
}
pub fn setOrder(order: &str) {
    ORDER.set(order.into())
}
pub fn createResolverNative(timeout: Option<i32>, tries: Option<u32>) -> io::Result<ResolverRef> {
    let delay = timeout.unwrap_or(-1);
    let n = tries.unwrap_or(4) as i32;
    if delay < -1 || n < 1 {
        return Err(io::Error::other(
            "ERR_OUT_OF_RANGE: Invalid timeout or tries",
        ));
    }
    Ok(ResolverRef(Rc::new(RefCell::new(Config {
        timeout: delay,
        tries: n,
        servers: None,
        local: None,
        active: vec![],
    }))))
}

fn open(cfg: &Config) -> io::Result<Query> {
    let fds = Arc::new(Mutex::new(Vec::new()));
    let watch = fds.clone();
    let mut opts = Options::new();
    opts.set_tries(cfg.tries as u32)
        .set_socket_state_callback(move |fd, r, w| {
            // c-ares delivers the final interest change before closing the
            // socket, including on destruction of the last query handle.
            if !r && !w {
                let _ = wait::interrupt(fd);
            }
            let mut f = watch.lock().unwrap();
            f.retain(|&n| n != fd && n != !fd);
            if r {
                f.push(fd)
            }
            if w {
                f.push(!fd)
            }
        });
    if cfg.timeout >= 0 {
        opts.set_timeout(Duration::from_millis(cfg.timeout as u64));
    }
    let mut c = Channel::with_options(opts).map_err(dns)?;
    if let Some(servers) = &cfg.servers {
        c.set_servers(servers).map_err(|_| invalid_server())?;
    }
    if let Some((v4, v6)) = cfg.local {
        c.set_local_ipv4(v4).set_local_ipv6(v6);
    }
    Ok(Query(Rc::new(State {
        channel: RefCell::new(c),
        answer: Arc::default(),
        fds,
        wake: RefCell::default(),
    })))
}
impl ResolverRef {
    pub fn getServers(&self) -> io::Result<Vec<String>> {
        let q = open(&self.0.borrow())?;
        Ok(q.0
            .channel
            .borrow()
            .servers()
            .into_iter()
            .map(|s| {
                s.strip_suffix(":53")
                    .map(|v| v.trim_matches(['[', ']']).to_owned())
                    .unwrap_or(s)
            })
            .collect())
    }
    pub fn cancel(&self) {
        for q in self.0.borrow().active.iter().filter_map(Weak::upgrade) {
            // Channel::cancel closes watched sockets synchronously. Keep the
            // channel alive until all racing wait registrations have retired.
            if q.answer.set(Err(c_ares::Error::ECANCELLED)).is_ok() {
                if let Some(s) = q.wake.take() {
                    nativeWake(&s)
                }
            }
        }
    }
}
pub fn resolverSetLocalAddressNative(
    r: &ResolverRef,
    ipv4: &str,
    ipv6: &Option<tsonic_runtime::Text>,
) -> io::Result<()> {
    r.0.borrow_mut().local = Some((
        ipv4.parse()
            .map_err(|_| io::Error::other("ERR_INVALID_ARG_VALUE: Invalid local IPv4 address"))?,
        ipv6.as_deref()
            .unwrap_or("::")
            .parse()
            .map_err(|_| io::Error::other("ERR_INVALID_ARG_VALUE: Invalid local IPv6 address"))?,
    ));
    Ok(())
}
fn invalid_server() -> io::Error {
    io::Error::other("ERR_INVALID_IP_ADDRESS: Invalid DNS server address")
}
// c-ares accepts lists, URI schemes and abbreviated IPv4. A public entry
// denotes one IP literal with an optional port, checked before installation.
fn server_address(entry: &str) -> io::Result<String> {
    let (host, port) = if let Some(rest) = entry.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').ok_or_else(invalid_server)?;
        let port = if tail.is_empty() {
            ""
        } else {
            tail.strip_prefix(':').ok_or_else(invalid_server)?
        };
        (host, port)
    } else if let Some((host, port)) = entry.split_once(':')
        && !port.contains(':')
    {
        if port.is_empty() {
            return Err(invalid_server());
        }
        (host, port)
    } else {
        (entry, "")
    };
    let host = match host.split_once('%') {
        Some((ip, zone)) if ip.parse::<Ipv6Addr>().is_ok() && !zone.is_empty()
            && zone.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) => ip,
        _ => host,
    };
    let ip = host.parse::<IpAddr>().map_err(|_| invalid_server())?;
    if port.is_empty() {
        return Ok(ip.to_string());
    }
    if !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid_server());
    }
    let port = port.parse::<u16>().map_err(|_| io::Error::other(
        "ERR_SOCKET_BAD_PORT: DNS server port must be in the range 0 to 65535"
    ))?;
    if port == 0 || port == 53 {
        return Ok(ip.to_string());
    }
    Ok(std::net::SocketAddr::new(ip, port).to_string())
}

pub fn resolverSetServersNative(r: &ResolverRef, servers: &[tsonic_runtime::Text]) -> io::Result<()> {
    let servers = servers
        .iter()
        .map(|s| server_address(s))
        .collect::<io::Result<Vec<_>>>()?;
    let q = open(&r.0.borrow())?;
    q.0.channel
        .borrow_mut()
        .set_servers(&servers)
        .map_err(|_| invalid_server())?;
    r.0.borrow_mut().servers = Some(servers);
    Ok(())
}
fn reverse(name: &str) -> io::Result<String> {
    match name
        .parse::<IpAddr>()
        .map_err(|_| io::Error::other("EINVAL: Invalid IP address"))?
    {
        IpAddr::V4(a) => {
            let [a, b, c, d] = a.octets();
            Ok(format!("{d}.{c}.{b}.{a}.in-addr.arpa"))
        }
        IpAddr::V6(a) => Ok(a
            .octets()
            .iter()
            .rev()
            .map(|b| format!("{:x}.{:x}.", b & 15, b >> 4))
            .collect::<String>()
            + "ip6.arpa"),
    }
}
pub fn beginQuery(r: &ResolverRef, name: &str, kind: i32) -> io::Result<Query> {
    let mut cfg = r.0.borrow_mut();
    let q = open(&cfg)?;

    if name.contains('\0') {
        return Err(io::Error::other("EINVAL: Invalid DNS query name"));
    }
    let host = if kind == 0 {
        reverse(name)?
    } else {
        name.into()
    };
    cfg.active.retain(|q| q.strong_count() > 0);
    cfg.active.push(Rc::downgrade(&q.0));
    let answer = q.0.answer.clone();
    let record = match kind {
        0 => PTR,
        1 => A,
        2 => NS,
        5 => CNAME,
        6 => SOA,
        12 => PTR,
        15 => MX,
        16 => TXT,
        28 => AAAA,
        33 => SRV,
        35 => NAPTR,
        52 => TLSA,
        255 => ANY,
        257 => CAA,
        _ => return Err(bad()),
    };
    q.0.channel
        .borrow_mut()
        .query_dnsrec(&host, DnsCls::IN, record, move |reply| {
            let _ = answer.set(reply.and_then(DnsRecord::try_clone));
        })
        .map_err(dns)?;
    Ok(q)
}
pub fn complete(q: &Query) -> bool {
    q.0.answer.get().is_some()
}
pub fn listenForCancel(q: &Query, s: &NativeSignal) {
    q.0.wake.replace(Some(s.clone()));
}
pub fn interestCount(q: &Query) -> u32 {
    q.0.fds.lock().unwrap().len() as u32
}
/// tsonic:loop
pub fn readiness(
    q: &Query,
    index: u32,
) -> Result<impl Future<Output = Result<(), Failure>> + use<>, Failure> {
    let mut delay = None;
    let mut watch = None;
    if index == 0 {
        delay = Some(wait::sleep(
            q.0.channel.borrow().timeout(None).unwrap_or_default(),
        )?);
    } else {
        let fd = q.0.fds.lock().unwrap()[index as usize - 1];
        watch = Some(if fd < 0 {
            wait::writable(!fd)?
        } else {
            wait::readable(fd)?
        })
    }
    let owner = q.clone();
    Ok(async move {
        let _owner = owner;
        if let Some(t) = delay {
            t.await
        } else {
            watch.unwrap().await
        }
    })
}
pub fn advance(q: &Query, index: u32) {
    if complete(q) {
        return;
    }
    let fd = if index == 0 {
        -1
    } else {
        q.0.fds.lock().unwrap()[index as usize - 1]
    };

    q.0.channel.borrow_mut().process_fd(
        (fd >= 0).then_some(fd),
        (index > 0 && fd < 0).then_some(!fd),
    );
}
fn answer(q: &Query) -> io::Result<&DnsRecord> {
    q.0.answer
        .get()
        .ok_or_else(bad)?
        .as_ref()
        .map_err(|e| dns(*e))
}
pub fn checkAnswer(q: &Query) -> io::Result<()> {
    answer(q).map(drop)
}
pub fn answerCount(q: &Query) -> io::Result<u32> {
    Ok(answer(q)?.rr_count(Answer) as u32)
}
fn record(q: &Query, i: u32) -> io::Result<&DnsRr> {
    answer(q)?.rr(Answer, i as usize).ok_or_else(bad)
}
pub fn answerKind(q: &Query, i: u32) -> io::Result<u32> {
    Ok(match record(q, i)?.rr_type() {
        A => 1,
        NS => 2,
        CNAME => 5,
        SOA => 6,
        PTR => 12,
        MX => 15,
        TXT => 16,
        AAAA => 28,
        SRV => 33,
        NAPTR => 35,
        TLSA => 52,
        ANY => 255,
        CAA => 257,
        _ => 0,
    })
}
pub fn answerTtl(q: &Query, i: u32) -> io::Result<u32> {
    Ok(record(q, i)?.ttl())
}
pub fn answerNumber(q: &Query, i: u32, key: u32) -> io::Result<u32> {
    let r = record(q, i)?;
    Ok(match (r.rr_type(), key) {
        (SOA, 3) => r.get_u32(SOA_SERIAL),
        (SOA, 4) => r.get_u32(SOA_REFRESH),
        (SOA, 5) => r.get_u32(SOA_RETRY),
        (SOA, 6) => r.get_u32(SOA_EXPIRE),
        (SOA, 7) => r.get_u32(SOA_MINIMUM),
        (MX, 1) => r.get_u16(MX_PREFERENCE).into(),
        (SRV, 2) => r.get_u16(SRV_PRIORITY).into(),
        (SRV, 3) => r.get_u16(SRV_WEIGHT).into(),
        (SRV, 4) => r.get_u16(SRV_PORT).into(),
        (NAPTR, 1) => r.get_u16(NAPTR_ORDER).into(),
        (NAPTR, 2) => r.get_u16(NAPTR_PREFERENCE).into(),
        (TLSA, 1) => r.get_u8(TLSA_CERT_USAGE).into(),
        (TLSA, 2) => r.get_u8(TLSA_SELECTOR).into(),
        (TLSA, 3) => r.get_u8(TLSA_MATCH).into(),
        (CAA, 1) => r.get_u8(CAA_CRITICAL).into(),
        _ => return Err(bad()),
    })
}
pub fn answerText(q: &Query, i: u32, key: u32) -> io::Result<String> {
    let r = record(q, i)?;
    let k = match (r.rr_type(), key) {
        (NS, 1) => NS_NSDNAME,
        (CNAME, 1) => CNAME_CNAME,
        (PTR, 1) => PTR_DNAME,
        (MX, 2) => MX_EXCHANGE,
        (SOA, 1) => SOA_MNAME,
        (SOA, 2) => SOA_RNAME,
        (SRV, 5) => SRV_TARGET,
        (NAPTR, 3) => NAPTR_FLAGS,
        (NAPTR, 4) => NAPTR_SERVICES,
        (NAPTR, 5) => NAPTR_REGEXP,
        (NAPTR, 6) => NAPTR_REPLACEMENT,
        (CAA, 2) => CAA_TAG,
        (CAA, 3) => {
            return Ok(
                String::from_utf8_lossy(r.get_bin(CAA_VALUE).unwrap_or_default()).into_owned(),
            );
        }
        _ => return Err(bad()),
    };
    Ok(r.get_str(k).unwrap_or_default().to_owned())
}
pub fn answerAddress(q: &Query, i: u32) -> io::Result<String> {
    let r = record(q, i)?;
    match r.rr_type() {
        A => r.get_addr(A_ADDR).map(|v| v.to_string()),
        AAAA => r.get_addr6(AAAA_ADDR).map(|v| v.to_string()),
        _ => None,
    }
    .ok_or_else(bad)
}
pub fn answerEntries(q: &Query, i: u32) -> io::Result<Vec<String>> {
    let r = record(q, i)?;
    Ok((0..r.get_abin_count(TXT_DATA))
        .map(|n| String::from_utf8_lossy(r.get_abin(TXT_DATA, n).unwrap_or_default()).into_owned())
        .collect())
}
pub fn answerBytes(q: &Query, i: u32) -> io::Result<Vec<u8>> {
    Ok(record(q, i)?
        .get_bin(TLSA_DATA)
        .unwrap_or_default()
        .to_vec())
}

#[test]
fn descriptor_order_unpolled_query_wait() {
    wait::finish(async {
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap().to_string();
        let resolver = createResolverNative(None, None).unwrap();
        resolverSetServersNative(&resolver, &[address.as_str().into()]).unwrap();
        let query = beginQuery(&resolver, "test.invalid.", 1).unwrap();
        assert!(interestCount(&query) > 0);
        let pending = readiness(&query, 1)?;
        drop(query);
        drop(pending);
        Ok(())
    })
    .unwrap();
}

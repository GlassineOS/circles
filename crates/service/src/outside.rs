// SPDX-License-Identifier: GPL-2.0-or-later
//! The process that strangers' bytes reach. It locks itself up before it opens a socket, has no
//! secret that matters, and speaks with the service in lines of words, numbers and hex. The service
//! treats what it says like a stranger's words.

use crate::near::near;
use crate::sandbox;
use crate::wire::{get, put};
use circles_core::link::{good_name, Msg, Pipe, FRAME};
use circles_core::{err, hex, random, unhex, Res};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo, TxtProperty};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::process::exit;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FIND: &str = "_circles._tcp.local.";
const ADD: &str = "_circles-add._tcp.local.";
const GOODBYE: Duration = Duration::from_millis(300);
const REACH: Duration = Duration::from_secs(6);
const STEP: Duration = Duration::from_secs(5);

/// The next line of the service. Its end is the end of this process.
fn line() -> Vec<String> {
    let mut s = String::new();
    match std::io::stdin().lock().read_line(&mut s) {
        Ok(n) if n > 0 => s.split_whitespace().map(String::from).collect(),
        _ => vec![],
    }
}

fn say(s: std::fmt::Arguments) {
    let mut o = std::io::stdout().lock();
    if writeln!(o, "{s}").and_then(|_| o.flush()).is_err() {
        exit(0);
    }
}

fn daemon() -> Res<ServiceDaemon> {
    let d = ServiceDaemon::new().map_err(err)?;
    d.disable_interface(vec![IfKind::LoopbackV4, IfKind::IPv6]).map_err(err)?;
    Ok(d)
}

/// Random names each time, never the device's. Being random they need no check that they are free,
/// and that check is what a stranger's forged answers could keep failing for ever.
fn announce(d: &ServiceDaemon, ty: &str, port: u16, txt: Vec<TxtProperty>) -> Res<String> {
    let host = format!("{}.local.", hex(&random::<8>()));
    let i = ServiceInfo::new(ty, &hex(&random::<8>()), &host, "", port, txt).map_err(err)?;
    let mut i = i.enable_addr_auto();
    i.set_requires_probe(false);
    let name = i.get_fullname().to_string();
    d.register(i).map_err(err)?;
    Ok(name)
}

fn goodbye(d: &ServiceDaemon, name: &str) -> ! {
    if let Ok(r) = d.unregister(name) {
        let _ = r.recv_timeout(GOODBYE);
    }
    std::thread::sleep(Duration::from_millis(50));
    exit(0)
}

/// In: `announce PORT`. Out: `seen IP PORT` and `gone IP PORT`.
pub fn find() -> Res<()> {
    sandbox::enter(false)?;
    let d = daemon()?;
    let l = line();
    let port = l.get(1).ok_or("bad line")?.parse().map_err(err)?;
    let mine = announce(&d, FIND, port, vec![("v", "1").into()])?;
    let seen = d.browse(FIND).map_err(err)?;
    let own = mine.clone();
    std::thread::spawn(move || {
        let mut at: HashMap<String, HashSet<SocketAddr>> = HashMap::new();
        for ev in seen {
            match ev {
                ServiceEvent::ServiceResolved(s) if s.fullname != own => {
                    let n = at.len();
                    let known = at.entry(s.fullname.clone()).or_default();
                    for a in s.get_addresses_v4() {
                        let a = SocketAddr::from((a, s.get_port()));
                        if n < 200 && known.len() < 16 && near(a.ip()) && known.insert(a) {
                            say(format_args!("seen {} {}", a.ip(), a.port()));
                        }
                    }
                }
                ServiceEvent::ServiceRemoved(_, name) => {
                    for a in at.remove(&name).unwrap_or_default() {
                        say(format_args!("gone {} {}", a.ip(), a.port()));
                    }
                }
                _ => {}
            }
        }
    });
    while !line().is_empty() {}
    goodbye(&d, &mine)
}

/// One connection of linking: the outer channel, and who may write to it.
struct Conn {
    ip: IpAddr,
    open: Option<(TcpStream, Arc<Mutex<Pipe>>)>,
}
type Conns = Arc<Mutex<HashMap<u32, Conn>>>;

fn shake(first: bool, s: &mut TcpStream) -> Res<Pipe> {
    s.set_read_timeout(Some(STEP)).map_err(err)?;
    s.set_write_timeout(Some(STEP)).map_err(err)?;
    s.set_nodelay(true).map_err(err)?;
    let (mut p, hello) = Pipe::new(first)?;
    if let Some(h) = hello {
        put(s, &h)?;
    }
    if let Some(h) = p.shake(&get(s, FRAME)?)? {
        put(s, &h)?;
    }
    Ok(p)
}

/// The connection to one of these addresses. An announcement is a hint: anyone can send an altered
/// copy. So all are called at once, and of those that answer soon after the first any one is taken.
/// Wi-Fi that saves power loses the first packet, and the system sends it again after 1 and 3 seconds.
fn reach(at: Vec<SocketAddr>) -> Option<(SocketAddr, TcpStream)> {
    let (to, from) = std::sync::mpsc::channel();
    for a in at {
        let to = to.clone();
        std::thread::spawn(move || {
            if let Ok(s) = TcpStream::connect_timeout(&a, REACH) {
                let _ = to.send((a, s));
            }
        });
    }
    drop(to);
    let mut up = vec![from.recv().ok()?];
    let end = Instant::now() + Duration::from_millis(300);
    while let Ok(x) = from.recv_timeout(end.saturating_duration_since(Instant::now())) {
        up.push(x);
    }
    Some(up.swap_remove(u32::from_be_bytes(random()) as usize % up.len()))
}

/// From the handshake to the end of the connection. Out: `open ID HASH`, `in ID MESSAGE`,
/// `closed ID`.
fn serve(id: u32, mut s: TcpStream, conns: Conns) {
    let r = (|| -> Res<()> {
        let mut p = shake(id == 0, &mut s)?;
        let hash = hex(&p.hash);
        // who only connects takes no place: the question has to come first
        let start = if id == 0 { None } else { Some(p.open(&get(&mut s, FRAME)?)?) };
        if start.as_ref().is_some_and(|m| !matches!(m, Msg::Start { .. })) {
            return Err("no start".into());
        }
        let p = Arc::new(Mutex::new(p));
        match conns.lock().unwrap().get_mut(&id) {
            Some(c) => c.open = Some((s.try_clone().map_err(err)?, p.clone())),
            None => return Ok(()),
        }
        say(format_args!("open {id} {hash}"));
        if let Some(m) = start {
            say(format_args!("in {id} {}", hex(&m.pack())));
        }
        s.set_read_timeout(Some(Duration::from_secs(400))).map_err(err)?;
        for _ in 0..8 {
            let b = get(&mut s, FRAME)?;
            let m = p.lock().unwrap().open(&b)?;
            say(format_args!("in {id} {}", hex(&m.pack())));
        }
        Ok(())
    })();
    if let (0, Err(e)) = (id, &r) {
        eprintln!("linking: the connection ended: {e}");
    }
    let _ = s.shutdown(Shutdown::Both);
    conns.lock().unwrap().remove(&id);
    say(format_args!("closed {id}"));
}

/// In: `name HEX` first; then `pick ID` (once), `out CONNECTION MESSAGE`, `close CONNECTION`.
/// Out: `found ID HEX`, `lost ID`, and what `serve` says. The connection to whom we picked is 0.
pub fn link() -> Res<()> {
    sandbox::enter(true)?;
    let l = line();
    let name = String::from_utf8(unhex(l.get(1).ok_or("bad line")?)?).map_err(err)?;
    let d = daemon()?;
    let t = TcpListener::bind("0.0.0.0:0").map_err(err)?;
    let port = t.local_addr().map_err(err)?.port();
    let mine = announce(&d, ADD, port, vec![("v", "1").into(), ("name", name.as_str()).into()])?;
    let conns: Conns = Arc::default();

    // who asks us: up to 8, one for each address; the person chooses
    let c = conns.clone();
    std::thread::spawn(move || {
        let ids = AtomicU32::new(1);
        for s in t.incoming().flatten() {
            let Ok(ip) = s.peer_addr().map(|a| a.ip()) else { continue };
            if !near(ip) {
                continue;
            }
            let id = ids.fetch_add(1, SeqCst);
            {
                let mut m = c.lock().unwrap();
                if m.len() >= 8 || m.iter().any(|(i, x)| *i != 0 && x.ip == ip) {
                    continue;
                }
                m.insert(id, Conn { ip, open: None });
            }
            let c = c.clone();
            std::thread::spawn(move || serve(id, s, c));
        }
    });

    // who can be picked. Every announcement is an entry of its own, also when two show one name.
    type Found = HashMap<String, (u32, HashSet<SocketAddr>)>;
    let found: Arc<Mutex<Found>> = Arc::default();
    let (f, own, seen) = (found.clone(), mine.clone(), d.browse(ADD).map_err(err)?);
    std::thread::spawn(move || {
        let mut next = 1;
        for ev in seen {
            match ev {
                ServiceEvent::ServiceResolved(s) if s.fullname != own => {
                    let Some(name) = s.get_property_val_str("name").filter(|n| good_name(n)) else { continue };
                    let mut f = f.lock().unwrap();
                    let new = !f.contains_key(&s.fullname);
                    if new && f.len() >= 64 {
                        continue;
                    }
                    let at: Vec<_> =
                        s.get_addresses_v4().into_iter().map(|a| SocketAddr::from((a, s.get_port()))).collect();
                    let at: Vec<_> = at.into_iter().filter(|a| near(a.ip())).collect();
                    if at.is_empty() {
                        continue;
                    }
                    let e = f.entry(s.fullname.clone()).or_insert((next, HashSet::new()));
                    for a in at {
                        if e.1.len() < 32 {
                            e.1.insert(a);
                        }
                    }
                    if new {
                        next += 1;
                        say(format_args!("found {} {}", e.0, hex(name.as_bytes())));
                    }
                }
                ServiceEvent::ServiceRemoved(_, name) => {
                    if let Some((id, _)) = f.lock().unwrap().remove(&name) {
                        say(format_args!("lost {id}"));
                    }
                }
                _ => {}
            }
        }
    });

    let mut picked = false;
    loop {
        let l = line();
        let id = |i: usize| -> Res<u32> { l.get(i).ok_or("bad line")?.parse().map_err(err) };
        match l.first().map(String::as_str) {
            Some("pick") if !picked => {
                picked = true;
                let id = id(1)?;
                let at: Vec<_> = found
                    .lock()
                    .unwrap()
                    .values()
                    .find(|f| f.0 == id)
                    .map(|f| f.1.iter().copied().collect())
                    .unwrap_or_default();
                let conns = conns.clone();
                std::thread::spawn(move || match reach(at) {
                    Some((a, s)) => {
                        conns.lock().unwrap().insert(0, Conn { ip: a.ip(), open: None });
                        serve(0, s, conns);
                    }
                    None => {
                        eprintln!("linking: no address answered");
                        say(format_args!("closed 0"));
                    }
                });
            }
            Some("out") => {
                let m = Msg::unpack(&unhex(l.get(2).ok_or("bad line")?)?)?;
                if let Some((s, p)) = conns.lock().unwrap().get(&id(1)?).and_then(|c| c.open.as_ref()) {
                    let b = p.lock().unwrap().seal(&m)?;
                    let _ = put(&mut &*s, &b);
                }
            }
            Some("close") => {
                if let Some((s, _)) = conns.lock().unwrap().get(&id(1)?).and_then(|c| c.open.as_ref()) {
                    let _ = s.shutdown(Shutdown::Both);
                }
            }
            None => goodbye(&d, &mine),
            _ => return Err("bad line".into()),
        }
    }
}

/// Starts this program again as one of the two, with nothing of ours but the two pipes.
pub fn start(role: &str) -> Res<std::process::Child> {
    use std::process::{Command, Stdio};
    // not its path: after an update that is another version, or gone
    let mut c = Command::new("/proc/self/exe");
    c.args(["outside", role]).env_clear().current_dir("/").stdin(Stdio::piped()).stdout(Stdio::piped());
    c.spawn().map_err(err)
}

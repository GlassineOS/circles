// SPDX-License-Identifier: GPL-2.0-or-later
//! The lockdown of the process that strangers' bytes reach: no files at all and none of the
//! session's sockets (Landlock), and only the system calls it needs (seccomp). If any of it can't be
//! had, the process doesn't run.

use circles_core::{err, Res};
use landlock::{Access, AccessFs, AccessNet, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetStatus, Scope, ABI};
use libseccomp::{ScmpAction, ScmpArgCompare, ScmpCompareOp, ScmpFilterContext, ScmpSyscall};

const ALLOWED: &[&str] = &[
    // memory, threads, time
    "brk",
    "mmap",
    "mmap2",
    "munmap",
    "mprotect",
    "mremap",
    "madvise",
    "futex",
    "futex_time64",
    "clone",
    "clone3",
    "exit",
    "exit_group",
    "rt_sigaction",
    "rt_sigprocmask",
    "rt_sigreturn",
    "sigreturn",
    "sigaltstack",
    "sched_yield",
    "nanosleep",
    // how the kernel goes on with a wait after the device slept
    "restart_syscall",
    "clock_nanosleep",
    "clock_nanosleep_time64",
    "clock_gettime",
    "clock_gettime64",
    "gettimeofday",
    "getrandom",
    "gettid",
    "getpid",
    "tkill",
    "set_tid_address",
    "set_robust_list",
    "sched_getaffinity",
    "membarrier",
    "rseq",
    // the pipes to the service, and sockets that are open
    "read",
    "write",
    "readv",
    "writev",
    "close",
    "fcntl",
    "fcntl64",
    "ioctl",
    "pipe2",
    "eventfd2",
    "poll",
    "ppoll",
    "ppoll_time64",
    "epoll_create1",
    "epoll_ctl",
    "epoll_wait",
    "epoll_pwait",
    "epoll_pwait2",
    "bind",
    "listen",
    "accept4",
    "connect",
    "getsockname",
    "getpeername",
    "setsockopt",
    "getsockopt",
    "sendto",
    "recvfrom",
    "sendmsg",
    "recvmsg",
    "shutdown",
];

/// `tcp`: linking talks to strangers over TCP. Finding must not.
pub fn enter(tcp: bool) -> Res<()> {
    let hard = Ruleset::default().set_compatibility(CompatLevel::HardRequirement);
    let r =
        hard.handle_access(AccessFs::from_all(ABI::V5)).map_err(err)?.scope(Scope::from_all(ABI::V6)).map_err(err)?;
    let r = if tcp { r } else { r.handle_access(AccessNet::from_all(ABI::V4)).map_err(err)? };
    // what newer kernels can refuse as well; the filter below closes the same doors
    let r = r.set_compatibility(CompatLevel::BestEffort).handle_access(AccessFs::from_all(ABI::V9)).map_err(err)?;
    let s = r.create().map_err(err)?.restrict_self().map_err(err)?;
    if s.ruleset == RulesetStatus::NotEnforced || !s.no_new_privs {
        return Err("no Landlock".into());
    }
    filter().map_err(err)
}

fn filter() -> Result<(), libseccomp::error::SeccompError> {
    let mut f = ScmpFilterContext::new(ScmpAction::KillProcess)?;
    for n in ALLOWED {
        // a call that this processor doesn't have
        if let Ok(c) = ScmpSyscall::from_name(n) {
            f.add_rule(ScmpAction::Allow, c)?;
        }
    }
    let first = |v: i32| [ScmpArgCompare::new(0, ScmpCompareOp::Equal, v as u64)];
    // no Unix sockets: those lead to the session's bus and key store
    for d in [libc::AF_INET, libc::AF_INET6, libc::AF_NETLINK] {
        f.add_rule_conditional(ScmpAction::Allow, ScmpSyscall::from_name("socket")?, &first(d))?;
    }
    f.add_rule_conditional(ScmpAction::Allow, ScmpSyscall::from_name("prctl")?, &first(libc::PR_SET_NAME))?;
    f.load()
}

/// Takes the place of the C library's, which asks over a Unix socket. Those stay shut, and the same
/// question works over an internet socket.
///
/// # Safety
/// `name` is a C string, as for the C library's function.
#[no_mangle]
pub unsafe extern "C" fn if_nametoindex(name: *const libc::c_char) -> libc::c_uint {
    let mut r: libc::ifreq = std::mem::zeroed();
    let n = libc::strlen(name);
    if n >= r.ifr_name.len() {
        return 0;
    }
    std::ptr::copy_nonoverlapping(name, r.ifr_name.as_mut_ptr(), n);
    let s = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
    if s < 0 {
        return 0;
    }
    let ok = libc::ioctl(s, libc::SIOCGIFINDEX as _, &mut r) == 0;
    libc::close(s);
    if ok {
        r.ifr_ifru.ifru_ifindex as libc::c_uint
    } else {
        0
    }
}

/// `glassine-circles-service lockdown`: tries from inside what must not work, each in a process of
/// its own, and fails if anything does. For a new device or kernel.
pub fn check() -> Res<()> {
    let me = std::env::current_exe().map_err(err)?;
    let mut bad = 0;
    for what in ["read", "write", "unix", "exec", "kill", "ptrace", "tcp", "udp"] {
        let run = |locked: &str| {
            let o = std::process::Command::new(&me).args(["lockdown", what, locked]).output();
            o.is_ok_and(|o| o.stdout == b"done\n")
        };
        let (open, shut) = (run("open"), run("locked"));
        // Finding needs UDP; everything else has to work outside and fail inside. Many systems refuse
        // ptrace of a parent anyway.
        let good = (open || what == "ptrace") && shut == (what == "udp");
        bad += !good as u32;
        println!("{what:<7} {} outside, {} inside{}", word(open), word(shut), if good { "" } else { "   WRONG" });
    }
    if bad == 0 {
        Ok(())
    } else {
        Err("the lockdown doesn't hold here".into())
    }
}

fn word(done: bool) -> &'static str {
    if done {
        "works"
    } else {
        "fails"
    }
}

pub fn attempt(what: &str, locked: bool) -> Res<()> {
    // SAFETY: plain system calls without pointers.
    let parent = unsafe { libc::getppid() };
    let sys = |r: libc::c_long| if r == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) };
    if locked {
        enter(false)?;
    }
    let r = match what {
        "read" => std::fs::read("/proc/self/status").map(drop),
        "write" => std::fs::File::create(format!("/tmp/circles-lockdown-{}", std::process::id())).map(drop),
        "unix" => std::os::unix::net::UnixDatagram::unbound().map(drop),
        "exec" => std::process::Command::new("/bin/true").status().map(drop),
        "kill" => sys(unsafe { libc::kill(parent, 0) } as _),
        "ptrace" => sys(unsafe { libc::ptrace(libc::PTRACE_SEIZE, parent, 0, 0) } as _),
        "tcp" => std::net::TcpListener::bind("127.0.0.1:0").map(drop),
        "udp" => std::net::UdpSocket::bind("127.0.0.1:0").map(drop),
        _ => return Err("?".into()),
    };
    if !locked && what == "write" {
        let _ = std::fs::remove_file(format!("/tmp/circles-lockdown-{}", std::process::id()));
    }
    r.map_err(err)?;
    println!("done");
    Ok(())
}

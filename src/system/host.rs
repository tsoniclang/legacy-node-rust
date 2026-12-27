pub fn linux() -> bool {
    cfg!(target_os = "linux")
}
pub fn signalRows(names: &mut Vec<tsonic_runtime::Text>, values: &mut Vec<i32>) {
    names.clear();
    values.clear();
    for (name, id) in [
        ("SIGHUP", 1),
        ("SIGINT", 2),
        ("SIGQUIT", 3),
        ("SIGILL", 4),
        ("SIGTRAP", 5),
        ("SIGABRT", 6),
        ("SIGIOT", 6),
        ("SIGBUS", if linux() { 7 } else { 10 }),
        ("SIGFPE", 8),
        ("SIGKILL", 9),
        ("SIGUSR1", if linux() { 10 } else { 30 }),
        ("SIGSEGV", 11),
        ("SIGUSR2", if linux() { 12 } else { 31 }),
        ("SIGPIPE", 13),
        ("SIGALRM", 14),
        ("SIGTERM", 15),
        ("SIGCHLD", if linux() { 17 } else { 20 }),
        ("SIGSTKFLT", if linux() { 16 } else { 0 }),
        ("SIGCONT", if linux() { 18 } else { 19 }),
        ("SIGSTOP", if linux() { 19 } else { 17 }),
        ("SIGTSTP", if linux() { 20 } else { 18 }),
        ("SIGTTIN", 21),
        ("SIGTTOU", 22),
        ("SIGURG", if linux() { 23 } else { 16 }),
        ("SIGXCPU", 24),
        ("SIGXFSZ", 25),
        ("SIGVTALRM", 26),
        ("SIGPROF", 27),
        ("SIGWINCH", 28),
        ("SIGIO", if linux() { 29 } else { 23 }),
        ("SIGPOLL", if linux() { 29 } else { 0 }),
        ("SIGPWR", if linux() { 30 } else { 0 }),
        ("SIGINFO", if linux() { 0 } else { 29 }),
        ("SIGSYS", if linux() { 31 } else { 12 }),
    ] {
        if id != 0 {
            names.push(name.into());
            values.push(id)
        }
    }
}
pub fn errorRows(names: &mut Vec<tsonic_runtime::Text>, values: &mut Vec<i32>) {
    names.clear();
    values.clear();
    for &(name, id) in crate::system_errno::ROWS {
        names.push(name.into());
        values.push(id)
    }
}

//! Qué procesos son de la sesión, y cómo se cortan.

use std::{
    collections::{HashMap, HashSet},
    fs,
    thread::sleep,
    time::{Duration, Instant},
};

use rustix::process::{Pid, Signal, WaitOptions, getpid, kill_process, wait};
use tracing::{info, warn};

/// Lo que interesa de `/proc/PID/stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Process {
    parent: i32,
    session: i32,
    zombie: bool,
}

fn parse(stat: &str) -> Option<Process> {
    // El nombre va entre paréntesis y puede tener cualquier cosa, también paréntesis.
    let mut fields = stat.rsplit_once(')')?.1.split_ascii_whitespace();
    let zombie = matches!(fields.next()?, "Z" | "X");
    let parent = fields.next()?.parse().ok()?;
    let session = fields.nth(1)?.parse().ok()?;
    Some(Process {
        parent,
        session,
        zombie,
    })
}

fn all() -> HashMap<i32, Process> {
    let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
    entries
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            let stat = fs::read(entry.path().join("stat")).ok()?;
            Some((pid, parse(&String::from_utf8_lossy(&stat))?))
        })
        .collect()
}

/// Descendientes de `root` que siguen en su sesión de terminal. Uno que creó la suya, como
/// `tmux`, pidió seguir después de cerrar sesión.
fn descendants(root: i32, all: &HashMap<i32, Process>) -> Vec<i32> {
    let Some(session) = all.get(&root).map(|process| process.session) else {
        return Vec::new();
    };
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for (pid, process) in all {
        children.entry(process.parent).or_default().push(*pid);
    }
    let mut seen = HashSet::from([root]);
    let mut pending = vec![root];
    while let Some(pid) = pending.pop() {
        let new = children.get(&pid).into_iter().flatten();
        pending.extend(new.filter(|child| seen.insert(**child)));
    }
    seen.remove(&root);
    seen.retain(|pid| {
        all.get(pid)
            .is_some_and(|process| process.session == session && !process.zombie)
    });
    seen.into_iter().collect()
}

pub fn signal(pid: i32, signal: Signal) {
    if let Some(pid) = Pid::from_raw(pid) {
        // Falla si ya terminó.
        let _ = kill_process(pid, signal);
    }
}

/// Recoge los procesos que terminaron, para que no queden como zombis.
pub fn finished() -> Vec<(i32, bool)> {
    let mut finished = Vec::new();
    while let Ok(Some((pid, status))) = wait(WaitOptions::NOHANG) {
        if status.exited() || status.signaled() {
            finished.push((pid.as_raw_nonzero().get(), status.exit_status() == Some(0)));
        }
    }
    finished
}

/// Pide terminar a todo lo que abrió la sesión, salvo a `except`. Lo que no hace caso en `patience`
/// se corta.
pub fn end_all(patience: Duration, except: Option<i32>) {
    let start = Instant::now();
    let mut asked = HashSet::new();
    loop {
        finished();
        let mut left = descendants(getpid().as_raw_nonzero().get(), &all());
        left.retain(|pid| Some(*pid) != except);
        if left.is_empty() {
            return;
        }
        let elapsed = start.elapsed();
        if elapsed > patience + Duration::from_secs(1) {
            warn!(procesos = left.len(), "no se pudo cerrar todo");
            return;
        }
        for pid in left {
            if elapsed > patience {
                info!(pid, "no terminó a tiempo: se corta");
                signal(pid, Signal::KILL);
            } else if asked.insert(pid) {
                signal(pid, Signal::TERM);
            }
        }
        sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_anything_inside() {
        let process = parse("42 (a) S 1 (b) S 7 42 9 34816 42 4194304").unwrap();
        assert_eq!((process.parent, process.session), (7, 9));
        assert!(!process.zombie);
        assert!(parse("42 (sh) Z 7 42 9").unwrap().zombie);
        assert_eq!(parse("basura"), None);
        assert_eq!(parse("1 (x) S"), None);
    }

    #[test]
    fn who_asked_to_stay_is_left_alone() {
        let process = |parent, session| Process {
            parent,
            session,
            zombie: false,
        };
        // 10 es la sesión; 13 creó la suya, y 14 es de otro.
        let all = HashMap::from([
            (1, process(0, 1)),
            (10, process(1, 5)),
            (11, process(10, 5)),
            (12, process(11, 5)),
            (13, process(10, 13)),
            (14, process(1, 5)),
        ]);
        let mut found = descendants(10, &all);
        found.sort_unstable();
        assert_eq!(found, [11, 12]);
        assert!(descendants(99, &all).is_empty());
    }
}

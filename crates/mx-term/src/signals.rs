use std::time::Duration;

#[cfg(unix)]
use rustix::process::{Pid, Signal, kill_process, kill_process_group};

pub const GRACE: Duration = Duration::from_secs(3);

#[cfg(windows)]
fn signal(pid: u32) -> bool {
    if pid <= 4 {
        return false;
    }
    mx_core::proc::kill_group(pid, true);
    true
}

#[cfg(windows)]
pub fn hang_up(pid: u32) -> bool {
    signal(pid)
}

#[cfg(windows)]
pub fn force_kill(pid: u32) -> bool {
    signal(pid)
}

#[cfg(unix)]
fn signal(pid: u32, sig: Signal) -> bool {
    let Some(pid) = i32::try_from(pid).ok().filter(|p| *p > 1).and_then(Pid::from_raw) else {
        return false;
    };
    kill_process_group(pid, sig).is_ok() || kill_process(pid, sig).is_ok()
}

#[cfg(unix)]
pub fn hang_up(pid: u32) -> bool {
    signal(pid, Signal::HUP)
}

#[cfg(unix)]
pub fn force_kill(pid: u32) -> bool {
    signal(pid, Signal::KILL)
}

#[cfg(unix)]
pub fn exit_code(status: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.code().or_else(|| status.signal().map(|s| -s))
}

#[cfg(unix)]
pub fn idle_shell(pty: impl std::os::fd::AsFd, pid: u32) -> bool {
    let Ok(group) = rustix::termios::tcgetpgrp(pty) else { return false };
    Pid::as_raw(Some(group)) as u32 == pid && shell_without_children(pid)
}

#[cfg(target_os = "linux")]
fn shell_without_children(pid: u32) -> bool {
    const SHELLS: [&str; 6] = ["zsh", "bash", "fish", "sh", "dash", "ksh"];
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    let children = std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_else(|_| "?".into());
    SHELLS.contains(&comm.trim()) && children.trim().is_empty()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn shell_without_children(_: u32) -> bool {
    true
}

#[cfg(any(test, unix))]
const BASH_TOOL_MARK: &str = "/shell-snapshots/snapshot-";

#[cfg(target_os = "linux")]
pub fn runs_bash_tool(pid: u32) -> bool {
    let mut level = vec![pid];
    for _ in 0..3 {
        let children: Vec<u32> = level.iter().flat_map(|p| children_of(*p)).collect();
        if children.iter().any(|c| {
            let cmdline = std::fs::read(format!("/proc/{c}/cmdline")).unwrap_or_default();
            String::from_utf8_lossy(&cmdline).contains(BASH_TOOL_MARK)
        }) {
            return true;
        }
        level = children;
    }
    false
}

#[cfg(target_os = "linux")]
fn children_of(pid: u32) -> Vec<u32> {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else { return Vec::new() };
    tasks
        .flatten()
        .filter_map(|t| std::fs::read_to_string(t.path().join("children")).ok())
        .flat_map(|c| c.split_whitespace().filter_map(|p| p.parse().ok()).collect::<Vec<u32>>())
        .collect()
}

#[cfg(target_os = "linux")]
pub fn has_children(pid: u32) -> bool {
    !children_of(pid).is_empty()
}

#[cfg(all(unix, not(target_os = "linux")))]
pub fn has_children(pid: u32) -> bool {
    has_child_in_listing(&ps_listing(), pid)
}

#[cfg(windows)]
pub fn has_children(_: u32) -> bool {
    false
}

#[cfg(all(unix, not(target_os = "linux")))]
pub fn runs_bash_tool(pid: u32) -> bool {
    runs_bash_tool_by_ps(pid)
}

#[cfg(windows)]
pub fn runs_bash_tool(_: u32) -> bool {
    false
}

#[cfg(all(unix, any(test, not(target_os = "linux"))))]
fn runs_bash_tool_by_ps(pid: u32) -> bool {
    bash_tool_in_listing(&ps_listing(), pid)
}

#[cfg(all(unix, any(test, not(target_os = "linux"))))]
fn ps_listing() -> std::sync::Arc<str> {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    const FRESH: Duration = Duration::from_secs(5);
    static LAST: Mutex<Option<(Instant, Arc<str>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, listing)) = last.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
        return listing.clone();
    }
    let out = std::process::Command::new("ps")
        .args(["-A", "-ww", "-o", "pid=", "-o", "ppid=", "-o", "command="])
        .stderr(std::process::Stdio::null())
        .output();
    let listing: Arc<str> = out.map(|o| String::from_utf8_lossy(&o.stdout).into()).unwrap_or_else(|_| "".into());
    *last = Some((Instant::now(), listing.clone()));
    listing
}

#[cfg(any(test, all(unix, not(target_os = "linux"))))]
fn bash_tool_in_listing(listing: &str, pid: u32) -> bool {
    let rows: Vec<(u32, u32, &str)> = listing
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let child = cols.next()?.parse().ok()?;
            let parent = cols.next()?.parse().ok()?;
            Some((child, parent, line))
        })
        .collect();
    let mut level = vec![pid];
    for _ in 0..3 {
        let children: Vec<&(u32, u32, &str)> = rows.iter().filter(|r| level.contains(&r.1)).collect();
        if children.iter().any(|r| r.2.contains(BASH_TOOL_MARK)) {
            return true;
        }
        level = children.iter().map(|r| r.0).collect();
    }
    false
}

#[cfg(all(unix, not(target_os = "linux")))]
fn has_child_in_listing(listing: &str, pid: u32) -> bool {
    listing
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1)?.parse::<u32>().ok())
        .any(|parent| parent == pid)
}

#[cfg(unix)]
pub fn redraw(pty: impl std::os::fd::AsFd) {
    if let Ok(group) = rustix::termios::tcgetpgrp(pty) {
        let _ = kill_process_group(group, Signal::WINCH);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_signals_init_or_zero() {
        assert!(!hang_up(0));
        assert!(!hang_up(1));
        assert!(!force_kill(1));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn spots_a_bash_tool_command_among_descendants() {
        use std::os::unix::process::CommandExt;
        use std::process::Command;
        let script = "exec -a 'zsh -c source /home/u/.claude/shell-snapshots/snapshot-zsh-1.sh' sleep 30 & wait";
        let mut tool = Command::new("bash").args(["-c", script]).process_group(0).spawn().unwrap();
        let mut plain = Command::new("bash").args(["-c", "sleep 30 & wait"]).process_group(0).spawn().unwrap();
        let found = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            runs_bash_tool(tool.id())
        });
        let forked = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            !children_of(plain.id()).is_empty()
        });
        let missed = forked && !runs_bash_tool(plain.id());
        let by_ps = runs_bash_tool_by_ps(tool.id()) && !runs_bash_tool_by_ps(plain.id());
        force_kill(tool.id());
        force_kill(plain.id());
        let _ = (tool.wait(), plain.wait());
        assert!(found);
        assert!(missed);
        assert!(by_ps);
    }

    #[test]
    fn listing_finds_the_mark_up_to_three_levels_below() {
        let listing = "\
  10     1 claude
  11    10 node mcp-server.js
  12    10 /bin/zsh -c source /Users/u/.claude/shell-snapshots/snapshot-zsh-1.sh && eval 'sleep 300'
  13    12 sleep 300
  20     1 claude
  21    20 node mcp-server.js
  30     1 bash
  31    30 bash
  32    31 bash
  33    32 bash
  34    33 /bin/zsh -c source /Users/u/.claude/shell-snapshots/snapshot-zsh-2.sh
";
        assert!(bash_tool_in_listing(listing, 10));
        assert!(!bash_tool_in_listing(listing, 20));
        assert!(bash_tool_in_listing(listing, 31));
        assert!(!bash_tool_in_listing(listing, 30));
        assert!(!bash_tool_in_listing(listing, 12));
    }
}

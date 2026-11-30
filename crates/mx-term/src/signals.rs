use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process, kill_process_group};

pub const GRACE: Duration = Duration::from_secs(3);

fn signal(pid: u32, sig: Signal) -> bool {
    let Some(pid) = i32::try_from(pid).ok().filter(|p| *p > 1).and_then(Pid::from_raw) else {
        return false;
    };
    kill_process_group(pid, sig).is_ok() || kill_process(pid, sig).is_ok()
}

pub fn hang_up(pid: u32) -> bool {
    signal(pid, Signal::HUP)
}

pub fn force_kill(pid: u32) -> bool {
    signal(pid, Signal::KILL)
}

pub fn exit_code(status: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.code().or_else(|| status.signal().map(|s| -s))
}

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

#[cfg(not(target_os = "linux"))]
fn shell_without_children(_: u32) -> bool {
    true
}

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

#[cfg(not(target_os = "linux"))]
pub fn runs_bash_tool(_: u32) -> bool {
    false
}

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
        force_kill(tool.id());
        force_kill(plain.id());
        let _ = (tool.wait(), plain.wait());
        assert!(found);
        assert!(missed);
    }
}

//! Safe cleaning: a fixed allow-list, protection for the app/game in front,
//! and a small report with the RAM that was actually freed.

use std::collections::{HashMap, HashSet, VecDeque};
use std::thread;
use std::time::Duration;

use crate::model::TerminateError;
use crate::platform;

/// The only executables Clean may close.
///
/// Windows processes, security software, drivers, shell parts, audio, network
/// and unknown processes are never on this list. Matching is case-insensitive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllowEntry {
    pub exe: &'static str,
    pub friendly: &'static str,
}

pub const ALLOW_LIST: &[AllowEntry] = &[
    // Chat, music and sync apps that often keep running in the background.
    AllowEntry { exe: "spotify.exe", friendly: "Spotify" },
    AllowEntry { exe: "spotifywebhelper.exe", friendly: "Spotify helper" },
    AllowEntry { exe: "discord.exe", friendly: "Discord" },
    AllowEntry { exe: "slack.exe", friendly: "Slack" },
    AllowEntry { exe: "ms-teams.exe", friendly: "Microsoft Teams" },
    AllowEntry { exe: "teams.exe", friendly: "Microsoft Teams (classic)" },
    AllowEntry { exe: "telegram.exe", friendly: "Telegram" },
    AllowEntry { exe: "whatsapp.exe", friendly: "WhatsApp" },
    AllowEntry { exe: "skype.exe", friendly: "Skype" },
    AllowEntry { exe: "onedrive.exe", friendly: "OneDrive" },
    AllowEntry { exe: "dropbox.exe", friendly: "Dropbox" },
    // Game launchers. If a game is in front, its launcher is protected
    // because it is an ancestor of the foreground process.
    AllowEntry { exe: "steam.exe", friendly: "Steam" },
    AllowEntry { exe: "steamwebhelper.exe", friendly: "Steam helper" },
    AllowEntry { exe: "epicgameslauncher.exe", friendly: "Epic Games Launcher" },
    AllowEntry { exe: "epicwebhelper.exe", friendly: "Epic Games helper" },
    AllowEntry { exe: "eadesktop.exe", friendly: "EA app" },
    AllowEntry { exe: "origin.exe", friendly: "Origin" },
    AllowEntry { exe: "ubisoftconnect.exe", friendly: "Ubisoft Connect" },
    AllowEntry { exe: "upc.exe", friendly: "Ubisoft Connect (old)" },
    AllowEntry { exe: "battle.net.exe", friendly: "Battle.net" },
    AllowEntry { exe: "galaxyclient.exe", friendly: "GOG Galaxy" },
    AllowEntry { exe: "riotclientservices.exe", friendly: "Riot Client" },
    // Known startup extras.
    AllowEntry { exe: "wallpaper32.exe", friendly: "Wallpaper Engine" },
    AllowEntry { exe: "wallpaper64.exe", friendly: "Wallpaper Engine" },
    AllowEntry { exe: "jusched.exe", friendly: "Java updater" },
    AllowEntry { exe: "googleupdate.exe", friendly: "Google updater" },
    AllowEntry { exe: "microsoftedgeupdate.exe", friendly: "Edge updater" },
    AllowEntry { exe: "ituneshelper.exe", friendly: "iTunes helper" },
    AllowEntry { exe: "adobecollabsync.exe", friendly: "Adobe Collab Sync" },
    AllowEntry { exe: "ccxprocess.exe", friendly: "Adobe Creative Cloud helper" },
    AllowEntry { exe: "adobeipcbroker.exe", friendly: "Adobe IPC Broker" },
    AllowEntry { exe: "acrotray.exe", friendly: "Adobe Acrobat helper" },
];

/// Looks up an executable name in the fixed safe list.
pub fn allow_entry(exe_name: &str) -> Option<&'static AllowEntry> {
    ALLOW_LIST
        .iter()
        .find(|entry| entry.exe.eq_ignore_ascii_case(exe_name.trim()))
}

/// A process as reported by the platform layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawProcess {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_name: String,
    pub image_path: Option<String>,
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub pid: u32,
    pub exe_name: String,
    pub friendly: &'static str,
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateGroup {
    pub exe_name: String,
    pub friendly: &'static str,
    pub pids: Vec<u32>,
    pub memory_bytes: u64,
}

impl CandidateGroup {
    pub fn count(&self) -> usize {
        self.pids.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedProc {
    pub pid: u32,
    pub exe_name: String,
    pub friendly: &'static str,
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedProc {
    pub pid: u32,
    pub exe_name: String,
    pub friendly: &'static str,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanOutcome {
    pub closed: Vec<ClosedProc>,
    pub skipped: Vec<SkippedProc>,
    /// Increase in available physical RAM around the clean.
    pub freed_bytes: u64,
    /// Sum of the working sets of the processes that were closed.
    pub closed_memory_bytes: u64,
}

fn bytes_to_mb_rounded(bytes: u64) -> u64 {
    (bytes as f64 / 1_048_576.0).round() as u64
}

impl CleanOutcome {
    pub fn freed_mb(&self) -> u64 {
        bytes_to_mb_rounded(self.freed_bytes)
    }

    pub fn closed_memory_mb(&self) -> u64 {
        bytes_to_mb_rounded(self.closed_memory_bytes)
    }

    /// Friendly app names, unique, in the order they were closed.
    pub fn closed_names(&self) -> Vec<String> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut names = Vec::new();
        for proc in &self.closed {
            if seen.insert(proc.friendly) {
                names.push(proc.friendly.to_string());
            }
        }
        names
    }

    pub fn closed_headline(&self) -> String {
        if self.closed.is_empty() {
            return "Nothing was closed.".to_string();
        }
        let count = self.closed.len();
        let noun = if count == 1 { "process" } else { "processes" };
        format!(
            "Closed {} background {}: {}.",
            count,
            noun,
            self.closed_names().join(", ")
        )
    }

    pub fn freed_headline(&self) -> String {
        if self.closed.is_empty() {
            return String::new();
        }
        let freed = self.freed_mb();
        if freed > 0 {
            format!("Freed about {freed} MB of RAM.")
        } else if self.closed_memory_mb() > 0 {
            format!(
                "Windows has not reported extra free RAM yet. These apps used about {} MB.",
                self.closed_memory_mb()
            )
        } else {
            "Windows has not reported extra free RAM yet. Give it a few seconds.".to_string()
        }
    }
}

/// Normalises a Windows path for safe prefix checks.
pub fn normalise_windows_path(path: &str) -> String {
    let mut text = path.trim().replace('/', "\\");
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        text = stripped.to_string();
    }
    while text.ends_with('\\') && text.len() > 3 {
        text.pop();
    }
    text.to_ascii_lowercase()
}

/// True when `path` is inside the Windows directory or one of its children.
pub fn is_under_windows(path: &str, windows_dir: &str) -> bool {
    let windows_dir = normalise_windows_path(windows_dir);
    if windows_dir.is_empty() {
        return false;
    }
    let path = normalise_windows_path(path);
    path == windows_dir
        || (path.starts_with(&windows_dir) && path.as_bytes().get(windows_dir.len()) == Some(&b'\\'))
}

/// PIDs that Clean must never close: Azure Boost, the app/game in front,
/// everything that launched it (its ancestors) and its children.
pub fn protected_pids(
    processes: &[RawProcess],
    current_pid: u32,
    foreground_pid: Option<u32>,
) -> HashSet<u32> {
    let parent_by_pid: HashMap<u32, u32> = processes
        .iter()
        .map(|process| (process.pid, process.parent_pid))
        .collect();
    let mut protected = HashSet::new();
    protected.insert(current_pid);

    // The desktop shell is not a game. If Explorer is in front, its children
    // are ordinary apps and must stay on the candidate list.
    let foreground_pid = foreground_pid.filter(|pid| {
        !processes.iter().any(|process| {
            process.pid == *pid && process.exe_name.eq_ignore_ascii_case("explorer.exe")
        })
    });
    let Some(foreground_pid) = foreground_pid else {
        return protected;
    };
    if foreground_pid == 0 || foreground_pid == current_pid {
        return protected;
    }
    protected.insert(foreground_pid);

    // Walk up to the launcher and desktop shell, with a loop guard.
    let mut current = foreground_pid;
    for _ in 0..24 {
        let Some(&parent) = parent_by_pid.get(&current) else {
            break;
        };
        if parent == 0 || parent == current || !protected.insert(parent) {
            break;
        }
        current = parent;
    }

    // Protect child processes of the foreground app too.
    let mut queue = VecDeque::from([foreground_pid]);
    while let Some(pid) = queue.pop_front() {
        for process in processes {
            if process.parent_pid == pid
                && process.pid != 0
                && process.pid != pid
                && protected.insert(process.pid)
            {
                queue.push_back(process.pid);
            }
        }
    }
    protected
}

/// Chooses what Clean may close from a snapshot.
///
/// A process must be on the allow-list, have a readable image path outside the
/// Windows directory, and must not be protected. Unknown processes are skipped.
pub fn select_candidates(
    processes: &[RawProcess],
    foreground_pid: Option<u32>,
    current_pid: u32,
    windows_dir: &str,
) -> Vec<Candidate> {
    let protected = protected_pids(processes, current_pid, foreground_pid);
    let mut candidates = Vec::new();

    for process in processes {
        if process.pid == 0 || process.pid == 4 || protected.contains(&process.pid) {
            continue;
        }
        let Some(entry) = allow_entry(&process.exe_name) else {
            continue;
        };
        let Some(path) = process.image_path.as_deref() else {
            continue;
        };
        if path.trim().is_empty() || is_under_windows(path, windows_dir) {
            continue;
        }
        let base_name = path.rsplit(['\\', '/']).next().unwrap_or_default();
        if !base_name.eq_ignore_ascii_case(&process.exe_name) {
            continue;
        }
        candidates.push(Candidate {
            pid: process.pid,
            exe_name: process.exe_name.clone(),
            friendly: entry.friendly,
            memory_bytes: process.memory_bytes,
        });
    }

    candidates.sort_by(|a, b| {
        b.memory_bytes
            .cmp(&a.memory_bytes)
            .then_with(|| a.friendly.cmp(b.friendly))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    candidates
}

/// Groups candidates by app for the preview list. Groups with more RAM come first.
pub fn group_candidates(candidates: &[Candidate]) -> Vec<CandidateGroup> {
    let mut groups: Vec<CandidateGroup> = Vec::new();
    for candidate in candidates {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.exe_name.eq_ignore_ascii_case(&candidate.exe_name))
        {
            group.pids.push(candidate.pid);
            group.memory_bytes = group.memory_bytes.saturating_add(candidate.memory_bytes);
        } else {
            groups.push(CandidateGroup {
                exe_name: candidate.exe_name.clone(),
                friendly: candidate.friendly,
                pids: vec![candidate.pid],
                memory_bytes: candidate.memory_bytes,
            });
        }
    }
    groups.sort_by(|a, b| {
        b.memory_bytes
            .cmp(&a.memory_bytes)
            .then_with(|| a.friendly.cmp(b.friendly))
    });
    groups
}

/// Closes the approved candidates after checking each one again against a
/// fresh snapshot, the safe list and the foreground protection rules.
pub fn clean_now(candidates: &[Candidate]) -> CleanOutcome {
    let before = platform::available_ram_bytes();
    let mut outcome = CleanOutcome::default();

    for candidate in candidates {
        let snapshot = platform::snapshot_processes();
        let foreground = platform::foreground_process();
        let protected = protected_pids(
            &snapshot,
            platform::current_pid(),
            foreground.as_ref().map(|(pid, _)| *pid),
        );

        if protected.contains(&candidate.pid) {
            outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: candidate.exe_name.clone(),
                friendly: candidate.friendly,
                reason: "still in use".to_string(),
            });
            continue;
        }

        let Some(current) = snapshot.iter().find(|process| process.pid == candidate.pid) else {
            // It closed on its own. Nothing to report.
            continue;
        };
        let Some(entry) = allow_entry(&current.exe_name) else {
            outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: candidate.friendly,
                reason: "was not safe to close".to_string(),
            });
            continue;
        };
        if !current.exe_name.eq_ignore_ascii_case(&candidate.exe_name) {
            outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: candidate.friendly,
                reason: "changed since the scan".to_string(),
            });
            continue;
        }
        let windows_dir = platform::windows_dir();
        let outside_windows = current
            .image_path
            .as_deref()
            .map(|path| !path.trim().is_empty() && !is_under_windows(path, &windows_dir))
            .unwrap_or(false);
        if !outside_windows {
            outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: entry.friendly,
                reason: "was not safe to close".to_string(),
            });
            continue;
        }

        let foreground_now = platform::foreground_process();
        if foreground_now.as_ref().map(|(pid, _)| *pid) == Some(candidate.pid) {
            outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: entry.friendly,
                reason: "you are using it".to_string(),
            });
            continue;
        }

        match platform::terminate_process(candidate.pid) {
            Ok(()) => outcome.closed.push(ClosedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: entry.friendly,
                memory_bytes: current.memory_bytes,
            }),
            Err(TerminateError::AlreadyGone) => {}
            Err(TerminateError::AccessDenied) => outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: entry.friendly,
                reason: "needs permission".to_string(),
            }),
            Err(TerminateError::Other(code)) => outcome.skipped.push(SkippedProc {
                pid: candidate.pid,
                exe_name: current.exe_name.clone(),
                friendly: entry.friendly,
                reason: format!("could not close (error {code})"),
            }),
        }
    }

    outcome.closed_memory_bytes = outcome.closed.iter().map(|proc| proc.memory_bytes).sum();

    if !outcome.closed.is_empty() {
        // Give Windows a moment to release the working sets.
        thread::sleep(Duration::from_millis(350));
    }
    let after = platform::available_ram_bytes();
    outcome.freed_bytes = after.saturating_sub(before);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS_DIR: &str = r"C:\Windows";

    fn process(pid: u32, parent_pid: u32, exe: &str, path: &str, mb: u64) -> RawProcess {
        RawProcess {
            pid,
            parent_pid,
            exe_name: exe.to_string(),
            image_path: Some(path.to_string()),
            memory_bytes: mb * 1_048_576,
        }
    }

    fn sample_processes() -> Vec<RawProcess> {
        vec![
            process(10, 0, "explorer.exe", r"C:\Windows\explorer.exe", 90),
            process(20, 10, "steam.exe", r"C:\Program Files (x86)\Steam\steam.exe", 300),
            process(21, 20, "steamwebhelper.exe", r"C:\Program Files (x86)\Steam\steamwebhelper.exe", 180),
            process(30, 20, "Game.exe", r"D:\Games\Game\Game.exe", 2500),
            process(40, 10, "Discord.exe", r"C:\Users\frz\AppData\Local\Discord\Discord.exe", 350),
            process(41, 40, "Discord.exe", r"C:\Users\frz\AppData\Local\Discord\Discord.exe", 80),
            process(50, 10, "Spotify.exe", r"C:\Users\frz\AppData\Roaming\Spotify\Spotify.exe", 220),
            process(60, 4, "svchost.exe", r"C:\Windows\System32\svchost.exe", 40),
            process(70, 10, "chrome.exe", r"C:\Program Files\Google\Chrome\Application\chrome.exe", 900),
            process(80, 10, "fakespotify.exe", r"C:\Windows\System32\Spotify.exe", 20),
            process(90, 10, "NoPath.exe", "", 10),
        ]
    }

    #[test]
    fn allow_list_has_expected_user_apps() {
        assert_eq!(allow_entry("DISCORD.EXE").map(|e| e.friendly), Some("Discord"));
        assert_eq!(allow_entry("spötify.exe"), None);
        assert_eq!(allow_entry("Spotify.exe").map(|e| e.friendly), Some("Spotify"));
        assert_eq!(allow_entry("steamwebhelper.exe").map(|e| e.friendly), Some("Steam helper"));
        assert_eq!(allow_entry("OneDrive.exe").map(|e| e.friendly), Some("OneDrive"));
    }

    #[test]
    fn allow_list_never_contains_system_security_or_driver_processes() {
        for name in [
            "System",
            "Registry",
            "smss.exe",
            "csrss.exe",
            "wininit.exe",
            "services.exe",
            "lsass.exe",
            "winlogon.exe",
            "svchost.exe",
            "explorer.exe",
            "dwm.exe",
            "sihost.exe",
            "taskhostw.exe",
            "audiodg.exe",
            "SearchIndexer.exe",
            "MsMpEng.exe",
            "SecurityHealthService.exe",
            "SecurityHealthSystray.exe",
            "nvcontainer.exe",
            "igfxEM.exe",
            "RtkAudUService64.exe",
            "chrome.exe",
            "msedge.exe",
            "firefox.exe",
            "winword.exe",
            "OUTLOOK.EXE",
            "zoom.exe",
        ] {
            assert!(allow_entry(name).is_none(), "{name} must not be on the safe list");
        }
    }

    #[test]
    fn windows_path_check_handles_case_slashes_and_long_prefixes() {
        assert!(is_under_windows(r"C:\Windows\System32\svchost.exe", WINDOWS_DIR));
        assert!(is_under_windows(r"c:/windows/system32/svchost.exe", r"c:\windows"));
        assert!(is_under_windows(r"\\?\C:\Windows\Temp\app.exe", WINDOWS_DIR));
        assert!(is_under_windows(r"C:\Windows", r"C:\Windows\"));
        assert!(!is_under_windows(r"C:\Windows.old\app.exe", WINDOWS_DIR));
        assert!(!is_under_windows(r"C:\Users\frz\Spotify.exe", WINDOWS_DIR));
        assert!(!is_under_windows(r"C:\Windows\System32\svchost.exe", ""));
    }

    #[test]
    fn selects_only_safe_user_processes() {
        let candidates = select_candidates(&sample_processes(), None, 9999, WINDOWS_DIR);
        let names: Vec<&str> = candidates.iter().map(|c| c.exe_name.as_str()).collect();
        // Sorted by RAM: Discord, Steam, Spotify, Steam helper, Discord. The fake
        // Spotify under C:\Windows, svchost, Chrome, Game and NoPath are excluded.
        assert_eq!(
            names,
            vec![
                "Discord.exe",
                "steam.exe",
                "Spotify.exe",
                "steamwebhelper.exe",
                "Discord.exe"
            ]
        );
        assert!(candidates.iter().all(|c| c.pid != 30 && c.pid != 60 && c.pid != 80 && c.pid != 90));
    }

    #[test]
    fn protects_the_foreground_game_its_launcher_and_children() {
        let candidates = select_candidates(&sample_processes(), Some(30), 9999, WINDOWS_DIR);
        assert!(!candidates.iter().any(|c| c.pid == 30), "the game must stay open");
        assert!(!candidates.iter().any(|c| c.pid == 20), "the game's launcher must stay open");
        // Siblings from the launcher and unrelated apps are still safe to close.
        let pids: Vec<u32> = candidates.iter().map(|c| c.pid).collect();
        assert!(pids.contains(&40));
        assert!(pids.contains(&50));
        assert!(pids.contains(&21));
    }

    #[test]
    fn protects_the_app_itself() {
        let candidates = select_candidates(&sample_processes(), None, 40, WINDOWS_DIR);
        assert!(!candidates.iter().any(|c| c.pid == 40), "current process must stay open");
        assert!(candidates.iter().any(|c| c.pid == 41), "a sibling process is still safe to close");
        assert!(candidates.iter().any(|c| c.pid == 50));
    }

    #[test]
    fn explorer_in_front_does_not_block_clean() {
        // Explorer launched Steam, Discord and Spotify in the sample. When the
        // desktop is in front, those apps are still normal candidates.
        let candidates = select_candidates(&sample_processes(), Some(10), 9999, WINDOWS_DIR);
        let pids: Vec<u32> = candidates.iter().map(|c| c.pid).collect();
        assert!(pids.contains(&40));
        assert!(pids.contains(&50));
        assert!(pids.contains(&20));
        assert_eq!(candidates.len(), 5);
    }

    #[test]
    fn protected_set_handles_parent_cycles_and_children() {
        let processes = vec![
            process(1, 2, "a.exe", r"C:\Apps\a.exe", 1),
            process(2, 1, "b.exe", r"C:\Apps\b.exe", 1),
            process(3, 1, "c.exe", r"C:\Apps\c.exe", 1),
            process(4, 3, "d.exe", r"C:\Apps\d.exe", 1),
        ];
        let protected = protected_pids(&processes, 99, Some(1));
        assert!(protected.contains(&99));
        assert!(protected.contains(&1));
        assert!(protected.contains(&2), "cycle parent is protected");
        assert!(protected.contains(&3), "child is protected");
        assert!(protected.contains(&4), "grandchild is protected");
    }

    #[test]
    fn groups_merge_processes_and_sort_by_ram() {
        let candidates = select_candidates(&sample_processes(), None, 9999, WINDOWS_DIR);
        let groups = group_candidates(&candidates);
        // Discord has two processes: 350 + 80 = 430 MB, so it comes first.
        assert_eq!(groups[0].friendly, "Discord");
        assert_eq!(groups[0].count(), 2);
        assert_eq!(groups[0].memory_bytes, 430 * 1_048_576);
        assert_eq!(groups[0].pids.len(), 2);

        let steam = groups.iter().find(|g| g.friendly == "Steam").unwrap();
        assert_eq!(steam.count(), 1);
        assert_eq!(steam.memory_bytes, 300 * 1_048_576);
        assert!(groups.iter().any(|g| g.friendly == "Spotify" && g.count() == 1));
        assert_eq!(groups.iter().map(|g| g.count()).sum::<usize>(), 5);
    }

    #[test]
    fn outcome_headline_lists_apps_once_and_reports_freed_ram() {
        let outcome = CleanOutcome {
            closed: vec![
                ClosedProc { pid: 1, exe_name: "Discord.exe".into(), friendly: "Discord", memory_bytes: 300 * 1_048_576 },
                ClosedProc { pid: 2, exe_name: "Discord.exe".into(), friendly: "Discord", memory_bytes: 120 * 1_048_576 },
                ClosedProc { pid: 3, exe_name: "Spotify.exe".into(), friendly: "Spotify", memory_bytes: 200 * 1_048_576 },
            ],
            skipped: vec![],
            freed_bytes: 410 * 1_048_576,
            closed_memory_bytes: 620 * 1_048_576,
        };
        assert_eq!(outcome.closed_names(), vec!["Discord", "Spotify"]);
        assert_eq!(
            outcome.closed_headline(),
            "Closed 3 background processes: Discord, Spotify."
        );
        assert_eq!(outcome.freed_headline(), "Freed about 410 MB of RAM.");
        assert_eq!(outcome.freed_mb(), 410);
        assert_eq!(outcome.closed_memory_mb(), 620);
    }

    #[test]
    fn outcome_does_not_pretend_if_windows_reports_no_extra_ram() {
        let outcome = CleanOutcome {
            closed: vec![ClosedProc {
                pid: 1,
                exe_name: "Discord.exe".into(),
                friendly: "Discord",
                memory_bytes: 180 * 1_048_576,
            }],
            skipped: vec![],
            freed_bytes: 0,
            closed_memory_bytes: 180 * 1_048_576,
        };
        assert_eq!(outcome.freed_headline(), "Windows has not reported extra free RAM yet. These apps used about 180 MB.");
        assert_eq!(outcome.closed_headline(), "Closed 1 background process: Discord.");
    }

    #[test]
    fn outcome_for_no_closed_processes_is_honest() {
        let outcome = CleanOutcome::default();
        assert_eq!(outcome.closed_headline(), "Nothing was closed.");
        assert_eq!(outcome.freed_headline(), "");
        assert!(outcome.closed_names().is_empty());
    }
}

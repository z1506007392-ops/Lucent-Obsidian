//! What the app's former names (Lucent Obsidian, Lucent, WinGloss, WinGlass) left on this PC beside their programs, which
//! the installer removes: their data folders, once this version has their contents, the browser profile of the versions
//! that were a web page, and installers their updaters downloaded. Runs at every start, so what was in use or could not be
//! taken over yet is tried again.
//!
//! Only names these versions are known to have made are deleted, and a folder only once it is empty.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use super::db::{FORMER, appdata, data_dir, healthy, is_live_db};
use super::media;
use crate::win32::{exit_log, guardian, uninstall};

const FORMER_APPS: [&str; 4] = ["Lucent Obsidian", "Lucent", "WinGloss", "WinGlass"];
const WEB_PROFILES: [&str; 3] = ["com.ayoubyone.lucent", "com.wingloss.app", "com.winglass.app"];
/// Up to 1.0.1 these two lived in the former `%APPDATA%\lucent`.
const TASKBAR_STATE: [&str; 2] = ["taskbar_state.json", "appbars.json"];

/// Before the taskbar is touched: a former version that was killed left the state to give back in its own folder.
pub fn adopt_taskbar_state() {
    if guardian::instance_running(guardian::TAURI_MUTEX) {
        return;
    }
    let (from, to) = (appdata().join("lucent"), data_dir());
    for name in TASKBAR_STATE {
        if !from.join(name).exists() {
            continue;
        }
        let _ = std::fs::create_dir_all(&to);
        // Ours is the newer one.
        let done = if to.join(name).exists() { std::fs::remove_file(from.join(name)) } else { std::fs::rename(from.join(name), to.join(name)) };
        if let Err(err) = done {
            exit_log(&format!("airybar: {name} of a former version: {err}"));
        }
    }
}

/// Everything else. The app's database must be open already, so that it exists and was repaired if it had to be.
pub fn remove() {
    // One that is still there (Windows was not allowed to uninstall it) keeps what it needs.
    if guardian::instance_running(guardian::TAURI_MUTEX) || uninstall::installed(&FORMER_APPS) {
        return;
    }
    remove_downloads(&std::env::temp_dir());
    if let Err(err) = remove_profiles(&appdata(), &data_dir()) {
        exit_log(&format!("airybar: kept the data of a former version: {err}"));
        return;
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from) {
        for id in WEB_PROFILES {
            let _ = std::fs::remove_dir_all(local.join(id).join("EBWebView"));
            let _ = std::fs::remove_dir(local.join(id));
        }
    }
}

/// Oldest first: each version took over the one before it, which only the dates of both can tell. One that has to stay keeps
/// the newer ones too, or the next start would compare it with the wrong one.
fn remove_profiles(base: &Path, data: &Path) -> Result<(), String> {
    for (i, (folder, db)) in FORMER.into_iter().enumerate().rev() {
        let dir = base.join(folder);
        if !dir.is_dir() {
            continue;
        }
        let newer = FORMER[..i].iter().rev().map(|(folder, db)| base.join(folder).join(db)).find(|db| db.exists()).unwrap_or(data.join("lucent.db"));
        if remove_profile(&dir, db, &newer, data).map_err(|err| format!("{folder}: {err}"))? {
            exit_log(&format!("airybar: removed the data of a former version ({folder})"));
        }
    }
    Ok(())
}

/// `newer`: the database that began as a copy of this one. True once the folder is gone. Files that are not the app's stay, and so does their folder.
fn remove_profile(dir: &Path, db: &str, newer: &Path, data: &Path) -> Result<bool, String> {
    if dir.join(db).exists() {
        taken_over(&dir.join(db), newer)?;
        keep_files(dir, data)?;
    }
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let Some(name) = name.to_str() else { continue };
        if matches!(name, "icon_cache" | "icon_cache_128" | "icon_cache_128_cut") {
            let _ = std::fs::remove_dir_all(path);
        } else if name == "widget_media" {
            for file in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                if file.file_name().to_str().is_some_and(media::valid_name) {
                    let _ = std::fs::remove_file(file.path());
                }
            }
            let _ = std::fs::remove_dir(path);
        } else if is_live_db(name) || is_db_copy(name) || TASKBAR_STATE.contains(&name) || matches!(name, "exit.log" | "perf.log" | "lucent.db.rebuild") {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(std::fs::remove_dir(dir).is_ok())
}

/// `lucent.db.backup-<time>` (made before an import) and `lucent.db.damaged-<time>`, with SQLite's files.
fn is_db_copy(name: &str) -> bool {
    ["lucent.db.backup-", "lucent.db.damaged-"].iter().filter_map(|p| name.strip_prefix(p)).any(|rest| {
        let time = rest.strip_suffix("-wal").or(rest.strip_suffix("-shm")).unwrap_or(rest);
        !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit())
    })
}

/// `new` began as a copy of `old`, and is fine. A version without a database always starts from the former one, so `old` was
/// taken over if it was last written before `new` was made. Written later: that version was used again since, and what it
/// holds is nowhere else.
fn taken_over(old: &Path, new: &Path) -> Result<(), String> {
    if !healthy(new) {
        return Err("the new database does not open".into());
    }
    if !healthy(old) {
        return Err("it is damaged and could not be copied whole".into());
    }
    let written = |p: &Path| std::fs::metadata(p).and_then(|m| Ok((m.len(), m.modified()?))).ok();
    let mut wal = old.as_os_str().to_owned();
    wal.push("-wal");
    let last = written(old).into_iter().chain(written(Path::new(&wal)).filter(|(len, _)| *len > 0)).map(|(_, at)| at).max();
    let made = std::fs::metadata(new).and_then(|m| m.created()).map_err(|e| e.to_string())?;
    if last.is_none_or(|at| at > made) {
        return Err("it was used after it was taken over".into());
    }
    if has_settings(old) && !has_settings(new) {
        return Err("its settings are not in the new database".into());
    }
    Ok(())
}

fn has_settings(db: &Path) -> bool {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.query_row("SELECT 1 FROM kv WHERE key = 'settings'", [], |_| Ok(())).optional())
        .is_ok_and(|row| row.is_some())
}

/// Pictures still in use and backups that did not make it over (a locked file did not stop the first start) come now.
fn keep_files(dir: &Path, data: &Path) -> Result<(), String> {
    let db = Connection::open_with_flags(data.join("lucent.db"), OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let used = |name: &str| {
        db.query_row("SELECT EXISTS(SELECT 1 FROM kv WHERE instr(value, ?1)) OR EXISTS(SELECT 1 FROM notes WHERE instr(content, ?1))", params![name], |r| r.get::<_, bool>(0))
    };
    for (sub, wanted) in [("", false), ("widget_media", true)] {
        for file in std::fs::read_dir(dir.join(sub)).into_iter().flatten().flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str() else { continue };
            let target = data.join(sub).join(name);
            let missing = if wanted { media::valid_name(name) && !target.exists() && used(name).map_err(|e| e.to_string())? } else { name.starts_with("lucent.db.backup-") && is_db_copy(name) && !target.exists() };
            if missing {
                std::fs::create_dir_all(data.join(sub)).and_then(|()| std::fs::copy(file.path(), target)).map_err(|e| format!("{name}: {e}"))?;
            }
        }
    }
    Ok(())
}

/// `LucentObsidian_<version>_x64-setup.exe`, and Lucent 2.x's `Lucent-<version>-updater-<random>\Lucent-<version>-installer.exe`.
fn remove_downloads(temp: &Path) {
    let version = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.strip_prefix("LucentObsidian_").and_then(|n| n.strip_suffix("_x64-setup.exe")).is_some_and(version) {
            let _ = std::fs::remove_file(entry.path());
        } else if let Some((v, _)) = name.strip_prefix("Lucent-").and_then(|n| n.split_once("-updater-")).filter(|(v, _)| version(v)) {
            let _ = std::fs::remove_file(entry.path().join(format!("Lucent-{v}-installer.exe")));
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db::Db;

    fn folder(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("lucent-leftovers-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["old/widget_media", "old/icon_cache_128_cut", "new"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        root
    }

    fn profile(dir: &Path, settings: &str) {
        Db::open_file(&dir.join("lucent.db")).unwrap().kv_set("settings", settings).unwrap();
    }

    /// The clock Windows stamps files with moves in steps.
    fn later() {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    #[test]
    fn a_profile_that_was_taken_over_goes_whole() {
        let root = folder("whole");
        let (old, new) = (root.join("old"), root.join("new"));
        profile(&old, "{}");
        for name in ["exit.log", "taskbar_state.json", "lucent.db.backup-17", "lucent.db.damaged-17", "lucent.db.damaged-17-wal", "icon_cache_128_cut/a.png", "widget_media/frame-1.png", "widget_media/frame-2.png"] {
            std::fs::write(old.join(name), name).unwrap();
        }
        later();
        profile(&new, r#"{"startButtonImagePath":"frame-1.png"}"#);
        assert_eq!(remove_profile(&old, "lucent.db", &new.join("lucent.db"), &new), Ok(true));
        assert!(!old.exists());
        assert!(new.join("widget_media/frame-1.png").exists(), "a picture in use that was missing");
        assert!(!new.join("widget_media/frame-2.png").exists(), "one the user took off since");
        assert!(new.join("lucent.db.backup-17").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn other_peoples_files_and_their_folder_stay() {
        let root = folder("foreign");
        let (old, new) = (root.join("old"), root.join("new"));
        profile(&old, "{}");
        for name in ["notes.txt", "lucent.db.backup-mine", "widget_media/holiday.png"] {
            std::fs::write(old.join(name), "mine").unwrap();
        }
        later();
        profile(&new, "{}");
        assert_eq!(remove_profile(&old, "lucent.db", &new.join("lucent.db"), &new), Ok(false));
        assert!(!old.join("lucent.db").exists() && !old.join("icon_cache_128_cut").exists());
        for name in ["notes.txt", "lucent.db.backup-mine", "widget_media/holiday.png"] {
            assert!(old.join(name).exists(), "{name}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_that_are_nowhere_else_stay() {
        let root = folder("kept");
        let (old, new) = (root.join("old"), root.join("new"));
        profile(&old, "{}");
        assert!(remove_profile(&old, "lucent.db", &new.join("lucent.db"), &new).is_err(), "nothing was taken over");
        std::fs::write(new.join("lucent.db"), "unreadable").unwrap();
        assert!(remove_profile(&old, "lucent.db", &new.join("lucent.db"), &new).is_err(), "the copy does not open");
        std::fs::remove_file(new.join("lucent.db")).unwrap();
        later();
        drop(Db::open_file(&new.join("lucent.db")).unwrap());
        assert!(remove_profile(&old, "lucent.db", &new.join("lucent.db"), &new).is_err(), "the copy has no settings");
        profile(&new, "{}");
        later();
        profile(&old, r#"{"theme":"cobalt"}"#);
        assert!(remove_profile(&old, "lucent.db", &new.join("lucent.db"), &new).is_err(), "the former version was used again");
        assert!(old.join("lucent.db").exists() && old.join("icon_cache_128_cut").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn each_former_version_is_held_against_the_next_one() {
        let root = folder("chain");
        let (lucent, obsidian, data) = (root.join("lucent"), root.join("lucent-obsidian"), root.join("airybar"));
        for dir in [&lucent, &obsidian, &data] {
            std::fs::create_dir_all(dir).unwrap();
        }
        // Lucent used again after Lucent Obsidian had taken it over: older than Airybar's data, yet nowhere in it.
        profile(&obsidian, "{}");
        later();
        profile(&lucent, "{}");
        later();
        profile(&data, "{}");
        for _ in 0..2 {
            assert!(remove_profiles(&root, &data).is_err());
            assert!(lucent.join("lucent.db").exists() && obsidian.join("lucent.db").exists());
        }
        std::fs::remove_dir_all(&obsidian).unwrap();
        std::fs::create_dir_all(&obsidian).unwrap();
        profile(&obsidian, "{}");
        // Another folder: Windows gives a file made again under its old name its old date.
        let data = root.join("airybar-2");
        std::fs::create_dir_all(&data).unwrap();
        later();
        profile(&data, "{}");
        assert_eq!(remove_profiles(&root, &data), Ok(()));
        assert!(!lucent.exists() && !obsidian.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_the_updaters_own_downloads_go() {
        let root = folder("temp");
        for dir in ["Lucent-2.1.5-updater-aB3xYz", "Lucent-2.1.5-updater-mine", "Lucent-x-updater-1"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("Lucent-2.1.5-installer.exe"), "x").unwrap();
        }
        let kept = ["Lucent-2.1.5-updater-mine/mine.txt", "Lucent-x-updater-1/Lucent-2.1.5-installer.exe", "LucentObsidian_copy_x64-setup.exe", "Airybar_1.0.1_x64-setup.exe"];
        for name in kept.iter().chain(&["LucentObsidian_3.0.26_x64-setup.exe"]) {
            std::fs::write(root.join(name), "x").unwrap();
        }
        remove_downloads(&root);
        assert!(!root.join("Lucent-2.1.5-updater-aB3xYz").exists() && !root.join("LucentObsidian_3.0.26_x64-setup.exe").exists());
        for name in kept {
            assert!(root.join(name).exists(), "{name}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

//! Finds a newer release on GitHub and, when the player asks for it, puts it in
//! place of this program.

use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

use serde::Deserialize;
use windows::{
    Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider},
    Storage::Streams::IBuffer,
};

use crate::{
    lang::tr,
    sources::{Http, bytes_of, decode, now},
};

const LATEST: &str = "https://api.github.com/repos/enviGit/tft-lite-overlay/releases/latest";
const ARCHIVE: &str = "tft-lite-overlay-x64.zip";
/// Name of the program inside the archive.
const PROGRAM: &str = "tft-lite-overlay.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The program to start again once this one has closed.
static RESTART: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    /// The page for people.
    pub page: String,
    archive: String,
    /// Lowercase hex SHA-256 of the archive.
    sha256: String,
}

/// This version, or another one given by the CI smoke test.
pub fn current() -> String {
    std::env::args()
        .find_map(|arg| arg.strip_prefix("--pretend-version=").map(str::to_owned))
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned())
}

/// Must run on a WinRT thread, like everything here that downloads.
pub fn check() -> Result<Option<Release>, String> {
    // The program that this one replaced can be deleted by now.
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("old"));
    }
    // The number makes each address new, so Windows cannot answer from its
    // cache with a release from an hour ago.
    let address = format!("{LATEST}?t={}", now());
    let release = read_release(&Http::new()?.get(&address)?)?;
    Ok(release.filter(|release| is_newer(&release.version, &current())))
}

/// None when the release has no archive with a checksum.
fn read_release(raw: &[u8]) -> Result<Option<Release>, String> {
    #[derive(Deserialize)]
    struct Response {
        tag_name: String,
        html_url: String,
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
        digest: Option<String>,
    }
    let response: Response = decode(raw)?;
    let asset = response.assets.into_iter().find(|a| a.name == ARCHIVE);
    Ok(asset.and_then(|asset| {
        Some(Release {
            version: response.tag_name.trim_start_matches('v').to_owned(),
            page: response.html_url,
            archive: asset.browser_download_url,
            sha256: asset.digest?.strip_prefix("sha256:")?.to_lowercase(),
        })
    }))
}

fn is_newer(found: &str, current: &str) -> bool {
    let parts = |version: &str| -> Option<Vec<u32>> {
        version.split('.').map(|part| part.parse().ok()).collect()
    };
    match (parts(found), parts(current)) {
        (Some(found), Some(current)) => found > current,
        _ => false,
    }
}

/// Downloads the release and puts it in place. The program has to be started
/// again to use it, see [`restart`].
pub fn install(release: &Release) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = exe.parent().ok_or("no folder")?;
    // Next to the program, which also shows whether the folder can be written.
    let work = folder.join("update");
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", folder.display()))?;
    let done = download(release, &work).and_then(|()| replace(&exe, folder, &work));
    let _ = fs::remove_dir_all(&work);
    done?;
    let _ = RESTART.set(exe);
    Ok(())
}

fn download(release: &Release, work: &Path) -> Result<(), String> {
    let archive = Http::new()?
        .buffer(&release.archive)
        .map_err(|e| e.message().trim().to_owned())?;
    if sha256(&archive).map_err(|e| e.message())? != release.sha256 {
        return Err(tr(
            "pobrany plik ma inną sumę kontrolną",
            "the download has another checksum",
        )
        .into());
    }
    let zip = work.join(ARCHIVE);
    fs::write(&zip, bytes_of(&archive).map_err(|e| e.message())?).map_err(|e| e.to_string())?;
    // Part of Windows since 10 version 1803, so nothing is shipped to unpack.
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let status = Command::new(Path::new(&system).join("System32").join("tar.exe"))
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(work)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("tar: {e}"))?;
    if !status.success() || !work.join(PROGRAM).is_file() {
        return Err(tr("nie udało się rozpakować", "could not unpack").into());
    }
    Ok(())
}

/// A running program cannot be overwritten, but it can be renamed.
fn replace(exe: &Path, folder: &Path, work: &Path) -> Result<(), String> {
    let old = exe.with_extension("old");
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = fs::copy(work.join(PROGRAM), exe) {
        // Back to the version that works.
        let _ = fs::remove_file(exe);
        let _ = fs::rename(&old, exe);
        return Err(e.to_string());
    }
    // The new program has all the data inside, so these may fail.
    let _ = fs::create_dir_all(folder.join("data"));
    for file in ["data/set19.json", "README.md"] {
        let _ = fs::copy(work.join(file), folder.join(file));
    }
    Ok(())
}

/// Called at the very end, when the hotkeys are free for the new program.
pub fn restart() {
    if let Some(exe) = RESTART.get() {
        let _ = Command::new(exe).spawn();
    }
}

/// Shows the page of a release in the browser.
pub fn open_page(release: &Release) {
    if release.page.starts_with("https://github.com/") {
        let _ = Command::new("explorer.exe").arg(&release.page).spawn();
    }
}

fn sha256(data: &IBuffer) -> windows::core::Result<String> {
    let provider = HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha256()?)?;
    let hash = bytes_of(&provider.HashData(data)?)?;
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Storage::Streams::DataWriter;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.2.10", "0.2.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.2.4", "0.2.4"));
        assert!(!is_newer("0.2.3", "0.2.4"));
        assert!(!is_newer("0.3.0-beta", "0.2.4"));
        assert_eq!(current(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn a_release_needs_an_archive_with_a_checksum() {
        let raw = |digest: &str| {
            format!(
                r#"{{"tag_name":"v0.3.0","html_url":"https://github.com/x","assets":[
                    {{"name":"other.txt","browser_download_url":"a","digest":null}},
                    {{"name":"{ARCHIVE}","browser_download_url":"b","digest":{digest}}}]}}"#
            )
        };
        let release = read_release(raw("\"sha256:AB12\"").as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!((&*release.version, &*release.archive), ("0.3.0", "b"));
        assert_eq!(release.sha256, "ab12");
        assert_eq!(read_release(raw("null").as_bytes()).unwrap(), None);
        assert_eq!(read_release(raw("\"md5:1\"").as_bytes()).unwrap(), None);
    }

    #[test]
    fn hashes_like_everyone_else() {
        let writer = DataWriter::new().unwrap();
        writer.WriteBytes(b"abc").unwrap();
        assert_eq!(
            sha256(&writer.DetachBuffer().unwrap()).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_failed_replacement_keeps_the_old_program() {
        let folder = std::env::temp_dir().join(format!("tft-lite-update-{}", std::process::id()));
        let work = folder.join("update");
        fs::create_dir_all(&work).unwrap();
        let exe = folder.join("my overlay.exe");
        fs::write(&exe, "old").unwrap();
        assert!(replace(&exe, &folder, &work).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        fs::write(work.join(PROGRAM), "new").unwrap();
        replace(&exe, &folder, &work).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(
            fs::read_to_string(exe.with_extension("old")).unwrap(),
            "old"
        );
        fs::remove_dir_all(folder).unwrap();
    }
}

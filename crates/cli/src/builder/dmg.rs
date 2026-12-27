//! The macOS disk image: a small window with one large icon, "Install <app>", on a picture that
//! says what to do. The window's look is written into the image here (see `dsstore`), so it doesn't
//! depend on Finder answering a script.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use bach_pack::i18n::{self, Key};
use bach_pack::manifest::Manifest;

use crate::dsstore::{self, Picture, Record};

/// The window's content, in points; the picture is exactly this size.
const WIDTH: u32 = 560;
const HEIGHT: u32 = 380;
/// Finder's window bounds include the title bar above the content.
const TITLE_BAR: u32 = 28;
/// Where the icon's centre sits.
const ICON: (u32, u32) = (280, 186);
const FOLDER: &str = ".background";
const FILE: &str = "background.png";

/// The sentences of the picture, in the app's first language (English when the app offers it).
pub(super) struct Instructions {
    title: String,
    start: String,
    next: String,
    /// What to do when Gatekeeper stops the Setup app; empty for a notarized one.
    blocked: String,
}

impl Instructions {
    pub(super) fn of(manifest: &Manifest, notarized: bool) -> Self {
        let language = i18n::pick(&manifest.locale.languages, &["en".to_string()]);
        let text = |key: Key| {
            let template = manifest.custom_text(key, language.code).unwrap_or_else(|| language.strings.get(key));
            i18n::fill(template, &[("name", &manifest.app.name), ("version", &manifest.app.version)])
        };
        Instructions {
            title: text(Key::install_title),
            start: text(Key::disk_image_start),
            next: text(Key::disk_image_next),
            blocked: if notarized { String::new() } else { text(Key::disk_image_blocked) },
        }
    }
}

/// A compressed disk image holding the folder's contents.
pub(super) fn make(folder: &Path, volume: &str, instructions: &Instructions, output: &Path) -> Result<()> {
    let volume: String = volume.chars().filter(|c| !c.is_control() && *c != '/' && *c != ':').take(27).collect();
    let volume = if volume.trim().is_empty() { "Setup".to_string() } else { volume.trim().to_string() };
    // Without Swift there is no picture; the window is still small, with one large icon.
    let picture = render_background(folder, instructions);
    let writable = output.with_extension("rw.dmg");
    let _ = fs::remove_file(&writable);
    let result = (|| -> Result<()> {
        hdiutil(&["create", "-quiet", "-ov", "-format", "UDRW", "-fs", "HFS+", "-volname", &volume, "-srcfolder"], &[folder, &writable])
            .context("hdiutil couldn't make the disk image")?;
        lay_out(&writable, folder, &volume, picture).context("couldn't lay out the disk image's window")?;
        hdiutil(&["convert", "-quiet", "-format", "UDZO", "-imagekey", "zlib-level=9", "-o"], &[output, &writable])
            .context("hdiutil couldn't compress the disk image")
    })();
    let _ = fs::remove_file(&writable);
    result
}

/// Runs `step` until it works, waiting a little longer each time; the last error when it never does.
fn again(mut step: impl FnMut(u32) -> Result<()>) -> Result<()> {
    let mut result = step(0);
    for attempt in 1..8 {
        if result.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_secs(u64::from(attempt)));
        result = step(attempt);
    }
    result
}

fn hdiutil(args: &[&str], paths: &[&Path]) -> Result<()> {
    let ran = Command::new("hdiutil").args(args).args(paths).output().context("couldn't run hdiutil (it comes with macOS)")?;
    if !ran.status.success() {
        bail!("{} {}", String::from_utf8_lossy(&ran.stderr).trim(), String::from_utf8_lossy(&ran.stdout).trim());
    }
    Ok(())
}

/// Mounts the writable image out of sight and writes its `.DS_Store`.
fn lay_out(image: &Path, folder: &Path, volume: &str, picture: bool) -> Result<()> {
    let mount = image.with_extension("mount");
    fs::create_dir_all(&mount).with_context(|| format!("couldn't create {}", mount.display()))?;
    // A Mac that is busy with the image it has just made (Spotlight, the disk image helper)
    // refuses for a moment, so both ends are tried again. No `-quiet`: it would hide why.
    again(|_| hdiutil(&["attach", "-nobrowse", "-noverify", "-noautoopen", "-readwrite", "-mountpoint"], &[&mount, image]))?;
    let written = write_layout(&mount, folder, volume, picture);
    let detached = again(|attempt| {
        let args: &[&str] = if attempt < 2 { &["detach"] } else { &["detach", "-force"] };
        hdiutil(args, &[&mount])
    });
    let _ = fs::remove_dir(&mount);
    written.and(detached)
}

fn write_layout(mount: &Path, folder: &Path, volume: &str, picture: bool) -> Result<()> {
    let items: Vec<String> = fs::read_dir(folder)?.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    let app = items.iter().find(|name| name.ends_with(".app")).context("the disk image has no Setup app")?;
    let alias = if picture { Some(dsstore::alias(&picture_on(mount, volume)?)) } else { None };
    let window = format!(
        "<key>WindowBounds</key><string>{{{{200, 140}}, {{{WIDTH}, {}}}}}</string>\
         <key>ShowToolbar</key><false/><key>ShowSidebar</key><false/><key>ShowStatusBar</key><false/>\
         <key>ShowPathbar</key><false/><key>ShowTabView</key><false/><key>ContainerShowSidebar</key><false/>\
         <key>PreviewPaneVisibility</key><false/>",
        HEIGHT + TITLE_BAR
    );
    let background = match &alias {
        Some(alias) => {
            format!("<key>backgroundType</key><integer>2</integer><key>backgroundImageAlias</key><data>{}</data>", base64(alias))
        }
        None => "<key>backgroundType</key><integer>0</integer>".to_string(),
    };
    let view = format!(
        "<key>viewOptionsVersion</key><integer>1</integer>{background}\
         <key>backgroundColorRed</key><real>1</real><key>backgroundColorGreen</key><real>1</real>\
         <key>backgroundColorBlue</key><real>1</real><key>arrangeBy</key><string>none</string>\
         <key>iconSize</key><real>128</real><key>textSize</key><real>13</real><key>labelOnBottom</key><true/>\
         <key>gridOffsetX</key><real>0</real><key>gridOffsetY</key><real>0</real><key>gridSpacing</key><real>100</real>\
         <key>showIconPreview</key><true/><key>showItemInfo</key><false/>"
    );
    let mut records = vec![
        Record::Window(binary_plist(&window)?),
        Record::IconView(binary_plist(&view)?),
        Record::Position { name: app, x: ICON.0, y: ICON.1 },
    ];
    // Hidden items stay out of sight even for someone who shows hidden files: far below the window.
    records.push(Record::Position { name: FOLDER, x: ICON.0, y: HEIGHT * 3 });
    let store = dsstore::ds_store(records).context("the window's layout doesn't fit its file")?;
    fs::write(mount.join(".DS_Store"), store)?;
    Ok(())
}

/// What the alias needs to know about the picture as it is on the mounted volume.
fn picture_on<'a>(mount: &Path, volume: &'a str) -> Result<Picture<'a>> {
    let folder = fs::metadata(mount.join(FOLDER))?;
    let file = fs::metadata(mount.join(FOLDER).join(FILE))?;
    let created =
        |meta: &fs::Metadata| meta.created().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_secs());
    Ok(Picture {
        volume,
        folder: FOLDER,
        file: FILE,
        folder_id: file_number(&folder),
        file_id: file_number(&file),
        volume_created: created(&fs::metadata(mount)?),
        file_created: created(&file),
    })
}

fn file_number(meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        u32::try_from(meta.ino()).unwrap_or(0)
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        0
    }
}

/// Finder reads binary property lists; `plutil`, part of macOS, makes one from these entries.
fn binary_plist(entries: &str) -> Result<Vec<u8>> {
    let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{entries}</dict></plist>");
    let mut child = Command::new("plutil")
        .args(["-convert", "binary1", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("couldn't run plutil (it comes with macOS)")?;
    child.stdin.take().context("plutil took no input")?.write_all(xml.as_bytes())?;
    let done = child.wait_with_output()?;
    if !done.status.success() {
        bail!("plutil couldn't read the window's layout");
    }
    Ok(done.stdout)
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0u32, |bits, (at, byte)| bits | u32::from(*byte) << (16 - 8 * at));
        for place in 0..4 {
            if place <= chunk.len() {
                out.push(ALPHABET[(bits >> (18 - 6 * place) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Draws the picture into `folder/.background` (hidden, so Finder shows only the app). Needs Swift,
/// which comes with Xcode's command line tools; false when it isn't there.
fn render_background(folder: &Path, instructions: &Instructions) -> bool {
    const SOURCE: &str = include_str!("dmg_background.swift");
    let dir = folder.join(FOLDER);
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let script: PathBuf = std::env::temp_dir().join(format!("bach-dmg-background-{}.swift", std::process::id()));
    if fs::write(&script, SOURCE).is_err() {
        return false;
    }
    let target = dir.join(FILE);
    let child = Command::new("swift")
        .arg(&script)
        .arg(&target)
        .args([&instructions.title, &instructions.start, &instructions.next, &instructions.blocked])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut drawn = false;
    if let Ok(mut child) = child {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(90) {
            match child.try_wait() {
                Ok(Some(status)) => {
                    drawn = status.success();
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => break,
            }
        }
        if !drawn {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let _ = fs::remove_file(&script);
    if !drawn || !target.is_file() {
        let _ = fs::remove_dir_all(&dir);
        say!("  note: the disk image has no instructions picture, because Swift couldn't draw it (install Xcode's command line tools)");
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_like_everyone_elses() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}

//! File type associations: making Soundwave the app that opens audio files.
//!
//! - **macOS:** Launch Services sets the default handler directly. This needs Soundwave to run
//!   from its `.app` bundle.
//! - **Linux:** `xdg-mime` sets the default. If no `soundwave.desktop` is installed (for example
//!   when running from the tarball), one is written to `~/.local/share/applications` first.
//! - **Windows:** apps may not make themselves the default since Windows 8. Soundwave registers
//!   itself as a handler for the current user (no admin needed) and opens Settings → Default apps,
//!   where the user confirms the choice.
//!
//! All functions block (Linux runs `xdg-mime` processes), so call them off the UI thread.

/// A file type Soundwave can be associated with.
pub struct FileType {
    /// File extension, without the dot.
    pub ext: &'static str,
    pub name: &'static str,
    /// MIME types (Linux). The first one is used to query the current default.
    pub mimes: &'static [&'static str],
    /// Video containers: Soundwave only plays their audio, so they are not ticked by default.
    pub video: bool,
}

const fn audio(ext: &'static str, name: &'static str, mimes: &'static [&'static str]) -> FileType {
    FileType { ext, name, mimes, video: false }
}
const fn video(ext: &'static str, name: &'static str, mimes: &'static [&'static str]) -> FileType {
    FileType { ext, name, mimes, video: true }
}

pub const TYPES: &[FileType] = &[
    audio("mp3", "MP3 audio", &["audio/mpeg", "audio/mp3"]),
    audio("m4a", "AAC / Apple Lossless audio", &["audio/mp4", "audio/x-m4a"]),
    audio("m4b", "Audiobook", &["audio/x-m4b"]),
    audio("aac", "AAC audio", &["audio/aac", "audio/x-aac"]),
    audio("flac", "FLAC audio", &["audio/flac", "audio/x-flac"]),
    audio("wav", "WAV audio", &["audio/x-wav", "audio/wav", "audio/vnd.wave"]),
    audio("aiff", "AIFF audio", &["audio/x-aiff", "audio/aiff"]),
    audio("aif", "AIFF audio", &["audio/x-aiff", "audio/aiff"]),
    audio("ogg", "Ogg Vorbis audio", &["audio/ogg", "audio/x-vorbis+ogg", "audio/vorbis"]),
    audio("caf", "Core Audio file", &["audio/x-caf"]),
    audio("mka", "Matroska audio", &["audio/x-matroska"]),
    video("mp4", "MP4 video", &["video/mp4"]),
    video("m4v", "MPEG-4 video", &["video/x-m4v"]),
    video("mov", "QuickTime movie", &["video/quicktime"]),
    video("mkv", "Matroska video", &["video/x-matroska"]),
    video("webm", "WebM video", &["video/webm"]),
];

/// Which app currently opens a file type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handler {
    Soundwave,
    Other(String),
    /// No app is set.
    Nothing,
    /// The system couldn't tell.
    Unknown,
}

/// What this platform/build can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Support {
    /// Soundwave sets the defaults itself.
    Direct,
    /// Soundwave registers itself; the user picks it in the system settings (Windows).
    ViaSystemSettings,
    /// Not possible here; the reason is shown to the user.
    Unavailable(String),
}

pub fn support() -> Support {
    imp::support()
}

/// The current default app for each type, in the same order.
pub fn current(types: &[&FileType]) -> Vec<Handler> {
    imp::current(types)
}

/// Makes Soundwave the default for `types` (or, on Windows, registers it and opens Settings).
/// On success returns a message for the user.
pub fn set_default(types: &[&FileType]) -> Result<String, String> {
    if types.is_empty() {
        return Err("No file types selected.".into());
    }
    imp::set_default(types)
}

// ---------------------------------------------------------------------------------------------
// macOS

#[cfg(target_os = "macos")]
mod imp {
    //! macOS 12+ uses NSWorkspace; on macOS 11 it falls back to the older Launch Services calls
    //! (which newer releases accept but silently ignore).
    use super::{FileType, Handler, Support};
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send, sel};
    use objc2_foundation::{NSString, NSURL};
    use std::ffi::c_void;
    use std::time::Duration;

    // CFStringRef / CFURLRef are toll-free bridged with NSString / NSURL.
    type CFTypeRef = *const c_void;
    const ROLES_ALL: u32 = 0xFFFF_FFFF;

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn UTTypeCreatePreferredIdentifierForTag(tag_class: CFTypeRef, tag: CFTypeRef, conforming_to: CFTypeRef) -> CFTypeRef;
        fn LSCopyDefaultRoleHandlerForContentType(content_type: CFTypeRef, role: u32) -> CFTypeRef;
        fn LSSetDefaultRoleHandlerForContentType(content_type: CFTypeRef, role: u32, handler_bundle_id: CFTypeRef) -> i32;
        fn LSRegisterURL(url: CFTypeRef, update: u8) -> i32;
    }
    // Provides the UTType class used by the NSWorkspace calls.
    #[link(name = "UniformTypeIdentifiers", kind = "framework")]
    unsafe extern "C" {}

    fn cf<T>(obj: &T) -> CFTypeRef {
        obj as *const T as CFTypeRef
    }

    /// Takes ownership of a CF string returned by a Create/Copy function.
    fn owned_string(p: CFTypeRef) -> Option<Retained<NSString>> {
        // SAFETY: Create/Copy functions return a +1 reference (or null); NSString is bridged.
        unsafe { Retained::from_raw(p as *mut NSString) }
    }

    fn workspace() -> Retained<AnyObject> {
        unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] }
    }

    /// Whether the macOS 12+ NSWorkspace default-app API is available.
    fn modern() -> bool {
        let sel = sel!(setDefaultApplicationAtURL:toOpenContentType:completionHandler:);
        let ok: Bool = unsafe { msg_send![&*workspace(), respondsToSelector: sel] };
        ok.as_bool()
    }

    /// The UTType object for a file extension (macOS 11+).
    fn ut_type(ext: &str) -> Option<Retained<AnyObject>> {
        let ext = NSString::from_str(ext);
        unsafe { msg_send![class!(UTType), typeWithFilenameExtension: &*ext] }
    }

    /// The Uniform Type Identifier string for a file extension (e.g. "mp3" → "public.mp3").
    fn uti(ext: &str) -> Option<Retained<NSString>> {
        let class = NSString::from_str("public.filename-extension");
        let ext = NSString::from_str(ext);
        owned_string(unsafe { UTTypeCreatePreferredIdentifierForTag(cf(&*class), cf(&*ext), std::ptr::null()) })
    }

    /// The bundle identifier and URL of the running app, if it runs from a `.app` bundle.
    fn bundle() -> Option<(String, Retained<NSURL>)> {
        unsafe {
            let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle), mainBundle];
            let bundle = bundle?;
            let url: Option<Retained<NSURL>> = msg_send![&*bundle, bundleURL];
            let url = url?;
            if !url.path()?.to_string().ends_with(".app") {
                return None;
            }
            let id: Option<Retained<NSString>> = msg_send![&*bundle, bundleIdentifier];
            Some((id?.to_string(), url))
        }
    }

    /// The bundle identifier of the app at `url`.
    fn bundle_id_at(url: &NSURL) -> Option<String> {
        unsafe {
            let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle), bundleWithURL: url];
            let id: Option<Retained<NSString>> = msg_send![&*bundle?, bundleIdentifier];
            Some(id?.to_string())
        }
    }

    fn app_name_at(url: &NSURL) -> Option<String> {
        let path = url.path()?.to_string();
        std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned())
    }

    /// The display name of the app with `bundle_id`, e.g. "Music".
    fn app_name(bundle_id: &str) -> Option<String> {
        let id = NSString::from_str(bundle_id);
        let url: Option<Retained<NSURL>> = unsafe { msg_send![&*workspace(), URLForApplicationWithBundleIdentifier: &*id] };
        app_name_at(&*url?)
    }

    pub fn support() -> Support {
        match bundle() {
            // macOS ignores apps on a mounted disk image, in a temporary folder, or run from a
            // randomized read-only path (App Translocation of a quarantined download) as default
            // handlers: setting one "succeeds" but has no effect.
            Some((_, url))
                if url.path().map(|p| p.to_string()).is_some_and(|p| {
                    p.starts_with("/Volumes/") || p.contains("/AppTranslocation/") || p.starts_with("/private/tmp/") || p.starts_with("/private/var/folders/")
                }) =>
            {
                Support::Unavailable(
                    "Move Soundwave to your Applications folder and open it from there, then set file associations.".into(),
                )
            }
            Some(_) => Support::Direct,
            None => Support::Unavailable(
                "Soundwave isn't running from its app bundle. Install Soundwave.app (for example from the DMG) and open it from there to set file associations.".into(),
            ),
        }
    }

    fn handler(ext: &str, me: Option<&str>, modern: bool) -> Handler {
        let is_me = |id: &str| me.is_some_and(|m| m.eq_ignore_ascii_case(id));
        if modern {
            let Some(t) = ut_type(ext) else { return Handler::Unknown };
            let url: Option<Retained<NSURL>> = unsafe { msg_send![&*workspace(), URLForApplicationToOpenContentType: &*t] };
            let Some(url) = url else { return Handler::Nothing };
            match bundle_id_at(&url) {
                Some(id) if is_me(&id) => Handler::Soundwave,
                id => Handler::Other(app_name_at(&url).or(id).unwrap_or_else(|| "Unknown app".into())),
            }
        } else {
            let Some(uti) = uti(ext) else { return Handler::Unknown };
            match owned_string(unsafe { LSCopyDefaultRoleHandlerForContentType(cf(&*uti), ROLES_ALL) }) {
                None => Handler::Nothing,
                Some(h) if is_me(&h.to_string()) => Handler::Soundwave,
                Some(h) => {
                    let id = h.to_string();
                    Handler::Other(app_name(&id).unwrap_or(id))
                }
            }
        }
    }

    pub fn current(types: &[&FileType]) -> Vec<Handler> {
        let me = bundle().map(|b| b.0);
        let modern = modern();
        types.iter().map(|t| handler(t.ext, me.as_deref(), modern)).collect()
    }

    /// Sets the default via NSWorkspace and waits for its completion handler.
    fn set_modern(app: &NSURL, ext: &str) -> Result<(), String> {
        let t = ut_type(ext).ok_or("unknown type")?;
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let block = RcBlock::new(move |err: *mut AnyObject| {
            let result = if err.is_null() {
                Ok(())
            } else {
                // SAFETY: a non-null argument is an NSError.
                let desc: Option<Retained<NSString>> = unsafe { msg_send![&*err, localizedDescription] };
                Err(desc.map(|d| d.to_string()).unwrap_or_else(|| "failed".into()))
            };
            let _ = tx.send(result);
        });
        unsafe {
            let _: () = msg_send![
                &*workspace(),
                setDefaultApplicationAtURL: app,
                toOpenContentType: &*t,
                completionHandler: &*block
            ];
        }
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| Err("timed out".into()))
    }

    fn set_legacy(bundle_id: &str, ext: &str) -> Result<(), String> {
        let uti = uti(ext).ok_or("unknown type")?;
        let handler = NSString::from_str(bundle_id);
        match unsafe { LSSetDefaultRoleHandlerForContentType(cf(&*uti), ROLES_ALL, cf(&*handler)) } {
            0 => Ok(()),
            status => Err(format!("error {status}")),
        }
    }

    pub fn set_default(types: &[&FileType]) -> Result<String, String> {
        let (id, url) = bundle().ok_or("Soundwave isn't running from its app bundle.")?;
        // Make sure Launch Services knows this copy of the app and its document types.
        unsafe { LSRegisterURL(cf(&*url), 1) };
        let modern = modern();
        let mut failed = Vec::new();
        for t in types {
            let result = if modern { set_modern(&url, t.ext) } else { set_legacy(&id, t.ext) };
            if let Err(e) = result {
                failed.push(format!(".{} ({e})", t.ext));
            }
        }
        if failed.is_empty() {
            Ok(format!("Soundwave now opens {} file type{}.", types.len(), if types.len() == 1 { "" } else { "s" }))
        } else {
            Err(format!("Couldn't change the default app for {}.", failed.join(", ")))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Windows

#[cfg(windows)]
mod imp {
    use super::{FileType, Handler, Support};
    use std::ffi::c_void;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};

    const PROG_ID: &str = "Soundwave.AudioFile";
    const APP_NAME: &str = "Soundwave";
    const CAPABILITIES: &str = r"Software\Clients\Media\Soundwave\Capabilities";
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event_id: i32, flags: u32, item1: *const c_void, item2: *const c_void);
    }

    pub fn support() -> Support {
        Support::ViaSystemSettings
    }

    /// The ProgID Windows uses for `.ext`: the user's choice in Settings, else the class default.
    fn prog_id(ext: &str) -> Option<String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let choice = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoice");
        if let Ok(id) = hkcu.open_subkey(choice).and_then(|k| k.get_value::<String, _>("ProgId")) {
            return Some(id);
        }
        RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey(format!(".{ext}"))
            .and_then(|k| k.get_value::<String, _>(""))
            .ok()
            .filter(|s| !s.is_empty())
    }

    /// A readable name for a ProgID: its description, else the ID itself.
    fn friendly(prog_id: &str) -> String {
        RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey(prog_id)
            .and_then(|k| k.get_value::<String, _>(""))
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| prog_id.to_string())
    }

    pub fn current(types: &[&FileType]) -> Vec<Handler> {
        types
            .iter()
            .map(|t| match prog_id(t.ext) {
                Some(id) if id.eq_ignore_ascii_case(PROG_ID) => Handler::Soundwave,
                Some(id) => Handler::Other(friendly(&id)),
                None => Handler::Nothing,
            })
            .collect()
    }

    fn register(types: &[&FileType]) -> std::io::Result<()> {
        let exe = std::env::current_exe()?.display().to_string();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (classes, _) = hkcu.create_subkey(r"Software\Classes")?;

        // The ProgID: how Windows opens a file with Soundwave.
        let (prog, _) = classes.create_subkey(PROG_ID)?;
        prog.set_value("", &"Soundwave audio file")?;
        prog.create_subkey("DefaultIcon")?.0.set_value("", &format!("\"{exe}\",0"))?;
        prog.create_subkey(r"shell\open\command")?.0.set_value("", &format!("\"{exe}\" \"%1\""))?;

        // Offer Soundwave in each type's "Open with" list.
        for t in types {
            classes.create_subkey(format!(r".{}\OpenWithProgids", t.ext))?.0.set_value(PROG_ID, &"")?;
        }

        // Capabilities make Soundwave show up in Settings → Default apps.
        let (caps, _) = hkcu.create_subkey(CAPABILITIES)?;
        caps.set_value("ApplicationName", &APP_NAME)?;
        caps.set_value("ApplicationDescription", &"A fast, modern, native audio player")?;
        let (assoc, _) = caps.create_subkey("FileAssociations")?;
        for t in types {
            assoc.set_value(format!(".{}", t.ext), &PROG_ID)?;
        }
        hkcu.create_subkey(r"Software\RegisteredApplications")?.0.set_value(APP_NAME, &CAPABILITIES)?;

        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, 0, std::ptr::null(), std::ptr::null()) };
        Ok(())
    }

    pub fn set_default(types: &[&FileType]) -> Result<String, String> {
        register(types).map_err(|e| format!("Couldn't register Soundwave: {e}"))?;
        // Windows only lets the user change defaults; open Soundwave's page in Settings.
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}"))
            .spawn();
        Ok("Soundwave is registered. In Settings → Default apps, choose Soundwave for the file types you want.".into())
    }
}

// ---------------------------------------------------------------------------------------------
// Linux and other Unix desktops (freedesktop.org)

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::{FileType, Handler, Support, TYPES};
    use std::path::PathBuf;
    use std::process::Command;

    const DESKTOP_ID: &str = "soundwave.desktop";

    fn data_home() -> Option<PathBuf> {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
    }

    fn data_dirs() -> Vec<PathBuf> {
        let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
        let dirs = if dirs.is_empty() { "/usr/local/share:/usr/share".to_string() } else { dirs };
        data_home().into_iter().chain(dirs.split(':').filter(|d| !d.is_empty()).map(PathBuf::from)).collect()
    }

    fn desktop_entry_installed() -> bool {
        data_dirs().iter().any(|d| d.join("applications").join(DESKTOP_ID).is_file())
    }

    /// Writes a user-level `soundwave.desktop` (and icon) pointing at this executable.
    fn install_desktop_entry() -> Result<(), String> {
        let home = data_home().ok_or("Couldn't find your home folder.")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let icon = home.join("icons/hicolor/512x512/apps/soundwave.png");
        let apps = home.join("applications");
        let io = |e: std::io::Error| format!("Couldn't install a desktop entry: {e}");
        std::fs::create_dir_all(icon.parent().unwrap()).map_err(io)?;
        std::fs::write(&icon, crate::ui::ICON_PNG).map_err(io)?;
        std::fs::create_dir_all(&apps).map_err(io)?;
        let mut mimes: Vec<&str> = TYPES.iter().flat_map(|t| t.mimes.iter().copied()).collect();
        mimes.sort_unstable();
        mimes.dedup();
        let exec = exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Soundwave\nGenericName=Audio Player\n\
             Comment=Play MP3, AAC, FLAC, WAV and other audio files\nExec=\"{exec}\" %F\nIcon=soundwave\n\
             Terminal=false\nCategories=AudioVideo;Audio;Player;\nMimeType={};\nStartupWMClass=soundwave\n",
            mimes.join(";")
        );
        std::fs::write(apps.join(DESKTOP_ID), entry).map_err(io)?;
        // Optional cache refreshes; fine if the tools aren't installed.
        let _ = Command::new("update-desktop-database").arg(&apps).output();
        Ok(())
    }

    pub fn support() -> Support {
        match Command::new("xdg-mime").arg("--version").output() {
            Ok(_) => Support::Direct,
            Err(_) => Support::Unavailable("xdg-mime isn't installed. Install your distribution's xdg-utils package to set file associations.".into()),
        }
    }

    pub fn current(types: &[&FileType]) -> Vec<Handler> {
        types
            .iter()
            .map(|t| {
                let Ok(out) = Command::new("xdg-mime").args(["query", "default", t.mimes[0]]).output() else {
                    return Handler::Unknown;
                };
                let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if id.is_empty() {
                    Handler::Nothing
                } else if id == DESKTOP_ID {
                    Handler::Soundwave
                } else {
                    Handler::Other(id.trim_end_matches(".desktop").to_string())
                }
            })
            .collect()
    }

    pub fn set_default(types: &[&FileType]) -> Result<String, String> {
        if !desktop_entry_installed() {
            install_desktop_entry()?;
        }
        let mimes: Vec<&str> = types.iter().flat_map(|t| t.mimes.iter().copied()).collect();
        let out = Command::new("xdg-mime")
            .arg("default")
            .arg(DESKTOP_ID)
            .args(&mimes)
            .output()
            .map_err(|e| format!("Couldn't run xdg-mime: {e}"))?;
        if out.status.success() {
            Ok(format!("Soundwave now opens {} file type{}.", types.len(), if types.len() == 1 { "" } else { "s" }))
        } else {
            Err(format!("xdg-mime failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Anything else

#[cfg(not(any(unix, windows)))]
mod imp {
    use super::{FileType, Handler, Support};
    pub fn support() -> Support {
        Support::Unavailable("File associations aren't supported on this platform.".into())
    }
    pub fn current(types: &[&FileType]) -> Vec<Handler> {
        vec![Handler::Unknown; types.len()]
    }
    pub fn set_default(_: &[&FileType]) -> Result<String, String> {
        Err("File associations aren't supported on this platform.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_is_playable() {
        for t in TYPES {
            assert!(crate::engine::source::SUPPORTED_EXTENSIONS.contains(&t.ext), ".{} isn't decodable", t.ext);
            assert!(!t.mimes.is_empty());
        }
    }

    #[test]
    fn desktop_entry_lists_every_mime_type() {
        let entry = include_str!("../packaging/linux/soundwave.desktop");
        let line = entry.lines().find(|l| l.starts_with("MimeType=")).unwrap();
        let listed: Vec<&str> = line["MimeType=".len()..].split(';').collect();
        for m in TYPES.iter().flat_map(|t| t.mimes) {
            assert!(listed.contains(m), "{m} missing from packaging/linux/soundwave.desktop");
        }
    }
}

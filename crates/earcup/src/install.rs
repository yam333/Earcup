//! Putting Earcup on a PC and taking it off again, for the current user only.
//! There is one file to copy: the program that is running.

use std::io::{self, ErrorKind};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::{env, fs};

use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, HSTRING, Interface};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::desktop::{self, wide};

const PROGRAM: &str = "Earcup.exe";
const SHORTCUT: &str = "Earcup.lnk";
/// Windows starts nothing with a path of 260 or more, and shortcuts want some
/// room as well.
const LONGEST_PATH: usize = 240;
/// Where Windows keeps the list of installed apps.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Earcup";

/// The removed program while it still runs, see `clean_up`.
static MOVED: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub folder: PathBuf,
    pub start_menu: bool,
    pub desktop: bool,
}

/// What is on this PC already.
pub struct Installed {
    pub plan: Plan,
    pub version: String,
}

impl Plan {
    pub fn new() -> Plan {
        Plan { folder: known(&FOLDERID_UserProgramFiles).join("Earcup"), start_menu: true, desktop: false }
    }
}

/// Lets go of COM when dropped.
pub struct Com;

impl Com {
    pub fn start() -> Com {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Com
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub fn installed() -> Option<Installed> {
    let folder = PathBuf::from(read("InstallLocation")?);
    let program = folder.join(PROGRAM);
    program.exists().then(|| Installed {
        plan: Plan {
            start_menu: leads_to(&start_menu(), &program),
            desktop: leads_to(&desktop_shortcut(), &program),
            folder,
        },
        version: read("DisplayVersion").unwrap_or_default(),
    })
}

/// Earcup gets a folder of its own inside the one that was picked.
pub fn own_folder(picked: PathBuf) -> PathBuf {
    let own = picked.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Earcup"));
    if own { picked } else { picked.join("Earcup") }
}

pub fn size() -> u64 {
    env::current_exe().and_then(fs::metadata).map_or(0, |file| file.len())
}

/// `step` hears what is about to happen.
pub fn install(plan: &Plan, mut step: impl FnMut(&str)) -> Result<(), String> {
    let program = plan.folder.join(PROGRAM);
    if program.as_os_str().encode_wide().count() > LONGEST_PATH {
        return Err("The path of that folder is too long for Windows. Go back and pick a shorter one.".into());
    }
    let _com = Com::start();
    if desktop::app_is_open() {
        step("Closing Earcup");
        if !desktop::close_app() {
            return Err("Earcup is still open. Close it, then try again.".into());
        }
    }
    let before = installed().map(|there| there.plan.folder);

    step("Copying the program");
    let new_here = !program.exists();
    copy_to(&program).map_err(|error| match error.kind() {
        ErrorKind::PermissionDenied => {
            "Windows doesn't allow changes in that folder. Go back and pick another one.".into()
        }
        ErrorKind::StorageFull => "That drive is full. Make some room or pick another folder.".into(),
        _ => format!("The program could not be copied. Windows says: {error}"),
    })?;

    let mut rest = || {
        step("Placing the shortcuts");
        for (wanted, file) in [(plan.start_menu, start_menu()), (plan.desktop, desktop_shortcut())] {
            let done = if wanted { place_shortcut(&file, &program) } else { remove_shortcut(&file) };
            done.map_err(|error| format!("The shortcut could not be placed. Windows says: {error}"))?;
        }
        step("Adding it to your apps");
        register(plan, &program).map_err(|error| format!("Windows would not list the app. It says: {error}"))
    };
    // Nothing lists a program that was only half installed, so nobody would
    // find it to remove it.
    rest().inspect_err(|_: &String| {
        if new_here {
            for file in [start_menu(), desktop_shortcut()].iter().filter(|file| leads_to(file, &program)) {
                let _ = fs::remove_file(file);
            }
            let _ = fs::remove_file(&program);
            let _ = fs::remove_dir(&plan.folder);
        }
    })?;

    // It was somewhere else before.
    if let Some(old) = before.filter(|old| !same_file(&old.join(PROGRAM), &program)) {
        let _ = fs::remove_file(old.join(PROGRAM));
        let _ = fs::remove_dir(old);
    }
    Ok(())
}

pub fn remove(mut step: impl FnMut(&str)) -> Result<(), String> {
    let _com = Com::start();
    let Some(folder) = read("InstallLocation").map(PathBuf::from) else {
        return Err("Earcup isn't installed on this PC.".into());
    };
    // Windows keeps a folder that a program was started in.
    let _ = env::set_current_dir(env::temp_dir());
    if desktop::app_is_open() {
        step("Closing Earcup");
        if !desktop::close_app() {
            return Err("Earcup is still open. Close it, then try again.".into());
        }
    }

    step("Taking the shortcuts away");
    for file in [start_menu(), desktop_shortcut()] {
        remove_shortcut(&file).map_err(|error| format!("A shortcut would not go. Windows says: {error}"))?;
    }

    step("Deleting the program");
    let program = folder.join(PROGRAM);
    let itself = env::current_exe().is_ok_and(|running| same_file(&running, &program));
    let gone = if itself {
        move_out_of(&folder, &program)
    } else if program.exists() {
        fs::remove_file(&program)
    } else {
        // Somebody deleted it by hand. The rest still has to go.
        Ok(())
    };
    gone.map_err(|error| format!("The program could not be deleted. Windows says: {error}"))?;
    // Stays if there is anything else in it.
    let _ = fs::remove_dir(&folder);

    step("Taking it off your list of apps");
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(ENTRY).as_ptr()) };
    Ok(())
}

/// A running program can't be deleted, only moved. The temporary folder can be
/// on another drive, and then it goes beside its old folder.
fn move_out_of(folder: &Path, program: &Path) -> io::Result<()> {
    let name = format!("earcup-removed-{}.tmp", process::id());
    let places = [env::temp_dir().join(&name), folder.with_file_name(&name)];
    let mut result = Ok(());
    for place in places {
        result = fs::rename(program, &place);
        if result.is_ok() {
            *MOVED.lock().unwrap() = Some(place);
            break;
        }
    }
    result
}

/// Call this last. If the program that is running was removed, the command
/// line deletes what is left of it, trying once a second until it has closed.
pub fn clean_up() {
    let Some(file) = MOVED.lock().unwrap().take() else { return };
    let _ = Command::new("cmd.exe")
        .raw_arg(r#"/d /c for /l %i in (1,1,30) do @if exist "%EARCUP_OLD%" (ping -n 2 127.0.0.1 >nul & del /f /q "%EARCUP_OLD%" 2>nul)"#)
        .env("EARCUP_OLD", file)
        .current_dir(env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn start(folder: &Path) -> io::Result<()> {
    Command::new(folder.join(PROGRAM)).current_dir(folder).spawn().map(drop)
}

pub fn pick_folder(owner: Option<isize>, from: &Path) -> Option<PathBuf> {
    let _com = Com::start();
    let pick = || unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(&HSTRING::from("Pick a folder for Earcup"))?;
        // The folder itself may not be there yet.
        if let Some(there) = from.ancestors().find(|folder| folder.is_dir()) {
            let there: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(there), None)?;
            dialog.SetFolder(&there)?;
        }
        dialog.Show(owner.map(|window| windows::Win32::Foundation::HWND(window as _)))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(name.to_string()?);
        CoTaskMemFree(Some(name.0 as _));
        windows::core::Result::Ok(path)
    };
    pick().ok()
}

/// Written beside the old file first, so an update that fails halfway leaves
/// the old one working. The bytes are copied rather than the file, which would
/// bring along the mark that says it was downloaded.
fn copy_to(program: &Path) -> io::Result<()> {
    let running = env::current_exe()?;
    if same_file(&running, program) {
        return Ok(());
    }
    fs::create_dir_all(program.parent().unwrap_or(Path::new("")))?;
    if let Ok(mut old) = fs::metadata(program).map(|file| file.permissions()) {
        // A write-protected file can't be replaced.
        #[expect(clippy::permissions_set_readonly_false, reason = "only means something else on Unix")]
        old.set_readonly(false);
        let _ = fs::set_permissions(program, old);
    }
    let fresh = program.with_extension("new");
    let done = fs::read(running).and_then(|bytes| fs::write(&fresh, bytes)).and_then(|()| fs::rename(&fresh, program));
    if done.is_err() {
        let _ = fs::remove_file(&fresh);
    }
    done
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn start_menu() -> PathBuf {
    known(&FOLDERID_Programs).join(SHORTCUT)
}

fn desktop_shortcut() -> PathBuf {
    known(&FOLDERID_Desktop).join(SHORTCUT)
}

fn known(folder: &GUID) -> PathBuf {
    unsafe {
        let Ok(name) = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) else { return PathBuf::new() };
        let path = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as _));
        path.into()
    }
}

fn place_shortcut(file: &Path, program: &Path) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program))?;
        link.SetWorkingDirectory(&HSTRING::from(program.parent().unwrap_or(program)))?;
        link.SetDescription(&HSTRING::from("Settings for Bose headphones"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(file), true)
    }
}

/// Leaves a shortcut alone if it leads to another copy.
fn remove_shortcut(file: &Path) -> windows::core::Result<()> {
    let ours = installed_program().is_some_and(|program| leads_to(file, &program));
    if ours { Ok(fs::remove_file(file)?) } else { Ok(()) }
}

fn installed_program() -> Option<PathBuf> {
    read("InstallLocation").map(|folder| Path::new(&folder).join(PROGRAM))
}

fn leads_to(file: &Path, program: &Path) -> bool {
    let target = || unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(file), STGM_READ)?;
        let mut path = [0u16; 1024];
        link.GetPath(&mut path, &mut WIN32_FIND_DATAW::default(), SLGP_RAWPATH.0 as u32)?;
        let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        windows::core::Result::Ok(PathBuf::from(String::from_utf16_lossy(&path[..end])))
    };
    // Windows writes the long form of a folder like RUNNER~1 into a shortcut.
    file.exists() && target().is_ok_and(|target| target == program || same_file(&target, program))
}

fn register(plan: &Plan, program: &Path) -> io::Result<()> {
    let program = program.display();
    let mut key = null_mut();
    check(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(ENTRY).as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        )
    })?;
    let texts = [
        ("DisplayName", "Earcup".to_owned()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_owned()),
        ("DisplayIcon", program.to_string()),
        ("Publisher", "Earcup contributors".to_owned()),
        ("InstallLocation", plan.folder.display().to_string()),
        ("UninstallString", format!("\"{program}\" --uninstall")),
        ("QuietUninstallString", format!("\"{program}\" --uninstall --quiet")),
    ];
    let numbers = [("EstimatedSize", (size() / 1024) as u32), ("NoModify", 1), ("NoRepair", 1)];
    let set = |name: &str, kind, data: &[u8]| {
        check(unsafe { RegSetValueExW(key, wide(name).as_ptr(), 0, kind, data.as_ptr(), data.len() as u32) })
    };
    let done = texts
        .iter()
        .try_for_each(|(name, text)| {
            let bytes: Vec<u8> = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
            set(name, REG_SZ, &bytes)
        })
        .and_then(|()| numbers.iter().try_for_each(|(name, n)| set(name, REG_DWORD, &n.to_le_bytes())));
    unsafe { RegCloseKey(key) };
    done
}

fn read(name: &str) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(ENTRY).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = (size as usize / 2).saturating_sub(1);
    (status == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]))
}

fn check(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(status as i32)) }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;

    use super::*;

    #[test]
    fn always_gets_a_folder_of_its_own() {
        assert_eq!(own_folder(r"D:\Tools".into()), Path::new(r"D:\Tools\Earcup"));
        assert_eq!(own_folder(r"D:\Tools\earcup".into()), Path::new(r"D:\Tools\earcup"));
        assert_eq!(own_folder(r"D:\".into()), Path::new(r"D:\Earcup"));
    }

    /// The old form of a path, with names of at most eight letters. The same
    /// path on a drive that doesn't keep those.
    fn short(path: &Path) -> PathBuf {
        let mut text = [0u16; 1024];
        let length = unsafe { GetShortPathNameW(&HSTRING::from(path), Some(&mut text)) } as usize;
        PathBuf::from(String::from_utf16_lossy(&text[..length]))
    }

    #[test]
    fn a_shortcut_is_recognized_by_where_it_leads() {
        let _com = Com::start();
        let folder = env::temp_dir().join(format!("earcup-test-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (program, link) = (folder.join(PROGRAM), folder.join(SHORTCUT));
        copy_to(&program).unwrap();
        place_shortcut(&link, &program).unwrap();
        assert!(leads_to(&link, &program));
        assert!(!leads_to(&link, &folder.join("Other.exe")));
        assert!(!leads_to(&folder.join("missing.lnk"), &program));
        assert!(leads_to(&link, &short(&program)));
        assert!(!folder.join("Earcup.new").exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}

//! A folder that only this user, and Windows itself, can open. What is made in it is as private: a socket there takes
//! no connection from another account, as connecting needs the right to write to the socket's file.

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SetSecurityInfo};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetTokenInformation, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{CreateDirectoryW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, READ_CONTROL, WRITE_DAC};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// `ACCESS_ALLOWED_ACE_TYPE` of winnt.h.
const ALLOWED: u8 = 0;

/// Makes `path`, or closes it to everybody else when it is this user's already. Refuses a link, a file and the folder
/// of another account, and a drive that keeps no permissions.
pub fn make(path: &Path) -> io::Result<()> {
    let wanted = Descriptor::ours()?;
    let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: wanted.0, bInheritHandle: 0 };
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `name` ends with a NUL and, like the descriptor, lives across the call.
    if unsafe { CreateDirectoryW(name.as_ptr(), &attributes) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(error);
        }
        let folder = open(path, READ_CONTROL | WRITE_DAC)?;
        if !folder.metadata()?.is_dir() {
            return Err(io::Error::other(format!("{} is not a directory.", path.display())));
        }
        if !same(Descriptor::of(&folder)?.owner()?, wanted.owner()?) {
            return Err(io::Error::other(format!("{} is owned by another user.", path.display())));
        }
        if check(path)? {
            return Ok(());
        }
        allow(&folder, &wanted)?;
    }
    if check(path)? { Ok(()) } else { Err(io::Error::other(format!("{} cannot be closed to other users.", path.display()))) }
}

/// Whether the folder `path` is this user's and lets in nobody but them and Windows itself. An error when it is
/// not there or cannot be read.
pub fn check(path: &Path) -> io::Result<bool> {
    let file = open(path, READ_CONTROL)?;
    if file.metadata()?.is_symlink() {
        return Ok(false);
    }
    let (wanted, found) = (Descriptor::ours()?, Descriptor::of(&file)?);
    Ok(same(found.owner()?, wanted.owner()?) && lets_in_only(&wanted, &found)?)
}

/// Whether everybody `found` lets in is in the list of `wanted` too.
fn lets_in_only(wanted: &Descriptor, found: &Descriptor) -> io::Result<bool> {
    let (trusted, listed) = (entries(wanted.list()?)?, entries(found.list()?)?);
    Ok(listed.iter().all(|(kind, sid)| *kind == ALLOWED && trusted.iter().any(|(_, known)| same(*sid, *known))))
}

/// Replaces the access list of `file`, open with WRITE_DAC, and takes nothing from the folder above.
fn allow(file: &File, wanted: &Descriptor) -> io::Result<()> {
    // SAFETY: an open handle, and a list that lives across the call.
    let error = unsafe { SetSecurityInfo(file.as_raw_handle(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, null_mut(), null_mut(), wanted.list()?, null_mut()) };
    if error == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(error as i32)) }
}

fn open(path: &Path, access: u32) -> io::Result<File> {
    std::fs::OpenOptions::new().access_mode(access).custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(path)
}

fn same(a: PSID, b: PSID) -> bool {
    // SAFETY: both come from live descriptors, which hold valid SIDs.
    unsafe { EqualSid(a, b) != 0 }
}

/// The type and the account of each entry of `list`.
fn entries(list: *mut ACL) -> io::Result<Vec<(u8, PSID)>> {
    // SAFETY: `list` is the access list of a live descriptor, and GetAce checks each index against it. The SID of every
    // entry type without object GUIDs starts where an allowing one's does; the type is compared before the SID.
    unsafe {
        (0..u32::from((*list).AceCount))
            .map(|index| {
                let mut entry: *mut c_void = null_mut();
                if GetAce(list, index, &mut entry) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
                Ok(((*entry).Header.AceType, (&raw mut (*entry).SidStart).cast()))
            })
            .collect()
    }
}

/// A security descriptor Windows allocated.
struct Descriptor(*mut c_void);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the call that returned it, and freed once.
        unsafe { LocalFree(self.0) };
    }
}

impl Descriptor {
    /// This user as the owner, and full access for them and for Windows itself, handed on to what is made inside.
    /// Nothing comes from the folder above.
    fn ours() -> io::Result<Descriptor> {
        let me = user()?;
        Descriptor::read(&format!("O:{me}D:P(A;OICI;FA;;;{me})(A;OICI;FA;;;SY)"))
    }

    /// From Windows' own text form, SDDL.
    fn read(text: &str) -> io::Result<Descriptor> {
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut descriptor = null_mut();
        // SAFETY: `text` ends with a NUL; the out pointer is live.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor(descriptor))
    }

    fn of(file: &File) -> io::Result<Descriptor> {
        let mut descriptor = null_mut();
        // SAFETY: an open handle with READ_CONTROL and a live out pointer.
        let error =
            unsafe { GetSecurityInfo(file.as_raw_handle(), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, null_mut(), null_mut(), null_mut(), null_mut(), &mut descriptor) };
        if error == 0 { Ok(Descriptor(descriptor)) } else { Err(io::Error::from_raw_os_error(error as i32)) }
    }

    fn owner(&self) -> io::Result<PSID> {
        let (mut owner, mut defaulted) = (null_mut(), 0);
        // SAFETY: a live descriptor and live out pointers.
        let read = unsafe { GetSecurityDescriptorOwner(self.0, &mut owner, &mut defaulted) } != 0;
        if read && !owner.is_null() { Ok(owner) } else { Err(io::Error::other("The folder has no owner.")) }
    }

    /// The access list; without one everybody has every right, so that is an error.
    fn list(&self) -> io::Result<*mut ACL> {
        let (mut present, mut list, mut defaulted) = (0, null_mut(), 0);
        // SAFETY: a live descriptor and live out pointers.
        let read = unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut list, &mut defaulted) } != 0;
        if read && present != 0 && !list.is_null() { Ok(list) } else { Err(io::Error::other("The folder keeps no permissions.")) }
    }
}

/// The SID of the account this process runs as, `S-1-5-21-…`.
fn user() -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: the pseudo handle needs no closing; the out pointer is live.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // A TOKEN_USER and the longest SID take 84 bytes; u64 gives the alignment.
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the buffer's size is passed with it.
    if unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, buffer.as_mut_ptr().cast(), size_of_val(&buffer) as u32, &mut length) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut text = null_mut();
    // SAFETY: the call above wrote a TOKEN_USER whose SID lies in the same buffer.
    if unsafe { ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a NUL-terminated string Windows allocated, freed once after it is copied.
    unsafe {
        let length = (0..).take_while(|at| *text.add(*at) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(sid)
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Security::{AdjustTokenPrivileges, ImpersonateSelf, SecurityImpersonation, TOKEN_ADJUST_PRIVILEGES};
    use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    use super::*;
    use crate::local_socket;

    /// Gives `path` the access list `text`.
    fn let_in(path: &Path, text: &str) {
        allow(&open(path, READ_CONTROL | WRITE_DAC).unwrap(), &Descriptor::read(text).unwrap()).unwrap();
    }

    /// A process with administrator rights makes files that belong to the Administrators group, so the owner is left out.
    fn closed(path: &Path) -> bool {
        lets_in_only(&Descriptor::ours().unwrap(), &Descriptor::of(&open(path, READ_CONTROL).unwrap()).unwrap()).unwrap()
    }

    #[test]
    fn a_folder_and_the_socket_in_it_let_in_this_user_and_the_system_alone() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("control");
        make(&folder).unwrap();
        let socket = folder.join("app.sock");
        let _listener = local_socket::bind(&socket).unwrap();
        assert!(check(&folder).unwrap());
        assert!(closed(&socket));
        local_socket::connect(&socket).unwrap();
        make(&folder).unwrap();
        local_socket::connect(&socket).unwrap();
        // BU: every account of this computer, as the folders of a drive have it.
        for more in ["(A;;FR;;;BU)", "(A;;FA;;;WD)", "(A;;0x2;;;BU)"] {
            let_in(&socket, &format!("D:P(A;;FA;;;{})(A;;FA;;;SY){more}", user().unwrap()));
            assert!(!closed(&socket), "{more}");
        }
    }

    /// Connects from a thread without this process' privileges: Git Bash turns on an administrator's SeBackupPrivilege
    /// and SeRestorePrivilege, which open a file whatever its access list says.
    fn connect_unprivileged(path: &Path) -> io::Result<local_socket::Stream> {
        let connect = || {
            let mut token = null_mut();
            // SAFETY: the pseudo handle needs no closing; the out pointer is live.
            unsafe {
                assert_ne!(ImpersonateSelf(SecurityImpersonation), 0);
                assert_ne!(OpenThreadToken(GetCurrentThread(), TOKEN_ADJUST_PRIVILEGES, 0, &mut token), 0);
            }
            // SAFETY: a new handle that nothing else owns.
            let token = unsafe { OwnedHandle::from_raw_handle(token) };
            // SAFETY: an open token; turning every privilege off reads no list.
            assert_ne!(unsafe { AdjustTokenPrivileges(token.as_raw_handle(), 1, null_mut(), 0, null_mut(), null_mut()) }, 0);
            local_socket::connect(path)
        };
        std::thread::scope(|scope| scope.spawn(connect).join().unwrap())
    }

    /// Connecting needs the right to write to the socket's file, which is what keeps other accounts out. This account
    /// stands in for another one.
    #[test]
    fn an_account_the_socket_does_not_let_in_cannot_connect() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("control");
        make(&folder).unwrap();
        let socket = folder.join("app.sock");
        let _listener = local_socket::bind(&socket).unwrap();
        connect_unprivileged(&socket).unwrap();
        let_in(&socket, "D:P(A;;FA;;;SY)");
        assert_eq!(connect_unprivileged(&socket).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_folder_left_open_is_closed_and_a_link_a_file_and_another_accounts_folder_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("folder");
        make(&folder).unwrap();
        let_in(&folder, "D:P(A;OICI;FA;;;WD)");
        assert!(!check(&folder).unwrap(), "everybody has every right");
        make(&folder).unwrap();
        assert!(check(&folder).unwrap());

        let link = temp.path().join("link");
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&folder).output().unwrap().status.success());
        assert!(!check(&link).unwrap());
        assert!(make(&link).unwrap_err().to_string().ends_with("is not a directory."));
        let file = folder.join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(make(&file).unwrap_err().to_string().ends_with("is not a directory."));
        assert_eq!(check(&temp.path().join("none")).unwrap_err().kind(), io::ErrorKind::NotFound);

        let windows = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap();
        assert!(!check(&windows).unwrap());
        assert!(make(&windows).is_err());
    }
}

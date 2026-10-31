//! Safe native ownership checks. These reject accidental redirection; they are
//! not a sandbox against another process running with the same user credentials.
use std::{
    fs::{self, File, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path},
};
use windows_permissions::{
    LocalBox, SecurityDescriptor,
    constants::{AceFlags, AceType, SeObjectType, SecurityInformation},
    utilities::current_process_sid,
    wrappers,
};

pub(super) fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn paths(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err("installation paths must be absolute without parent references".into());
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.file_attributes() & 0x400 != 0 => {
                return Err(format!(
                    "reparse point is forbidden: {}",
                    ancestor.display()
                ));
            }
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(failure) => return Err(error(failure)),
        }
    }
    Ok(())
}

pub(super) fn open(path: &Path, write: bool) -> Result<File, String> {
    paths(path)?;
    OpenOptions::new()
        .read(true)
        .write(write)
        .share_mode(7)
        .custom_flags(0x0020_0000 | 0x0200_0000)
        .open(path)
        .map_err(error)
}

pub(super) fn protect(file: &mut File) -> Result<(), String> {
    let sid = current_process_sid().map_err(error)?;
    let flags = if file.metadata().map_err(error)?.is_dir() {
        "OICI"
    } else {
        ""
    };
    let descriptor: LocalBox<SecurityDescriptor> =
        format!("D:P(A;{flags};FA;;;{sid})(A;{flags};FA;;;SY)(A;{flags};FA;;;BA)")
            .parse()
            .map_err(error)?;
    wrappers::SetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
        None,
        None,
        descriptor.dacl(),
        None,
    )
    .map_err(error)
}

pub(super) fn controlled(file: &File) -> Result<(), String> {
    let descriptor = wrappers::GetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner | SecurityInformation::Dacl,
    )
    .map_err(error)?;
    let sid = current_process_sid().map_err(error)?;
    if descriptor.owner() != Some(sid.as_ref()) {
        return Err("installation path must belong to the current user".into());
    }
    let dacl = descriptor
        .dacl()
        .ok_or("installation path has no restrictive DACL")?;
    for index in 0..dacl.len() {
        let ace = dacl.get_ace(index).ok_or("invalid installation DACL")?;
        if ace.flags().contains(AceFlags::InheritOnly)
            || ace.ace_type() == AceType::ACCESS_DENIED_ACE_TYPE
        {
            continue;
        }
        if ace.ace_type() != AceType::ACCESS_ALLOWED_ACE_TYPE {
            return Err("unsupported installation access rule".into());
        }
        let owner = ace
            .sid()
            .ok_or("installation access rule has no identity")?
            .to_string();
        // Generic write/all, DELETE, WRITE_DAC/OWNER, and file/directory mutation
        // bits. Read/execute access by other principals does not grant control.
        if owner != sid.to_string()
            && owner != "S-1-5-18"
            && owner != "S-1-5-32-544"
            && ace.mask().bits() & 0x500d_0156 != 0
        {
            return Err("installation path grants mutation outside the user, SYSTEM, and administrators; correct its ACL before retrying".into());
        }
    }
    Ok(())
}

pub(super) fn identity(file: &File) -> Result<(u64, u64), String> {
    let info = winapi_util::file::information(file).map_err(error)?;
    if info.file_attributes() & 0x400 != 0 {
        return Err("redirected installation object".into());
    }
    Ok((info.volume_serial_number(), info.file_index()))
}

pub(super) fn regular(file: &File) -> Result<(), String> {
    let metadata = file.metadata().map_err(error)?;
    let info = winapi_util::file::information(file).map_err(error)?;
    if !metadata.is_file() || info.number_of_links() != 1 || info.file_attributes() & 0x400 != 0 {
        return Err("installation files must be regular, unredirected, and single-link".into());
    }
    Ok(())
}

pub(crate) fn verify_owned_directory(path: &Path) -> Result<(), String> {
    let file = open(path, false)?;
    if !file.metadata().map_err(error)?.is_dir() {
        return Err(format!(
            "expected installation directory: {}",
            path.display()
        ));
    }
    controlled(&file)
}

pub(super) fn anchor_directory(path: &Path) -> Result<(), String> {
    let file = open(path, false)?;
    if !file.metadata().map_err(error)?.is_dir() {
        return Err(format!(
            "expected existing installation anchor: {}",
            path.display()
        ));
    }
    Ok(())
}

pub(crate) fn create_private_directory(path: &Path) -> Result<(), String> {
    paths(path)?;
    if path.try_exists().map_err(error)? {
        return verify_owned_directory(path);
    }
    let parent = path.parent().ok_or("missing installation parent")?;
    if parent.try_exists().map_err(error)? {
        anchor_directory(parent)?;
    } else {
        create_private_directory(parent)?;
    }
    match fs::create_dir(path) {
        Ok(()) => {
            let mut file = OpenOptions::new()
                .access_mode(0x8004_0000)
                .share_mode(7)
                .custom_flags(0x0020_0000 | 0x0200_0000)
                .open(path)
                .map_err(error)?;
            protect(&mut file)?;
        }
        Err(failure) if failure.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(failure) => return Err(error(failure)),
    }
    verify_owned_directory(path)
}

/// Windows does not expose a portable directory fsync through the safe standard
/// library. Files and journals are flushed before rename; parent identity/ACLs
/// are rechecked here. This does not promise survival of sudden machine power loss.
pub(crate) fn sync_directory(path: &Path) -> Result<(), String> {
    verify_owned_directory(path)
}

pub(super) fn create_file(path: &Path) -> Result<File, String> {
    paths(path)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .access_mode(0xc004_0000)
        .create_new(true)
        .share_mode(7)
        .custom_flags(0x0020_0000)
        .open(path)
        .map_err(error)?;
    protect(&mut file)?;
    Ok(file)
}

pub(super) fn move_new(source: &Path, destination: &Path) -> Result<(), String> {
    let mut tracked = tempfile::TempPath::try_from_path(source).map_err(error)?;
    tracked.disable_cleanup(true);
    tracked.persist_noclobber(destination).map_err(|failure| {
        let reason = error(failure.error);
        match failure.path.keep() {
            Ok(_) => reason,
            Err(cleanup) => format!(
                "{reason}; could not restore retained source attributes: {}",
                cleanup.error
            ),
        }
    })
}

pub(super) struct Directory {
    pub(super) path: std::path::PathBuf,
    file: File,
    id: (u64, u64),
}
impl Directory {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        verify_owned_directory(path)?;
        let file = open(path, false)?;
        let id = identity(&file)?;
        Ok(Self {
            path: path.to_owned(),
            file,
            id,
        })
    }
    pub(super) fn verify(&self) -> Result<(), String> {
        verify_owned_directory(&self.path)?;
        if identity(&self.file)? != self.id || identity(&open(&self.path, false)?)? != self.id {
            return Err("installation parent changed identity".into());
        }
        Ok(())
    }
}

//! Native file identity and private admission-lock permissions through safe APIs.
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows_permissions::{
    LocalBox, SecurityDescriptor,
    constants::{AceFlags, AceType, SeObjectType, SecurityInformation},
    utilities::current_process_sid,
    wrappers,
};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub(super) fn protect_new(file: &mut File) -> io::Result<()> {
    let sid = current_process_sid()?;
    let descriptor: LocalBox<SecurityDescriptor> =
        format!("D:P(A;;FA;;;{sid})(A;;FA;;;SY)(A;;FA;;;BA)").parse()?;
    wrappers::SetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
        None,
        None,
        descriptor.dacl(),
        None,
    )
}

fn nofollow(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(0x0020_0000)
        .open(path)
}

pub(super) fn validate_regular(path: &Path, metadata: &Metadata) -> io::Result<()> {
    if metadata.file_attributes() & 0x400 != 0 {
        return Err(invalid(
            "database and opening lock must not be reparse points",
        ));
    }
    let file = nofollow(path)?;
    let info = winapi_util::file::information(&file)?;
    if info.number_of_links() != 1 || info.file_attributes() & 0x400 != 0 {
        return Err(invalid(
            "database and opening lock require a single unredirected file identity",
        ));
    }
    Ok(())
}

pub(super) fn validate_descriptor(path: &Path, file: &File) -> io::Result<()> {
    let other = nofollow(path)?;
    let held = winapi_util::file::information(file)?;
    let named = winapi_util::file::information(&other)?;
    if (held.volume_serial_number(), held.file_index())
        != (named.volume_serial_number(), named.file_index())
    {
        return Err(invalid("opening lock pathname changed identity"));
    }
    let descriptor = wrappers::GetSecurityInfo(
        file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Owner | SecurityInformation::Dacl,
    )?;
    let user = current_process_sid()?;
    if descriptor.owner() != Some(user.as_ref()) {
        return Err(invalid("opening lock must belong to the current user"));
    }
    let dacl = descriptor
        .dacl()
        .ok_or_else(|| invalid("opening lock has no restrictive DACL"))?;
    for index in 0..dacl.len() {
        let ace = dacl
            .get_ace(index)
            .ok_or_else(|| invalid("invalid opening lock DACL"))?;
        if ace.flags().contains(AceFlags::InheritOnly)
            || ace.ace_type() == AceType::ACCESS_DENIED_ACE_TYPE
        {
            continue;
        }
        if ace.ace_type() != AceType::ACCESS_ALLOWED_ACE_TYPE {
            return Err(invalid("unsupported opening lock access rule"));
        }
        let sid = ace
            .sid()
            .ok_or_else(|| invalid("opening lock rule has no identity"))?
            .to_string();
        if sid != user.to_string()
            && sid != "S-1-5-18"
            && sid != "S-1-5-32-544"
            && !ace.mask().is_empty()
        {
            return Err(invalid(
                "opening lock grants access outside the user, SYSTEM, and administrators",
            ));
        }
    }
    let _ = fs::symlink_metadata(path)?;
    Ok(())
}

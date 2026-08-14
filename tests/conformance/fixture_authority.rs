#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImportFixtureAuthority {
    _project_folder: String,
    _project_path: String,
    _packet_digest: String,
    _document_count: u32,
    _retired_allocation_count: u32,
}

impl ImportFixtureAuthority {
    pub(crate) fn new(
        project_folder: impl Into<String>,
        project_path: &str,
        packet_digest: impl Into<String>,
        document_count: u32,
        retired_allocation_count: u32,
    ) -> Result<Self, String> {
        let project_folder = project_folder.into();
        if !project_folder.starts_with("plans/P")
            || project_folder.contains("..")
            || project_folder.starts_with('/')
        {
            return Err(format!(
                "fixture import project folder is not normalized: {project_folder:?}"
            ));
        }
        if project_path.len() != 3
            || !project_path.starts_with('P')
            || !project_path[1..].bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(format!(
                "fixture import project path is not canonical: {project_path:?}"
            ));
        }
        let packet_digest = packet_digest.into();
        packet_digest
            .strip_prefix("sha256:")
            .filter(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            })
            .ok_or_else(|| {
                format!("fixture import packet digest is not canonical: {packet_digest:?}")
            })?;
        Ok(Self {
            _project_folder: project_folder,
            _project_path: project_path.to_owned(),
            _packet_digest: packet_digest,
            _document_count: document_count,
            _retired_allocation_count: retired_allocation_count,
        })
    }
}

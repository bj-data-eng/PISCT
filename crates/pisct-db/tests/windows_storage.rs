#![cfg(windows)]

use pisct_db::{Database, EntityAddress, EntityCreate};

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "pisct-windows-資料-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            assert!(
                std::thread::panicking(),
                "owned fixture cleanup failed: {error}"
            );
            eprintln!("owned fixture cleanup failed: {error}");
        }
    }
}

#[tokio::test]
async fn device_namespace_is_rejected_before_filesystem_access() {
    let path = std::path::Path::new(r"\\?\GLOBALROOT\Device\Null\pisct.db");
    assert_eq!(
        Database::open(path).await.unwrap_err().kind(),
        pisct_db::ErrorKind::InvalidPath
    );
}

#[tokio::test]
async fn unicode_database_reopens_committed_entities() {
    let fixture = Fixture::new();
    let path = fixture.0.join("ledger.db");
    {
        let database = Database::open(&path)
            .await
            .expect("open native Windows database");
        let mut batch = database.prepare().await.unwrap().write_batch();
        batch
            .create_entity(EntityCreate::new(EntityAddress::new(
                b"persisted".as_slice(),
            )))
            .unwrap();
        database.apply(&batch).await.unwrap();
    }
    {
        let database = Database::open_existing(&path)
            .await
            .expect("reopen native Windows database");
        assert!(
            database
                .entity_by_address(&EntityAddress::new(b"persisted".as_slice()))
                .await
                .unwrap()
                .is_some()
        );
    }
}

#[tokio::test]
async fn hardlinked_database_is_rejected_before_backend_or_lock_creation() {
    let fixture = Fixture::new();
    let original = fixture.0.join("original.db");
    let alias = fixture.0.join("alias.db");
    std::fs::write(&original, b"unrelated bytes").unwrap();
    std::fs::hard_link(&original, &alias).unwrap();
    assert_eq!(
        Database::open_existing(&alias).await.unwrap_err().kind(),
        pisct_db::ErrorKind::InvalidPath
    );
    assert_eq!(std::fs::read(&original).unwrap(), b"unrelated bytes");
    assert!(!fixture.0.join("alias.db.open.lock").exists());
}

#[tokio::test]
async fn opening_lock_with_public_access_is_rejected_without_changing_it() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_permissions::{
        LocalBox, SecurityDescriptor,
        constants::{SeObjectType, SecurityInformation},
        wrappers,
    };
    let fixture = Fixture::new();
    let database = fixture.0.join("ledger.db");
    let lock = fixture.0.join("ledger.db.open.lock");
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .access_mode(0xc004_0000)
        .open(&lock)
        .unwrap();
    let descriptor: LocalBox<SecurityDescriptor> = "D:P(A;;FA;;;WD)".parse().unwrap();
    wrappers::SetSecurityInfo(
        &mut file,
        SeObjectType::SE_FILE_OBJECT,
        SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
        None,
        None,
        descriptor.dacl(),
        None,
    )
    .unwrap();
    assert_eq!(
        Database::open(&database).await.unwrap_err().kind(),
        pisct_db::ErrorKind::InvalidPath
    );
    assert_eq!(std::fs::metadata(lock).unwrap().len(), 0);
    assert!(!database.exists());
}

#![cfg(windows)]

use pisct_db::{Database, EntityAddress, EntityCreate};

struct Fixture(std::path::PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            assert!(std::thread::panicking(), "owned fixture cleanup failed: {error}");
            eprintln!("owned fixture cleanup failed: {error}");
        }
    }
}

#[tokio::test]
async fn unicode_database_reopens_committed_entities() {
    let root = std::env::temp_dir().join(format!("pisct-windows-資料-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let fixture = Fixture(root);
    let path = fixture.0.join("ledger.db");
    {
        let database = Database::open(&path).await.expect("open native Windows database");
        let mut batch = database.prepare().await.unwrap().write_batch();
        batch.create_entity(EntityCreate::new(EntityAddress::new(b"persisted".as_slice()))).unwrap();
        database.apply(&batch).await.unwrap();
    }
    {
        let database = Database::open_existing(&path).await.expect("reopen native Windows database");
        assert!(database.entity_by_address(&EntityAddress::new(b"persisted".as_slice())).await.unwrap().is_some());
    }
}

#![cfg(windows)]

use pisct_host::{ErrorKind, Registry};

#[test]
fn registry_rejects_network_and_device_namespaces_before_io() {
    for path in [
        r"\\server\share\registry.db",
        r"\\?\UNC\server\share\registry.db",
        r"\\?\GLOBALROOT\Device\Null\registry.db",
        r"\\.\pipe\registry.db",
    ] {
        assert_eq!(
            Registry::new(path).unwrap_err().kind(),
            ErrorKind::InvalidInput,
            "{path}"
        );
    }
    assert!(Registry::new(r"C:\資料\registry.db").is_ok());
    assert!(Registry::new(r"\\?\C:\資料\registry.db").is_ok());
}

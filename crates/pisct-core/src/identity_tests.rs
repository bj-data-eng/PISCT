use super::*;
use crate::PathCode;

#[test]
fn workspace_scopes_otherwise_equal_local_names() {
    let first = ProjectKey::new(
        WorkspaceName::new("one").expect("workspace"),
        ProjectPath::new(PathCode::new(1).expect("code")),
    );
    let second = ProjectKey::new(
        WorkspaceName::new("two").expect("workspace"),
        ProjectPath::new(PathCode::new(1).expect("code")),
    );
    assert_ne!(first, second);
}

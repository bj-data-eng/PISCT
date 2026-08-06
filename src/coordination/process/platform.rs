use tokio::process::Command;

#[derive(Clone, Copy)]
pub(super) enum Terminator {
    Platform,
    #[cfg(test)]
    Fail,
    #[cfg(test)]
    Hang,
}

#[cfg(unix)]
pub(super) fn configure_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;

    command.as_std_mut().process_group(0);
}

#[cfg(windows)]
pub(super) fn configure_process_group(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command
        .as_std_mut()
        .creation_flags(CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
pub(super) fn terminator_command(process_id: u32, terminator: Terminator) -> Command {
    #[cfg(test)]
    if matches!(terminator, Terminator::Hang) {
        let mut command = Command::new("sh");
        command.args(["-c", "while :; do :; done"]);
        return command;
    }
    let _ = terminator;

    let mut command = Command::new("kill");
    command.arg("-KILL").arg(format!("-{process_id}"));
    command
}

#[cfg(windows)]
pub(super) fn terminator_command(process_id: u32, terminator: Terminator) -> Command {
    #[cfg(test)]
    if matches!(terminator, Terminator::Hang) {
        let mut command = Command::new("cmd.exe");
        command.args(["/D", "/Q", "/C", "for /L %i in () do @rem"]);
        return command;
    }
    let _ = terminator;

    let mut command = Command::new("taskkill.exe");
    command
        .arg("/PID")
        .arg(process_id.to_string())
        .args(["/T", "/F"]);
    command
}

use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use tokio::process::Command;
use tokio::time::timeout;

const PACKAGE_ID: &str = "yetone.Magpie.CLI";
const INSTALL_ARGS: &[&str] = &[
    "install",
    "--id",
    PACKAGE_ID,
    "--exact",
    "--accept-source-agreements",
    "--accept-package-agreements",
];
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(super) enum InstallResult {
    Installed,
    Unavailable { message: &'static str },
    Failed { message: String },
    TimedOut { message: &'static str },
}

pub(super) async fn install() -> InstallResult {
    let mut child = match Command::new("winget.exe")
        .args(INSTALL_ARGS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return InstallResult::Unavailable {
                message: "WinGet is unavailable. Install Magpie from its official download page.",
            };
        }
        Err(_) => {
            return InstallResult::Failed {
                message: "WinGet could not be started. Try installing Magpie from its official download page.".into(),
            };
        }
    };

    match timeout(INSTALL_TIMEOUT, child.wait()).await {
        Err(_) => InstallResult::TimedOut {
            message: "Magpie installation timed out. Check WinGet and try again.",
        },
        Ok(Ok(status)) if status.success() => InstallResult::Installed,
        Ok(Ok(_)) => InstallResult::Failed {
            message: "WinGet could not install Magpie. Check WinGet and try again, or use the official download page.".into(),
        },
        Ok(Err(_)) => InstallResult::Failed {
            message: "WinGet stopped unexpectedly. Try again or use the official download page.".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winget_invocation_is_fixed_and_consent_scoped() {
        assert_eq!(PACKAGE_ID, "yetone.Magpie.CLI");
        assert_eq!(
            INSTALL_ARGS,
            [
                "install",
                "--id",
                "yetone.Magpie.CLI",
                "--exact",
                "--accept-source-agreements",
                "--accept-package-agreements",
            ]
        );
        let result = serde_json::to_value(InstallResult::Unavailable {
            message: "WinGet is unavailable.",
        })
        .expect("serialize result");
        assert_eq!(result["state"], "unavailable");
        assert_eq!(result["message"], "WinGet is unavailable.");
    }
}

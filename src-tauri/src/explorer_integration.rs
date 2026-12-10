//! Windows Explorer Integration — HKCU Registry Context Menu
//!
//! Pure-Rust helper for registering/unregistering per-user context menu verbs
//! under `HKEY_CURRENT_USER\Software\Classes`. No Admin privileges required,
//! fully reversible, and portable-safe (keys travel with user profile).

#[cfg(windows)]
use std::path::Path;

#[cfg(windows)]
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
#[cfg(windows)]
use winreg::RegKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeepAction {
    SearchFolder,
    TriageFolder,
    InspectFile,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeepActionPayload {
    pub action: DeepAction,
    pub path: String,
}

#[cfg(windows)]
fn get_exe_path() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

#[cfg(windows)]
fn make_command(exe: &Path, args_template: &str) -> String {
    format!("\"{}\" {}", exe.display(), args_template)
}

#[cfg(windows)]
fn create_verb_key(
    hkcu: &RegKey,
    subkey_path: &str,
    verb_name: &str,
    command_template: &str,
    exe: &Path,
) -> Result<(), String> {
    let classes = hkcu
        .open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS)
        .map_err(|e| format!("Failed to open HKCU\\Software\\Classes: {}", e))?;

    let (verb_key, _disp) = classes
        .create_subkey(subkey_path)
        .map_err(|e| format!("Failed to create {}: {}", subkey_path, e))?;

    verb_key
        .set_value("", &verb_name.to_string())
        .map_err(|e| format!("Failed to set verb name: {}", e))?;

    let (command_key, _disp) = verb_key
        .create_subkey("command")
        .map_err(|e| format!("Failed to create command subkey: {}", e))?;

    let cmd = make_command(exe, command_template);
    command_key
        .set_value("", &cmd)
        .map_err(|e| format!("Failed to set command: {}", e))?;

    Ok(())
}

#[cfg(windows)]
fn delete_verb_key(hkcu: &RegKey, subkey_path: &str) -> Result<(), String> {
    let classes = hkcu
        .open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS)
        .map_err(|e| format!("Failed to open HKCU\\Software\\Classes: {}", e))?;

    let _ = classes.delete_subkey_all(subkey_path);
    Ok(())
}

/// Register FileMind context menu verbs under HKCU\Software\Classes
#[cfg(windows)]
pub fn register_explorer_menu() -> Result<(), String> {
    let exe = get_exe_path()?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    // Directory (folder) context menu
    create_verb_key(
        &hkcu,
        "Directory\\shell\\FileMindSearch",
        "Search with FileMind",
        "--search \"%V\"",
        &exe,
    )?;

    create_verb_key(
        &hkcu,
        "Directory\\shell\\FileMindTriage",
        "Organize with FileMind",
        "--triage \"%V\"",
        &exe,
    )?;

    // Directory background (right-click empty space in folder)
    create_verb_key(
        &hkcu,
        "Directory\\Background\\shell\\FileMindSearch",
        "Search here with FileMind",
        "--search \"%V\"",
        &exe,
    )?;

    // File context menu (all files)
    create_verb_key(
        &hkcu,
        "*\\shell\\FileMindInspect",
        "Inspect in FileMind",
        "--inspect \"%1\"",
        &exe,
    )?;

    Ok(())
}

/// Unregister FileMind context menu verbs
#[cfg(windows)]
pub fn unregister_explorer_menu() -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    delete_verb_key(&hkcu, "Directory\\shell\\FileMindSearch")?;
    delete_verb_key(&hkcu, "Directory\\shell\\FileMindTriage")?;
    delete_verb_key(&hkcu, "Directory\\Background\\shell\\FileMindSearch")?;
    delete_verb_key(&hkcu, "*\\shell\\FileMindInspect")?;

    Ok(())
}

/// Check if explorer menu is currently registered
#[cfg(windows)]
pub fn is_explorer_menu_registered() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = match hkcu.open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS) {
        Ok(c) => c,
        Err(_) => return false,
    };

    let paths = [
        "Directory\\shell\\FileMindSearch",
        "Directory\\shell\\FileMindTriage",
        "Directory\\Background\\shell\\FileMindSearch",
        "*\\shell\\FileMindInspect",
    ];

    paths.iter().all(|path| classes.open_subkey(path).is_ok())
}

/// Parse CLI arguments for deep actions
pub fn parse_deep_action(args: &[String]) -> Option<DeepActionPayload> {
    if args.len() < 2 {
        return None;
    }

    let flag = &args[1];
    let path = if args.len() > 2 {
        args[2].clone()
    } else {
        return None;
    };

    let action = match flag.as_str() {
        "--search" => DeepAction::SearchFolder,
        "--triage" => DeepAction::TriageFolder,
        "--inspect" => DeepAction::InspectFile,
        _ => return None,
    };

    Some(DeepActionPayload { action, path })
}

// Non-Windows stubs
#[cfg(not(windows))]
pub fn register_explorer_menu() -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
pub fn unregister_explorer_menu() -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
pub fn is_explorer_menu_registered() -> bool {
    false
}

#[cfg(not(windows))]
pub fn parse_deep_action(_args: &[String]) -> Option<DeepActionPayload> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn test_parse_deep_action_search() {
        let args = vec![
            "filemind.exe".to_string(),
            "--search".to_string(),
            "C:\\Users\\Docs".to_string(),
        ];
        let result = parse_deep_action(&args);
        assert!(result.is_some());
        let payload = result.unwrap();
        assert_eq!(payload.action, DeepAction::SearchFolder);
        assert_eq!(payload.path, "C:\\Users\\Docs");
    }

    #[test]
    fn test_parse_deep_action_triage() {
        let args = vec![
            "filemind.exe".to_string(),
            "--triage".to_string(),
            "C:\\Projects".to_string(),
        ];
        let result = parse_deep_action(&args);
        assert!(result.is_some());
        let payload = result.unwrap();
        assert_eq!(payload.action, DeepAction::TriageFolder);
        assert_eq!(payload.path, "C:\\Projects");
    }

    #[test]
    fn test_parse_deep_action_inspect() {
        let args = vec![
            "filemind.exe".to_string(),
            "--inspect".to_string(),
            "C:\\file.txt".to_string(),
        ];
        let result = parse_deep_action(&args);
        assert!(result.is_some());
        let payload = result.unwrap();
        assert_eq!(payload.action, DeepAction::InspectFile);
        assert_eq!(payload.path, "C:\\file.txt");
    }

    #[test]
    fn test_parse_deep_action_invalid() {
        let args = vec![
            "filemind.exe".to_string(),
            "--unknown".to_string(),
            "path".to_string(),
        ];
        assert!(parse_deep_action(&args).is_none());

        let args = vec!["filemind.exe".to_string()];
        assert!(parse_deep_action(&args).is_none());

        let args = vec!["filemind.exe".to_string(), "--search".to_string()];
        assert!(parse_deep_action(&args).is_none());
    }
}

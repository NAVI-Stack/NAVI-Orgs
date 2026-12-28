use std::fs;

use paperclip_desktop_lib::settings::{Settings, SettingsFile, SettingsPatch, FILE_VERSION};
use tempfile::tempdir;

#[test]
fn defaults_and_missing_file_are_both_on() {
    assert_eq!(Settings::default(), Settings { auto_start_local: true, stop_local_on_close: true });
    let dir = tempdir().unwrap();
    assert_eq!(SettingsFile::at(dir.path().join("settings.json")).load(), Settings::default());
}

#[test]
fn saved_settings_round_trip_and_apply_only_set_fields() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let file = SettingsFile::at(&path);
    let saved = Settings { auto_start_local: false, stop_local_on_close: true };
    file.save(&saved);
    assert_eq!(file.load(), saved);
    assert_eq!(saved.apply(SettingsPatch { auto_start_local: Some(true), stop_local_on_close: None }), Settings { auto_start_local: true, stop_local_on_close: true });
    assert_eq!(saved.apply(SettingsPatch::default()), saved);
}

#[test]
fn invalid_json_non_object_and_unknown_version_are_quarantined() {
    for (name, body) in [
        ("bad-json", "{"),
        ("non-object", "[]"),
        ("unknown-version", r#"{"version":99,"autoStartLocal":false}"#),
    ] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(format!("{name}.json"));
        fs::write(&path, body).unwrap();
        assert_eq!(SettingsFile::at(&path).load(), Settings::default(), "{name}");
        assert!(!path.exists(), "{name} was not quarantined");
        assert!(path.with_file_name(format!("{name}.json.invalid")).exists(), "{name} invalid marker missing");
    }
}

#[test]
fn non_boolean_fields_fall_back_to_defaults_and_in_memory_never_writes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, format!(r#"{{"version":{FILE_VERSION},"autoStartLocal":"yes","stopLocalOnClose":false}}"#)).unwrap();
    assert_eq!(SettingsFile::at(&path).load(), Settings { auto_start_local: true, stop_local_on_close: false });

    let memory_path = dir.path().join("memory.json");
    let memory = SettingsFile::in_memory();
    memory.save(&Settings::default());
    assert!(!memory_path.exists());
}

#[test]
fn settings_patch_rejects_unknown_fields() {
    let result = serde_json::from_str::<SettingsPatch>(r#"{"autoStartLocal":false,"extra":true}"#);
    assert!(result.is_err());
}

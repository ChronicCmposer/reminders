use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use deploy_lib::{
    find_bundle, parse_args, stage_linux, stage_macos, Bundle, CheckOutcome, LinuxPaths, MacPaths,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "reminders-deploy-{}-{}-{}",
            label,
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("chmod temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_file(path: &Path, bytes: &[u8], mode: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, bytes).expect("write file");
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod file");
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .expect("stat path")
        .permissions()
        .mode()
        & 0o777
}

fn make_bundle(root: &Path) {
    write_file(&root.join("BUILD-INFO"), b"commit=test\n", 0o644);
    write_file(
        &root.join("mac/RemindersBridge.app/Contents/Info.plist"),
        b"<plist><string>info</string></plist>",
        0o644,
    );
    write_file(
        &root.join("mac/RemindersBridge.app/Contents/MacOS/reminders-bridge"),
        b"bridge-binary-v1",
        0o755,
    );
    write_file(
        &root.join("mac/config.json"),
        b"{\"list_name\":\"Test List\"}",
        0o600,
    );
    write_file(
        &root.join("mac/cc.cmposer.reminders-bridge.plist"),
        b"<plist><string>launch-agent</string></plist>",
        0o644,
    );
    write_file(
        &root.join("linux/bin/reminders-mcp"),
        b"stdio-bridge-binary",
        0o640,
    );
    write_file(
        &root.join("linux/plugin/reminders-bridge/index.ts"),
        b"export default plugin;",
        0o644,
    );
    write_file(&root.join("client/ca.crt"), b"bundle-ca", 0o600);
    write_file(&root.join("client/client.crt"), b"bundle-cert", 0o600);
    write_file(&root.join("client/client.key"), b"bundle-key", 0o600);
}

fn open_bundle(root: &Path) -> Bundle {
    Bundle::open(root).expect("open bundle")
}

fn pass_check(_binary: &Path) -> deploy_lib::Result<CheckOutcome> {
    Ok(CheckOutcome {
        success: true,
        exit_code: Some(0),
        timed_out: false,
    })
}

#[test]
fn parse_args_accepts_no_args_or_force_only() {
    assert!(!parse_args(&[]).unwrap());
    assert!(parse_args(&["--force".to_string()]).unwrap());
    assert!(parse_args(&["--other".to_string()]).is_err());
    assert!(parse_args(&["a".to_string(), "b".to_string()]).is_err());
}

#[test]
fn find_bundle_prefers_next_to_binary_then_downloads() {
    let temp = TempDir::new("bundle-find");
    let home = temp.path().join("home");
    let exe_dir = temp.path().join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&exe_dir).unwrap();

    assert!(find_bundle(&exe_dir, &home).is_err());

    let downloads = home.join("Downloads/reminders-bridge");
    fs::create_dir_all(&downloads).unwrap();
    write_file(&downloads.join("BUILD-INFO"), b"downloads", 0o644);
    let found = find_bundle(&exe_dir, &home).unwrap();
    assert_eq!(found.root(), downloads.as_path());

    write_file(&exe_dir.join("BUILD-INFO"), b"next-to-binary", 0o644);
    let found = find_bundle(&exe_dir, &home).unwrap();
    assert_eq!(found.root(), exe_dir.as_path());
}

#[test]
fn mac_staging_writes_expected_layout_modes_and_guidance() {
    let temp = TempDir::new("mac-stage");
    let bundle_root = temp.path().join("bundle");
    let home = temp.path().join("home");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = MacPaths::for_home(&home);

    let mut checked: Vec<PathBuf> = Vec::new();
    let mut check = |binary: &Path| -> deploy_lib::Result<CheckOutcome> {
        checked.push(binary.to_path_buf());
        pass_check(binary)
    };
    let outcome = stage_macos(&paths, &bundle, "test-mac", &mut check).unwrap();

    assert_eq!(checked, vec![paths.app_executable()]);
    assert!(outcome.check.success);

    let app = paths.app_bundle();
    assert_eq!(
        fs::read(app.join("Contents/Info.plist")).unwrap(),
        b"<plist><string>info</string></plist>"
    );
    let app_binary = app.join("Contents/MacOS/reminders-bridge");
    assert_eq!(fs::read(&app_binary).unwrap(), b"bridge-binary-v1");
    assert_eq!(mode_of(&app_binary), 0o755);
    assert_eq!(mode_of(&app.join("Contents/Info.plist")), 0o644);

    let config = paths.config();
    assert_eq!(fs::read(&config).unwrap(), b"{\"list_name\":\"Test List\"}");
    assert_eq!(mode_of(&config), 0o600);

    let pki = paths.pki();
    assert_eq!(mode_of(&pki.dir), 0o700);
    for path in pki.files() {
        assert!(path.is_file(), "missing {}", path.display());
        assert_eq!(mode_of(path), 0o600);
    }

    let client = bundle_root.join("client");
    assert_eq!(mode_of(&client), 0o700);
    assert_eq!(fs::read(client.join("ca.crt")).unwrap(), fs::read(&pki.ca_cert).unwrap());
    assert_eq!(
        fs::read(client.join("client.crt")).unwrap(),
        fs::read(&pki.client_cert).unwrap()
    );
    assert_eq!(
        fs::read(client.join("client.key")).unwrap(),
        fs::read(&pki.client_key).unwrap()
    );
    assert_eq!(mode_of(&client.join("client.key")), 0o600);
    assert_eq!(mode_of(&client.join("ca.crt")), 0o600);

    let signer_cert = paths.signing_dir().join("RemindersBridgeSigner.crt");
    let signer_key = paths.signing_dir().join("RemindersBridgeSigner.key");
    assert_eq!(mode_of(&paths.signing_dir()), 0o700);
    assert_eq!(mode_of(&signer_cert), 0o600);
    assert_eq!(mode_of(&signer_key), 0o600);
    assert!(fs::read_to_string(&signer_cert).unwrap().contains("BEGIN CERTIFICATE"));
    assert!(fs::read_to_string(&signer_key).unwrap().contains("BEGIN PRIVATE KEY"));

    let plist = paths.plist();
    assert_eq!(
        fs::read(&plist).unwrap(),
        b"<plist><string>launch-agent</string></plist>"
    );
    assert_eq!(mode_of(&plist), 0o644);

    assert!(outcome.guidance.contains("security import"));
    assert!(outcome.guidance.contains("set-key-partition-list"));
    assert!(outcome.guidance.contains("add-trusted-cert"));
    assert!(outcome.guidance.contains("codesign --force --sign"));
    assert!(outcome.guidance.contains("launchctl bootstrap gui/$(id -u)"));
    assert!(outcome.guidance.contains("launchctl kickstart -k gui/$(id -u)/cc.cmposer.reminders-bridge"));
}

#[test]
fn mac_staging_is_idempotent_and_preserves_pki_config_and_signing() {
    let temp = TempDir::new("mac-idempotent");
    let bundle_root = temp.path().join("bundle");
    let home = temp.path().join("home");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = MacPaths::for_home(&home);

    let mut check = pass_check;
    stage_macos(&paths, &bundle, "test-mac", &mut check).unwrap();
    let pki = paths.pki();
    let pki_snapshot: Vec<Vec<u8>> = pki.files().iter().map(|p| fs::read(p).unwrap()).collect();
    let signing_dir = paths.signing_dir();
    let signer_cert = fs::read(signing_dir.join("RemindersBridgeSigner.crt")).unwrap();
    let signer_key = fs::read(signing_dir.join("RemindersBridgeSigner.key")).unwrap();
    let stored_config = fs::read(paths.config()).unwrap();
    let client_key = fs::read(bundle_root.join("client/client.key")).unwrap();

    write_file(
        &bundle_root.join("mac/config.json"),
        b"{\"list_name\":\"Changed List\"}",
        0o600,
    );
    write_file(
        &bundle_root.join("mac/RemindersBridge.app/Contents/MacOS/reminders-bridge"),
        b"bridge-binary-v2",
        0o755,
    );

    stage_macos(&paths, &bundle, "test-mac", &mut check).unwrap();

    assert_eq!(fs::read(paths.config()).unwrap(), stored_config);
    for (path, snapshot) in pki.files().iter().zip(pki_snapshot.iter()) {
        assert_eq!(&fs::read(path).unwrap(), snapshot);
    }
    assert_eq!(
        fs::read(signing_dir.join("RemindersBridgeSigner.crt")).unwrap(),
        signer_cert
    );
    assert_eq!(
        fs::read(signing_dir.join("RemindersBridgeSigner.key")).unwrap(),
        signer_key
    );
    assert_eq!(
        fs::read(bundle_root.join("client/client.key")).unwrap(),
        client_key
    );
    assert_eq!(
        fs::read(paths.app_executable()).unwrap(),
        b"bridge-binary-v2"
    );
}

#[test]
fn mac_staging_rejects_partial_pki_without_overwriting() {
    let temp = TempDir::new("mac-partial-pki");
    let bundle_root = temp.path().join("bundle");
    let home = temp.path().join("home");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = MacPaths::for_home(&home);
    write_file(&paths.pki().ca_cert, b"existing-ca", 0o600);

    let mut check = pass_check;
    let error = stage_macos(&paths, &bundle, "test-mac", &mut check).unwrap_err();
    assert!(error.to_string().contains("incomplete PKI"));
    assert_eq!(fs::read(paths.pki().ca_cert).unwrap(), b"existing-ca");
    assert!(!paths.pki().ca_key.exists());
}

#[test]
fn mac_staging_enforces_existing_file_modes_without_rewriting_pki() {
    let temp = TempDir::new("mac-pki-modes");
    let bundle_root = temp.path().join("bundle");
    let home = temp.path().join("home");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = MacPaths::for_home(&home);

    let mut check = pass_check;
    stage_macos(&paths, &bundle, "test-mac", &mut check).unwrap();
    let ca_content = fs::read(paths.pki().ca_cert).unwrap();
    fs::set_permissions(&paths.pki().ca_cert, fs::Permissions::from_mode(0o644)).unwrap();
    stage_macos(&paths, &bundle, "test-mac", &mut check).unwrap();
    assert_eq!(mode_of(&paths.pki().ca_cert), 0o600);
    assert_eq!(fs::read(paths.pki().ca_cert).unwrap(), ca_content);
}

#[test]
fn linux_staging_installs_expected_layout_modes_and_guidance() {
    let temp = TempDir::new("linux-stage");
    let bundle_root = temp.path().join("bundle");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = LinuxPaths {
        install_dir: temp.path().join("data/reminders-bridge"),
        plugin_dir: temp.path().join("config/opencode/plugins/reminders-bridge"),
    };

    let outcome = stage_linux(&paths, &bundle, false).unwrap();

    assert_eq!(fs::read(paths.bin_path()).unwrap(), b"stdio-bridge-binary");
    assert_eq!(mode_of(&paths.bin_path()), 0o755);
    assert_eq!(fs::read(paths.ca_cert()).unwrap(), b"bundle-ca");
    assert_eq!(mode_of(&paths.ca_cert()), 0o600);
    assert_eq!(fs::read(paths.client_cert()).unwrap(), b"bundle-cert");
    assert_eq!(mode_of(&paths.client_cert()), 0o600);
    assert_eq!(fs::read(paths.client_key()).unwrap(), b"bundle-key");
    assert_eq!(mode_of(&paths.client_key()), 0o600);
    assert_eq!(fs::read(paths.plugin_file()).unwrap(), b"export default plugin;");
    assert_eq!(mode_of(&paths.plugin_file()), 0o644);
    assert_eq!(outcome.installed.len(), 5);
    assert!(outcome.guidance.contains("Reload OpenCode"));
}

#[test]
fn linux_staging_is_idempotent_for_identical_key() {
    let temp = TempDir::new("linux-idempotent");
    let bundle_root = temp.path().join("bundle");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = LinuxPaths {
        install_dir: temp.path().join("data/reminders-bridge"),
        plugin_dir: temp.path().join("config/opencode/plugins/reminders-bridge"),
    };

    stage_linux(&paths, &bundle, false).unwrap();
    fs::set_permissions(paths.client_key(), fs::Permissions::from_mode(0o644)).unwrap();
    stage_linux(&paths, &bundle, false).unwrap();
    assert_eq!(fs::read(paths.client_key()).unwrap(), b"bundle-key");
    assert_eq!(mode_of(&paths.client_key()), 0o600);
}

#[test]
fn linux_staging_refuses_different_existing_key_without_force() {
    let temp = TempDir::new("linux-force");
    let bundle_root = temp.path().join("bundle");
    make_bundle(&bundle_root);
    let bundle = open_bundle(&bundle_root);
    let paths = LinuxPaths {
        install_dir: temp.path().join("data/reminders-bridge"),
        plugin_dir: temp.path().join("config/opencode/plugins/reminders-bridge"),
    };
    write_file(&paths.client_key(), b"existing-key", 0o600);

    let error = stage_linux(&paths, &bundle, false).unwrap_err();
    assert!(error.to_string().contains("--force"));
    assert_eq!(fs::read(paths.client_key()).unwrap(), b"existing-key");
    assert!(!paths.bin_path().exists());

    let outcome = stage_linux(&paths, &bundle, true).unwrap();
    assert_eq!(outcome.installed.len(), 5);
    assert_eq!(fs::read(paths.client_key()).unwrap(), b"bundle-key");
    assert_eq!(mode_of(&paths.client_key()), 0o600);
    assert_eq!(mode_of(&paths.bin_path()), 0o755);
}

#[test]
fn linux_staging_fails_before_writing_when_bundle_inputs_are_missing() {
    let temp = TempDir::new("linux-missing");
    let bundle_root = temp.path().join("bundle");
    make_bundle(&bundle_root);
    fs::remove_file(bundle_root.join("client/client.key")).unwrap();
    let bundle = open_bundle(&bundle_root);
    let paths = LinuxPaths {
        install_dir: temp.path().join("data/reminders-bridge"),
        plugin_dir: temp.path().join("config/opencode/plugins/reminders-bridge"),
    };

    let error = stage_linux(&paths, &bundle, false).unwrap_err();
    assert!(error.to_string().contains("client.key"));
    assert!(!paths.install_dir.exists());
    assert!(!paths.plugin_dir.exists());
}

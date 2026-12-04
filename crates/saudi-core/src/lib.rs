pub mod bios_manager;
pub mod downloader;
pub mod emulator_installer;
pub mod emulators;
pub mod hardware;
pub mod security;
pub mod updater;

#[cfg(test)]
mod tests {
    use crate::bios_manager::{provision_and_check_bios, ConsoleGen};
    use crate::emulators::{build_emulator_launch_spec, GraphicsPreset};
    use crate::hardware::inspect_host_hardware;
    use crate::security::archive_guard::{audit_zip_archive, ArchiveAuditResult};
    use crate::security::defender_scan::{status_from_mpcmdrun_output, DefenderScanStatus};
    use crate::security::hash_verifier::{compute_and_verify_sha256, verify_catalog_signature};
    use crate::security::magic_inspector::{
        inspect_file_magic, DetectedFormat, MagicInspectionVerdict,
    };
    use crate::security::quarantine::run_five_layer_security_audit;
    use crate::updater::is_newer_version;
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    #[test]
    fn handles_mpcmdrun_0x80004005_error_gracefully_without_false_threat() {
        let user_screenshot_error = "[Failed][0x80004005] Unspecified error CmdTool: Failed with hr = 0x80004005. Check C:\\Users\\test\\AppData\\Local\\Temp\\MpCmdRun.log for more information";
        let status = status_from_mpcmdrun_output(Some(2), user_screenshot_error);
        assert!(
            matches!(status, DefenderScanStatus::EngineUnavailable { .. }),
            "0x80004005 service failure must NOT be treated as ThreatDetected"
        );

        let genuine_threat = "Scan starting...\nScanning file.iso found 1 threats.\nThreat  Trojan:Win32/Fake was found.";
        let threat_status = status_from_mpcmdrun_output(Some(2), genuine_threat);
        assert!(matches!(
            threat_status,
            DefenderScanStatus::ThreatDetected { .. }
        ));
    }

    #[test]
    fn compares_release_semver_accurately_for_auto_updater() {
        assert!(is_newer_version("1.3.0", "v1.4.0"));
        assert!(is_newer_version("1.3.0", "1.3.1"));
        assert!(is_newer_version("1.3.0", "v2.0.0"));
        assert!(is_newer_version("1.3.0", "v1.10.0"));
        assert!(!is_newer_version("1.3.0", "v1.3.0"));
        assert!(!is_newer_version("1.3.0", "v1.2.0"));
    }

    #[test]
    fn blocks_disguised_windows_exe_pretending_to_be_spy_vs_spy_iso() {
        let dir = tempdir().unwrap();
        let fake_iso = dir.path().join("Spy_vs_Spy_PS2_SLES53078.iso");
        let mut payload = b"MZ\x90\x00\x03\x00\x00\x00FakeTrojanPayload".to_vec();
        payload.resize(4096, 0);
        fs::write(&fake_iso, &payload).unwrap();

        let verdict = inspect_file_magic(&fake_iso).unwrap();
        assert!(matches!(
            verdict,
            MagicInspectionVerdict::BlockedExecutablePayload { .. }
        ));

        let report = run_five_layer_security_audit(&fake_iso, None, false, true);
        assert!(!report.safe_to_install);
        assert!(report.quarantined_deleted);
        assert!(!fake_iso.exists());
    }

    #[test]
    fn verifies_authentic_spy_vs_spy_sles_53078_iso_and_blocks_autorun_trap() {
        let dir = tempdir().unwrap();
        let clean_iso = dir.path().join("Spy vs. Spy (Europe).iso");

        let mut iso_bytes = vec![0u8; 0x9000];
        iso_bytes[0x8001..0x8006].copy_from_slice(b"CD001");
        let sys_cnf = b"BOOT2 = cdrom0:\\SLES_530.78;1\r\nVER = 1.01\r\nVMODE = PAL\r\n";
        iso_bytes[0x8800..0x8800 + sys_cnf.len()].copy_from_slice(sys_cnf);
        fs::write(&clean_iso, &iso_bytes).unwrap();

        let report = run_five_layer_security_audit(&clean_iso, None, false, false);
        assert!(report.safe_to_install);
        assert_eq!(report.extracted_serial.as_deref(), Some("SLES-53078"));
        assert!(report
            .matched_official_title
            .as_deref()
            .unwrap_or("")
            .contains("Spy vs. Spy"));

        let spec = build_emulator_launch_spec(
            ConsoleGen::PS2,
            dir.path(),
            dir.path(),
            &clean_iso,
            GraphicsPreset::Ultra4k,
            Some("SLES-53078"),
        );
        assert!(spec
            .generated_config_content
            .contains("MultitapPort1 = true"));
        assert!(spec
            .generated_config_content
            .contains("SettingsVersion = 1"));

        let trapped_iso = dir.path().join("Spy_vs_Spy_Trapped.iso");
        let trap = b"[autorun]\r\nopen=malware.exe\r\n";
        iso_bytes[0x8900..0x8900 + trap.len()].copy_from_slice(trap);
        fs::write(&trapped_iso, &iso_bytes).unwrap();

        let bad_report = run_five_layer_security_audit(&trapped_iso, None, false, true);
        assert!(!bad_report.safe_to_install);
        assert!(bad_report.quarantined_deleted);
        assert!(!trapped_iso.exists());
    }

    #[test]
    fn blocks_poisoned_zip_with_nested_executable_and_double_extension() {
        let dir = tempdir().unwrap();
        let poisoned_zip = dir.path().join("SpyVsSpy_PS2.zip");
        {
            let file = fs::File::create(&poisoned_zip).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("SpyVsSpy.chd", opts).unwrap();
            zip.write_all(b"MComprHD_legit_header_bytes").unwrap();
            zip.start_file("Unlock_All_Spies.iso.exe", opts).unwrap();
            zip.write_all(b"MZ_trojan").unwrap();
            zip.finish().unwrap();
        }

        let audit = audit_zip_archive(&poisoned_zip);
        assert!(matches!(
            audit,
            ArchiveAuditResult::BlockedMaliciousEntry { .. }
        ));

        let report = run_five_layer_security_audit(&poisoned_zip, None, true, true);
        assert!(!report.safe_to_install);
        assert!(report.quarantined_deleted);
    }

    #[test]
    fn blocks_tampered_sha256_even_when_chd_magic_header_is_valid() {
        let dir = tempdir().unwrap();
        let chd_path = dir.path().join("GranTurismo4.chd");
        fs::write(&chd_path, b"MComprHD\x00\x00\x00\x05TamperedDiscSectorData").unwrap();

        let wrong_expected_hash =
            "0000000000000000000000000000000000000000000000000000000000000000";
        let report =
            run_five_layer_security_audit(&chd_path, Some(wrong_expected_hash), true, true);
        assert!(!report.safe_to_install);
        assert!(report.quarantined_deleted);
    }

    #[test]
    fn approves_authentic_ps4_pkg_with_matching_sha256_and_ed25519_catalog() {
        let dir = tempdir().unwrap();
        let pkg_path = dir.path().join("Homebrew_CUSA09999.pkg");
        let content = b"\x7FCNT\x00\x00\x01\x00AuthenticPS4PackageDataStream";
        fs::write(&pkg_path, content).unwrap();

        let expected_sha256 = hex::encode(Sha256::digest(content));

        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let verifying_key_hex = hex::encode(signing_key.verifying_key().to_bytes());
        let catalog_bytes = br#"{"id":"homebrew","sha256":"verified"}"#;
        let sig_hex = hex::encode(signing_key.sign(catalog_bytes).to_bytes());
        assert!(verify_catalog_signature(catalog_bytes, &sig_hex, &verifying_key_hex).unwrap());

        let hash_check = compute_and_verify_sha256(&pkg_path, &expected_sha256).unwrap();
        assert!(hash_check.matches);

        let report = run_five_layer_security_audit(&pkg_path, Some(&expected_sha256), true, true);
        assert!(report.safe_to_install);
        assert_eq!(report.detected_format, Some(DetectedFormat::PlayStationPkg));
        assert_eq!(report.layers.len(), 5);
        assert!(report.layers.iter().all(|l| l.passed));
    }

    #[test]
    fn provisions_bios_and_generates_all_four_emulator_configs() {
        let dir = tempdir().unwrap();
        let embedded = dir.path().join("resources_bios");
        let runtime = dir.path().join("appdata_bios");

        fs::create_dir_all(embedded.join("ps1")).unwrap();
        fs::write(embedded.join("ps1").join("scph5501.bin"), b"stub_test").unwrap();
        fs::create_dir_all(embedded.join("ps2")).unwrap();
        fs::write(embedded.join("ps2").join("scph39001.bin"), vec![0u8; 4096]).unwrap();

        let statuses = provision_and_check_bios(&embedded, &runtime).unwrap();
        assert_eq!(statuses.len(), 4);
        assert!(statuses[0].embedded_ready);
        assert!(statuses[1].embedded_ready);
        assert!(statuses.iter().all(|s| s.integrity_verified));

        let emu_root = dir.path().join("emulators");
        let sample_game = dir.path().join("game.bin");
        fs::write(&sample_game, vec![0u8; 2352]).unwrap();
        for gen in [
            ConsoleGen::PS1,
            ConsoleGen::PS2,
            ConsoleGen::PS3,
            ConsoleGen::PS4,
        ] {
            let spec = build_emulator_launch_spec(
                gen,
                &emu_root,
                &runtime,
                &sample_game,
                GraphicsPreset::Ultra4k,
                None,
            );
            assert!(!spec.generated_config_content.is_empty());
            assert!(!spec.args.is_empty());
        }

        let hw = inspect_host_hardware();
        assert!(hw.logical_cores >= 1);
    }
}

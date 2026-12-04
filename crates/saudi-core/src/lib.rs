pub mod bios_manager;
pub mod downloader;
pub mod emulators;
pub mod hardware;
pub mod security;

#[cfg(test)]
mod tests {
    use crate::bios_manager::{provision_and_check_bios, ConsoleGen};
    use crate::emulators::{build_emulator_launch_spec, GraphicsPreset};
    use crate::hardware::inspect_host_hardware;
    use crate::security::archive_guard::{audit_zip_archive, ArchiveAuditResult};
    use crate::security::hash_verifier::{compute_and_verify_sha256, verify_catalog_signature};
    use crate::security::magic_inspector::{
        inspect_file_magic, DetectedFormat, MagicInspectionVerdict,
    };
    use crate::security::quarantine::run_five_layer_security_audit;
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    #[test]
    fn blocks_disguised_windows_exe_pretending_to_be_ps2_iso() {
        let dir = tempdir().unwrap();
        let fake_iso = dir.path().join("GodOfWar2_Arabic.iso");
        // Write real Windows PE "MZ" header inside a file named .iso
        let mut payload = b"MZ\x90\x00\x03\x00\x00\x00FakeTrojanPayload".to_vec();
        payload.resize(4096, 0);
        fs::write(&fake_iso, &payload).unwrap();

        let verdict = inspect_file_magic(&fake_iso).unwrap();
        assert!(matches!(
            verdict,
            MagicInspectionVerdict::BlockedExecutablePayload { .. }
        ));

        // Full 5-layer audit must reject AND immediately delete the booby-trapped file
        let report = run_five_layer_security_audit(&fake_iso, None, true, true);
        assert!(!report.safe_to_install);
        assert!(report.quarantined_deleted);
        assert!(!fake_iso.exists(), "Malicious disguised EXE must be deleted from quarantine");
    }

    #[test]
    fn blocks_poisoned_zip_with_nested_executable_and_double_extension() {
        let dir = tempdir().unwrap();
        let poisoned_zip = dir.path().join("CrashBandicoot_PS1.zip");
        {
            let file = fs::File::create(&poisoned_zip).unwrap();
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("CrashBandicoot.chd", opts).unwrap();
            zip.write_all(b"MComprHD_legit_header_bytes").unwrap();
            // Attacker hides a trojan script/executable alongside the game
            zip.start_file("ReadMe_Patch.iso.exe", opts).unwrap();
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
        assert!(!poisoned_zip.exists());
    }

    #[test]
    fn blocks_tampered_sha256_even_when_chd_magic_header_is_valid() {
        let dir = tempdir().unwrap();
        let chd_path = dir.path().join("GranTurismo4.chd");
        fs::write(&chd_path, b"MComprHD\x00\x00\x00\x05TamperedDiscSectorData").unwrap();

        let wrong_expected_hash =
            "0000000000000000000000000000000000000000000000000000000000000000";
        let report = run_five_layer_security_audit(
            &chd_path,
            Some(wrong_expected_hash),
            true,
            true,
        );
        assert!(!report.safe_to_install);
        assert!(report.quarantined_deleted);
    }

    #[test]
    fn approves_authentic_ps4_pkg_with_matching_sha256_and_ed25519_catalog() {
        let dir = tempdir().unwrap();
        let pkg_path = dir.path().join("DesertLegends_CUSA09999.pkg");
        let content = b"\x7FCNT\x00\x00\x01\x00AuthenticPS4PackageDataStream";
        fs::write(&pkg_path, content).unwrap();

        let expected_sha256 = hex::encode(Sha256::digest(content));

        // Verify Ed25519 signed catalog JSON
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let verifying_key_hex = hex::encode(signing_key.verifying_key().to_bytes());
        let catalog_bytes = br#"{"id":"desert-legends","sha256":"verified"}"#;
        let sig_hex = hex::encode(signing_key.sign(catalog_bytes).to_bytes());
        assert!(verify_catalog_signature(catalog_bytes, &sig_hex, &verifying_key_hex).unwrap());

        let hash_check = compute_and_verify_sha256(&pkg_path, &expected_sha256).unwrap();
        assert!(hash_check.matches);

        let report = run_five_layer_security_audit(&pkg_path, Some(&expected_sha256), true, true);
        assert!(report.safe_to_install);
        assert_eq!(report.detected_format, Some(DetectedFormat::PlayStationPkg));
        assert_eq!(report.layers.len(), 5);
        assert!(report.layers.iter().all(|l| l.passed));
        assert!(pkg_path.exists());
    }

    #[test]
    fn provisions_embedded_bios_and_generates_all_four_emulator_configs() {
        let dir = tempdir().unwrap();
        let embedded = dir.path().join("resources_bios");
        let runtime = dir.path().join("appdata_bios");

        fs::create_dir_all(embedded.join("ps2")).unwrap();
        fs::write(embedded.join("ps2").join("scph39001.mec"), b"stub_test").unwrap();

        let statuses = provision_and_check_bios(&embedded, &runtime).unwrap();
        assert_eq!(statuses.len(), 4);
        // PS1 OpenBIOS auto-healed + PS2 bundled file copied
        assert!(statuses[0].embedded_ready);
        assert!(statuses[1].embedded_ready);
        assert!(statuses.iter().all(|s| s.integrity_verified));

        let emu_root = dir.path().join("emulators");
        let sample_game = dir.path().join("game.chd");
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
            );
            assert!(!spec.generated_config_content.is_empty());
            assert!(!spec.args.is_empty());
        }

        let hw = inspect_host_hardware();
        assert!(hw.logical_cores >= 1);
        assert!(hw.ps1_ready);
    }
}

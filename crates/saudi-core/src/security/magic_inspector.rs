use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetectedFormat {
    ChdDisc,
    Iso9660Disc,
    Ps1RawBin,
    CueSheet,
    Ps1EbootPbp,
    PlayStationPkg,
    ZipArchive,
    SevenZipArchive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MagicInspectionVerdict {
    SafeGameContainer(DetectedFormat),
    BlockedExecutablePayload { signature_name: String },
    UnknownOrCorruptedHeader { hex_preview: String },
}

/// Inspects the real binary header (Magic Bytes) of a downloaded file to block disguised Windows malware
/// (such as a Trojan `.exe` renamed to `.iso` or `.pkg`) and confirm authentic PlayStation container formats.
pub fn inspect_file_magic(path: &Path) -> std::io::Result<MagicInspectionVerdict> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let file_len = metadata.len();

    let mut head = [0u8; 64];
    let bytes_read = file.read(&mut head)?;
    let slice = &head[..bytes_read];

    if bytes_read < 4 {
        return Ok(MagicInspectionVerdict::UnknownOrCorruptedHeader {
            hex_preview: hex::encode(slice),
        });
    }

    // 1. Block executable / script / installer signatures immediately regardless of file extension
    if slice.starts_with(b"MZ") {
        return Ok(MagicInspectionVerdict::BlockedExecutablePayload {
            signature_name: "Windows PE Executable / DLL (MZ Header)".to_string(),
        });
    }
    if slice.starts_with(b"\x7FELF") {
        return Ok(MagicInspectionVerdict::BlockedExecutablePayload {
            signature_name: "ELF Executable Binary".to_string(),
        });
    }
    if slice.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return Ok(MagicInspectionVerdict::BlockedExecutablePayload {
            signature_name: "Windows MSI / OLE Compound Installer".to_string(),
        });
    }
    if slice.starts_with(&[0x4C, 0x00, 0x00, 0x00, 0x01, 0x14, 0x02, 0x00]) {
        return Ok(MagicInspectionVerdict::BlockedExecutablePayload {
            signature_name: "Windows Shell Shortcut (.LNK Exploit)".to_string(),
        });
    }
    if slice.starts_with(b"#!")
        || slice_starts_ascii_nocase(slice, b"@echo")
        || slice_starts_ascii_nocase(slice, b"powershell")
        || slice_starts_ascii_nocase(slice, b"regedit")
        || slice_starts_ascii_nocase(slice, b"<script")
        || slice_starts_ascii_nocase(slice, b"mshta")
    {
        return Ok(MagicInspectionVerdict::BlockedExecutablePayload {
            signature_name: "Executable Script Payload (Batch/PowerShell/HTA)".to_string(),
        });
    }

    // 2. Check supported compressed containers (which must also pass Archive Guard)
    if slice.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::ZipArchive,
        ));
    }
    if slice.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::SevenZipArchive,
        ));
    }

    // 3. Check authentic PlayStation game image & package headers
    // MAME Compressed Hunks of Data (CHD) used by DuckStation & PCSX2
    if slice.starts_with(b"MComprHD") {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::ChdDisc,
        ));
    }

    // PS3 PKG (\x7F P K G) and PS4 CNT PKG (\x7F C N T)
    if slice.starts_with(b"\x7FPKG") || slice.starts_with(b"\x7FCNT") {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::PlayStationPkg,
        ));
    }

    // PS1 EBOOT.PBP (\x00 P B P)
    if slice.starts_with(b"\x00PBP") {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::Ps1EbootPbp,
        ));
    }

    // ISO9660 primary volume descriptor ("CD001" at 0x8001 for 2048-byte sectors, or 0x9319 for 2352-byte raw PS1/PS2 .bin)
    if file_len > 0x8006 {
        let mut marker = [0u8; 5];
        file.seek(SeekFrom::Start(0x8001))?;
        if file.read_exact(&mut marker).is_ok() && &marker == b"CD001" {
            return Ok(MagicInspectionVerdict::SafeGameContainer(
                DetectedFormat::Iso9660Disc,
            ));
        }
    }
    if file_len > 0x931E {
        let mut marker = [0u8; 5];
        file.seek(SeekFrom::Start(0x9319))?;
        if file.read_exact(&mut marker).is_ok() && &marker == b"CD001" {
            return Ok(MagicInspectionVerdict::SafeGameContainer(
                DetectedFormat::Ps1RawBin,
            ));
        }
    }

    // Raw 12-byte CD-ROM sync pattern (00 FF FF FF FF FF FF FF FF FF FF 00) for PS1 raw tracks
    if bytes_read >= 12
        && slice[0] == 0x00
        && slice[1..11].iter().all(|&b| b == 0xFF)
        && slice[11] == 0x00
    {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::Ps1RawBin,
        ));
    }

    // Plain-text .cue sheet validation
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("cue"))
        .unwrap_or(false)
        && slice_starts_ascii_nocase(slice, b"FILE ")
    {
        return Ok(MagicInspectionVerdict::SafeGameContainer(
            DetectedFormat::CueSheet,
        ));
    }

    Ok(MagicInspectionVerdict::UnknownOrCorruptedHeader {
        hex_preview: hex::encode(&slice[..bytes_read.min(16)]),
    })
}

fn slice_starts_ascii_nocase(haystack: &[u8], needle: &[u8]) -> bool {
    let trimmed = haystack
        .iter()
        .skip_while(|&&b| b == b' ' || b == b'\t' || b == b'\r' || b == b'\n')
        .copied()
        .collect::<Vec<u8>>();
    trimmed.len() >= needle.len() && trimmed[..needle.len()].eq_ignore_ascii_case(needle)
}

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HashVerificationResult {
    pub computed_sha256: String,
    pub computed_sha1: String,
    pub expected_sha256: String,
    pub matches: bool,
}

/// Streams any file in 64 KiB chunks to compute BOTH SHA-256 and SHA-1 digests simultaneously
/// (allowing instant matching against both SHA-256 catalogs and Redump.org SHA-1 preservation databases).
pub fn compute_and_verify_sha256(
    path: &Path,
    expected_sha256_hex: &str,
) -> std::io::Result<HashVerificationResult> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher256 = Sha256::new();
    let mut hasher1 = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher256.update(&buffer[..count]);
        hasher1.update(&buffer[..count]);
    }

    let computed256 = hex::encode(hasher256.finalize());
    let computed1 = hex::encode(hasher1.finalize());
    let normalized_expected = expected_sha256_hex.trim().to_ascii_lowercase();
    let matches = !normalized_expected.is_empty()
        && (computed256 == normalized_expected || computed1 == normalized_expected);

    Ok(HashVerificationResult {
        computed_sha256: computed256,
        computed_sha1: computed1,
        expected_sha256: normalized_expected,
        matches,
    })
}

/// Verifies an Ed25519 cryptographic signature on a remote `catalog.json` payload.
pub fn verify_catalog_signature(
    payload_bytes: &[u8],
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<bool, String> {
    let pub_bytes: [u8; 32] = hex::decode(public_key_hex.trim())
        .map_err(|e| format!("Invalid public key hex: {e}"))?
        .try_into()
        .map_err(|_| "Ed25519 public key must be 32 bytes".to_string())?;

    let sig_bytes: [u8; 64] = hex::decode(signature_hex.trim())
        .map_err(|e| format!("Invalid signature hex: {e}"))?
        .try_into()
        .map_err(|_| "Ed25519 signature must be 64 bytes".to_string())?;

    let verifying_key =
        VerifyingKey::from_bytes(&pub_bytes).map_err(|e| format!("Invalid verifying key: {e}"))?;
    let signature = Signature::from_bytes(&sig_bytes);

    Ok(verifying_key.verify(payload_bytes, &signature).is_ok())
}

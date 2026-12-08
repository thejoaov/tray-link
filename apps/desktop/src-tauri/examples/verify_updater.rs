use std::{env, fs};

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use serde_json::Value;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let [manifest, archive, version]: [String; 3] = env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Usage: verify_updater MANIFEST ARCHIVE RELEASE_VERSION")?;
    let manifest: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    if manifest["version"].as_str() != Some(version.as_str()) {
        return Err("Updater manifest version does not match the release version".into());
    }
    let public_key = env::var("TAURI_UPDATER_PUBLIC_KEY")?;
    let public_key = PublicKey::decode(&String::from_utf8(STANDARD.decode(public_key.trim())?)?)?;
    let bytes = fs::read(archive)?;
    for target in ["darwin-aarch64", "darwin-x86_64"] {
        let encoded = manifest["platforms"][target]["signature"]
            .as_str()
            .ok_or("The updater manifest is missing a macOS signature")?;
        verify(&public_key, &bytes, encoded, &version)
            .map_err(|error| format!("Invalid updater signature for {target}: {error}"))?;
    }
    println!("Verified the macOS updater signature and signed version {version}");
    Ok(())
}

fn verify(
    public_key: &PublicKey,
    bytes: &[u8],
    encoded: &str,
    version: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let signature = Signature::decode(&String::from_utf8(STANDARD.decode(encoded.trim())?)?)?;
    public_key.verify(bytes, &signature, true)?;
    let signed_version = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    if signed_version != Some(version) {
        return Err(format!("the signed version does not match {version}").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_the_signed_bytes_and_release_version() {
        let key = include_str!("fixtures/updater.pub").trim();
        let key =
            PublicKey::decode(&String::from_utf8(STANDARD.decode(key).unwrap()).unwrap()).unwrap();
        let bytes = include_bytes!("fixtures/updater.txt");
        let signature = include_str!("fixtures/updater.txt.sig");
        assert!(verify(&key, bytes, signature, "2.4.0").is_ok());
        assert!(verify(&key, bytes, signature, "2.5.0").is_err());
        assert!(verify(&key, b"corrupted package", signature, "2.4.0").is_err());
    }
}

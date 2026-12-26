#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

struct Keys {
    public: String,
    pair: minisign::KeyPair,
}

fn keys() -> Keys {
    let pair =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let public = B64.encode(pair.pk.to_box().unwrap().into_string());
    Keys { public, pair }
}

fn sign(keys: &Keys, data: &[u8]) -> String {
    let sig = minisign::sign(Some(&keys.pair.pk), &keys.pair.sk, data, None, None).unwrap();
    B64.encode(sig.into_string())
}

fn manifest(version: &str) -> Manifest {
    parse_manifest(&format!(
        r#"{{"version":"{version}","notes":"Fixes","pub_date":"2027-01-01T00:00:00Z",
            "platforms":{{"windows-x86_64":{{"url":"https://example.org/a.exe","signature":"c2ln"}}}}}}"#
    ))
    .unwrap()
}

#[test]
fn the_built_in_public_key_is_valid() {
    let text = B64
        .decode(PUBLIC_KEY.trim())
        .expect("updater.pub is base64");
    minisign_verify::PublicKey::decode(&String::from_utf8(text).unwrap())
        .expect("updater.pub holds a minisign public key");
}

#[test]
fn a_good_signature_passes_and_a_bad_one_fails() {
    let k = keys();
    let data = b"installer bytes";
    let sig = sign(&k, data);
    assert!(verify(&k.public, data, &sig).is_ok());
    assert!(matches!(
        verify(&k.public, b"tampered bytes", &sig),
        Err(UpdateError::BadSignature)
    ));
    let other = keys();
    assert!(verify(&other.public, data, &sig).is_err());
    assert!(verify(&k.public, data, "not base64 !").is_err());
}

#[test]
fn offers_only_newer_unskipped_versions_for_this_platform() {
    let m = manifest("1.2.0");
    let o = offer(&m, "1.1.9", None, "windows-x86_64").unwrap().unwrap();
    assert_eq!(o.version, "1.2.0");
    assert_eq!(o.notes, "Fixes");
    assert_eq!(offer(&m, "1.2.0", None, "windows-x86_64").unwrap(), None);
    assert_eq!(offer(&m, "1.3.0", None, "windows-x86_64").unwrap(), None);
    assert_eq!(
        offer(&m, "1.1.0", Some("1.2.0"), "windows-x86_64").unwrap(),
        None
    );
    assert!(
        offer(&m, "1.1.0", Some("1.1.5"), "windows-x86_64")
            .unwrap()
            .is_some()
    );
    assert_eq!(offer(&m, "1.1.0", None, "darwin-aarch64").unwrap(), None);
    assert!(offer(&manifest("next"), "1.0.0", None, "windows-x86_64").is_err());
}

#[test]
fn checks_are_daily_and_can_be_turned_off() {
    let now = 1_800_000_000;
    assert!(check_due(true, None, now));
    assert!(!check_due(true, Some(now - 3600), now));
    assert!(check_due(true, Some(now - CHECK_INTERVAL_SECS), now));
    assert!(!check_due(false, None, now));
    // A clock moved back does not block checks forever.
    assert!(check_due(true, Some(now + 10_000), now));
}

struct FakeNet {
    manifest: String,
    file: Vec<u8>,
}

impl Fetch for FakeNet {
    fn fetch(&self, url: &str, _limit: u64) -> Result<Vec<u8>, UpdateError> {
        if url.ends_with("latest.json") {
            Ok(self.manifest.clone().into_bytes())
        } else {
            Ok(self.file.clone())
        }
    }
}

#[test]
fn check_then_download_verifies_the_file() {
    let k = keys();
    let file = b"new installer".to_vec();
    let net = FakeNet {
        manifest: format!(
            r#"{{"version":"9.0.0","platforms":{{"{}":{{"url":"https://example.org/setup","signature":"{}"}}}}}}"#,
            platform_id(),
            sign(&k, &file)
        ),
        file: file.clone(),
    };
    let offer = check(&net, "https://example.org/latest.json", "1.0.0", None)
        .unwrap()
        .unwrap();
    assert_eq!(download(&net, &offer, &k.public).unwrap(), file);

    let tampered = FakeNet {
        file: b"evil".to_vec(),
        ..net
    };
    assert!(matches!(
        download(&tampered, &offer, &k.public),
        Err(UpdateError::BadSignature)
    ));
}

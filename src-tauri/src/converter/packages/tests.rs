use super::*;
use amp_core::transcription::catalog::Catalog;
use ring::signature::{Ed25519KeyPair, KeyPair};

fn zip_image(name: &str, data: &[u8]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(io::Cursor::new(vec![]));
    writer
        .start_file(name, zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(data).unwrap();
    writer.finish().unwrap().into_inner()
}

fn fixture(archive: &[u8]) -> (Model, String) {
    let mut model = Catalog::parse(crate::converter::models::Official::Dettato.seed())
        .unwrap()
        .models
        .pop()
        .unwrap();
    let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let worker_sha256 = hex(&Sha256::digest(b"image"));
    let message = [
        "AMP-WORKER-1",
        TARGET,
        "dettato.cpp",
        "pcm-f32le-44100-mono",
        &worker_sha256,
    ]
    .join("\n");
    model.packages.insert(
        TARGET.into(),
        WorkerPackage {
            download_url: "https://github.com/example/worker.zip".into(),
            sha256: hex(&Sha256::digest(archive)),
            bytes: archive.len() as u64,
            worker_sha256,
            worker_bytes: 5,
            signature: STANDARD.encode(key.sign(message.as_bytes()).as_ref()),
        },
    );
    (model, STANDARD.encode(key.public_key().as_ref()))
}

#[test]
fn authentication_binds_engine_rate_and_binary() {
    let (mut model, key) = fixture(&zip_image(WORKER, b"image"));
    authorize(&model, &key).unwrap();
    assert!(authorize(&model, "").is_err());
    model.input = Some("pcm-f32le-48000-mono".into());
    assert!(authorize(&model, &key).is_err());
    model.input = Some("pcm-f32le-44100-mono".into());
    model.engine = "another.cpp".into();
    assert!(authorize(&model, &key).is_err());
    model.engine = "dettato.cpp".into();
    model.packages.get_mut(TARGET).unwrap().worker_sha256 = "0".repeat(64);
    assert!(authorize(&model, &key).is_err());
}

#[test]
fn installation_checks_the_archive_and_rechecks_the_installed_image() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let stop = AtomicBool::new(false);
    for (name, data) in [
        ("../worker", b"image"),
        ("other.exe", b"image"),
        (WORKER, b"wrong"),
    ] {
        let archive = zip_image(name, data);
        let (model, key) = fixture(&archive);
        let p = authorize(&model, &key).unwrap();
        assert!(extract(root, &archive, p, &stop).is_err());
        assert!(installed(root, p).unwrap().is_none());
    }
    let archive = zip_image(WORKER, b"image");
    let (model, key) = fixture(&archive);
    let p = authorize(&model, &key).unwrap();
    let repair = plan(root, Some(&model), &model);
    assert!(repair.update && repair.needs_worker);
    assert_eq!(repair.download_bytes, p.bytes);
    assert_eq!(
        plan(root, None, &model).download_bytes,
        model.bytes + p.bytes
    );
    assert!(extract(root, &archive[1..], p, &stop).is_err());
    assert!(extract(root, &archive, p, &AtomicBool::new(true)).is_err());
    extract(root, &archive, p, &stop).unwrap();
    let cached = plan(root, Some(&model), &model);
    assert!(!cached.update && !cached.needs_worker);
    assert_eq!(cached.download_bytes, 0);
    assert_eq!(plan(root, None, &model).download_bytes, model.bytes);
    let worker = installed(root, p).unwrap().unwrap();
    let path = worker.path.clone();
    drop(worker);
    fs::remove_file(&path).unwrap();
    assert!(installed(root, p).unwrap().is_none());
    extract(root, &archive, p, &stop).unwrap();
    assert!(installed(root, p).unwrap().is_some());
    fs::write(&path, b"wrong").unwrap();
    assert!(installed(root, p).is_err());
}

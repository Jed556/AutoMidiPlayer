//! A proof is local to this process and one exact model. File length and
//! last-write time alone cannot detect replacement or a restored timestamp.
use super::*;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStamp {
    size: u64,
    modified: SystemTime,
    volume: u64,
    id: u128,
    changed: i128,
}

impl FileStamp {
    pub fn read(path: &Path) -> Option<Self> {
        Self::of(&File::open(path).ok()?)
    }

    fn of(file: &File) -> Option<Self> {
        let meta = file.metadata().ok()?;
        let (volume, id, changed) = identity(file, &meta)?;
        Some(Self {
            size: meta.len(),
            modified: meta.modified().ok()?,
            volume,
            id,
            changed,
        })
    }
}

#[cfg(unix)]
fn identity(_: &File, meta: &std::fs::Metadata) -> Option<(u64, u128, i128)> {
    use std::os::unix::fs::MetadataExt;
    Some((
        meta.dev(),
        meta.ino().into(),
        i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec()),
    ))
}

#[cfg(windows)]
fn identity(file: &File, _: &std::fs::Metadata) -> Option<(u64, u128, i128)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO, FILE_ID_INFO,
    };
    let mut basic = FILE_BASIC_INFO::default();
    let mut id = FILE_ID_INFO::default();
    // SAFETY: both information classes match the supplied buffers. The file
    // owns the handle and the buffers live for the synchronous calls.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut basic).cast(),
            std::mem::size_of_val(&basic) as u32,
        ) != 0
            && GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&raw mut id).cast(),
                std::mem::size_of_val(&id) as u32,
            ) != 0
    };
    let index = u128::from_le_bytes(id.FileId.Identifier);
    (ok && basic.ChangeTime != 0 && index != 0).then_some((
        id.VolumeSerialNumber,
        index,
        basic.ChangeTime.into(),
    ))
}

#[cfg(not(any(unix, windows)))]
fn identity(_: &File, _: &std::fs::Metadata) -> Option<(u64, u128, i128)> {
    None
}

/// Share a successful background hash with the converter. A conversion
/// joining an in-flight check waits for that check instead of doing it twice.
#[derive(Default)]
pub struct ModelVerifier(Mutex<Option<(ModelFile, FileStamp)>>);

impl ModelVerifier {
    pub fn verify(&self, model: &ModelFile, cancel: &AtomicBool) -> Result<()> {
        let mut cached = loop {
            if cancel.load(Ordering::Acquire) {
                return Err(TranscriptionError::Cancelled);
            }
            match self.0.try_lock() {
                Ok(cache) => break cache,
                Err(TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(10)),
            }
        };
        let mut file = model.open()?;
        let before = FileStamp::of(&file);
        if cached
            .as_ref()
            .is_some_and(|(key, stamp)| key == model && Some(stamp) == before.as_ref())
        {
            return Ok(());
        }
        *cached = None;
        model.verify_file(&mut file, cancel)?;
        if let Some(stamp) = before {
            // A rename can change the path without changing the open handle.
            if FileStamp::of(&file).as_ref() != Some(&stamp)
                || FileStamp::read(model.path()).as_ref() != Some(&stamp)
            {
                return Err(TranscriptionError::Integrity(model.path.clone()));
            }
            *cached = Some((model.clone(), stamp));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_length_rewrite_replacement_and_catalog_changes_invalidate_verification() {
        let path = std::env::temp_dir().join(format!("amp-model-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"right").unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let model = ModelFile::linked(
            path.clone(),
            "id".into(),
            "rev".into(),
            5,
            Sha256::digest(b"right")
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect(),
        );
        let cache = ModelVerifier::default();
        let cancel = AtomicBool::new(false);
        cache.verify(&model, &cancel).unwrap();
        assert!(cache.0.lock().unwrap().is_some());
        cache.verify(&model, &cancel).unwrap();
        let mut wrong = model.clone();
        wrong.sha256 = "0".repeat(64);
        assert!(matches!(
            cache.verify(&wrong, &cancel),
            Err(TranscriptionError::Integrity(_))
        ));
        cache.verify(&model, &cancel).unwrap();
        for replace in [false, true] {
            thread::sleep(Duration::from_millis(20));
            if replace {
                std::fs::remove_file(&path).unwrap();
            }
            std::fs::write(&path, b"wrong").unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(modified)
                .unwrap();
            assert!(matches!(
                cache.verify(&model, &cancel),
                Err(TranscriptionError::Integrity(_))
            ));
            std::fs::write(&path, b"right").unwrap();
            cache.verify(&model, &cancel).unwrap();
        }
        assert!(matches!(
            cache.verify(&model, &AtomicBool::new(true)),
            Err(TranscriptionError::Cancelled)
        ));
        std::fs::remove_file(path).unwrap();
        assert!(matches!(
            cache.verify(&model, &cancel),
            Err(TranscriptionError::MissingWeights(_))
        ));
    }
}

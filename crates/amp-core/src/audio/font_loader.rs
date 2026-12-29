use super::{font_stack::FontStack, synth::AudioCommand};
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use rustysynth::{SoundFont, SynthesizerSettings};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Weak,
    },
    time::SystemTime,
};

fn read_font(path: &Path) -> Result<Arc<SoundFont>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // SF2 tables contain many small fields. Read them in blocks off the audio thread.
    SoundFont::new(&mut BufReader::new(file))
        .map(Arc::new)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The device owns the initial bank. Only the first stack restore may reuse it.
pub(super) struct StartupFont {
    path: PathBuf,
    stamp: Option<(u64, SystemTime)>,
    font: Weak<SoundFont>,
}

impl StartupFont {
    fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
        let metadata = path.metadata().ok()?;
        Some((metadata.len(), metadata.modified().ok()?))
    }

    pub fn open(path: PathBuf) -> Result<(Arc<SoundFont>, Self), String> {
        let stamp = Self::stamp(&path);
        let font = read_font(&path)?;
        let initial = Self {
            path,
            stamp,
            font: Arc::downgrade(&font),
        };
        Ok((font, initial))
    }

    fn reuse(&self, path: &Path) -> Option<Arc<SoundFont>> {
        if self.path != path || self.stamp? != Self::stamp(path)? {
            return None;
        }
        self.font.upgrade()
    }
}

pub(super) enum FontInput {
    Paths(Vec<PathBuf>),
    Fonts(Vec<Arc<SoundFont>>),
}
struct Request {
    id: u64,
    input: FontInput,
    reply: Sender<Result<(), String>>,
}

/// Constructed only by the preparation worker, consumed at an audio block boundary.
pub struct PreparedSoundFont {
    pub(super) stack: Box<FontStack>,
    pub(super) id: u64,
    pub(super) latest: Arc<AtomicU64>,
    pub(super) reply: Sender<Result<(), String>>,
}

impl PreparedSoundFont {
    pub(super) fn is_current(&self) -> bool {
        self.latest.load(Ordering::Acquire) == self.id
    }
}

pub(super) struct FontLoader {
    tx: Sender<Request>,
    latest: Arc<AtomicU64>,
}
impl FontLoader {
    pub fn new(
        commands: Sender<AudioCommand>,
        sample_rate: u32,
        mut startup: Option<StartupFont>,
    ) -> Self {
        let (tx, rx) = unbounded::<Request>();
        let latest = Arc::new(AtomicU64::new(0));
        let revision = latest.clone();
        std::thread::Builder::new()
            .name("soundfont-loader".into())
            .spawn(move || {
                while let Ok(mut request) = rx.recv() {
                    // Pending selections do not each need a disk read or a new synth.
                    while let Ok(next) = rx.try_recv() {
                        if next.id > request.id {
                            let _ = request
                                .reply
                                .send(Err("SoundFont change superseded".into()));
                            request = next;
                        } else {
                            let _ = next.reply.send(Err("SoundFont change superseded".into()));
                        }
                    }
                    if revision.load(Ordering::Acquire) != request.id {
                        let _ = request
                            .reply
                            .send(Err("SoundFont change superseded".into()));
                        continue;
                    }
                    // A clear, cancellation or superseding request also invalidates reuse.
                    let initial = startup.take().filter(|_| request.id == 1);
                    let result = prepare(request.input, sample_rate, initial);
                    if revision.load(Ordering::Acquire) != request.id {
                        let _ = request
                            .reply
                            .send(Err("SoundFont change superseded".into()));
                        continue;
                    }
                    match result {
                        Ok(stack) => {
                            let prepared = PreparedSoundFont {
                                stack: Box::new(stack),
                                id: request.id,
                                latest: revision.clone(),
                                reply: request.reply,
                            };
                            if commands
                                .send(AudioCommand::InstallSoundFont(Box::new(prepared)))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(error) => {
                            let _ = request.reply.send(Err(error));
                        }
                    }
                }
            })
            .expect("start SoundFont loader");
        Self { tx, latest }
    }

    pub fn submit(&self, input: FontInput) -> Result<Receiver<Result<(), String>>, String> {
        let id = self.latest.fetch_add(1, Ordering::AcqRel) + 1;
        let (reply, rx) = bounded(1);
        self.tx
            .send(Request { id, input, reply })
            .map_err(|_| "SoundFont loader stopped")?;
        Ok(rx)
    }

    pub fn load(&self, input: FontInput) -> Result<(), String> {
        self.submit(input)?
            .recv()
            .map_err(|_| "Audio output stopped before SoundFont handoff")?
    }

    pub fn cancel_pending(&self) {
        self.latest.fetch_add(1, Ordering::AcqRel);
    }
}

fn prepare(
    input: FontInput,
    sample_rate: u32,
    initial: Option<StartupFont>,
) -> Result<FontStack, String> {
    let fonts = match input {
        FontInput::Fonts(fonts) => fonts,
        FontInput::Paths(paths) => paths
            .into_iter()
            .map(|path| match initial.as_ref().and_then(|font| font.reuse(&path)) {
                Some(font) => Ok(font),
                None => read_font(&path),
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    FontStack::new(fonts, &SynthesizerSettings::new(sample_rate as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_reuse_requires_a_live_bank_at_the_same_path_size_and_time() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/resources/soundfonts/Roland GM.sf2");
        let (font, mut startup) = StartupFont::open(path.clone()).unwrap();
        let (size, time) = startup.stamp.unwrap();
        assert!(Arc::ptr_eq(&startup.reuse(&path).unwrap(), &font));
        assert!(startup.reuse(&path.with_file_name("missing.sf2")).is_none());
        startup.stamp = Some((size + 1, time));
        assert!(startup.reuse(&path).is_none());
        startup.stamp = Some((size, SystemTime::UNIX_EPOCH));
        assert!(startup.reuse(&path).is_none());
        startup.stamp = None;
        assert!(startup.reuse(&path).is_none());
        startup.stamp = Some((size, time));
        drop(font);
        assert!(startup.reuse(&path).is_none());
    }
}

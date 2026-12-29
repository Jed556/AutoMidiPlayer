use super::Track;
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use thiserror::Error;

// 120 BPM is a time base, not an estimate of the performance's tempo.
const QUARTER_US: u32 = 500_000;
const PPQN: u16 = 1000;
pub const TICK_US: u64 = QUARTER_US as u64 / PPQN as u64;
const PERCUSSION: u8 = 9;
const DEFAULT_VELOCITY: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelPolicy {
    RequireDistinct,
    /// Use only after the user accepts that simultaneous tracks may share a sound.
    AllowSharing,
}

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("no selected tracks with notes")]
    Empty,
    #[error("too many tracks for a Standard MIDI File")]
    TooManyTracks,
    #[error("invalid track or note in track {0}")]
    InvalidTrack(usize),
    #[error("more than 15 simultaneous melodic instruments need MIDI channels. Confirm channel sharing or deselect tracks")]
    ChannelSharingRequired,
    #[error("MIDI event gap exceeds the Standard MIDI File limit")]
    GapTooLong,
    #[error("writing MIDI failed: {0}")]
    Write(#[from] std::io::Error),
}

#[derive(Default, Copy, Clone)]
struct Channel {
    program: Option<u8>,
    free_at: u64,
}

// A program can reclaim a channel after a rest. Prefer keeping the same
// program loaded, then a never-used channel, then the longest idle one.
fn assign(
    channels: &mut [Channel; 16],
    program: u8,
    start: u64,
    end: u64,
    policy: ChannelPolicy,
) -> Result<(u8, bool), ExportError> {
    let melodic = (0..16).filter(|&i| i != PERCUSSION as usize);
    let idle = melodic.clone().filter(|&i| channels[i].free_at <= start);
    let index = melodic
        .clone()
        .find(|&i| channels[i].program == Some(program))
        .or_else(|| idle.min_by_key(|&i| channels[i].free_at))
        .or_else(|| {
            (policy == ChannelPolicy::AllowSharing).then(|| {
                // Keep the existing program until all its voices have ended.
                melodic
                    .min_by_key(|&i| channels[i].program.unwrap_or(0).abs_diff(program))
                    .unwrap()
            })
        })
        .ok_or(ExportError::ChannelSharingRequired)?;
    let slot = &mut channels[index];
    let available = slot.free_at <= start;
    if available {
        slot.program = Some(program);
    }
    slot.free_at = slot.free_at.max(end);
    Ok((index as u8, slot.program == Some(program)))
}

fn meta(message: MetaMessage<'_>) -> TrackEvent<'_> {
    TrackEvent {
        delta: 0.into(),
        kind: TrackEventKind::Meta(message),
    }
}

fn tick(us: u64) -> u64 {
    us / TICK_US + u64::from(us % TICK_US >= TICK_US / 2)
}

/// Encode only the supplied tracks. Track zero holds the tempo and song name.
/// The shared export path deliberately has no reference to a preview mixer.
pub fn export_midi(
    title: &str,
    selected: &[&Track],
    policy: ChannelPolicy,
) -> Result<Vec<u8>, ExportError> {
    if selected.len() >= u16::MAX as usize {
        return Err(ExportError::TooManyTracks);
    }
    if selected.is_empty() || selected.iter().all(|t| t.notes.is_empty()) {
        return Err(ExportError::Empty);
    }
    let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical(PPQN.into())));
    smf.tracks.push(vec![
        meta(MetaMessage::TrackName(title.as_bytes())),
        meta(MetaMessage::Tempo(QUARTER_US.into())),
        meta(MetaMessage::EndOfTrack),
    ]);

    let mut notes = Vec::new();
    for (index, track) in selected.iter().enumerate() {
        if track.name.trim().is_empty() || track.program.is_some_and(|p| p > 127) {
            return Err(ExportError::InvalidTrack(index));
        }
        for note in &track.notes {
            if note.pitch > 127
                || note.velocity.is_some_and(|v| !(1..=127).contains(&v))
                || note.end_us <= note.start_us
            {
                return Err(ExportError::InvalidTrack(index));
            }
            let start = tick(note.start_us);
            let end = tick(note.end_us).max(start + 1);
            notes.push((
                start,
                index,
                note.pitch,
                end,
                note.velocity.unwrap_or(DEFAULT_VELOCITY),
            ));
        }
    }
    notes.sort_unstable();
    let mut channels = [Channel::default(); 16];
    let mut events = vec![Vec::new(); selected.len()];
    let mut previous = vec![None; selected.len()];
    for (start, index, pitch, end, velocity) in notes {
        let row = &mut events[index];
        let channel = if let Some(program) = selected[index].program {
            let (channel, assigned) = assign(&mut channels, program, start, end, policy)?;
            // Emit the instrument on this named track, even when another track
            // already selected the same sound. Reassert after a rest if needed.
            if assigned && previous[index].is_none_or(|(ch, until)| ch != channel || until <= start)
            {
                row.push((
                    start,
                    1u8,
                    channel,
                    MidiMessage::ProgramChange {
                        program: program.into(),
                    },
                ));
            }
            let until = previous[index].map_or(end, |(_, until): (u8, u64)| end.max(until));
            previous[index] = Some((channel, until));
            channel
        } else {
            PERCUSSION
        };
        let key = pitch.into();
        row.push((
            start,
            2,
            channel,
            MidiMessage::NoteOn {
                key,
                vel: velocity.into(),
            },
        ));
        row.push((end, 0, channel, MidiMessage::NoteOff { key, vel: 0.into() }));
    }

    for (mut row, track) in events.into_iter().zip(selected) {
        // A repeat releases its previous voice before the same-tick onset.
        row.sort_by_key(|&(tick, order, ..)| (tick, order));
        let mut midi = vec![meta(MetaMessage::TrackName(track.name.as_bytes()))];
        let mut last = 0;
        for (at, _, channel, message) in row {
            let delta = at - last;
            if delta > 0x0fff_ffff {
                return Err(ExportError::GapTooLong);
            }
            midi.push(TrackEvent {
                delta: (delta as u32).into(),
                kind: TrackEventKind::Midi {
                    channel: channel.into(),
                    message,
                },
            });
            last = at;
        }
        midi.push(meta(MetaMessage::EndOfTrack));
        smf.tracks.push(midi);
    }
    let mut out = Vec::new();
    smf.write_std(&mut out)?;
    Ok(out)
}

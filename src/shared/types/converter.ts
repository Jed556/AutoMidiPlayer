export interface ProcessingSettings {
  processingDevice: string;
  /** null uses half of this machine's available threads. */
  cpuThreads: number | null;
}

export type NonPausingChoice = 'alwaysAsk' | 'keepConverting' | 'stopConversion';
export type ConversionChoice = NonPausingChoice | 'pauseConversion';
export interface TranscriptionSettings extends ProcessingSettings {
  playbackProtection: boolean;
  resumeDelaySeconds: number;
  whenModelCanPause: ConversionChoice;
  whenModelCannotPause: NonPausingChoice;
  gameFocus: 'throttle' | 'pauseAndUnload';
  backgroundSpeed: number | null;
  catalogRefreshInterval: 'everyOpen' | '10min' | 'hourly' | 'daily' | 'weekly' | 'manual';
  modelOrder: string[];
  hiddenModels: string[];
  preloadModels: boolean;
  modelRetention: 'adaptive' | 'immediate' | 'custom';
  modelRetentionSeconds: number;
  paceWhenBackgrounded: boolean;
}

export interface ProtectedRoutes {
  song: boolean;
  live: boolean;
}

export type ConversionControl =
  | { kind: 'pause' | 'continue' | 'park' | 'stop' }
  | { kind: 'protect'; routes: ProtectedRoutes; pause: boolean };

export interface Hardware {
  devices: { id: string; name: string; backend: string }[];
  availableThreads: number;
  autoThreads: number;
  instruments: string[];
  warning: string | null;
}

export interface Model {
  id: string;
  name: string;
  engine?: string;
  instruments?: 'all' | string[];
  revision: string;
  bytes: number;
  sha256: string;
  license: { id: string; attribution: string; url: string; noticeUrl: string } | null;
  capabilities: { instrumentTargeting: boolean; pause: boolean; resume: boolean; progressive: boolean; cancel: boolean };
}

export type AddonAction =
  | { kind: 'scan' }
  | { kind: 'subscribe'; address: string; model?: string }
  | { kind: 'refreshPublished'; manual: boolean; source?: string }
  | { kind: 'add'; path: string }
  | { kind: 'connect'; address: string }
  | { kind: 'approve'; source: string; endpoint: string }
  | { kind: 'remove'; source: string };

export interface LocalAddon {
  source: string;
  name: string;
  version: string;
  endpoint: string | null;
  instruments: string[];
  requiresApproval: boolean;
  available: boolean;
  error: string | null;
  count: number;
}

export interface PublishedSource {
  source: string;
  url: string;
  defaultModel: string | null;
  name: string;
  count: number;
  error: string | null;
  inUse: boolean;
}

export interface PublishedModel {
  source: string;
  name: string;
  version: string;
  endpoint: string | null;
  instruments: string[];
  privacy: string | null;
  retention: string | null;
  error: string | null;
}

export interface UploadOffer {
  token: string;
  draftId: string;
  recording: string;
  model: string;
  provider: string;
  endpoint: string;
  privacy: string | null;
  retention: string | null;
}

export type RemoteAction =
  | { kind: 'sync' }
  | { kind: 'check' | 'stop'; draftId: string; versionId: string }
  | { kind: 'revoke'; token: string };

export interface ModelChoice {
  entry: Model;
  /** Set only on entries from an AMP-supplied catalog. */
  official?: { url: string; error: string | null };
  local?: LocalAddon;
  published?: PublishedModel;
  installed?: { model: Model; managed: boolean } | null;
  update?: boolean;
  downloadBytes?: number;
  needsWorker?: boolean;
  inUse: boolean;
  localCandidate?: boolean;
}

export interface Catalog {
  version: string;
  defaultModel: string;
  choices: ModelChoice[];
  /** One inline raster image per official URL or custom source key. */
  icons?: Record<string, string>;
  sources?: PublishedSource[];
  check: { lastAttempt: number | null; lastSuccess: number | null; error: string | null };
}

export interface TrackControls {
  save: boolean;
  volume: number;
  muted: boolean;
  solo: boolean;
}

export interface ConversionPart {
  id: string;
  name: string;
  notes: number;
  source: number | null;
  controls: TrackControls;
}

export interface ConversionVersion {
  id: string;
  number: number;
  /** Optional user label. The model name stays separate for display and recovery. */
  customName?: string;
  model: { source: string; model: string; revision: string; sha256: string } | null;
  name: string;
  instruments: string[];
  processing: ProcessingSettings;
  device: string;
  threads: number;
  /** Active transcription time across attempts. Older and combined versions have no timer. */
  elapsedMs?: number;
  status: 'pending' | 'complete' | 'paused' | 'interrupted' | 'stopped' | 'failed' | 'cancelled' | 'unknown' | 'incomplete' | 'expired';
  remote?: {
    attempt: string;
    jobId: string | null;
    endpoint: string;
    provider: string;
    capabilities: Model['capabilities'];
    sequence: number;
    uploaded: boolean;
    stop: 'pending' | 'rejected' | null;
  };
  checkpoint?: {
    canPause: boolean;
    canResume: boolean;
    progressive: boolean;
    fraction: number;
    throughUs: number;
    sequence: number;
  } | null;
  error: string | null;
  tracks: number;
  notes: number;
  parts: ConversionPart[];
}

export interface Draft {
  id: string;
  name: string;
  path: string;
  durationUs: number;
  rate: number;
  channels: number;
  versions: ConversionVersion[];
}

export interface Waveform {
  peakBinUs: number;
  peaks: [number, number][];
  linkError: string | null;
}

export interface Transcription {
  durationUs: number;
  tracks: {
    name: string;
    program: number | null;
    notes: { startUs: number; endUs: number; pitch: number; velocity: number | null }[];
  }[];
}

export interface LiveProgress {
  revision: number;
  throughUs: number;
  notes: number;
}

export interface NoteUpdates extends LiveProgress {
  draftId: string;
  versionId: string;
  after: number;
  tracks: (Transcription['tracks'][number] & { index: number })[];
}

export interface ConverterProgress {
  draftId: string | null;
  versionId?: string | null;
  elapsedMs?: number;
  live?: LiveProgress | null;
  modelId: string;
  attempt?: string;
  canPause?: boolean;
  canResume?: boolean;
  canCancel?: boolean;
  reason?: 'manual' | 'playback' | 'idle' | 'focus' | null;
  remainingSeconds?: number | null;
  duty?: number;
  unloaded?: boolean;
  stage: 'checking' | 'uploading' | 'pausing' | 'paused' | 'starting' | 'verifying' | 'loading' | 'running' | 'downloading' | 'deleting' | 'cancelling';
  fraction: number;
  device: string | null;
}

export interface ModelRequest {
  action: 'download' | 'delete' | 'convert' | 'downloadAndConvert';
  modelId: string;
  sha256: string;
  draftId?: string;
  versionId?: string;
  instruments?: string[];
  canPause?: boolean;
  protect?: ProtectedRoutes;
  upload?: string;
}

export interface PreviewMix {
  /** Whole MIDI percentage, from 0 (original only) to 100 (MIDI only). */
  midiPercent: number;
  levels: number[];
  unseenGain?: number;
}

export type SaveDestination = 'songs' | 'export';
export type SaveRequest =
  | { action: 'save'; draftId: string; versionId: string; destination: SaveDestination;
      partIds: string[]; allowSharing: boolean; title: string }
  | { action: 'resolve'; token: string; keepBoth: boolean };

export type SaveOutcome =
  | { kind: 'cancelled' | 'channelWarning' }
  | { kind: 'conflict'; path: string; token: string }
  | { kind: 'duplicate'; path: string; songId: string; title: string }
  | { kind: 'saved'; path: string; songId: string | null };

export type PreviewRequest =
  | { action: 'play'; startUs: number; volume: number; speed: number; versionId?: string; extraVersionIds?: string[];
      mix?: PreviewMix; midiOnly?: boolean }
  | { action: 'speed'; speed: number }
  | { action: 'mix'; mix: PreviewMix }
  | { action: 'volume'; volume: number }
  | { action: 'position' | 'stop' };

export interface ConverterApi {
  openAudio: (title: string, extensions: readonly string[], multiple?: boolean) => Promise<string[]>;
  openModelsFolder: () => Promise<void>;
  pickModel: (title: string, folder: boolean) => Promise<string | null>;
  addon: (action: AddonAction) => Promise<{ selected: string | null; warnings: string[] }>;
  localModels: () => Promise<ModelChoice[]>;
  snapshot: () => Promise<{ warning?: string | null; drafts: Draft[]; models: Catalog; operation: ConverterProgress | null }>;
  verifyLocal: () => Promise<boolean>;
  refresh: (manual: boolean) => Promise<boolean>;
  importAudio: (paths: string[]) => Promise<{ ids: string[]; errors: string[]; waveform?: Waveform }>;
  waveform: (draftId: string) => Promise<Waveform>;
  midiPeaks: (draftId: string, versionId: string, tile: number, levels: number[], unseenGain?: number,
    extraVersionIds?: string[]) => Promise<[number, number][]>;
  releaseScore: (versionId: string) => Promise<void>;
  result: (draftId: string, versionId: string) => Promise<Transcription>;
  notes: (draftId: string, versionId: string, after: number) => Promise<NoteUpdates | null>;
  review: (draftId: string, versionId: string, controls: TrackControls[]) => Promise<void>;
  combine: (draftId: string, partIds: string[]) => Promise<string>;
  renameVersion: (draftId: string, versionId: string, name: string) => Promise<void>;
  removeVersion: (draftId: string, versionId: string) => Promise<void>;
  save: (request: SaveRequest) => Promise<SaveOutcome>;
  discard: (draftId: string) => Promise<void>;
  hardware: (modelId?: string, sha256?: string) => Promise<Hardware>;
  visibility: (visible: boolean) => Promise<void>;
  prepare: (selection: Pick<ModelRequest, 'modelId' | 'sha256'> | null,
    opening?: { draftId?: string; versionId?: string } | null) => Promise<void>;
  uploadOffer: (request: ModelRequest) => Promise<UploadOffer>;
  remote: (action: RemoteAction) => Promise<void>;
  execute: (request: ModelRequest) => Promise<void>;
  progress: () => Promise<ConverterProgress | null>;
  control: (attempt: string, action: ConversionControl) => Promise<void>;
  hold: (held: boolean, present: boolean) => Promise<void>;
  locate: (draftId: string, path: string) => Promise<boolean>;
  cancel: (attempt: string) => Promise<void>;
  preview: (draftId: string, request: PreviewRequest) => Promise<{ playing: boolean; positionUs: number }>;
}

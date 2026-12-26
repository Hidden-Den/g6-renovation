export type OutputTarget = "headphones" | "speakers";

export type DacFilter =
  | "fast_min"
  | "slow_min"
  | "nos"
  | "fast_linear"
  | "slow_linear";

export type SpdifOutMode = "off" | "direct" | "stereo_mix";

export type HidConnectionState = "connected" | "reconnecting" | "disconnected";

export type AudioFormatPreset = "pcm32_384" | "pcm24_96" | "pcm24_48";

export type ChannelLayout = "stereo" | "surround51" | "surround71";

export type SbxEffect =
  | "surround"
  | "dialog_plus"
  | "smart_volume"
  | "crystalizer"
  | "bass";

export type SmartVolumeMode = "normal" | "loud" | "night";

export interface SbxState {
  surroundEnabled: boolean;
  surroundLevel: number;
  crystalizerEnabled: boolean;
  crystalizerLevel: number;
  bassEnabled: boolean;
  bassLevel: number;
  bassXover: number;
  smartVolumeEnabled: boolean;
  smartVolumeLevel: number;
  smartVolumeMode: SmartVolumeMode;
  dialogPlusEnabled: boolean;
  dialogPlusLevel: number;
}

export interface EqState {
  enabled: boolean;
  preamp: number;
  bands: number[];
}

export interface DspSnapshot {
  sbx: SbxState;
  eq: EqState;
}

export interface SoundProfile {
  id: string;
  name: string;
  builtin: boolean;
  sbxMaster: boolean;
  scoutMode: boolean;
  sbx: SbxState;
  eq: EqState;
}

export type SbImportKind = "sbx_profile" | "eq_preset";

export interface SbImportCandidate {
  id: string;
  kind: SbImportKind;
  name: string;
  isCustom: boolean;
  sourcePath: string;
  sbxMaster: boolean | null;
  scoutMode: boolean | null;
  sbx: SbxState | null;
  eq: EqState | null;
}

export interface SbImportScanResult {
  sourceDir: string | null;
  items: SbImportCandidate[];
  skippedFiles: number;
}

export interface HidSnapshot {
  connection: HidConnectionState;
  firmware: string | null;
  serial: string | null;
  output: OutputTarget;
  directMode: boolean;
  spdifMode: SpdifOutMode;
  dacFilter: DacFilter;
  sbxActive: boolean;
  scoutActive: boolean;
  dsp: DspSnapshot;
}

export interface AudioSnapshot {
  endpointFound: boolean;
  endpointName: string | null;
  volume: number;
  muted: boolean;
  format: AudioFormatPreset;
  channelLayout: ChannelLayout;
  sampleRate: number;
  bitsPerSample: number;
  channels: number;
}

export interface OutputVolumeMemory {
  volume: number;
  muted: boolean;
}

export interface PersistedState {
  headphones: OutputVolumeMemory;
  speakers: OutputVolumeMemory;
  destroyOnClose: boolean;
}

export interface AppStateSnapshot {
  hid: HidSnapshot;
  audio: AudioSnapshot;
  outputMemory: PersistedState;
  sbCommandRunning: boolean;
  profiles: SoundProfile[];
  activeProfileId: string | null;
}

export interface CommandError {
  code: string;
  message: string;
}

export type NavTab = "output" | "sound" | "mixer" | "device" | "auto" | "settings";

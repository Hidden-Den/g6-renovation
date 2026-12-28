export type OutputTarget = "headphones" | "speakers";

export type DacFilter =
  | "fast_min"
  | "slow_min"
  | "nos"
  | "fast_linear"
  | "slow_linear";

export type SpdifOutMode = "off" | "direct" | "stereo_mix";

export type SpeakerConnection = "line_out" | "optical";

export type DecoderMode = "full" | "normal" | "night";

export type LightingMode = "off" | "static" | "pulsate" | "cycle";

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface LightingState {
  enabled: boolean;
  mode: LightingMode;
  color: RgbColor;
}

export type MicSwitch = "echo_cancellation" | "noise_reduction" | "smart_volume";

export interface VoiceState {
  noiseReductionEnabled: boolean;
  noiseReductionLevel: number;
  smartVolumeEnabled: boolean;
  aecEnabled: boolean;
  micBoostDb: number;
  voiceClarityActive: boolean;
}

export type InputKind = "external_mic" | "line_in" | "spdif_in" | "mic_monitoring";

export type EndpointStatus = "active" | "disabled" | "unplugged" | "unavailable";

export interface InputEndpointSnapshot {
  kind: InputKind;
  status: EndpointStatus;
  endpointName: string | null;
  volume: number;
  muted: boolean;
}

export type AutoMatchMode = "foreground_window" | "running_process";

export interface AutoProfileRule {
  id: string;
  name: string;
  exeName: string;
  enabled: boolean;
  matchMode: AutoMatchMode;
  profileId: string | null;
  output: OutputTarget | null;
  directMode: boolean | null;
}

export interface HotkeyBindings {
  toggleOutput: string;
  toggleDirect: string;
  toggleMicMute: string;
}

export interface AutoProfilesConfig {
  enabled: boolean;
  rules: AutoProfileRule[];
  hotkeys: HotkeyBindings;
}

export type HidConnectionState = "connected" | "reconnecting" | "disconnected";

export type AudioFormatPreset = "pcm32_384" | "pcm24_96" | "pcm24_48";

export interface AudioFormatOption {
  sampleRate: number;
  bitsPerSample: number;
}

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

export type ProfileCategory = "gear" | "genres" | "gaming_cinema" | "custom";

export type PeqFilterType = "PK" | "LSC" | "HSC";

export interface PeqBand {
  filterType: PeqFilterType;
  freqHz: number;
  gainDb: number;
  q: number;
}

export interface ParametricEqPreset {
  preamp: number;
  bands: PeqBand[];
}

export type AutoEqFormFactor = "open_back" | "closed_back" | "iem" | "wireless";

export interface AutoEqEntry {
  id: string;
  brand: string;
  model: string;
  name: string;
  formFactor: AutoEqFormFactor;
  source: string;
  parametricEq: ParametricEqPreset;
  eq: EqState;
}

export type TxtEqFormat = "peq" | "graphic_eq";

export interface TxtEqImportPreview {
  name: string;
  format: TxtEqFormat;
  filterCount: number;
  parametricEq: ParametricEqPreset | null;
  eq: EqState;
}

export interface DspAbSlot {
  sbxMaster: boolean;
  scoutMode: boolean;
  sbx: SbxState;
  eq: EqState;
  profileId: string | null;
  peqEnabled?: boolean;
  peq?: ParametricEqPreset;
}

export interface SoundProfile {
  id: string;
  name: string;
  customName?: boolean;
  builtin: boolean;
  category: ProfileCategory;
  sbxMaster: boolean;
  scoutMode: boolean;
  sbx: SbxState;
  eq: EqState;
  parametricEq?: ParametricEqPreset | null;
  recommendedOutput?: OutputTarget | null;
  source?: string | null;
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
  decoderMode: DecoderMode;
  lighting: LightingState;
  voice: VoiceState;
}

export interface AudioSnapshot {
  endpointFound: boolean;
  endpointName: string | null;
  volume: number;
  muted: boolean;
  balance: number;
  format: AudioFormatPreset;
  channelLayout: ChannelLayout;
  sampleRate: number;
  bitsPerSample: number;
  channels: number;
  isDefaultPlayback?: boolean;
  lastFormatError?: string | null;
  supportedFormats: AudioFormatOption[];
  supportedChannelLayouts: ChannelLayout[];
  inputs: InputEndpointSnapshot[];
  micMuted: boolean;
  micControlAvailable: boolean;
}

export interface OutputVolumeMemory {
  volume: number;
  muted: boolean;
}

export type CrossfeedMode = "off" | "light" | "studio" | "warm";

export interface OutputPeqState {
  enabled: boolean;
  peq: ParametricEqPreset;
}

export interface SoftwareDspSettings {
  enabled: boolean;
  peqEnabled: boolean;
  peq: ParametricEqPreset;
  headphonesPeq?: OutputPeqState;
  speakersPeq?: OutputPeqState;
  crossfeed: CrossfeedMode;
  opticalVolumeEnabled: boolean;
  opticalVolumeDb: number;
  opticalVolumeMuted: boolean;
}

export interface SoftwareDspStatus {
  apoInstalled: boolean;
  apoConnected: boolean;
  configPath: string;
  activeDspPath: string;
  backupExists: boolean;
  opticalVolumeActive: boolean;
  lastWriteError?: string | null;
  crossfeedBypassReason?: string | null;
}

export type CloseBehavior = "hide_to_tray" | "unload_ui" | "quit";

export interface PersistedState {
  headphones: OutputVolumeMemory;
  speakers: OutputVolumeMemory;
  closeBehavior: CloseBehavior;
  destroyOnClose: boolean;
  balance: number;
  notificationsEnabled: boolean;
  speakerConnection: SpeakerConnection;
  restoreDirectOnHeadphones?: boolean;
  softwareDsp: SoftwareDspSettings;
}

export interface AppStateSnapshot {
  hid: HidSnapshot;
  audio: AudioSnapshot;
  outputMemory: PersistedState;
  sbCommandRunning: boolean;
  profiles: SoundProfile[];
  activeProfileId: string | null;
  headphonesProfileId: string | null;
  speakersProfileId: string | null;
  headphonesQuickIds: string[];
  speakersQuickIds: string[];
  deletedBuiltinCount: number;
  autoprofiles: AutoProfilesConfig;
  autostartEnabled: boolean;
  hotkeyErrors: string[];
  softwareDspStatus: SoftwareDspStatus;
}

export interface CommandError {
  code: string;
  message: string;
}

export type NavTab = "output" | "sound" | "mixer" | "device" | "auto" | "settings";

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
}

export interface CommandError {
  code: string;
  message: string;
}

export type NavTab = "output" | "sound" | "mixer" | "device" | "auto" | "settings";

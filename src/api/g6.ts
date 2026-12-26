import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppStateSnapshot,
  AudioFormatPreset,
  ChannelLayout,
  CommandError,
  DacFilter,
  OutputTarget,
  SpdifOutMode,
} from "./types";

export const EVENT_STATE_CHANGED = "g6-state-changed";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function normalizeCommandError(err: unknown): CommandError {
  if (typeof err === "object" && err !== null && "code" in err && "message" in err) {
    const e = err as { code: unknown; message: unknown };
    return {
      code: String(e.code),
      message: String(e.message),
    };
  }
  return {
    code: "ERR_UNKNOWN",
    message: err instanceof Error ? err.message : String(err),
  };
}

/** Realistic in-memory backend for Vite browser preview, Visual QA, and Vitest. */
export class MockG6Backend {
  private state: AppStateSnapshot;
  private listeners = new Set<(snap: AppStateSnapshot) => void>();

  constructor(initial?: Partial<AppStateSnapshot>) {
    const params =
      typeof window !== "undefined"
        ? new URLSearchParams(window.location.search)
        : new URLSearchParams();
    const sbConflict = params.get("sb_conflict") === "1";
    const directMode = params.get("direct") === "1";
    const disconnected = params.get("disconnected") === "1";

    this.state = {
      hid: {
        connection: disconnected ? "disconnected" : "connected",
        firmware: disconnected ? null : "2.1.250903.1324",
        serial: disconnected ? null : "2E006F435BX",
        output: "headphones",
        directMode,
        spdifMode: "off",
        dacFilter: "fast_min",
        sbxActive: true,
        scoutActive: false,
      },
      audio: {
        endpointFound: !disconnected,
        endpointName: disconnected ? null : "Sound BlasterX G6",
        volume: 68,
        muted: false,
        format: "pcm32_384",
        channelLayout: "stereo",
        sampleRate: 384000,
        bitsPerSample: 32,
        channels: 2,
      },
      outputMemory: {
        headphones: { volume: 68, muted: false },
        speakers: { volume: 42, muted: false },
        destroyOnClose: true,
      },
      sbCommandRunning: sbConflict,
      ...initial,
    };
  }

  private emit(): AppStateSnapshot {
    const clone = structuredClone(this.state);
    this.listeners.forEach((fn) => fn(clone));
    return clone;
  }

  subscribe(fn: (snap: AppStateSnapshot) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  getStateSync(): AppStateSnapshot {
    return structuredClone(this.state);
  }

  async getState(): Promise<AppStateSnapshot> {
    return structuredClone(this.state);
  }

  async refreshState(): Promise<AppStateSnapshot> {
    return this.emit();
  }

  async setOutput(target: OutputTarget): Promise<AppStateSnapshot> {
    const prev = this.state.hid.output;
    if (prev !== target) {
      this.state.outputMemory[prev] = {
        volume: this.state.audio.volume,
        muted: this.state.audio.muted,
      };
      const restored = this.state.outputMemory[target];
      this.state.hid.output = target;
      this.state.audio.volume = restored.volume;
      this.state.audio.muted = restored.muted;
    }
    return this.emit();
  }

  async setDirectMode(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.hid.connection = "reconnecting";
    this.emit();
    await new Promise((r) => setTimeout(r, 120));
    this.state.hid.directMode = enabled;
    this.state.hid.connection = "connected";
    return this.emit();
  }

  async setVolume(volume: number): Promise<AppStateSnapshot> {
    const clamped = Math.max(0, Math.min(100, Math.round(volume)));
    this.state.audio.volume = clamped;
    this.state.outputMemory[this.state.hid.output].volume = clamped;
    return this.emit();
  }

  async setMute(muted: boolean): Promise<AppStateSnapshot> {
    this.state.audio.muted = muted;
    this.state.outputMemory[this.state.hid.output].muted = muted;
    return this.emit();
  }

  async setDacFilter(filter: DacFilter): Promise<AppStateSnapshot> {
    this.state.hid.dacFilter = filter;
    return this.emit();
  }

  async setSpdifMode(mode: SpdifOutMode): Promise<AppStateSnapshot> {
    if (mode === "stereo_mix") {
      throw {
        code: "ERR_SPDIF_UNSUPPORTED",
        message: "S/PDIF Stereo Mix is not supported over MI_04 HID",
      } satisfies CommandError;
    }
    this.state.hid.connection = "reconnecting";
    this.emit();
    await new Promise((r) => setTimeout(r, 120));
    this.state.hid.spdifMode = mode;
    this.state.hid.connection = "connected";
    return this.emit();
  }

  async setAudioFormat(format: AudioFormatPreset): Promise<AppStateSnapshot> {
    this.state.audio.format = format;
    if (format === "pcm32_384") {
      this.state.audio.sampleRate = 384000;
      this.state.audio.bitsPerSample = 32;
    } else if (format === "pcm24_96") {
      this.state.audio.sampleRate = 96000;
      this.state.audio.bitsPerSample = 24;
    } else {
      this.state.audio.sampleRate = 48000;
      this.state.audio.bitsPerSample = 24;
    }
    return this.emit();
  }

  async setChannelLayout(layout: ChannelLayout): Promise<AppStateSnapshot> {
    this.state.audio.channelLayout = layout;
    this.state.audio.channels = layout === "surround71" ? 8 : layout === "surround51" ? 6 : 2;
    return this.emit();
  }

  async playChannelTest(): Promise<void> {
    await new Promise((r) => setTimeout(r, 250));
  }

  async setDestroyOnClose(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.outputMemory.destroyOnClose = enabled;
    return this.emit();
  }
}

const mockBackend = new MockG6Backend();

export const g6Api = {
  getInitialStateSync(): AppStateSnapshot | null {
    return isTauriRuntime() ? null : mockBackend.getStateSync();
  },
  async getState(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("get_app_state") : mockBackend.getState();
  },
  async refreshState(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("refresh_state") : mockBackend.refreshState();
  },
  async setOutput(target: OutputTarget): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_output", { target }) : mockBackend.setOutput(target);
  },
  async setDirectMode(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_direct_mode", { enabled })
      : mockBackend.setDirectMode(enabled);
  },
  async setVolume(volume: number): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_volume", { volume }) : mockBackend.setVolume(volume);
  },
  async setMute(muted: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_mute", { muted }) : mockBackend.setMute(muted);
  },
  async setDacFilter(filter: DacFilter): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_dac_filter", { filter })
      : mockBackend.setDacFilter(filter);
  },
  async setSpdifMode(mode: SpdifOutMode): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_spdif_mode", { mode }) : mockBackend.setSpdifMode(mode);
  },
  async setAudioFormat(format: AudioFormatPreset): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_audio_format", { format })
      : mockBackend.setAudioFormat(format);
  },
  async setChannelLayout(layout: ChannelLayout): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_channel_layout", { layout })
      : mockBackend.setChannelLayout(layout);
  },
  async playChannelTest(): Promise<void> {
    return isTauriRuntime() ? invoke("play_channel_test") : mockBackend.playChannelTest();
  },
  async setDestroyOnClose(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_destroy_on_close", { enabled })
      : mockBackend.setDestroyOnClose(enabled);
  },
  async subscribe(onChange: (snap: AppStateSnapshot) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      const unlisten = await listen<AppStateSnapshot>(EVENT_STATE_CHANGED, (event) => {
        onChange(event.payload);
      });
      return unlisten;
    }
    return mockBackend.subscribe(onChange);
  },
};

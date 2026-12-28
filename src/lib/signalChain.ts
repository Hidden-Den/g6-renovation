import type { AppStateSnapshot } from "../api/types";
import { evaluatePeqCurve } from "./eqMath";

export type ChainPillAction =
  | "disable_direct"
  | "disable_spdif_direct"
  | "disable_scout"
  | "disable_sbx_master"
  | "disable_hw_eq"
  | "disable_sw_peq"
  | "disable_crossfeed"
  | "reset_balance";

export interface ChainPill {
  id: string;
  labelKey:
    | "chain.pill.direct"
    | "chain.pill.spdifDirect"
    | "chain.pill.scout"
    | "chain.pill.hwEq"
    | "chain.pill.swPeq"
    | "chain.pill.crossfeed"
    | "chain.pill.optVol"
    | "chain.pill.balance"
    | "sound.sbx.surround"
    | "sound.sbx.crystalizer"
    | "sound.sbx.bass"
    | "sound.sbx.smartVolume"
    | "sound.sbx.dialogPlus";
  value?: string;
  action?: ChainPillAction;
  tone?: "neutral" | "warn";
}

export type SilenceReasonId =
  | "not_default_device"
  | "windows_muted"
  | "windows_volume_zero"
  | "optical_apo_muted"
  | "direct_optical_conflict"
  | "optical_format_incompatible"
  | "format_error"
  | "apo_write_error";

export interface SilenceIssue {
  id: SilenceReasonId;
  detail?: string | null;
}

export interface SignalChainSummary {
  pills: ChainPill[];
  estimatedPeakDb: number;
  clippingRisk: boolean;
  doubleEqRisk: boolean;
  silenceIssues: SilenceIssue[];
  hwEqLive: boolean;
  swPeqLive: boolean;
  opticalActive: boolean;
}

const PEAK_SAMPLE_FREQS = (() => {
  const out: number[] = [];
  const lo = Math.log(20);
  const hi = Math.log(20000);
  for (let i = 0; i < 64; i++) {
    out.push(Math.exp(lo + (i / 63) * (hi - lo)));
  }
  return out;
})();

export function computeSignalChainSummary(state: AppStateSnapshot): SignalChainSummary {
  const { hid, audio, softwareDspStatus } = state;
  const sw = state.outputMemory.softwareDsp;
  const opticalActive =
    hid.output === "speakers" &&
    (state.outputMemory.speakerConnection === "optical" || hid.spdifMode === "direct");
  const spdifDirect = hid.output === "speakers" && hid.spdifMode === "direct";
  const hwBypassed = hid.directMode || spdifDirect;
  const apoReady = softwareDspStatus.apoConnected && sw.enabled;
  const hwEqLive =
    hid.connection === "connected" && !hwBypassed && !hid.scoutActive && hid.dsp.eq.enabled;
  const swPeqLive = apoReady && sw.peqEnabled;
  const doubleEqRisk = hwEqLive && swPeqLive;

  const pills: ChainPill[] = [];

  if (hid.directMode) {
    pills.push({ id: "direct", labelKey: "chain.pill.direct", action: "disable_direct" });
  }
  if (spdifDirect) {
    pills.push({
      id: "spdif-direct",
      labelKey: "chain.pill.spdifDirect",
      action: "disable_spdif_direct",
      tone: "warn",
    });
  }
  if (hid.scoutActive && !hwBypassed) {
    pills.push({
      id: "scout",
      labelKey: "chain.pill.scout",
      action: "disable_scout",
      tone: "warn",
    });
  }

  let sbxHeadroomDb = 0;
  if (hid.connection === "connected" && !hwBypassed && !hid.scoutActive && hid.sbxActive) {
    const sbx = hid.dsp.sbx;
    if (sbx.surroundEnabled && sbx.surroundLevel > 0) {
      pills.push({
        id: "sbx-surround",
        labelKey: "sound.sbx.surround",
        value: `${sbx.surroundLevel}%`,
        action: "disable_sbx_master",
      });
    }
    if (sbx.crystalizerEnabled && sbx.crystalizerLevel > 0) {
      sbxHeadroomDb += (sbx.crystalizerLevel / 100) * 1.5;
      pills.push({
        id: "sbx-crystalizer",
        labelKey: "sound.sbx.crystalizer",
        value: `${sbx.crystalizerLevel}%`,
        action: "disable_sbx_master",
      });
    }
    if (sbx.bassEnabled && sbx.bassLevel > 0) {
      sbxHeadroomDb += (sbx.bassLevel / 100) * 3.0;
      pills.push({
        id: "sbx-bass",
        labelKey: "sound.sbx.bass",
        value: `${sbx.bassLevel}%`,
        action: "disable_sbx_master",
      });
    }
    if (sbx.smartVolumeEnabled && sbx.smartVolumeLevel > 0) {
      pills.push({
        id: "sbx-svm",
        labelKey: "sound.sbx.smartVolume",
        value: `${sbx.smartVolumeLevel}%`,
        action: "disable_sbx_master",
      });
    }
    if (sbx.dialogPlusEnabled && sbx.dialogPlusLevel > 0) {
      sbxHeadroomDb += (sbx.dialogPlusLevel / 100) * 1.0;
      pills.push({
        id: "sbx-dialog",
        labelKey: "sound.sbx.dialogPlus",
        value: `${sbx.dialogPlusLevel}%`,
        action: "disable_sbx_master",
      });
    }
  }

  let hwPeakDb = 0;
  if (hwEqLive) {
    const maxBand = hid.dsp.eq.bands.reduce((m, v) => Math.max(m, Number.isFinite(v) ? v : 0), 0);
    hwPeakDb = maxBand + hid.dsp.eq.preamp;
    pills.push({
      id: "hw-eq",
      labelKey: "chain.pill.hwEq",
      value: `${hwPeakDb > 0 ? "+" : ""}${hwPeakDb.toFixed(1)} dB`,
      action: "disable_hw_eq",
      tone: doubleEqRisk ? "warn" : "neutral",
    });
  }

  let swPeakDb = 0;
  if (swPeqLive && sw.peq.bands.length > 0) {
    const curve = evaluatePeqCurve(sw.peq, PEAK_SAMPLE_FREQS);
    const maxPeq = curve.reduce((m, v) => Math.max(m, Number.isFinite(v) ? v : 0), 0);
    swPeakDb = maxPeq + sw.peq.preamp;
    pills.push({
      id: "sw-peq",
      labelKey: "chain.pill.swPeq",
      value: `${swPeakDb > 0 ? "+" : ""}${swPeakDb.toFixed(1)} dB`,
      action: "disable_sw_peq",
      tone: doubleEqRisk ? "warn" : "neutral",
    });
  }

  if (
    apoReady &&
    hid.output === "headphones" &&
    sw.crossfeed !== "off" &&
    !softwareDspStatus.crossfeedBypassReason
  ) {
    pills.push({
      id: "crossfeed",
      labelKey: "chain.pill.crossfeed",
      value: sw.crossfeed,
      action: "disable_crossfeed",
    });
  }

  if (softwareDspStatus.opticalVolumeActive) {
    pills.push({
      id: "opt-vol",
      labelKey: "chain.pill.optVol",
      value: sw.opticalVolumeMuted ? "Mute" : `${Math.round(sw.opticalVolumeDb)} dB`,
      tone: sw.opticalVolumeMuted ? "warn" : "neutral",
    });
  }

  if (audio.balance !== 0) {
    pills.push({
      id: "balance",
      labelKey: "chain.pill.balance",
      value: audio.balance < 0 ? `L${Math.abs(audio.balance)}` : `R${audio.balance}`,
      action: "reset_balance",
    });
  }

  const eqPeakDb = (hwEqLive ? hwPeakDb : 0) + (swPeqLive ? swPeakDb : 0);
  const estimatedPeakDb = Math.round((eqPeakDb + sbxHeadroomDb) * 10) / 10;
  const clippingRisk = estimatedPeakDb > 0.5 || doubleEqRisk;

  const silenceIssues: SilenceIssue[] = [];
  if (audio.endpointFound && audio.isDefaultPlayback === false) {
    silenceIssues.push({ id: "not_default_device" });
  }
  if (opticalActive && hid.directMode) {
    silenceIssues.push({ id: "direct_optical_conflict" });
  }
  if (softwareDspStatus.opticalVolumeActive && sw.opticalVolumeMuted) {
    silenceIssues.push({ id: "optical_apo_muted" });
  } else if (audio.endpointFound && !opticalActive && audio.muted) {
    silenceIssues.push({ id: "windows_muted" });
  } else if (audio.endpointFound && !opticalActive && audio.volume === 0) {
    silenceIssues.push({ id: "windows_volume_zero" });
  }
  if (
    opticalActive &&
    audio.endpointFound &&
    (audio.bitsPerSample > 24 || audio.sampleRate > 96000 || audio.channels > 2)
  ) {
    silenceIssues.push({ id: "optical_format_incompatible" });
  }
  if (audio.lastFormatError) {
    silenceIssues.push({ id: "format_error", detail: audio.lastFormatError });
  }
  if (softwareDspStatus.lastWriteError) {
    silenceIssues.push({ id: "apo_write_error", detail: softwareDspStatus.lastWriteError });
  }

  return {
    pills,
    estimatedPeakDb,
    clippingRisk,
    doubleEqRisk,
    silenceIssues,
    hwEqLive,
    swPeqLive,
    opticalActive,
  };
}

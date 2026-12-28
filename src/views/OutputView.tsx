import type {
  AppStateSnapshot,
  AudioFormatOption,
  ChannelLayout,
  DacFilter,
  SpeakerConnection,
  SpdifOutMode,
} from "../api/types";
import type { I18nKey } from "../i18n";

interface OutputViewProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  busy: boolean;
  testingChannels: boolean;
  testingChannel: string | null;
  onSetDacFilter: (filter: DacFilter) => void;
  onSetAudioFormat: (sampleRate: number, bitsPerSample: number) => void;
  onSetChannelLayout: (layout: ChannelLayout) => void;
  onPlayChannelTest: () => void;
  onSetSpeakerConnection: (connection: SpeakerConnection) => void;
  onSetSpdifMode: (mode: SpdifOutMode) => void;
  onSetG6DefaultPlayback: () => void;
}

const DAC_FILTERS: { id: DacFilter; labelKey: I18nKey }[] = [
  { id: "fast_min", labelKey: "output.filter.fast_min" },
  { id: "slow_min", labelKey: "output.filter.slow_min" },
  { id: "nos", labelKey: "output.filter.nos" },
  { id: "fast_linear", labelKey: "output.filter.fast_linear" },
  { id: "slow_linear", labelKey: "output.filter.slow_linear" },
];

const CHANNEL_LAYOUTS: { id: ChannelLayout; labelKey: I18nKey }[] = [
  { id: "stereo", labelKey: "output.channel.stereo" },
  { id: "surround51", labelKey: "output.channel.surround51" },
  { id: "surround71", labelKey: "output.channel.surround71" },
];

function formatKey(opt: AudioFormatOption): string {
  return `${opt.bitsPerSample}:${opt.sampleRate}`;
}

function formatRateLabel(hz: number): string {
  const khz = hz / 1000;
  return Number.isInteger(khz) ? `${khz} kHz` : `${khz.toFixed(1)} kHz`;
}

function formatOptionLabel(opt: AudioFormatOption): string {
  return `${opt.bitsPerSample}-bit · ${formatRateLabel(opt.sampleRate)}`;
}

const VALID_TEST_CHANNELS = new Set(["fl", "fr", "fc", "lfe", "bl", "br", "sl", "sr"]);

export function OutputView({
  t,
  state,
  busy,
  testingChannels,
  testingChannel,
  onSetDacFilter,
  onSetAudioFormat,
  onSetChannelLayout,
  onPlayChannelTest,
  onSetSpeakerConnection,
  onSetSpdifMode,
  onSetG6DefaultPlayback,
}: OutputViewProps) {
  const { hid, audio } = state;
  const hidUnavailable = hid.connection !== "connected" || busy;
  const audioUnavailable = !audio.endpointFound || busy;
  const speakerConnection = state.outputMemory.speakerConnection;
  const opticalConfigured = speakerConnection === "optical" || hid.spdifMode === "direct";
  const opticalActive = hid.output === "speakers" && opticalConfigured;
  const opticalApoMuted =
    opticalActive &&
    state.softwareDspStatus.opticalVolumeActive &&
    state.outputMemory.softwareDsp.opticalVolumeMuted;
  const dacFilterDisabled = hidUnavailable || !hid.directMode || opticalActive;
  const spdifDirectDisabled = hidUnavailable || hid.output !== "speakers" || hid.directMode;
  const spdifDirectActive = hid.output === "speakers" && hid.spdifMode === "direct";
  const spdifPendingForSpeakers = hid.output !== "speakers" && hid.spdifMode === "direct";
  const spdifOffDisabled = hidUnavailable || spdifPendingForSpeakers;
  const spdifDirectHighlighted = hid.spdifMode === "direct";

  const currentFormat: AudioFormatOption = {
    sampleRate: audio.sampleRate,
    bitsPerSample: audio.bitsPerSample,
  };
  const currentKey = formatKey(currentFormat);
  const filteredSupportedFormats = opticalActive
    ? audio.supportedFormats.filter((f) => f.bitsPerSample <= 24 && f.sampleRate <= 96000)
    : audio.supportedFormats;
  const formatOptions = filteredSupportedFormats.some((f) => formatKey(f) === currentKey)
    ? filteredSupportedFormats
    : [currentFormat, ...filteredSupportedFormats];
  const allowedLayouts =
    hid.directMode || opticalActive
      ? (["stereo"] as ChannelLayout[])
      : audio.supportedChannelLayouts.length > 0
        ? audio.supportedChannelLayouts
        : (["stereo", "surround51", "surround71"] as ChannelLayout[]);
  const dacFilterHint = opticalActive
    ? t("output.dacFilterOpticalUnavailable")
    : hid.directMode
      ? t("output.dacFilterDesc")
      : t("output.dacFilterDirectOnly");
  const channelsHint = opticalActive
    ? t("output.channelsOpticalOnly")
    : hid.directMode
      ? t("output.channelsDirectOnly")
      : t("output.channelsDesc");
  const testButtonLabel =
    testingChannels && testingChannel && VALID_TEST_CHANNELS.has(testingChannel)
      ? `${t("output.testing")} · ${t(`output.ch.${testingChannel}` as I18nKey)}`
      : testingChannels
        ? t("output.testing")
        : t("output.test");

  return (
    <section aria-labelledby="output-heading" className="flex flex-col gap-4">
      <div>
        <h1 id="output-heading" className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0">
          {t("output.title")}
        </h1>
        <p className="text-[0.75rem] text-ink-muted mt-1 mb-0">{t("output.subtitle")}</p>
      </div>

      {!audio.endpointFound && (
        <div className="px-3 py-2.5 rounded-[10px] border border-hairline bg-paper text-[0.75rem] text-ink-muted">
          {t("output.endpointMissing")}
        </div>
      )}

      {audio.endpointFound && audio.isDefaultPlayback === false && (
        <div
          role="status"
          className="flex items-center justify-between gap-3 px-3 py-2.5 rounded-[10px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.75rem] text-[var(--status-warn-text)]"
        >
          <span className="min-w-0">{t("output.notDefaultTitle")}</span>
          <button
            type="button"
            disabled={busy}
            onClick={onSetG6DefaultPlayback}
            className="min-h-7 px-2.5 py-1 rounded-md border border-[var(--status-warn-border)] bg-panel text-ink text-[0.6875rem] font-medium cursor-pointer shrink-0 disabled:opacity-45 pressable"
          >
            {t("output.makeDefault")}
          </button>
        </div>
      )}

      {audio.lastFormatError && (
        <div
          role="alert"
          className="flex flex-col gap-0.5 px-3 py-2.5 rounded-[10px] border border-[var(--status-error-border)] bg-[var(--status-error-bg)] text-[0.75rem] text-[var(--status-error)]"
        >
          <span className="font-medium">{t("output.formatErrorTitle")}</span>
          <span className="text-[0.6875rem] opacity-90">{audio.lastFormatError}</span>
        </div>
      )}

      {opticalActive && hid.directMode && (
        <div
          role="status"
          className="flex items-start gap-2.5 px-3 py-2.5 rounded-[10px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.75rem] text-[var(--status-warn-text)]"
        >
          <span
            aria-hidden="true"
            className="w-2 h-2 mt-1 rounded-full shrink-0 bg-[var(--status-warn)]"
          />
          <span>{t("output.directOpticalWarning")}</span>
        </div>
      )}

      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        {/* 1. DAC Filter — all 5 verified Cirrus Logic CS43131 filters (Direct Mode only) */}
        <div className="flex flex-col gap-2 py-3 border-b border-subtle">
          <div className="min-w-0">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.dacFilter")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{dacFilterHint}</div>
          </div>
          <div role="group" aria-label={t("output.dacFilter")} className="flex items-center gap-1.5 flex-wrap">
            {DAC_FILTERS.map((f) => {
              const active = hid.dacFilter === f.id;
              return (
                <button
                  key={f.id}
                  type="button"
                  disabled={dacFilterDisabled}
                  aria-disabled={!hid.directMode || opticalActive ? "true" : undefined}
                  title={!hid.directMode || opticalActive ? dacFilterHint : undefined}
                  aria-pressed={active}
                  onClick={() => onSetDacFilter(f.id)}
                  className={`min-h-7 px-2.5 py-1 rounded-md border text-[0.6875rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
                    active
                      ? "bg-ink text-panel border-ink"
                      : "bg-panel text-ink-muted border-hairline hover:text-ink hover:bg-selection"
                  }`}
                >
                  {t(f.labelKey)}
                </button>
              );
            })}
          </div>
        </div>

        {/* 2. Audio Format — dynamic driver-supported formats for active mode & layout */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.audioFormat")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {opticalActive
                ? t("output.audioFormatDescOptical")
                : hid.directMode
                  ? t("output.audioFormatDescDirect")
                  : t("output.audioFormatDescDsp")}
            </div>
          </div>
          <select
            aria-label={t("output.audioFormat")}
            disabled={audioUnavailable || formatOptions.length === 0}
            value={currentKey}
            onChange={(e) => {
              const [bitsStr, rateStr] = e.target.value.split(":");
              const bitsPerSample = Number(bitsStr);
              const sampleRate = Number(rateStr);
              if (Number.isFinite(bitsPerSample) && Number.isFinite(sampleRate)) {
                onSetAudioFormat(sampleRate, bitsPerSample);
              }
            }}
            className="min-h-8 px-2.5 rounded-md border border-control bg-panel text-[0.75rem] font-medium tabular-nums text-ink cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed shrink-0"
          >
            {formatOptions.map((opt) => {
              const key = formatKey(opt);
              return (
                <option key={key} value={key}>
                  {formatOptionLabel(opt)}
                </option>
              );
            })}
          </select>
        </div>

        {/* 3. Channels + Test Tone */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.channels")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{channelsHint}</div>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <div
              role="group"
              aria-label={t("output.channels")}
              className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
            >
              {CHANNEL_LAYOUTS.map((layout) => {
                const active = audio.channelLayout === layout.id;
                const supported = allowedLayouts.includes(layout.id);
                return (
                  <button
                    key={layout.id}
                    type="button"
                    disabled={audioUnavailable || !supported}
                    aria-disabled={!supported ? "true" : undefined}
                    title={
                      !supported && (hid.directMode || opticalActive) ? channelsHint : undefined
                    }
                    aria-pressed={active}
                    onClick={() => onSetChannelLayout(layout.id)}
                    className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium tabular-nums whitespace-nowrap cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
                      active
                        ? "bg-ink text-panel"
                        : "bg-transparent text-ink-muted hover:text-ink"
                    }`}
                  >
                    {t(layout.labelKey)}
                  </button>
                );
              })}
            </div>

            <button
              type="button"
              disabled={audioUnavailable || testingChannels || audio.muted || opticalApoMuted}
              onClick={onPlayChannelTest}
              className="min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium whitespace-nowrap tabular-nums hover:bg-selection cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable"
            >
              {testButtonLabel}
            </button>
          </div>
        </div>

        {/* 4. Speaker Connection (Line-Out vs Optical S/PDIF) */}
        <div
          className={`flex items-center justify-between gap-4 py-3 ${
            opticalConfigured ? "border-b border-subtle" : ""
          }`}
        >
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.speakerConn")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {opticalConfigured
                ? t("output.speakerConnDescOptical")
                : t("output.speakerConnDescLineOut")}
            </div>
          </div>
          <div
            role="group"
            aria-label={t("output.speakerConn")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
          >
            <button
              type="button"
              disabled={busy || (hid.spdifMode === "direct" && hid.connection !== "connected")}
              aria-pressed={!opticalConfigured}
              onClick={() => {
                if (opticalConfigured) onSetSpeakerConnection("line_out");
              }}
              className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                !opticalConfigured
                  ? "bg-ink text-panel"
                  : "bg-transparent text-ink-muted hover:text-ink"
              }`}
            >
              {t("output.speakerConn.line_out")}
            </button>
            <button
              type="button"
              disabled={busy}
              aria-pressed={opticalConfigured}
              onClick={() => {
                if (!opticalConfigured) onSetSpeakerConnection("optical");
              }}
              className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                opticalConfigured
                  ? "bg-ink text-panel"
                  : "bg-transparent text-ink-muted hover:text-ink"
              }`}
            >
              {t("output.speakerConn.optical")}
            </button>
          </div>
        </div>

        {/* 5. Optical S/PDIF Out (DSP vs Direct bypass) — shown when Optical is selected */}
        {opticalConfigured && (
          <div className="flex items-center justify-between gap-4 py-3">
            <div className="min-w-0 flex-1">
              <div className="text-[0.8125rem] font-medium text-ink">{t("output.spdif")}</div>
              <div className="text-[0.6875rem] text-ink-muted mt-0.5">
                {hid.directMode
                  ? t("output.spdifDisabledByDirect")
                  : spdifPendingForSpeakers
                    ? t("output.spdifSavedForSpeakers")
                    : spdifDirectActive
                      ? t("output.spdifDirectActiveDesc")
                      : t("output.spdifDesc")}
              </div>
            </div>
            <div
              role="group"
              aria-label={t("output.spdif")}
              className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
            >
              <button
                type="button"
                disabled={spdifOffDisabled}
                aria-pressed={hid.spdifMode === "off"}
                onClick={() => {
                  if (hid.spdifMode !== "off") onSetSpdifMode("off");
                }}
                className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                  hid.spdifMode === "off"
                    ? "bg-ink text-panel"
                    : "bg-transparent text-ink-muted hover:text-ink"
                }`}
              >
                {t("output.spdif.off")}
              </button>
              <button
                type="button"
                disabled={spdifDirectDisabled}
                aria-pressed={spdifDirectHighlighted}
                onClick={() => {
                  if (hid.spdifMode !== "direct") onSetSpdifMode("direct");
                }}
                className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                  spdifDirectHighlighted
                    ? "bg-ink text-panel"
                    : "bg-transparent text-ink-muted hover:text-ink"
                }`}
              >
                {t("output.spdif.direct")}
              </button>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

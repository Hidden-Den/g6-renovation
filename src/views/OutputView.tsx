import type {
  AppStateSnapshot,
  AudioFormatOption,
  ChannelLayout,
  DacFilter,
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
  onSetSpdifMode: (mode: SpdifOutMode) => void;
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
  onSetSpdifMode,
}: OutputViewProps) {
  const { hid, audio } = state;
  const hidUnavailable = hid.connection !== "connected" || busy;
  const audioUnavailable = !audio.endpointFound || busy;
  const spdifDirectDisabled = hidUnavailable || hid.output !== "speakers";
  const spdifDirectActive = hid.output === "speakers" && hid.spdifMode === "direct";
  const spdifPendingForSpeakers = hid.output !== "speakers" && hid.spdifMode === "direct";

  const currentFormat: AudioFormatOption = {
    sampleRate: audio.sampleRate,
    bitsPerSample: audio.bitsPerSample,
  };
  const currentKey = formatKey(currentFormat);
  const formatOptions = audio.supportedFormats.some((f) => formatKey(f) === currentKey)
    ? audio.supportedFormats
    : [currentFormat, ...audio.supportedFormats];
  const allowedLayouts =
    audio.supportedChannelLayouts.length > 0
      ? audio.supportedChannelLayouts
      : hid.directMode
        ? (["stereo"] as ChannelLayout[])
        : (["stereo", "surround51", "surround71"] as ChannelLayout[]);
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

      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        {/* 1. DAC Filter — all 5 verified Cirrus Logic CS43131 filters */}
        <div className="flex flex-wrap items-center justify-between gap-3 py-3 border-b border-subtle">
          <div className="min-w-0">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.dacFilter")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t("output.dacFilterDesc")}
            </div>
          </div>
          <div role="group" aria-label={t("output.dacFilter")} className="flex flex-wrap gap-1.5">
            {DAC_FILTERS.map((f) => {
              const active = hid.dacFilter === f.id;
              return (
                <button
                  key={f.id}
                  type="button"
                  disabled={hidUnavailable}
                  aria-pressed={active}
                  onClick={() => onSetDacFilter(f.id)}
                  className={`min-h-7 px-2.5 py-1 rounded-md border text-[0.6875rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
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
        <div className="flex flex-wrap items-center justify-between gap-3 py-3 border-b border-subtle">
          <div className="min-w-0">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.audioFormat")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {hid.directMode ? t("output.audioFormatDescDirect") : t("output.audioFormatDescDsp")}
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
        <div className="flex flex-wrap items-center justify-between gap-3 py-3 border-b border-subtle">
          <div className="min-w-0">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.channels")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {hid.directMode ? t("output.channelsDirectOnly") : t("output.channelsDesc")}
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2 shrink-0">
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
                    title={!supported && hid.directMode ? t("output.channelsDirectOnly") : undefined}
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
              disabled={audioUnavailable || testingChannels || audio.muted}
              onClick={onPlayChannelTest}
              className="min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium whitespace-nowrap tabular-nums hover:bg-selection cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable"
            >
              {testButtonLabel}
            </button>
          </div>
        </div>

        {/* 4. Optical S/PDIF Out (Off / Direct verified; Stereo Mix honestly unsupported over MI_04) */}
        <div className="flex flex-wrap items-center justify-between gap-3 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("output.spdif")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {spdifPendingForSpeakers ? t("output.spdifSavedForSpeakers") : t("output.spdifDesc")}
            </div>
          </div>
          <div
            role="group"
            aria-label={t("output.spdif")}
            className="inline-flex flex-wrap p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
          >
            <button
              type="button"
              disabled={hidUnavailable}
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
              aria-pressed={spdifDirectActive}
              onClick={() => {
                if (hid.spdifMode !== "direct") onSetSpdifMode("direct");
              }}
              className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                spdifDirectActive
                  ? "bg-ink text-panel"
                  : "bg-transparent text-ink-muted hover:text-ink"
              }`}
            >
              {t("output.spdif.direct")}
            </button>
            <button
              type="button"
              disabled
              title={t("output.spdifStereoUnsupported")}
              aria-disabled="true"
              className="min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap bg-transparent text-ink-faint cursor-not-allowed"
            >
              {t("output.spdif.stereo_mix")}
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}

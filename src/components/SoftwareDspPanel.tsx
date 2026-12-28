import { useState } from "react";
import { ExternalLink, RefreshCw, Unplug } from "lucide-react";
import type {
  CrossfeedMode,
  OutputTarget,
  SoftwareDspSettings,
  SoftwareDspStatus,
} from "../api/types";
import type { I18nKey } from "../i18n";

interface SoftwareDspPanelProps {
  t: (key: I18nKey) => string;
  settings: SoftwareDspSettings;
  status: SoftwareDspStatus;
  output: OutputTarget;
  opticalActive: boolean;
  sampleRate: number;
  bitsPerSample: number;
  directMode: boolean;
  busy: boolean;
  onRefresh: () => void;
  onConnect: () => void;
  onDisconnect: () => void;
  onOpenSite: () => void;
  onSetEnabled: (enabled: boolean) => void;
  onSetCrossfeed: (mode: CrossfeedMode) => void;
  onSetOpticalVolumeEnabled: (enabled: boolean) => void;
}

function formatRateLabel(hz: number): string {
  const khz = hz / 1000;
  return Number.isInteger(khz) ? `${khz} kHz` : `${khz.toFixed(1)} kHz`;
}

const CROSSFEED_OPTIONS: { id: CrossfeedMode; labelKey: I18nKey }[] = [
  { id: "off", labelKey: "sound.crossfeed.off" },
  { id: "light", labelKey: "sound.crossfeed.light" },
  { id: "studio", labelKey: "sound.crossfeed.studio" },
  { id: "warm", labelKey: "sound.crossfeed.warm" },
];

export function SoftwareDspPanel({
  t,
  settings,
  status,
  output,
  opticalActive,
  sampleRate,
  bitsPerSample,
  directMode,
  busy,
  onRefresh,
  onConnect,
  onDisconnect,
  onOpenSite,
  onSetEnabled,
  onSetCrossfeed,
  onSetOpticalVolumeEnabled,
}: SoftwareDspPanelProps) {
  const isConnected = status.apoConnected;
  const isInstalled = status.apoInstalled;

  const badgeText = !isInstalled
    ? t("sound.apoStatus.missing")
    : !isConnected
      ? t("sound.apoStatus.ready")
      : settings.enabled
        ? t("sound.apoStatus.connected")
        : t("sound.apoStatus.disabled");

  const badgeClass = !isInstalled
    ? "border-hairline bg-panel text-ink-muted"
    : !isConnected
      ? "border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[var(--status-warn-text)]"
      : settings.enabled
        ? "border-hairline bg-ink text-panel"
        : "border-hairline bg-panel text-ink-muted";

  const onSpeakers = output === "speakers";
  const crossfeedBypassed = onSpeakers || Boolean(status.crossfeedBypassReason);
  const crossfeedBypassLabel =
    status.crossfeedBypassReason === "surround_layout"
      ? t("sound.apoCrossfeedBypassSurround")
      : status.crossfeedBypassReason === "sbx_surround"
        ? t("sound.apoCrossfeedBypassSbx")
        : t("sound.apoCrossfeedBypass");
  const needsOpticalSafetyConfirm =
    status.opticalVolumeActive &&
    (settings.opticalVolumeMuted || settings.opticalVolumeDb <= -6);
  const [pendingDangerAction, setPendingDangerAction] = useState<
    "disable_apo" | "disable_opt_vol" | "disconnect" | null
  >(null);

  const runOrConfirm = (
    action: "disable_apo" | "disable_opt_vol" | "disconnect",
    fn: () => void
  ) => {
    if (needsOpticalSafetyConfirm) {
      setPendingDangerAction(action);
      return;
    }
    fn();
  };

  const confirmDangerAction = () => {
    const act = pendingDangerAction;
    setPendingDangerAction(null);
    if (act === "disable_apo") onSetEnabled(false);
    else if (act === "disable_opt_vol") onSetOpticalVolumeEnabled(false);
    else if (act === "disconnect") onDisconnect();
  };

  return (
    <section
      aria-labelledby="apo-heading"
      className="bg-paper border border-hairline rounded-[10px] p-3.5 flex flex-col gap-3 min-w-0"
    >
      <div className="flex items-center justify-between gap-3 pb-2 border-b border-subtle">
        <div className="flex items-center gap-2 min-w-0 flex-1">
          <h2 id="apo-heading" className="text-[0.8125rem] font-semibold text-ink m-0 truncate">
            {t("sound.apoTitle")}
          </h2>
          <span
            className={`px-2 py-0.5 text-[0.6875rem] font-medium rounded border shrink-0 ${badgeClass}`}
          >
            {badgeText}
          </span>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            disabled={busy}
            onClick={onRefresh}
            className="inline-flex items-center gap-1 min-h-7 px-2.5 py-1 rounded-md border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-45 pressable"
          >
            <RefreshCw className="w-3 h-3 shrink-0" strokeWidth={1.75} />
            <span>{t("sound.apoRecheck")}</span>
          </button>

          {isConnected && (
            <button
              id="apo-master-switch"
              type="button"
              role="switch"
              aria-checked={settings.enabled}
              aria-label={t("sound.apoEnableSwitch")}
              disabled={busy}
              onClick={() => {
                if (settings.enabled) runOrConfirm("disable_apo", () => onSetEnabled(false));
                else onSetEnabled(true);
              }}
              className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
                settings.enabled ? "bg-ink border-ink" : "bg-transparent border-control"
              }`}
            >
              <span
                aria-hidden="true"
                className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                  settings.enabled
                    ? "translate-x-[1rem] bg-panel"
                    : "translate-x-[0.125rem] bg-ink-muted"
                }`}
              />
            </button>
          )}
        </div>
      </div>

      {!isInstalled && (
        <div className="flex items-center justify-between gap-3">
          <p className="text-[0.75rem] text-ink-muted m-0 min-w-0 flex-1 truncate">
            {t("sound.apoMissingDesc")}
          </p>
          <button
            type="button"
            onClick={onOpenSite}
            className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer shrink-0 pressable"
          >
            <ExternalLink className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span>{t("sound.apoDownload")}</span>
          </button>
        </div>
      )}

      {isInstalled && !isConnected && (
        <div className="flex items-center justify-between gap-3">
          <p className="text-[0.75rem] text-ink-muted m-0 min-w-0 flex-1">
            {t("sound.apoReadyDesc")}
          </p>
          <button
            type="button"
            disabled={busy}
            onClick={onConnect}
            className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer shrink-0 disabled:opacity-45 pressable"
          >
            <span>{t("sound.apoConnect")}</span>
          </button>
        </div>
      )}

      {isConnected && (
        <div className="flex flex-col gap-3">
          {status.lastWriteError && (
            <div
              role="alert"
              className="px-2.5 py-2 rounded-[8px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.6875rem] text-[var(--status-warn-text)]"
            >
              {`${t("sound.apoWriteError")}: ${status.lastWriteError}`}
            </div>
          )}

          {pendingDangerAction && (
            <div
              role="alert"
              className="flex flex-wrap items-center justify-between gap-2 px-2.5 py-2 rounded-[8px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.6875rem] text-[var(--status-warn-text)]"
            >
              <span className="font-medium">{t("sound.apoSafetyConfirmTitle")}</span>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={confirmDangerAction}
                  className="min-h-6 px-2 py-0.5 rounded bg-[var(--status-error)] text-white font-medium cursor-pointer pressable"
                >
                  {t("sound.apoSafetyConfirmYes")}
                </button>
                <button
                  type="button"
                  onClick={() => setPendingDangerAction(null)}
                  className="min-h-6 px-2 py-0.5 rounded border border-hairline bg-panel text-ink font-medium cursor-pointer pressable"
                >
                  {t("sound.apoSafetyConfirmCancel")}
                </button>
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2 text-[0.6875rem] text-ink-muted">
            {directMode && (
              <span className="inline-flex items-center gap-1.5 text-[var(--status-success-text)] font-medium">
                <span
                  aria-hidden="true"
                  className="w-1.5 h-1.5 rounded-full bg-[var(--status-success)] shrink-0"
                />
                <span>{`${t("sound.apoDirectReady")} · ${bitsPerSample}-bit ${formatRateLabel(sampleRate)}`}</span>
              </span>
            )}
            <span className="truncate">{t("sound.apoFileNote")}</span>
          </div>

          <div
            className={`flex items-center justify-between gap-3 transition-opacity duration-150 ${
              !settings.enabled || crossfeedBypassed ? "opacity-55" : ""
            }`}
          >
            <div className="flex items-center gap-2 min-w-0 flex-1">
              <span className="text-[0.75rem] font-medium text-ink truncate">
                {t("sound.apoCrossfeed")}
              </span>
              {crossfeedBypassed && (
                <span className="px-1.5 py-0.5 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                  {crossfeedBypassLabel}
                </span>
              )}
            </div>
            <div
              role="group"
              aria-label={t("sound.apoCrossfeed")}
              className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
            >
              {CROSSFEED_OPTIONS.map((opt) => {
                const active = settings.crossfeed === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    disabled={busy || !settings.enabled || crossfeedBypassed}
                    aria-pressed={active}
                    onClick={() => onSetCrossfeed(opt.id)}
                    className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.6875rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
                      active
                        ? "bg-ink text-panel"
                        : "bg-transparent text-ink-muted hover:text-ink"
                    }`}
                  >
                    {t(opt.labelKey)}
                  </button>
                );
              })}
            </div>
          </div>

          <div
            className={`flex items-center justify-between gap-3 pt-2 border-t border-subtle transition-opacity duration-150 ${
              !settings.enabled ? "opacity-55" : ""
            }`}
          >
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <label
                  htmlFor="apo-optical-vol-switch"
                  className="text-[0.75rem] font-medium text-ink cursor-pointer truncate"
                >
                  {t("sound.apoOpticalVolume")}
                </label>
                {!opticalActive && (
                  <span className="px-1.5 py-0.5 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                    {t("sound.apoOpticalOnly")}
                  </span>
                )}
              </div>
              <p className="text-[0.6875rem] text-ink-muted m-0 mt-0.5">
                {t("sound.apoOpticalVolumeDesc")}
              </p>
            </div>
            <button
              id="apo-optical-vol-switch"
              type="button"
              role="switch"
              aria-checked={settings.opticalVolumeEnabled}
              disabled={busy || !settings.enabled}
              onClick={() => {
                if (settings.opticalVolumeEnabled) {
                  runOrConfirm("disable_opt_vol", () => onSetOpticalVolumeEnabled(false));
                } else {
                  onSetOpticalVolumeEnabled(true);
                }
              }}
              className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
                settings.opticalVolumeEnabled
                  ? "bg-ink border-ink"
                  : "bg-transparent border-control"
              }`}
            >
              <span
                aria-hidden="true"
                className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                  settings.opticalVolumeEnabled
                    ? "translate-x-[1rem] bg-panel"
                    : "translate-x-[0.125rem] bg-ink-muted"
                }`}
              />
            </button>
          </div>

          <div className="flex items-center justify-between gap-3 pt-2 border-t border-subtle">
            <span className="text-[0.6875rem] text-ink-muted min-w-0 flex-1 truncate">
              {t("sound.apoDisconnectHint")}
            </span>
            <button
              type="button"
              disabled={busy}
              onClick={() => runOrConfirm("disconnect", onDisconnect)}
              className="inline-flex items-center gap-1.5 min-h-7 px-2.5 py-1 rounded-md border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted hover:text-[var(--status-error)] hover:bg-selection cursor-pointer disabled:opacity-45 shrink-0 pressable"
            >
              <Unplug className="w-3 h-3 shrink-0" strokeWidth={1.75} />
              <span>{t("sound.apoDisconnect")}</span>
            </button>
          </div>
        </div>
      )}
    </section>
  );
}

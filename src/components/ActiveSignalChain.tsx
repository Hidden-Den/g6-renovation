import { AlertTriangle, Sparkles, X } from "lucide-react";
import type { I18nKey } from "../i18n";
import type { ChainPillAction, SignalChainSummary, SilenceReasonId } from "../lib/signalChain";

interface ActiveSignalChainProps {
  t: (key: I18nKey) => string;
  summary: SignalChainSummary;
  busy: boolean;
  onAction: (action: ChainPillAction) => void;
  onAutoPreamp: () => void;
  onMakeDefault: () => void;
  onUnmute: () => void;
  onDisableDirect: () => void;
}

export function ActiveSignalChain({
  t,
  summary,
  busy,
  onAction,
  onAutoPreamp,
  onMakeDefault,
  onUnmute,
  onDisableDirect,
}: ActiveSignalChainProps) {
  const { pills, estimatedPeakDb, clippingRisk, silenceIssues, hwEqLive, swPeqLive } = summary;
  const showPeak = hwEqLive || swPeqLive || estimatedPeakDb > 0.5;
  const peakText = `${estimatedPeakDb > 0 ? "+" : ""}${estimatedPeakDb.toFixed(1)} dB`;

  const renderSilenceAction = (id: SilenceReasonId) => {
    if (id === "not_default_device") {
      return (
        <button
          type="button"
          disabled={busy}
          onClick={onMakeDefault}
          className="min-h-6 px-2 py-0.5 rounded border border-[var(--status-warn-border)] bg-panel text-[0.6875rem] font-medium text-ink cursor-pointer shrink-0 disabled:opacity-45 pressable"
        >
          {t("chain.silence.makeDefault")}
        </button>
      );
    }
    if (id === "windows_muted" || id === "optical_apo_muted") {
      return (
        <button
          type="button"
          disabled={busy}
          onClick={onUnmute}
          className="min-h-6 px-2 py-0.5 rounded border border-[var(--status-warn-border)] bg-panel text-[0.6875rem] font-medium text-ink cursor-pointer shrink-0 disabled:opacity-45 pressable"
        >
          {t("chain.silence.unmute")}
        </button>
      );
    }
    if (id === "direct_optical_conflict") {
      return (
        <button
          type="button"
          disabled={busy}
          onClick={onDisableDirect}
          className="min-h-6 px-2 py-0.5 rounded border border-[var(--status-warn-border)] bg-panel text-[0.6875rem] font-medium text-ink cursor-pointer shrink-0 disabled:opacity-45 pressable"
        >
          {t("chain.silence.disableDirect")}
        </button>
      );
    }
    return null;
  };

  return (
    <div className="flex flex-col gap-2 min-w-0">
      {silenceIssues.length > 0 && (
        <div
          role="alert"
          className="flex flex-col gap-1.5 px-3 py-2 rounded-[10px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.75rem] text-[var(--status-warn-text)]"
        >
          <div className="flex items-center gap-1.5 font-medium">
            <AlertTriangle className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span>{t("chain.silence.title")}</span>
          </div>
          <div className="flex flex-col gap-1">
            {silenceIssues.map((issue) => (
              <div key={issue.id} className="flex items-center justify-between gap-2 min-w-0">
                <span className="text-[0.6875rem] min-w-0 truncate">
                  {t(`chain.silence.${issue.id}` as I18nKey)}
                  {issue.detail ? ` · ${issue.detail}` : ""}
                </span>
                {renderSilenceAction(issue.id)}
              </div>
            ))}
          </div>
        </div>
      )}

      <div
        aria-label={t("chain.title")}
        className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 rounded-[10px] border border-hairline bg-paper min-w-0"
      >
        <div className="flex flex-wrap items-center gap-1.5 min-w-0 flex-1">
          <span className="text-[0.6875rem] font-semibold text-ink-muted mr-1 shrink-0">
            {t("chain.title")}
          </span>
          {pills.length === 0 ? (
            <span className="text-[0.6875rem] text-ink-muted">{t("chain.clean")}</span>
          ) : (
            pills.map((pill) => (
              <span
                key={pill.id}
                className={`inline-flex items-center gap-1 min-h-6 px-2 py-0.5 rounded-md border text-[0.6875rem] font-medium whitespace-nowrap ${
                  pill.tone === "warn"
                    ? "border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[var(--status-warn-text)]"
                    : "border-hairline bg-panel text-ink"
                }`}
              >
                <span>{t(pill.labelKey)}</span>
                {pill.value && (
                  <span className="text-ink-muted tabular-nums font-normal">{pill.value}</span>
                )}
                {pill.action && (
                  <button
                    type="button"
                    disabled={busy}
                    aria-label={`${t("chain.disable")} ${t(pill.labelKey)}`}
                    onClick={() => onAction(pill.action!)}
                    className="w-4 h-4 inline-flex items-center justify-center rounded text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-45"
                  >
                    <X className="w-3 h-3" strokeWidth={2} />
                  </button>
                )}
              </span>
            ))
          )}
        </div>

        {showPeak && (
          <div className="flex items-center gap-1.5 shrink-0">
            <span
              className={`inline-flex items-center gap-1 px-2 py-0.5 rounded border text-[0.6875rem] font-medium tabular-nums ${
                clippingRisk
                  ? "border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[var(--status-warn-text)]"
                  : "border-hairline bg-panel text-ink-muted"
              }`}
            >
              <span>{clippingRisk ? t("chain.clippingWarn") : t("chain.headroomPeak")}</span>
              <span>{peakText}</span>
            </span>
            {clippingRisk && (hwEqLive || swPeqLive) && (
              <button
                type="button"
                disabled={busy}
                onClick={onAutoPreamp}
                className="inline-flex items-center gap-1 min-h-6 px-2 py-0.5 rounded border border-[var(--status-warn-border)] bg-panel text-[0.6875rem] font-medium text-ink cursor-pointer disabled:opacity-45 pressable"
              >
                <Sparkles className="w-3 h-3 shrink-0" />
                <span>{t("chain.autoPreamp")}</span>
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

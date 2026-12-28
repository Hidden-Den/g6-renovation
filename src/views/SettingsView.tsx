import { useEffect, useRef, useState } from "react";
import { Check, Copy, Download, FolderOpen, RotateCcw } from "lucide-react";
import type { CloseBehavior } from "../api/types";
import type { I18nKey, Locale } from "../i18n";
import type { ThemeMode } from "../lib/theme";
import { ZOOM_MAX, ZOOM_MIN } from "../lib/zoom";

interface SettingsViewProps {
  t: (key: I18nKey) => string;
  theme: ThemeMode;
  onSetTheme: (mode: ThemeMode) => void;
  locale: Locale;
  onSetLocale: (locale: Locale) => void;
  zoom: number;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onZoomReset: () => void;
  closeBehavior: CloseBehavior;
  onSetCloseBehavior: (behavior: CloseBehavior) => void;
  autostartEnabled: boolean;
  onSetAutostart: (enabled: boolean) => void;
  notificationsEnabled: boolean;
  onSetNotificationsEnabled: (enabled: boolean) => void;
  onOpenLogs: () => void;
  onCopyReport: () => Promise<boolean>;
  onExportLogs: () => Promise<string | null>;
  busy: boolean;
  onResetAll: () => Promise<boolean>;
}

const THEMES: { id: ThemeMode; labelKey: I18nKey }[] = [
  { id: "light", labelKey: "settings.theme.light" },
  { id: "dark", labelKey: "settings.theme.dark" },
  { id: "system", labelKey: "settings.theme.system" },
];

const CLOSE_BEHAVIORS: { id: CloseBehavior; labelKey: I18nKey; descKey: I18nKey }[] = [
  {
    id: "hide_to_tray",
    labelKey: "settings.closeBehavior.hide_to_tray",
    descKey: "settings.closeBehaviorDesc.hide_to_tray",
  },
  {
    id: "unload_ui",
    labelKey: "settings.closeBehavior.unload_ui",
    descKey: "settings.closeBehaviorDesc.unload_ui",
  },
  {
    id: "quit",
    labelKey: "settings.closeBehavior.quit",
    descKey: "settings.closeBehaviorDesc.quit",
  },
];

export function SettingsView({
  t,
  theme,
  onSetTheme,
  locale,
  onSetLocale,
  zoom,
  onZoomIn,
  onZoomOut,
  onZoomReset,
  closeBehavior,
  onSetCloseBehavior,
  autostartEnabled,
  onSetAutostart,
  notificationsEnabled,
  onSetNotificationsEnabled,
  onOpenLogs,
  onCopyReport,
  onExportLogs,
  busy,
  onResetAll,
}: SettingsViewProps) {
  const zoomPct = Math.round(zoom * 100);
  const [copyStatus, setCopyStatus] = useState<"idle" | "ok" | "fail">("idle");
  const [exportPath, setExportPath] = useState<string | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const [resetDone, setResetDone] = useState(false);
  const copyTimerRef = useRef<number | null>(null);
  const resetTimerRef = useRef<number | null>(null);
  const lastCopyMsgRef = useRef<string>("");

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      if (resetTimerRef.current !== null) window.clearTimeout(resetTimerRef.current);
    };
  }, []);

  const handleConfirmReset = async () => {
    const ok = await onResetAll();
    setConfirmReset(false);
    if (ok) {
      setResetDone(true);
      if (resetTimerRef.current !== null) window.clearTimeout(resetTimerRef.current);
      resetTimerRef.current = window.setTimeout(() => setResetDone(false), 2500);
    }
  };

  const handleCopy = async () => {
    if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
    const ok = await onCopyReport();
    setCopyStatus(ok ? "ok" : "fail");
    copyTimerRef.current = window.setTimeout(() => setCopyStatus("idle"), 2000);
  };

  let copyMessage = "";
  if (copyStatus === "ok") {
    const base = t("settings.copied");
    copyMessage = base === lastCopyMsgRef.current ? `${base}\u00A0` : base;
  } else if (copyStatus === "fail") {
    copyMessage = t("settings.copyFailed");
  }
  if (copyMessage) lastCopyMsgRef.current = copyMessage;

  const handleExport = async () => {
    const path = await onExportLogs();
    if (path) setExportPath(path);
  };

  return (
    <section aria-labelledby="settings-heading" className="flex flex-col gap-4">
      <div>
        <h1
          id="settings-heading"
          className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0"
        >
          {t("settings.title")}
        </h1>
        <p className="text-[0.75rem] text-ink-muted mt-1 mb-0">{t("settings.subtitle")}</p>
      </div>

      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        {/* Theme */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("settings.theme")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t("settings.themeDesc")}</div>
          </div>
          <div
            role="group"
            aria-label={t("settings.theme")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
          >
            {THEMES.map((item) => {
              const active = theme === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onSetTheme(item.id)}
                  className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer pressable ${
                    active ? "bg-ink text-panel" : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {t(item.labelKey)}
                </button>
              );
            })}
          </div>
        </div>

        {/* Language */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("settings.language")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t("settings.languageDesc")}
            </div>
          </div>
          <div
            role="group"
            aria-label={t("settings.language")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
          >
            <button
              type="button"
              aria-pressed={locale === "ru"}
              onClick={() => onSetLocale("ru")}
              className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer pressable ${
                locale === "ru"
                  ? "bg-ink text-panel"
                  : "bg-transparent text-ink-muted hover:text-ink"
              }`}
            >
              {t("settings.lang.ru")}
            </button>
            <button
              type="button"
              aria-pressed={locale === "en"}
              onClick={() => onSetLocale("en")}
              className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer pressable ${
                locale === "en"
                  ? "bg-ink text-panel"
                  : "bg-transparent text-ink-muted hover:text-ink"
              }`}
            >
              {t("settings.lang.en")}
            </button>
          </div>
        </div>

        {/* Smart rem Zoom */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("settings.zoom")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t("settings.zoomDesc")}</div>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              disabled={zoom <= ZOOM_MIN}
              onClick={onZoomOut}
              aria-label={t("settings.zoomOut")}
              className="w-7 h-7 rounded-md border border-hairline bg-panel text-ink text-[0.875rem] font-medium hover:bg-selection cursor-pointer disabled:opacity-45 pressable"
            >
              −
            </button>
            <span className="min-w-[3.25rem] text-center text-[0.75rem] font-medium text-ink tabular-nums">
              {zoomPct}%
            </span>
            <button
              type="button"
              disabled={zoom >= ZOOM_MAX}
              onClick={onZoomIn}
              aria-label={t("settings.zoomIn")}
              className="w-7 h-7 rounded-md border border-hairline bg-panel text-ink text-[0.875rem] font-medium hover:bg-selection cursor-pointer disabled:opacity-45 pressable"
            >
              +
            </button>
            {zoomPct !== 100 && (
              <button
                type="button"
                onClick={onZoomReset}
                className="min-h-7 px-2.5 py-1 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection text-[0.75rem] font-medium cursor-pointer pressable ml-1"
              >
                {t("settings.zoomReset")}
              </button>
            )}
          </div>
        </div>

        {/* Window close behavior */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">
              {t("settings.closeBehavior")}
            </div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t(
                (CLOSE_BEHAVIORS.find((item) => item.id === closeBehavior) ?? CLOSE_BEHAVIORS[0])
                  .descKey
              )}
            </div>
          </div>
          <div
            role="group"
            aria-label={t("settings.closeBehavior")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
          >
            {CLOSE_BEHAVIORS.map((item) => {
              const active = closeBehavior === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  disabled={busy}
                  aria-pressed={active}
                  onClick={() => onSetCloseBehavior(item.id)}
                  className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
                    active ? "bg-ink text-panel" : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {t(item.labelKey)}
                </button>
              );
            })}
          </div>
        </div>

        {/* Autostart with Windows (HKCU\...\Run) */}
        <div className="flex items-center justify-between gap-4 py-3 border-b border-subtle">
          <div className="min-w-0 flex-1">
            <label
              htmlFor="settings-autostart"
              className="text-[0.8125rem] font-medium text-ink cursor-pointer"
            >
              {t("settings.autostart")}
            </label>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t("settings.autostartDesc")}
            </div>
          </div>
          <button
            id="settings-autostart"
            type="button"
            role="switch"
            aria-checked={autostartEnabled}
            disabled={busy}
            onClick={() => onSetAutostart(!autostartEnabled)}
            className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
              autostartEnabled ? "bg-ink border-ink" : "bg-transparent border-control"
            }`}
          >
            <span
              aria-hidden="true"
              className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                autostartEnabled
                  ? "translate-x-[1rem] bg-panel"
                  : "translate-x-[0.125rem] bg-ink-muted"
              }`}
            />
          </button>
        </div>

        {/* Native Windows Toast Notifications */}
        <div className="flex items-center justify-between gap-4 py-3">
          <div className="min-w-0 flex-1">
            <label
              htmlFor="settings-notifications"
              className="text-[0.8125rem] font-medium text-ink cursor-pointer"
            >
              {t("settings.notifications")}
            </label>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t("settings.notificationsDesc")}
            </div>
          </div>
          <button
            id="settings-notifications"
            type="button"
            role="switch"
            aria-checked={notificationsEnabled}
            disabled={busy}
            onClick={() => onSetNotificationsEnabled(!notificationsEnabled)}
            className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
              notificationsEnabled ? "bg-ink border-ink" : "bg-transparent border-control"
            }`}
          >
            <span
              aria-hidden="true"
              className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                notificationsEnabled
                  ? "translate-x-[1rem] bg-panel"
                  : "translate-x-[0.125rem] bg-ink-muted"
              }`}
            />
          </button>
        </div>
      </div>

      {/* Diagnostics */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-3 flex flex-col gap-2.5">
        <div className="flex items-center justify-between gap-4">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[0.8125rem] font-medium text-ink">
                {t("settings.diagnostics")}
              </span>
              <span
                role="status"
                className={`text-[0.6875rem] font-medium text-[var(--status-success-text)] transition-opacity duration-150 ${
                  copyStatus === "ok"
                    ? "opacity-100"
                    : copyStatus === "fail"
                      ? "opacity-100 text-[var(--status-error)]"
                      : "opacity-0 pointer-events-none"
                }`}
              >
                {copyMessage}
              </span>
            </div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t("settings.diagnosticsDesc")}
            </div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={onOpenLogs}
              className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable shrink-0"
            >
              <FolderOpen className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
              <span>{t("settings.openLogs")}</span>
            </button>

            <button
              type="button"
              onClick={() => void handleCopy()}
              className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable shrink-0"
            >
              {copyStatus === "ok" ? (
                <Check className="w-3.5 h-3.5 shrink-0 text-[var(--status-success)]" strokeWidth={2} />
              ) : (
                <Copy className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
              )}
              <span>{t("settings.copyReport")}</span>
            </button>

            <button
              type="button"
              onClick={() => void handleExport()}
              className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable shrink-0"
            >
              <Download className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
              <span>{t("settings.exportLogs")}</span>
            </button>
          </div>
        </div>

        {exportPath && (
          <div className="text-[0.6875rem] text-ink-muted font-mono truncate">
            {`${t("settings.exported")}: ${exportPath}`}
          </div>
        )}
      </div>

      {/* Reset All Defaults */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-3 flex items-center justify-between gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[0.8125rem] font-medium text-ink">
              {t("settings.resetTitle")}
            </span>
            {resetDone && (
              <span
                role="status"
                className="text-[0.6875rem] font-medium text-[var(--status-success-text)]"
              >
                {t("settings.resetDone")}
              </span>
            )}
          </div>
          <div className="text-[0.6875rem] text-ink-muted mt-0.5">
            {t("settings.resetDesc")}
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {confirmReset ? (
            <>
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleConfirmReset()}
                className="min-h-8 px-3 py-1 rounded-md bg-[var(--status-error)] text-white text-[0.75rem] font-medium cursor-pointer disabled:opacity-45 pressable shrink-0"
              >
                {t("settings.resetConfirm")}
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => setConfirmReset(false)}
                className="min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection text-[0.75rem] font-medium cursor-pointer disabled:opacity-45 pressable shrink-0"
              >
                {t("settings.resetCancel")}
              </button>
            </>
          ) : (
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setResetDone(false);
                setConfirmReset(true);
              }}
              className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink hover:text-[var(--status-error)] hover:bg-selection text-[0.75rem] font-medium cursor-pointer disabled:opacity-45 pressable shrink-0"
            >
              <RotateCcw className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
              <span>{t("settings.resetAction")}</span>
            </button>
          )}
        </div>
      </div>
    </section>
  );
}

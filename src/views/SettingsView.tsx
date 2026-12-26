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
  destroyOnClose: boolean;
  onSetDestroyOnClose: (enabled: boolean) => void;
}

const THEMES: { id: ThemeMode; labelKey: I18nKey }[] = [
  { id: "light", labelKey: "settings.theme.light" },
  { id: "dark", labelKey: "settings.theme.dark" },
  { id: "system", labelKey: "settings.theme.system" },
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
  destroyOnClose,
  onSetDestroyOnClose,
}: SettingsViewProps) {
  const zoomPct = Math.round(zoom * 100);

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
        <div className="flex flex-wrap items-center justify-between gap-3 py-3 border-b border-subtle">
          <div className="min-w-0">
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
        <div className="flex flex-wrap items-center justify-between gap-3 py-3 border-b border-subtle">
          <div className="min-w-0">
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
        <div className="flex flex-wrap items-center justify-between gap-3 py-3 border-b border-subtle">
          <div className="min-w-0">
            <div className="text-[0.8125rem] font-medium text-ink">{t("settings.zoom")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t("settings.zoomDesc")}</div>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              disabled={zoom <= ZOOM_MIN}
              onClick={onZoomOut}
              aria-label="Zoom out"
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
              aria-label="Zoom in"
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

        {/* Destroy-on-close tray toggle */}
        <div className="flex flex-wrap items-center justify-between gap-3 py-3">
          <div className="min-w-0">
            <label
              htmlFor="settings-destroy-on-close"
              className="text-[0.8125rem] font-medium text-ink cursor-pointer"
            >
              {t("settings.destroyOnClose")}
            </label>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {t("settings.destroyOnCloseDesc")}
            </div>
          </div>
          <button
            id="settings-destroy-on-close"
            type="button"
            role="switch"
            aria-checked={destroyOnClose}
            onClick={() => onSetDestroyOnClose(!destroyOnClose)}
            className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer transition-colors duration-150 ${
              destroyOnClose ? "bg-ink border-ink" : "bg-transparent border-control"
            }`}
          >
            <span
              aria-hidden="true"
              className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                destroyOnClose
                  ? "translate-x-[1rem] bg-panel"
                  : "translate-x-[0.125rem] bg-ink-muted"
              }`}
            />
          </button>
        </div>
      </div>
    </section>
  );
}

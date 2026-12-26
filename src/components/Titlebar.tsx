import { Minus, Search, Square, X } from "lucide-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "../api/g6";
import type { I18nKey } from "../i18n";

interface TitlebarProps {
  t: (key: I18nKey) => string;
  zoomPct: number;
  onResetZoom: () => void;
  onOpenPalette: () => void;
}

export function Titlebar({ t, zoomPct, onResetZoom, onOpenPalette }: TitlebarProps) {
  const handleMinimize = () => {
    if (isTauriRuntime()) {
      void getCurrentWindow().minimize();
    }
  };

  const handleToggleMaximize = () => {
    if (isTauriRuntime()) {
      void getCurrentWindow().toggleMaximize();
    }
  };

  const handleClose = () => {
    if (isTauriRuntime()) {
      void getCurrentWindow().close();
    }
  };

  return (
    <header
      data-tauri-drag-region
      className="flex items-center justify-between gap-3 min-h-[2.375rem] px-3 border-b border-hairline bg-window select-none shrink-0"
    >
      <div className="flex items-center gap-2 min-w-0" data-tauri-drag-region>
        <span
          aria-hidden="true"
          className="w-5 h-5 rounded-[5px] bg-ink text-panel inline-flex items-center justify-center text-[0.625rem] font-bold tracking-[-0.03em] shrink-0"
        >
          G6
        </span>
        <span className="text-[0.75rem] font-semibold text-ink truncate" data-tauri-drag-region>
          {t("app.name")}
        </span>
        <button
          type="button"
          onClick={onResetZoom}
          disabled={zoomPct === 100}
          title={t("settings.zoomReset")}
          style={{ WebkitAppRegion: "no-drag" } as React.CSSProperties}
          className="text-[0.6875rem] font-medium px-1.5 py-0.5 rounded border border-hairline bg-paper text-ink-muted tabular-nums shrink-0 enabled:hover:text-ink enabled:cursor-pointer disabled:cursor-default pressable"
        >
          {zoomPct}%
        </button>
      </div>

      <div
        className="flex items-center gap-1 shrink-0"
        style={{ WebkitAppRegion: "no-drag" } as React.CSSProperties}
      >
        <button
          type="button"
          onClick={onOpenPalette}
          aria-label={t("titlebar.commandPalette")}
          className="inline-flex items-center gap-1.5 h-7 px-2 rounded-md border border-hairline bg-paper text-ink-muted hover:text-ink hover:bg-selection text-[0.6875rem] font-medium cursor-pointer pressable mr-1"
        >
          <Search className="w-3 h-3 shrink-0" strokeWidth={1.75} />
          <kbd className="font-mono text-[0.625rem]">Ctrl K</kbd>
        </button>

        <button
          type="button"
          onClick={handleMinimize}
          aria-label={t("titlebar.minimize")}
          className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer pressable"
        >
          <Minus className="w-3.5 h-3.5" strokeWidth={1.75} />
        </button>
        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={t("titlebar.maximize")}
          className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer pressable"
        >
          <Square className="w-3 h-3" strokeWidth={1.75} />
        </button>
        <button
          type="button"
          onClick={handleClose}
          aria-label={t("titlebar.close")}
          className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer pressable"
        >
          <X className="w-3.5 h-3.5" strokeWidth={1.75} />
        </button>
      </div>
    </header>
  );
}

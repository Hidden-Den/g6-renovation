import { useEffect, useMemo, useRef, useState } from "react";
import { RefreshCw, Search, X } from "lucide-react";
import type { SbImportCandidate, SbImportKind, SbImportScanResult } from "../api/types";
import type { I18nKey } from "../i18n";

interface SbImportPanelProps {
  t: (key: I18nKey) => string;
  loading: boolean;
  importing: boolean;
  scanResult: SbImportScanResult | null;
  onScan: (customDir?: string) => void;
  onImport: (items: SbImportCandidate[]) => void;
  onClose: () => void;
}

interface SbImportDialogProps extends SbImportPanelProps {
  open: boolean;
}

type KindFilter = "all" | SbImportKind;

function summarizeCandidate(item: SbImportCandidate): string {
  if (item.kind === "sbx_profile" && item.sbx) {
    const parts: string[] = [];
    if (item.sbx.surroundEnabled) parts.push(`Surround ${item.sbx.surroundLevel}%`);
    if (item.sbx.crystalizerEnabled) parts.push(`Crystalizer ${item.sbx.crystalizerLevel}%`);
    if (item.sbx.bassEnabled) parts.push(`Bass ${item.sbx.bassLevel}%`);
    if (item.sbx.smartVolumeEnabled) parts.push(`Smart Vol ${item.sbx.smartVolumeLevel}%`);
    if (item.sbx.dialogPlusEnabled) parts.push(`Dialog+ ${item.sbx.dialogPlusLevel}%`);
    return parts.length > 0 ? parts.slice(0, 3).join(" · ") : "SBX";
  }
  if (item.kind === "eq_preset" && item.eq) {
    const peak = item.eq.bands.reduce((acc, v) => (Math.abs(v) > Math.abs(acc) ? v : acc), 0);
    const sign = peak > 0 ? "+" : "";
    return `Pre ${item.eq.preamp >= 0 ? "+" : ""}${item.eq.preamp.toFixed(1)} dB · Peak ${sign}${peak.toFixed(1)} dB`;
  }
  return "";
}

export function SbImportPanel({
  t,
  loading,
  importing,
  scanResult,
  onScan,
  onImport,
  onClose,
}: SbImportPanelProps) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<KindFilter>("all");
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [customDir, setCustomDir] = useState("");

  const items = scanResult?.items ?? [];

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return items.filter((item) => {
      if (filter !== "all" && item.kind !== filter) return false;
      if (!q) return true;
      return item.name.toLowerCase().includes(q);
    });
  }, [items, filter, query]);

  const toggleItem = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectVisible = () => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      filtered.forEach((item) => next.add(item.id));
      return next;
    });
  };

  const selectedItems = useMemo(
    () => items.filter((item) => selectedIds.has(item.id)),
    [items, selectedIds]
  );

  return (
    <div className="flex flex-col flex-1 min-h-0">

        {/* Source path + filter bar */}
        <div className="px-4 py-2.5 border-b border-subtle flex flex-col gap-2 shrink-0 bg-paper">
          {scanResult?.sourceDir && (
            <div className="flex items-center justify-between gap-2 text-[0.6875rem] text-ink-muted">
              <span className="font-mono truncate min-w-0" title={scanResult.sourceDir}>
                {scanResult.sourceDir}
              </span>
              <button
                type="button"
                disabled={loading}
                onClick={() => onScan(customDir || undefined)}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded border border-hairline bg-panel text-ink hover:bg-selection text-[0.6875rem] font-medium shrink-0 cursor-pointer disabled:opacity-50 pressable"
              >
                <RefreshCw className={`w-3 h-3 ${loading ? "animate-spin" : ""}`} />
                {t("import.rescan")}
              </button>
            </div>
          )}

          {items.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <div className="relative flex items-center flex-1 min-w-[10rem]">
                <Search className="w-3.5 h-3.5 text-ink-muted pointer-events-none absolute left-2.5" />
                <input
                  type="text"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={t("import.searchPlaceholder")}
                  aria-label={t("import.searchPlaceholder")}
                  className="w-full min-w-0 min-h-8 pl-8 pr-2.5 rounded-md border border-control bg-panel text-[0.75rem] text-ink placeholder:text-ink-muted"
                />
              </div>

              <div
                role="group"
                aria-label={t("import.filterGroup")}
                className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
              >
                {(
                  [
                    ["all", "import.filterAll"],
                    ["sbx_profile", "import.filterSbx"],
                    ["eq_preset", "import.filterEq"],
                  ] as const
                ).map(([id, key]) => (
                  <button
                    key={id}
                    type="button"
                    aria-pressed={filter === id}
                    onClick={() => setFilter(id)}
                    className={`min-h-7 px-2 py-0.5 rounded-[6px] text-[0.6875rem] font-medium cursor-pointer pressable ${
                      filter === id
                        ? "bg-ink text-panel"
                        : "bg-transparent text-ink-muted hover:text-ink"
                    }`}
                  >
                    {t(key)}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>

        {/* Body list or empty state */}
        <div className="g6-scroll flex-1 min-h-0 overflow-y-auto px-4 py-3">
          {loading ? (
            <div className="flex flex-col gap-2">
              {[0, 1, 2, 3].map((i) => (
                <div
                  key={i}
                  className="h-11 rounded-lg bg-paper border border-hairline animate-pulse"
                />
              ))}
            </div>
          ) : items.length === 0 ? (
            <div className="py-6 px-3 text-center flex flex-col items-center gap-3">
              <div>
                <div className="text-[0.8125rem] font-semibold text-ink">
                  {t("import.emptyTitle")}
                </div>
                <p className="text-[0.75rem] text-ink-muted mt-1 mb-0 max-w-sm">
                  {t("import.emptyDesc")}
                </p>
              </div>
              <div className="flex items-center gap-2 w-full max-w-md">
                <input
                  type="text"
                  value={customDir}
                  onChange={(e) => setCustomDir(e.target.value)}
                  placeholder={t("import.folderPlaceholder")}
                  aria-label={t("import.folderPlaceholder")}
                  className="flex-1 min-w-0 min-h-8 px-2.5 rounded-md border border-control bg-panel text-[0.75rem] text-ink placeholder:text-ink-muted"
                />
                <button
                  type="button"
                  onClick={() => onScan(customDir)}
                  className="min-h-8 px-3 rounded-md bg-ink text-panel text-[0.75rem] font-medium shrink-0 cursor-pointer pressable"
                >
                  {t("import.rescan")}
                </button>
              </div>
            </div>
          ) : filtered.length === 0 ? (
            <div className="py-8 text-center text-[0.75rem] text-ink-muted">
              {t("import.noMatches")}
            </div>
          ) : (
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between text-[0.6875rem] text-ink-muted pb-1">
                <span>{t("import.collisionHint")}</span>
                <div className="flex items-center gap-2 shrink-0">
                  <button
                    type="button"
                    onClick={selectVisible}
                    className="text-ink hover:underline cursor-pointer"
                  >
                    {t("import.selectAll")}
                  </button>
                  {selectedIds.size > 0 && (
                    <button
                      type="button"
                      onClick={() => setSelectedIds(new Set())}
                      className="text-ink-muted hover:text-ink cursor-pointer"
                    >
                      {t("import.clearSelection")}
                    </button>
                  )}
                </div>
              </div>

              {filtered.map((item) => {
                const checked = selectedIds.has(item.id);
                const summary = summarizeCandidate(item);
                return (
                  <label
                    key={item.id}
                    className={`flex items-center gap-3 min-h-11 px-3 py-2 rounded-lg border cursor-pointer transition-colors ${
                      checked
                        ? "border-ink bg-paper"
                        : "border-hairline bg-panel hover:bg-paper"
                    }`}
                  >
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() => toggleItem(item.id)}
                      className="w-4 h-4 shrink-0 cursor-pointer"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span className="text-[0.8125rem] font-medium text-ink truncate">
                          {item.name}
                        </span>
                        {item.isCustom && (
                          <span className="px-1.5 py-0.5 text-[0.625rem] font-medium rounded border border-hairline bg-window text-ink shrink-0">
                            {t("import.customBadge")}
                          </span>
                        )}
                      </div>
                      {summary && (
                        <div className="text-[0.6875rem] text-ink-muted tabular-nums truncate mt-0.5">
                          {summary}
                        </div>
                      )}
                    </div>
                    <span className="px-1.5 py-0.5 text-[0.625rem] font-semibold rounded border border-hairline bg-paper text-ink-muted shrink-0">
                      {item.kind === "sbx_profile" ? t("import.kindSbx") : t("import.kindEq")}
                    </span>
                  </label>
                );
              })}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-3 border-t border-subtle bg-paper shrink-0">
          <div className="text-[0.6875rem] text-ink-muted tabular-nums">
            {scanResult && scanResult.skippedFiles > 0
              ? `${t("import.skippedNote")}: ${scanResult.skippedFiles}`
              : ""}
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={onClose}
              className="min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable"
            >
              {t("import.close")}
            </button>
            <button
              type="button"
              disabled={selectedItems.length === 0 || importing}
              onClick={() => onImport(selectedItems)}
              className="inline-flex items-center gap-1.5 min-h-8 px-3.5 py-1 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed pressable"
            >
              <span>{t("import.confirm")}</span>
              {selectedItems.length > 0 && (
                <span className="px-1.5 py-0.25 rounded bg-panel/20 text-[0.6875rem] tabular-nums">
                  {selectedItems.length}
                </span>
              )}
            </button>
          </div>
        </div>
      </div>
  );
}

export function SbImportDialog(props: SbImportDialogProps) {
  const { t, open, onClose } = props;
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    else if (!open && dialog.open) dialog.close();
  }, [open]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || "closedBy" in HTMLDialogElement.prototype) return;
    const onClick = (event: MouseEvent) => {
      if (event.target !== dialog) return;
      const r = dialog.getBoundingClientRect();
      const inside =
        event.clientY >= r.top &&
        event.clientY <= r.bottom &&
        event.clientX >= r.left &&
        event.clientX <= r.right;
      if (!inside) dialog.close();
    };
    dialog.addEventListener("click", onClick);
    return () => dialog.removeEventListener("click", onClick);
  }, []);

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="sb-import-title"
      onClose={onClose}
      {...({ closedby: "any" } as Record<string, string>)}
      className="m-auto w-[min(38rem,calc(100vw-2rem))] max-h-[min(36rem,calc(100vh-2rem))] rounded-xl bg-panel border border-hairline p-0 text-ink backdrop:bg-black/45 backdrop:backdrop-blur-xs animate-surface-enter"
    >
      <div className="flex flex-col max-h-[min(36rem,calc(100vh-2rem))]">
        <div className="flex items-start justify-between gap-3 px-4 py-3 border-b border-subtle shrink-0">
          <div className="min-w-0">
            <h2 id="sb-import-title" className="text-[0.9375rem] font-semibold text-ink m-0 leading-[1.25]">
              {t("import.title")}
            </h2>
            <p className="text-[0.6875rem] text-ink-muted mt-0.5 mb-0">{t("import.subtitle")}</p>
          </div>
          <button
            type="button"
            aria-label={t("import.close")}
            onClick={onClose}
            className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer shrink-0 pressable"
          >
            <X className="w-4 h-4" strokeWidth={1.75} />
          </button>
        </div>
        <SbImportPanel {...props} />
      </div>
    </dialog>
  );
}

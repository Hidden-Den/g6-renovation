import { useEffect, useMemo, useRef, useState } from "react";
import { Pencil, Pin, PinOff, RotateCcw, Search, Trash2, Upload, X } from "lucide-react";
import type {
  AutoEqEntry,
  AutoEqFormFactor,
  OutputTarget,
  ProfileCategory,
  SbImportCandidate,
  SbImportScanResult,
  SoundProfile,
  TxtEqImportPreview,
} from "../api/types";
import type { I18nKey } from "../i18n";
import { MAX_TXT_IMPORT_BYTES } from "../lib/eqMath";
import { getProfileDisplayName } from "../lib/profileDisplay";
import { MiniEqCurve } from "./EqCurveChart";
import { SbImportPanel } from "./SbImportDialog";

export type CatalogTab = "curated" | "autoeq" | "sb" | "txt";

interface PresetCatalogDialogProps {
  t: (key: I18nKey) => string;
  open: boolean;
  initialTab: CatalogTab;
  hidConnected: boolean;
  busy: boolean;
  profiles: SoundProfile[];
  activeProfileId: string | null;
  currentOutput: OutputTarget;
  quickProfileIds: string[];
  deletedBuiltinCount: number;
  autoeqCatalog: AutoEqEntry[];
  sbLoading: boolean;
  sbImporting: boolean;
  sbScanResult: SbImportScanResult | null;
  onScanSb: (customDir?: string) => void;
  onImportSb: (items: SbImportCandidate[]) => void;
  onApplyProfile: (profileId: string) => void;
  onApplyAndPinProfile: (output: OutputTarget, profileId: string) => void;
  onDeleteProfile: (profileId: string) => void;
  onRenameProfile: (profileId: string, name: string) => void;
  onTogglePinProfile: (output: OutputTarget, profileId: string, pinned: boolean) => void;
  onRestoreBuiltinProfiles: () => void;
  onImportAutoeq: (entryId: string, applyNow: boolean) => void;
  onPreviewTxt: (name: string, content: string) => Promise<TxtEqImportPreview>;
  onImportTxt: (name: string, content: string, applyNow: boolean) => void;
  onClose: () => void;
}

const CAT_FILTERS: ("all" | ProfileCategory)[] = [
  "all",
  "gear",
  "genres",
  "gaming_cinema",
  "custom",
];

const FORM_FILTERS: ("all" | AutoEqFormFactor)[] = [
  "all",
  "open_back",
  "closed_back",
  "iem",
  "wireless",
];

function sourceLabel(t: (k: I18nKey) => string, src: string | null | undefined): string | null {
  if (src === "oratory1990") return t("catalog.source.oratory1990");
  if (src === "autoeq") return t("catalog.source.autoeq");
  if (src === "txt_import") return t("catalog.source.txt_import");
  if (src === "sb_command") return t("catalog.source.sb_command");
  return null;
}

export function PresetCatalogDialog({
  t,
  open,
  initialTab,
  hidConnected,
  busy,
  profiles,
  activeProfileId,
  currentOutput,
  quickProfileIds,
  deletedBuiltinCount,
  autoeqCatalog,
  sbLoading,
  sbImporting,
  sbScanResult,
  onScanSb,
  onImportSb,
  onApplyProfile,
  onApplyAndPinProfile,
  onDeleteProfile,
  onRenameProfile,
  onTogglePinProfile,
  onRestoreBuiltinProfiles,
  onImportAutoeq,
  onPreviewTxt,
  onImportTxt,
  onClose,
}: PresetCatalogDialogProps) {
  const applyDisabled = !hidConnected || busy;
  const dialogRef = useRef<HTMLDialogElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const pressedOutsideRef = useRef(false);

  const [tab, setTab] = useState<CatalogTab>(initialTab);
  const [presetQuery, setPresetQuery] = useState("");
  const [categoryFilter, setCategoryFilter] = useState<"all" | ProfileCategory>("all");
  const [autoeqQuery, setAutoeqQuery] = useState("");
  const [formFilter, setFormFilter] = useState<"all" | AutoEqFormFactor>("all");

  const [txtName, setTxtName] = useState("");
  const [txtContent, setTxtContent] = useState("");
  const [txtPreview, setTxtPreview] = useState<TxtEqImportPreview | null>(null);
  const [txtError, setTxtError] = useState<string | null>(null);
  const [txtParsing, setTxtParsing] = useState(false);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open) {
      setTab(initialTab);
      setPresetQuery("");
      setCategoryFilter("all");
      setAutoeqQuery("");
      setFormFilter("all");
      setTxtPreview(null);
      setTxtError(null);
      setRenamingId(null);
      setRenameDraft("");
      setConfirmDeleteId(null);
      if (!dialog.open) dialog.showModal();
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open, initialTab]);

  // Fallback light-dismiss for engines without native HTMLDialogElement.closedBy support
  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || "closedBy" in HTMLDialogElement.prototype) return;
    const isOutside = (e: PointerEvent) => {
      const r = dialog.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    const onDown = (e: PointerEvent) => {
      pressedOutsideRef.current = isOutside(e);
    };
    const onUp = (e: PointerEvent) => {
      if (pressedOutsideRef.current && isOutside(e)) dialog.close();
      pressedOutsideRef.current = false;
    };
    dialog.addEventListener("pointerdown", onDown);
    dialog.addEventListener("pointerup", onUp);
    return () => {
      dialog.removeEventListener("pointerdown", onDown);
      dialog.removeEventListener("pointerup", onUp);
    };
  }, []);

  const filteredProfiles = useMemo(() => {
    const q = presetQuery.trim().toLowerCase();
    return profiles.filter((p) => {
      if (categoryFilter !== "all" && p.category !== categoryFilter) return false;
      if (!q) return true;
      return (
        getProfileDisplayName(t, p).toLowerCase().includes(q) ||
        p.name.toLowerCase().includes(q)
      );
    });
  }, [profiles, categoryFilter, presetQuery, t]);

  const filteredAutoeq = useMemo(() => {
    const q = autoeqQuery.trim().toLowerCase();
    return autoeqCatalog.filter((e) => {
      if (formFilter !== "all" && e.formFactor !== formFilter) return false;
      if (!q) return true;
      return (
        e.name.toLowerCase().includes(q) ||
        e.brand.toLowerCase().includes(q) ||
        e.model.toLowerCase().includes(q)
      );
    });
  }, [autoeqCatalog, formFilter, autoeqQuery]);

  const runTxtPreview = async (name: string, content: string) => {
    if (!content.trim()) {
      setTxtPreview(null);
      setTxtError(null);
      return;
    }
    setTxtParsing(true);
    setTxtError(null);
    try {
      const preview = await onPreviewTxt(name || "AutoEQ Preset", content);
      setTxtPreview(preview);
    } catch (err) {
      setTxtPreview(null);
      setTxtError(
        typeof err === "object" && err !== null && "message" in err
          ? String((err as { message: unknown }).message)
          : String(err)
      );
    } finally {
      setTxtParsing(false);
    }
  };

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      if (file.size > MAX_TXT_IMPORT_BYTES) {
        setTxtPreview(null);
        setTxtError("EQ preset file exceeds 256 KiB limit");
        return;
      }
      const baseName = file.name.replace(/\.txt$/i, "");
      const text = await file.text();
      setTxtName(baseName);
      setTxtContent(text);
      void runTxtPreview(baseName, text);
    } catch (err) {
      setTxtPreview(null);
      setTxtError(err instanceof Error ? err.message : String(err));
    } finally {
      e.target.value = "";
    }
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="catalog-dialog-title"
      onClose={onClose}
      {...({ closedby: "any" } as Record<string, string>)}
      className="m-auto w-[min(42rem,calc(100vw-2rem))] max-h-[min(39rem,calc(100vh-2rem))] rounded-xl bg-panel border border-hairline p-0 text-ink backdrop:bg-black/45 backdrop:backdrop-blur-xs animate-surface-enter"
    >
      <div className="flex flex-col max-h-[min(39rem,calc(100vh-2rem))] rounded-xl overflow-hidden">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 px-4 py-3 border-b border-subtle shrink-0">
          <div className="min-w-0">
            <h2 id="catalog-dialog-title" className="text-[0.9375rem] font-semibold text-ink m-0 leading-[1.25]">
              {t("catalog.title")}
            </h2>
            <p className="text-[0.6875rem] text-ink-muted mt-0.5 mb-0">{t("catalog.subtitle")}</p>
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

        {/* Tab strip */}
        <div className="px-4 py-2 border-b border-subtle bg-paper shrink-0 overflow-x-auto">
          <div
            role="tablist"
            aria-label={t("catalog.tabsLabel")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
          >
            {(
              [
                ["curated", "catalog.tab.curated"],
                ["autoeq", "catalog.tab.autoeq"],
                ["sb", "catalog.tab.sb"],
                ["txt", "catalog.tab.txt"],
              ] as const
            ).map(([id, key]) => {
              const active = tab === id;
              return (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => setTab(id)}
                  className={`min-h-7 px-3 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer pressable ${
                    active
                      ? "bg-ink text-panel"
                      : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {t(key)}
                </button>
              );
            })}
          </div>
        </div>

        {/* Tab content */}
        {tab === "sb" ? (
          <SbImportPanel
            t={t}
            loading={sbLoading}
            importing={sbImporting}
            scanResult={sbScanResult}
            onScan={onScanSb}
            onImport={onImportSb}
            onClose={onClose}
          />
        ) : (
          <div className="flex flex-col flex-1 min-h-0">
            {tab === "curated" && (
              <>
                <div className="px-4 py-2.5 border-b border-subtle flex flex-col gap-2 shrink-0">
                  <div className="relative flex items-center">
                    <Search className="w-3.5 h-3.5 text-ink-muted pointer-events-none absolute left-2.5" />
                    <input
                      type="text"
                      autoFocus
                      value={presetQuery}
                      onChange={(e) => setPresetQuery(e.target.value)}
                      placeholder={t("catalog.searchPresets")}
                      aria-label={t("catalog.searchPresets")}
                      className="w-full min-w-0 min-h-8 pl-8 pr-2.5 rounded-md border border-control bg-panel text-[0.75rem] text-ink placeholder:text-ink-muted"
                    />
                  </div>
                  <div className="flex flex-wrap gap-1">
                    {CAT_FILTERS.map((cat) => {
                      const active = categoryFilter === cat;
                      return (
                        <button
                          key={cat}
                          type="button"
                          aria-pressed={active}
                          onClick={() => setCategoryFilter(cat)}
                          className={`min-h-6 px-2 py-0.5 rounded-md border text-[0.6875rem] font-medium cursor-pointer pressable ${
                            active
                              ? "bg-ink text-panel border-ink"
                              : "bg-panel text-ink-muted border-hairline hover:text-ink hover:bg-paper"
                          }`}
                        >
                          {t(`catalog.cat.${cat}` as I18nKey)}
                        </button>
                      );
                    })}
                  </div>
                </div>
                <div className="g6-scroll flex-1 min-h-0 overflow-y-auto px-4 py-3 flex flex-col gap-1.5">
                  {filteredProfiles.length === 0 ? (
                    <div className="py-8 text-center text-[0.75rem] text-ink-muted">
                      {t("catalog.noMatches")}
                    </div>
                  ) : (
                    filteredProfiles.map((prof) => {
                      const isActive = activeProfileId === prof.id;
                      const isPinned = quickProfileIds.includes(prof.id);
                      const isRenaming = renamingId === prof.id;
                      const isConfirmingDelete = confirmDeleteId === prof.id;
                      const src = sourceLabel(t, prof.source);
                      return (
                        <div
                          key={prof.id}
                          className={`flex items-center gap-2 min-h-12 px-2.5 py-2 rounded-lg border transition-colors ${
                            isActive ? "border-ink bg-paper" : "border-hairline bg-panel hover:bg-paper"
                          }`}
                        >
                          {isRenaming ? (
                            <form
                              onSubmit={(e) => {
                                e.preventDefault();
                                const trimmed = renameDraft.trim();
                                if (!trimmed) return;
                                onRenameProfile(prof.id, trimmed);
                                setRenamingId(null);
                                setRenameDraft("");
                              }}
                              onKeyDown={(e) => {
                                if (e.key === "Escape") {
                                  e.preventDefault();
                                  e.stopPropagation();
                                  setRenamingId(null);
                                  setRenameDraft("");
                                }
                              }}
                              className="flex items-center gap-2 flex-1 min-w-0"
                            >
                              <input
                                type="text"
                                autoFocus
                                value={renameDraft}
                                onChange={(e) => setRenameDraft(e.target.value)}
                                aria-label={t("sound.profileRename")}
                                className="flex-1 min-w-0 min-h-7 px-2 rounded-md border border-control bg-panel text-[0.75rem] text-ink"
                              />
                              <button
                                type="submit"
                                disabled={!renameDraft.trim()}
                                className="min-h-7 px-2.5 rounded-md bg-ink text-panel text-[0.6875rem] font-medium cursor-pointer disabled:opacity-45 shrink-0 pressable"
                              >
                                {t("sound.profileRenameConfirm")}
                              </button>
                              <button
                                type="button"
                                onClick={() => {
                                  setRenamingId(null);
                                  setRenameDraft("");
                                }}
                                className="min-h-7 px-2 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink text-[0.6875rem] font-medium cursor-pointer shrink-0 pressable"
                              >
                                {t("sound.profileCancel")}
                              </button>
                            </form>
                          ) : (
                            <>
                              <button
                                type="button"
                                disabled={applyDisabled}
                                onClick={() => {
                                  onApplyProfile(prof.id);
                                  onClose();
                                }}
                                className="flex items-center gap-3 flex-1 min-w-0 text-left bg-transparent border-0 p-0 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
                              >
                                <MiniEqCurve bands={prof.eq.bands} />
                                <div className="min-w-0 flex-1">
                                  <div className="flex items-center gap-1.5 min-w-0">
                                    <span className="text-[0.8125rem] font-medium text-ink truncate">
                                      {getProfileDisplayName(t, prof)}
                                    </span>
                                    {src && (
                                      <span className="px-1.5 py-0.25 text-[0.625rem] font-medium rounded border border-hairline bg-window text-ink-muted shrink-0">
                                        {src}
                                      </span>
                                    )}
                                  </div>
                                  <div className="text-[0.6875rem] text-ink-muted tabular-nums truncate mt-0.5">
                                    {`${t(`catalog.cat.${prof.category}` as I18nKey)} · Pre ${prof.eq.preamp > 0 ? "+" : ""}${prof.eq.preamp.toFixed(1)} dB`}
                                  </div>
                                </div>
                                <span
                                  className={`px-2 py-0.5 rounded text-[0.6875rem] font-medium shrink-0 ${
                                    isActive
                                      ? "bg-ink text-panel"
                                      : "text-ink-muted"
                                  }`}
                                >
                                  {isActive ? t("catalog.active") : t("catalog.apply")}
                                </span>
                              </button>

                              {isConfirmingDelete ? (
                                <div className="flex items-center gap-1 shrink-0">
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setConfirmDeleteId(null);
                                      onDeleteProfile(prof.id);
                                    }}
                                    className="min-h-7 px-2 rounded-md bg-[var(--status-error)] text-white text-[0.6875rem] font-medium cursor-pointer pressable"
                                  >
                                    {t("sound.profileConfirmDeleteYes")}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => setConfirmDeleteId(null)}
                                    className="min-h-7 px-2 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink text-[0.6875rem] font-medium cursor-pointer pressable"
                                  >
                                    {t("sound.profileCancel")}
                                  </button>
                                </div>
                              ) : (
                                <div className="flex items-center gap-0.5 shrink-0">
                                  <button
                                    type="button"
                                    aria-pressed={isPinned}
                                    aria-label={isPinned ? t("catalog.unpin") : t("catalog.pin")}
                                    title={isPinned ? t("catalog.unpin") : t("catalog.pin")}
                                    onClick={() => onTogglePinProfile(currentOutput, prof.id, !isPinned)}
                                    className={`w-7 h-7 inline-flex items-center justify-center rounded-md cursor-pointer shrink-0 pressable ${
                                      isPinned
                                        ? "bg-selection text-ink"
                                        : "text-ink-muted hover:text-ink hover:bg-selection"
                                    }`}
                                  >
                                    {isPinned ? (
                                      <PinOff className="w-3.5 h-3.5" strokeWidth={1.75} />
                                    ) : (
                                      <Pin className="w-3.5 h-3.5" strokeWidth={1.75} />
                                    )}
                                  </button>
                                  <button
                                    type="button"
                                    aria-label={t("sound.profileRename")}
                                    title={t("sound.profileRename")}
                                    onClick={() => {
                                      setConfirmDeleteId(null);
                                      setRenamingId(prof.id);
                                      setRenameDraft(getProfileDisplayName(t, prof));
                                    }}
                                    className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer shrink-0 pressable"
                                  >
                                    <Pencil className="w-3.5 h-3.5" strokeWidth={1.75} />
                                  </button>
                                  <button
                                    type="button"
                                    aria-label={t("sound.profileDelete")}
                                    title={t("sound.profileDelete")}
                                    onClick={() => {
                                      setRenamingId(null);
                                      setConfirmDeleteId(prof.id);
                                    }}
                                    className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-[var(--status-error)] hover:bg-selection cursor-pointer shrink-0 pressable"
                                  >
                                    <Trash2 className="w-3.5 h-3.5" strokeWidth={1.75} />
                                  </button>
                                </div>
                              )}
                            </>
                          )}
                        </div>
                      );
                    })
                  )}
                </div>
              </>
            )}

            {tab === "autoeq" && (
              <>
                <div className="px-4 py-2.5 border-b border-subtle flex flex-col gap-2 shrink-0">
                  <div className="relative flex items-center">
                    <Search className="w-3.5 h-3.5 text-ink-muted pointer-events-none absolute left-2.5" />
                    <input
                      type="text"
                      autoFocus
                      value={autoeqQuery}
                      onChange={(e) => setAutoeqQuery(e.target.value)}
                      placeholder={t("catalog.searchAutoeq")}
                      aria-label={t("catalog.searchAutoeq")}
                      className="w-full min-w-0 min-h-8 pl-8 pr-2.5 rounded-md border border-control bg-panel text-[0.75rem] text-ink placeholder:text-ink-muted"
                    />
                  </div>
                  <div className="flex flex-wrap gap-1">
                    {FORM_FILTERS.map((form) => {
                      const active = formFilter === form;
                      return (
                        <button
                          key={form}
                          type="button"
                          aria-pressed={active}
                          onClick={() => setFormFilter(form)}
                          className={`min-h-6 px-2 py-0.5 rounded-md border text-[0.6875rem] font-medium cursor-pointer pressable ${
                            active
                              ? "bg-ink text-panel border-ink"
                              : "bg-panel text-ink-muted border-hairline hover:text-ink hover:bg-paper"
                          }`}
                        >
                          {t(`catalog.form.${form}` as I18nKey)}
                        </button>
                      );
                    })}
                  </div>
                </div>
                <div className="g6-scroll flex-1 min-h-0 overflow-y-auto px-4 py-3 flex flex-col gap-1.5">
                  {filteredAutoeq.length === 0 ? (
                    <div className="py-8 text-center text-[0.75rem] text-ink-muted">
                      {t("catalog.noMatches")}
                    </div>
                  ) : (
                    filteredAutoeq.map((entry) => {
                      const existing = profiles.find(
                        (p) => p.name.trim().toLowerCase() === entry.name.trim().toLowerCase()
                      );
                      const isActiveExisting = existing && activeProfileId === existing.id;
                      return (
                        <div
                          key={entry.id}
                          className={`flex items-center gap-2.5 min-h-12 px-2.5 py-2 rounded-lg border transition-colors ${
                            isActiveExisting ? "border-ink bg-paper" : "border-hairline bg-panel hover:bg-paper"
                          }`}
                        >
                          <button
                            type="button"
                            disabled={applyDisabled}
                            onClick={() => {
                              if (existing) {
                                onApplyAndPinProfile(currentOutput, existing.id);
                              } else {
                                onImportAutoeq(entry.id, true);
                              }
                              onClose();
                            }}
                            className="flex items-center gap-3 flex-1 min-w-0 text-left bg-transparent border-0 p-0 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
                          >
                            <MiniEqCurve bands={entry.eq.bands} />
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <span className="text-[0.8125rem] font-medium text-ink truncate">
                                  {entry.name}
                                </span>
                                <span className="px-1.5 py-0.25 text-[0.625rem] font-medium rounded border border-hairline bg-window text-ink-muted shrink-0">
                                  {sourceLabel(t, entry.source) ?? entry.source}
                                </span>
                              </div>
                              <div className="text-[0.6875rem] text-ink-muted tabular-nums truncate mt-0.5">
                                {`${t(`catalog.form.${entry.formFactor}` as I18nKey)} · Pre ${entry.parametricEq.preamp.toFixed(1)} dB · ${entry.parametricEq.bands.length} PEQ`}
                              </div>
                            </div>
                          </button>
                          {existing ? (
                            <span
                              className={`px-2 py-0.5 rounded text-[0.6875rem] font-medium shrink-0 ${
                                isActiveExisting ? "bg-ink text-panel" : "text-ink-muted"
                              }`}
                            >
                              {isActiveExisting ? t("catalog.active") : t("catalog.added")}
                            </span>
                          ) : (
                            <button
                              type="button"
                              onClick={() => onImportAutoeq(entry.id, false)}
                              className="min-h-7 px-2.5 rounded-md border border-hairline bg-panel text-ink text-[0.6875rem] font-medium hover:bg-selection cursor-pointer shrink-0 pressable"
                            >
                              {t("catalog.add")}
                            </button>
                          )}
                        </div>
                      );
                    })
                  )}
                </div>
              </>
            )}

            {tab === "txt" && (
              <div className="g6-scroll flex-1 min-h-0 overflow-y-auto px-4 py-3 flex flex-col gap-3">
                <div>
                  <div className="text-[0.8125rem] font-semibold text-ink">{t("catalog.txtTitle")}</div>
                  <p className="text-[0.6875rem] text-ink-muted mt-0.5 mb-0">{t("catalog.txtDesc")}</p>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <input
                    ref={fileInputRef}
                    type="file"
                    accept=".txt,text/plain"
                    onChange={handleFileChange}
                    className="hidden"
                  />
                  <button
                    type="button"
                    onClick={() => fileInputRef.current?.click()}
                    className="inline-flex items-center gap-1.5 min-h-8 px-3 rounded-md border border-hairline bg-paper text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer shrink-0 pressable"
                  >
                    <Upload className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
                    <span>{t("catalog.txtChooseFile")}</span>
                  </button>
                  <input
                    type="text"
                    value={txtName}
                    onChange={(e) => setTxtName(e.target.value)}
                    placeholder={t("catalog.txtNamePlaceholder")}
                    aria-label={t("catalog.txtNamePlaceholder")}
                    className="flex-1 min-w-[10rem] min-h-8 px-2.5 rounded-md border border-control bg-panel text-[0.75rem] text-ink placeholder:text-ink-muted"
                  />
                </div>

                <textarea
                  rows={5}
                  value={txtContent}
                  onChange={(e) => {
                    setTxtContent(e.target.value);
                    setTxtPreview(null);
                    setTxtError(null);
                  }}
                  placeholder={t("catalog.txtPastePlaceholder")}
                  aria-label={t("catalog.txtPastePlaceholder")}
                  className="w-full p-2.5 rounded-md border border-control bg-panel text-[0.75rem] font-mono text-ink placeholder:text-ink-muted resize-y"
                />

                <div className="flex items-center justify-between gap-2">
                  <span className="text-[0.6875rem] text-ink-muted">{t("catalog.txtReadonly")}</span>
                  <button
                    type="button"
                    disabled={!txtContent.trim() || txtParsing}
                    onClick={() => void runTxtPreview(txtName, txtContent)}
                    className="min-h-8 px-3 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer disabled:opacity-45 pressable"
                  >
                    {t("catalog.txtParse")}
                  </button>
                </div>

                {txtError && (
                  <div
                    role="alert"
                    className="px-3 py-2 rounded-lg border border-[var(--status-error-border)] bg-[var(--status-error-bg)] text-[0.75rem] text-[var(--status-error)]"
                  >
                    {txtError}
                  </div>
                )}

                {txtPreview && (
                  <div className="flex flex-wrap items-center gap-3 p-3 rounded-lg border border-ink bg-paper">
                    <MiniEqCurve bands={txtPreview.eq.bands} />
                    <div className="min-w-0 flex-1">
                      <div className="text-[0.8125rem] font-semibold text-ink truncate">
                        {txtPreview.name}
                      </div>
                      <div className="text-[0.6875rem] text-ink-muted tabular-nums mt-0.5">
                        {`${txtPreview.format === "peq" ? t("catalog.txtFormatPeq") : t("catalog.txtFormatGeq")} · ${t("catalog.txtFilters")} ${txtPreview.filterCount} · Pre ${txtPreview.eq.preamp.toFixed(1)} dB`}
                      </div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        type="button"
                        onClick={() => {
                          onImportTxt(txtName || txtPreview.name, txtContent, false);
                          onClose();
                        }}
                        className="min-h-8 px-3 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable"
                      >
                        {t("catalog.add")}
                      </button>
                      <button
                        type="button"
                        disabled={applyDisabled}
                        onClick={() => {
                          onImportTxt(txtName || txtPreview.name, txtContent, true);
                          onClose();
                        }}
                        className="min-h-8 px-3.5 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable"
                      >
                        {t("catalog.addApply")}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )}

            <div className="flex items-center justify-between gap-2 px-4 py-2.5 border-t border-subtle bg-paper shrink-0">
              <div>
                {tab === "curated" && deletedBuiltinCount > 0 && (
                  <button
                    type="button"
                    onClick={onRestoreBuiltinProfiles}
                    className="inline-flex items-center gap-1.5 min-h-8 px-2.5 py-1 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection text-[0.75rem] font-medium cursor-pointer pressable"
                  >
                    <RotateCcw className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
                    <span>{t("catalog.restoreDefaults")}</span>
                  </button>
                )}
              </div>
              <button
                type="button"
                onClick={onClose}
                className="min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable"
              >
                {t("import.close")}
              </button>
            </div>
          </div>
        )}
      </div>
    </dialog>
  );
}

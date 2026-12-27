import { useEffect, useState } from "react";
import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";
import type {
  AppStateSnapshot,
  AutoProfileRule,
  HotkeyBindings,
  SoundProfile,
} from "../api/types";
import type { I18nKey } from "../i18n";

interface AutoProfilesViewProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  onSetEnabled: (enabled: boolean) => void;
  onAddRule: () => void;
  onEditRule: (rule: AutoProfileRule) => void;
  onToggleRule: (rule: AutoProfileRule, enabled: boolean) => void;
  onDeleteRule: (ruleId: string) => void;
  onMoveRule: (ruleId: string, delta: number) => void;
  onSetHotkeys: (bindings: HotkeyBindings) => void;
}

type HotkeyField = keyof HotkeyBindings;

function profileName(t: (k: I18nKey) => string, profiles: SoundProfile[], id: string | null): string | null {
  if (!id) return null;
  if (id === "music") return t("sound.profile.music");
  if (id === "gaming") return t("sound.profile.gaming");
  if (id === "movie") return t("sound.profile.movie");
  return profiles.find((p) => p.id === id)?.name ?? id;
}

function summarizeRule(t: (k: I18nKey) => string, profiles: SoundProfile[], rule: AutoProfileRule): string {
  const parts: string[] = [];
  const pName = profileName(t, profiles, rule.profileId);
  if (pName) parts.push(pName);
  if (rule.output === "headphones") parts.push(t("dock.headphones"));
  if (rule.output === "speakers") parts.push(t("dock.speakers"));
  if (rule.directMode === true) parts.push(`${t("dock.directMode")} ${t("auto.on")}`);
  if (rule.directMode === false) parts.push(`${t("dock.directMode")} ${t("auto.off")}`);
  parts.push(t(`auto.match.${rule.matchMode}` as I18nKey));
  return parts.join(" · ");
}

function formatKeyFromEvent(e: KeyboardEvent): { value?: string; error?: "modifier" } {
  const code = e.code;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Win");

  const isModOnly =
    code === "ControlLeft" ||
    code === "ControlRight" ||
    code === "AltLeft" ||
    code === "AltRight" ||
    code === "ShiftLeft" ||
    code === "ShiftRight" ||
    code === "MetaLeft" ||
    code === "MetaRight";
  if (isModOnly) return {};

  let keyLabel: string | null = null;
  if (code.startsWith("Key") && code.length === 4) {
    keyLabel = code.slice(3).toUpperCase();
  } else if (code.startsWith("Digit") && code.length === 6) {
    keyLabel = code.slice(5);
  } else if (/^F([1-9]|1[0-2])$/.test(code)) {
    keyLabel = code;
  } else if (code === "Space") {
    keyLabel = "Space";
  } else if (
    ["Insert", "Delete", "Home", "End", "PageUp", "PageDown", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(code)
  ) {
    keyLabel = code.replace("Arrow", "");
  }
  if (!keyLabel) return {};
  if (mods.length === 0) return { error: "modifier" };
  return { value: [...mods, keyLabel].join("+") };
}

export function AutoProfilesView({
  t,
  state,
  onSetEnabled,
  onAddRule,
  onEditRule,
  onToggleRule,
  onDeleteRule,
  onMoveRule,
  onSetHotkeys,
}: AutoProfilesViewProps) {
  const { autoprofiles, profiles, hotkeyErrors } = state;
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [recording, setRecording] = useState<HotkeyField | null>(null);
  const [hotkeyError, setHotkeyError] = useState<string | null>(null);

  useEffect(() => {
    if (!recording) return;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecording(null);
        setHotkeyError(null);
        return;
      }
      const parsed = formatKeyFromEvent(e);
      if (parsed.error === "modifier") {
        setHotkeyError(t("auto.hotkeyErrorModifier"));
        return;
      }
      if (!parsed.value) return;
      if (parsed.value.toLowerCase() === "ctrl+k") {
        setHotkeyError(t("auto.hotkeyErrorReserved"));
        return;
      }

      const others = (Object.entries(autoprofiles.hotkeys) as [HotkeyField, string][])
        .filter(([k]) => k !== recording)
        .map(([, v]) => v.toLowerCase());
      if (others.includes(parsed.value.toLowerCase())) {
        setHotkeyError(t("auto.hotkeyErrorDuplicate"));
        return;
      }

      onSetHotkeys({ ...autoprofiles.hotkeys, [recording]: parsed.value });
      setRecording(null);
      setHotkeyError(null);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recording, autoprofiles.hotkeys, onSetHotkeys, t]);

  const hotkeyRows: { field: HotkeyField; labelKey: I18nKey }[] = [
    { field: "toggleOutput", labelKey: "auto.hotkey.output" },
    { field: "toggleDirect", labelKey: "auto.hotkey.direct" },
    { field: "toggleMicMute", labelKey: "auto.hotkey.mic" },
  ];

  return (
    <section aria-labelledby="auto-heading" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h1 id="auto-heading" className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0">
            {t("auto.title")}
          </h1>
          <p className="text-[0.75rem] text-ink-muted mt-1 mb-0">{t("auto.subtitle")}</p>
        </div>

        <div className="flex items-center gap-3 shrink-0">
          <div className="flex items-center gap-2">
            <label
              htmlFor="auto-master-switch"
              className="text-[0.75rem] font-medium text-ink-soft cursor-pointer"
            >
              {t("auto.enabled")}
            </label>
            <button
              id="auto-master-switch"
              type="button"
              role="switch"
              aria-checked={autoprofiles.enabled}
              onClick={() => onSetEnabled(!autoprofiles.enabled)}
              className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer transition-colors duration-150 ${
                autoprofiles.enabled ? "bg-ink border-ink" : "bg-transparent border-control"
              }`}
            >
              <span
                aria-hidden="true"
                className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                  autoprofiles.enabled
                    ? "translate-x-[1rem] bg-panel"
                    : "translate-x-[0.125rem] bg-ink-muted"
                }`}
              />
            </button>
          </div>

          {autoprofiles.rules.length > 0 && (
            <button
              type="button"
              onClick={onAddRule}
              className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer shrink-0 pressable"
            >
              <Plus className="w-3.5 h-3.5 shrink-0" strokeWidth={2} />
              <span>{t("auto.addRule")}</span>
            </button>
          )}
        </div>
      </div>

      {/* Application Rules */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        <div className="py-2.5 border-b border-subtle flex flex-wrap items-baseline justify-between gap-2">
          <h2 className="text-[0.875rem] font-semibold text-ink m-0">{t("auto.rulesTitle")}</h2>
          <span className="text-[0.6875rem] text-ink-muted">{t("auto.rulesDesc")}</span>
        </div>

        {autoprofiles.rules.length === 0 ? (
          <div className="py-8 px-3 text-center flex flex-col items-center gap-2.5">
            <div className="text-[0.8125rem] font-medium text-ink">{t("auto.emptyTitle")}</div>
            <p className="text-[0.75rem] text-ink-muted m-0 max-w-sm">{t("auto.emptyDesc")}</p>
            <button
              type="button"
              onClick={onAddRule}
              className="mt-1 inline-flex items-center gap-1.5 min-h-8 px-3.5 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer pressable"
            >
              <Plus className="w-3.5 h-3.5 shrink-0" strokeWidth={2} />
              <span>{t("auto.addRule")}</span>
            </button>
          </div>
        ) : (
          autoprofiles.rules.map((rule, idx) => {
            const isLast = idx === autoprofiles.rules.length - 1;
            const confirming = confirmDeleteId === rule.id;
            return (
              <div
                key={rule.id}
                className={`flex flex-wrap items-center justify-between gap-2.5 py-2.5 ${
                  !isLast ? "border-b border-subtle" : ""
                } ${!autoprofiles.enabled || !rule.enabled ? "opacity-60" : ""}`}
              >
                <div className="flex items-center gap-2.5 min-w-0 flex-1">
                  <span className="w-5 h-5 inline-flex items-center justify-center rounded border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted tabular-nums shrink-0">
                    {idx + 1}
                  </span>
                  <button
                    type="button"
                    onClick={() => onEditRule(rule)}
                    className="min-w-0 flex-1 text-left bg-transparent border-0 p-0 cursor-pointer hover:opacity-80"
                  >
                    <div className="flex flex-wrap items-baseline gap-2 min-w-0">
                      <span className="text-[0.8125rem] font-medium text-ink font-mono truncate">
                        {rule.exeName}
                      </span>
                      {rule.name &&
                        rule.name.toLowerCase() !==
                          rule.exeName.replace(/\.exe$/i, "").toLowerCase() && (
                        <span className="text-[0.75rem] text-ink-muted truncate">{rule.name}</span>
                      )}
                    </div>
                    <div className="text-[0.6875rem] text-ink-muted truncate mt-0.5">
                      {summarizeRule(t, profiles, rule)}
                    </div>
                  </button>
                </div>

                {confirming ? (
                  <div className="flex items-center gap-1.5 shrink-0">
                    <span className="text-[0.6875rem] text-ink-muted">{t("auto.confirmDelete")}</span>
                    <button
                      type="button"
                      onClick={() => {
                        setConfirmDeleteId(null);
                        onDeleteRule(rule.id);
                      }}
                      className="min-h-7 px-2 rounded bg-[var(--status-error)] text-white text-[0.6875rem] font-medium cursor-pointer pressable"
                    >
                      {t("auto.delete")}
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirmDeleteId(null)}
                      className="min-h-7 px-2 rounded border border-hairline bg-panel text-ink text-[0.6875rem] font-medium cursor-pointer pressable"
                    >
                      {t("auto.cancel")}
                    </button>
                  </div>
                ) : (
                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      disabled={idx === 0}
                      aria-label={t("auto.moveUp")}
                      onClick={() => onMoveRule(rule.id, -1)}
                      className="w-7 h-7 inline-flex items-center justify-center rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed pressable"
                    >
                      <ArrowUp className="w-3.5 h-3.5" strokeWidth={1.75} />
                    </button>
                    <button
                      type="button"
                      disabled={isLast}
                      aria-label={t("auto.moveDown")}
                      onClick={() => onMoveRule(rule.id, 1)}
                      className="w-7 h-7 inline-flex items-center justify-center rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed pressable"
                    >
                      <ArrowDown className="w-3.5 h-3.5" strokeWidth={1.75} />
                    </button>
                    <button
                      type="button"
                      role="switch"
                      aria-label={rule.exeName}
                      aria-checked={rule.enabled}
                      onClick={() => onToggleRule(rule, !rule.enabled)}
                      className={`w-7 h-4 rounded-full border relative mx-1 shrink-0 cursor-pointer transition-colors duration-150 ${
                        rule.enabled ? "bg-ink border-ink" : "bg-transparent border-control"
                      }`}
                    >
                      <span
                        aria-hidden="true"
                        className={`block w-2.5 h-2.5 rounded-full transition-transform duration-150 ${
                          rule.enabled
                            ? "translate-x-[0.8125rem] bg-panel"
                            : "translate-x-[0.125rem] bg-ink-muted"
                        }`}
                      />
                    </button>
                    <button
                      type="button"
                      aria-label={t("auto.delete")}
                      onClick={() => setConfirmDeleteId(rule.id)}
                      className="w-7 h-7 inline-flex items-center justify-center rounded-md border border-hairline bg-panel text-ink-muted hover:text-[var(--status-error)] hover:bg-selection cursor-pointer pressable"
                    >
                      <Trash2 className="w-3.5 h-3.5" strokeWidth={1.75} />
                    </button>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Global Hotkeys */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        <div className="py-2.5 border-b border-subtle flex flex-wrap items-baseline justify-between gap-2">
          <h2 className="text-[0.875rem] font-semibold text-ink m-0">{t("auto.hotkeysTitle")}</h2>
          <span className="text-[0.6875rem] text-ink-muted">{t("auto.hotkeysDesc")}</span>
        </div>

        {(hotkeyError || hotkeyErrors.length > 0) && (
          <div
            role="status"
            className="my-2 px-3 py-2 rounded-lg border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.75rem] text-[var(--status-warn-text)]"
          >
            {hotkeyError ?? `${t("auto.hotkeyConflict")}: ${hotkeyErrors.join(" · ")}`}
          </div>
        )}

        {hotkeyRows.map((row, idx) => {
          const isRec = recording === row.field;
          const isLast = idx === hotkeyRows.length - 1;
          return (
            <div
              key={row.field}
              className={`flex flex-wrap items-center justify-between gap-3 py-3 ${
                !isLast ? "border-b border-subtle" : ""
              }`}
            >
              <span className="text-[0.8125rem] font-medium text-ink">{t(row.labelKey)}</span>
              <div className="flex items-center gap-2 shrink-0">
                <kbd className="px-2 py-0.5 rounded border border-hairline bg-panel text-[0.75rem] font-mono text-ink-soft tabular-nums">
                  {isRec ? t("auto.hotkeyRecording") : autoprofiles.hotkeys[row.field]}
                </kbd>
                <button
                  type="button"
                  onClick={() => {
                    setHotkeyError(null);
                    setRecording(isRec ? null : row.field);
                  }}
                  className={`min-h-7 px-2.5 py-1 rounded-md border text-[0.6875rem] font-medium cursor-pointer pressable ${
                    isRec
                      ? "bg-ink text-panel border-ink"
                      : "bg-panel text-ink-muted border-hairline hover:text-ink hover:bg-selection"
                  }`}
                >
                  {isRec ? t("auto.cancel") : t("auto.hotkeyEdit")}
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}

import type { AppStateSnapshot, NavTab, OutputTarget } from "../api/types";
import type { I18nKey } from "../i18n";
import { HardwareDock } from "./HardwareDock";

interface SidebarProps {
  t: (key: I18nKey) => string;
  width: number;
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  state: AppStateSnapshot;
  busy: boolean;
  onSetOutput: (target: OutputTarget) => void;
  onSetDirectMode: (enabled: boolean) => void;
  onSetVolume: (volume: number) => Promise<void> | void;
  onSetMute: (muted: boolean) => Promise<void> | void;
  onSetOpticalVolume: (db: number, muted?: boolean) => Promise<void> | void;
}

const NAV_ITEMS: { id: NavTab; labelKey: I18nKey }[] = [
  { id: "output", labelKey: "nav.output" },
  { id: "sound", labelKey: "nav.sound" },
  { id: "mixer", labelKey: "nav.mixer" },
  { id: "device", labelKey: "nav.device" },
  { id: "auto", labelKey: "nav.auto" },
  { id: "settings", labelKey: "nav.settings" },
];

export function Sidebar({
  t,
  width,
  activeTab,
  onSelectTab,
  state,
  busy,
  onSetOutput,
  onSetDirectMode,
  onSetVolume,
  onSetMute,
  onSetOpticalVolume,
}: SidebarProps) {
  return (
    <aside
      style={{ width: `${width}px` }}
      className="shrink-0 flex flex-col justify-between gap-2.5 px-2 py-0.5 min-h-0 overflow-hidden"
    >
      <nav aria-label={t("nav.main")} className="g6-scroll flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5">
        {NAV_ITEMS.map((item) => {
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              aria-current={active ? "page" : undefined}
              onClick={() => onSelectTab(item.id)}
              className={`w-full text-left min-h-8 px-2.5 py-1.5 rounded-[7px] text-[0.8125rem] font-medium flex items-center justify-between gap-2 cursor-pointer pressable ${
                active
                  ? "bg-selection text-ink"
                  : "bg-transparent text-ink-muted hover:text-ink hover:bg-paper"
              }`}
            >
              <span className="truncate">{t(item.labelKey)}</span>
            </button>
          );
        })}
      </nav>

      <HardwareDock
        t={t}
        state={state}
        busy={busy}
        onSetOutput={onSetOutput}
        onSetDirectMode={onSetDirectMode}
        onSetVolume={onSetVolume}
        onSetMute={onSetMute}
        onSetOpticalVolume={onSetOpticalVolume}
      />
    </aside>
  );
}

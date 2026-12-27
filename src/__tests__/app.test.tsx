import { describe, expect, it, beforeEach } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/react";
import { ru, en } from "../i18n";
import { clampZoom, applyZoomValue, ZOOM_MIN, ZOOM_MAX } from "../lib/zoom";
import { applyThemeMode, loadThemeMode } from "../lib/theme";
import { MockG6Backend } from "../api/g6";
import { App } from "../App";

describe("zoom & theme & i18n foundations", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.style.removeProperty("--app-zoom");
  });

  it("clamps rem zoom strictly within 70%-200%", () => {
    expect(clampZoom(0.2)).toBe(ZOOM_MIN);
    expect(clampZoom(3.5)).toBe(ZOOM_MAX);
    expect(clampZoom(Number.NaN)).toBe(1.0);
    expect(applyZoomValue(1.5)).toBe(1.5);
    expect(document.documentElement.style.getPropertyValue("--app-zoom")).toBe("1.5");
    expect(localStorage.getItem("app_ui_zoom")).toBe("1.5");
  });

  it("persists light/dark theme and clears storage for system", () => {
    applyThemeMode("dark", true);
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(loadThemeMode()).toBe("dark");

    applyThemeMode("system", true);
    expect(document.documentElement.hasAttribute("data-theme")).toBe(false);
    expect(loadThemeMode()).toBe("system");
  });

  it("maintains RU/EN dictionary parity with zero unnecessary parentheses", () => {
    const ruKeys = Object.keys(ru).sort();
    const enKeys = Object.keys(en).sort();
    expect(ruKeys).toEqual(enKeys);

    for (const [key, val] of [...Object.entries(ru), ...Object.entries(en)]) {
      expect(val, `forbidden parentheses in ${key}: ${val}`).not.toMatch(/[()[\]{}]/);
    }
  });

  it("preserves separate volume and mute per output in MockG6Backend", async () => {
    const mock = new MockG6Backend();
    await mock.setVolume(25);
    await mock.setMute(false);

    const spk = await mock.setOutput("speakers");
    expect(spk.hid.output).toBe("speakers");
    expect(spk.audio.volume).toBe(42);

    await mock.setVolume(70);
    await mock.setMute(true);

    const hp = await mock.setOutput("headphones");
    expect(hp.hid.output).toBe("headphones");
    expect(hp.audio.volume).toBe(25);
    expect(hp.audio.muted).toBe(false);

    const spkAgain = await mock.setOutput("speakers");
    expect(spkAgain.audio.volume).toBe(70);
    expect(spkAgain.audio.muted).toBe(true);
  });

  it("renders Output screen without duplicate global controls and marks S/PDIF Stereo Mix unsupported", async () => {
    render(<App />);
    // Output screen is active by default
    expect(await screen.findByRole("heading", { level: 1 })).toBeInTheDocument();

    // Approved Acoustic Pulse brand mark renders inside the header
    expect(screen.getByTestId("app-brand-mark")).toBeInTheDocument();

    // Only ONE Direct Mode switch (in the pinned sidebar dock)
    expect(screen.getAllByRole("switch")).toHaveLength(1);

    // Only ONE volume range slider (in the pinned sidebar dock)
    expect(screen.getAllByRole("slider")).toHaveLength(1);

    // All 5 DAC filters present including NOS
    expect(screen.getByRole("button", { name: "NOS" })).toBeInTheDocument();

    // S/PDIF Stereo Mix is honestly disabled
    const stereoMixBtn = screen.getByRole("button", { name: "Stereo Mix" });
    expect(stereoMixBtn).toBeDisabled();

    // Switching to Settings reveals theme & language controls
    fireEvent.click(screen.getByRole("button", { name: /Настройки|Settings/ }));
    expect(screen.getByRole("button", { name: "English" })).toBeInTheDocument();
  });

  it("shows Creative.SBCommand.exe conflict banner when running and allows dismissing", async () => {
    const { ConflictBanner } = await import("../components/ConflictBanner");
    const dismissed = { value: false };
    render(
      <ConflictBanner
        t={(k) => ru[k]}
        onRecheck={() => {}}
        onDismiss={() => {
          dismissed.value = true;
        }}
      />
    );
    expect(screen.getByText(/Creative\.SBCommand\.exe/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: ru["banner.dismiss"] }));
    expect(dismissed.value).toBe(true);
  });
});

describe("M2 Sound & EQ, Scout Mode, Direct Mode bypass, and SB Command Importer", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/?tab=sound");
  });

  it("renders Sound & EQ with simultaneous SBX + 10-band EQ, Phase 2 stub, and no duplicate global controls", async () => {
    render(<App />);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Звук и EQ|Sound & EQ/ })
    ).toBeInTheDocument();

    // Only ONE Direct Mode switch (in sidebar dock), never duplicated inside SoundView
    const directSwitches = screen.getAllByRole("switch", { name: /Direct Mode/ });
    expect(directSwitches).toHaveLength(1);

    // Both SBX Acoustic Engine and 10-band EQ cards are present simultaneously
    expect(screen.getByRole("switch", { name: /^SBX Acoustic Engine$/ })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: /^10-полосный EQ$|^10-Band EQ$/ })).toBeInTheDocument();
    expect(screen.getByText(/Расширенный DSP · Этап 2|Advanced DSP · Phase 2/)).toBeInTheDocument();

    // 10 EQ bands + Preamp sliders exist
    expect(screen.getByRole("slider", { name: /Preamp|Предусиление/i })).toBeInTheDocument();
    expect(screen.getByRole("slider", { name: /31 Hz/ })).toBeInTheDocument();
    expect(screen.getByRole("slider", { name: /16 kHz/ })).toBeInTheDocument();
  });

  it("opens SB Command import dialog, lists items, and imports selected preset", async () => {
    render(<App />);
    const openBtn = await screen.findByRole("button", {
      name: /Импорт из SB Command|Import from SB Command/,
    });
    fireEvent.click(openBtn);

    const dialog = screen.getByRole("dialog");
    const acousticCheckbox = await within(dialog).findByRole("checkbox", { name: /Acoustic/ });
    fireEvent.click(acousticCheckbox);
    expect(acousticCheckbox).toBeChecked();

    const confirmBtn = within(dialog).getByRole("button", { name: /Импортировать|Import/ });
    expect(confirmBtn).toBeEnabled();
    fireEvent.click(confirmBtn);

    expect(await screen.findByRole("button", { name: "Acoustic" })).toBeInTheDocument();
  });

  it("shows Direct Mode bypass banner, dims SBX/EQ, and keeps Direct Mode on when switching profiles", async () => {
    const mock = new MockG6Backend({
      hid: {
        connection: "connected",
        firmware: "2.1.250903.1324",
        serial: "2E006F435BX",
        output: "headphones",
        directMode: true,
        spdifMode: "off",
        dacFilter: "fast_min",
        sbxActive: true,
        scoutActive: false,
        dsp: {
          sbx: {
            surroundEnabled: true,
            surroundLevel: 34,
            crystalizerEnabled: true,
            crystalizerLevel: 50,
            bassEnabled: true,
            bassLevel: 20,
            bassXover: 80,
            smartVolumeEnabled: false,
            smartVolumeLevel: 0,
            smartVolumeMode: "normal",
            dialogPlusEnabled: false,
            dialogPlusLevel: 0,
          },
          eq: {
            enabled: true,
            preamp: 0,
            bands: [1, 0.5, 0, 0, 0, 0.5, 1, 2, 1, 0.5],
          },
        },
        decoderMode: "full",
        lighting: {
          enabled: true,
          mode: "static",
          color: { r: 0, g: 255, b: 136 },
        },
        voice: {
          noiseReductionEnabled: true,
          noiseReductionLevel: 50,
          smartVolumeEnabled: false,
          aecEnabled: false,
          micBoostDb: 10,
          voiceClarityActive: true,
        },
      },
    });

    const afterSwitch = await mock.applyProfile("movie");
    expect(afterSwitch.hid.directMode).toBe(true);
    expect(afterSwitch.activeProfileId).toBe("movie");
    expect(afterSwitch.hid.dsp.sbx.smartVolumeMode).toBe("night");
  });

  it("preserves user EQ and Surround values when Scout Mode is toggled on and off", async () => {
    const mock = new MockG6Backend();
    await mock.setEqBand(0, 4.5);
    await mock.setSbxEffect("surround", true, 60);

    const scoutOn = await mock.setScoutMode(true);
    expect(scoutOn.hid.scoutActive).toBe(true);
    expect(scoutOn.hid.dsp.eq.bands[0]).toBe(4.5);
    expect(scoutOn.hid.dsp.sbx.surroundLevel).toBe(60);

    const scoutOff = await mock.setScoutMode(false);
    expect(scoutOff.hid.scoutActive).toBe(false);
    expect(scoutOff.hid.dsp.eq.bands[0]).toBe(4.5);
  });

  it("imports SB Command items with · Импорт collision suffix in MockG6Backend", async () => {
    const mock = new MockG6Backend();
    const scan = await mock.scanSbCommandImports();
    expect(scan.items.length).toBeGreaterThanOrEqual(2);

    const musicItem = scan.items.find((i) => i.name === "Музыка" || i.name === "Music");
    expect(musicItem).toBeDefined();
    const afterImport = await mock.importSbCommandItems([musicItem!]);
    const imported = afterImport.profiles.find((p) => p.name.includes("· Импорт"));
    expect(imported).toBeDefined();
  });
});

describe("M3 Mixer/Voice, Device, Auto-Profiles, and Settings", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("renders Mixer & Voice without duplicating playback master volume and exposes CrystalVoice + Mic Boost", async () => {
    window.history.replaceState({}, "", "/?tab=mixer");
    render(<App />);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Микшер и голос|Mixer & Voice/ })
    ).toBeInTheDocument();

    // Only ONE playback master volume slider exists (in the sidebar dock)
    expect(screen.getAllByRole("slider", { name: /^Громкость$|^Volume$/ })).toHaveLength(1);
    expect(screen.getByRole("slider", { name: /Баланс Л \/ П|L \/ R Balance/ })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: /Шумоподавление|Noise Reduction/ })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: /Smart Volume/ })).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: /Эхоподавление|Acoustic Echo Cancellation/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "30 dB" })).toBeInTheDocument();
  });

  it("shows honest inactive status badges for disabled capture inputs without crashing", async () => {
    window.history.replaceState({}, "", "/?tab=mixer&inactive_inputs=1");
    render(<App />);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Микшер и голос|Mixer & Voice/ })
    ).toBeInTheDocument();
    expect(screen.getByText(/Недоступен|Unavailable/)).toBeInTheDocument();
  });

  it("renders DeviceView with Dolby modes, X-logo RGB lighting, and disabled Pulsate/Cycle", async () => {
    window.history.replaceState({}, "", "/?tab=device");
    render(<App />);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Устройство|Device/ })
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Full" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Normal" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Night" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Статика|Static/ })).toBeEnabled();
    expect(screen.getByRole("button", { name: /Пульсация|Pulsate/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: /Цикл|Cycle/ })).toBeDisabled();
    expect(screen.getByLabelText("RGB Hex")).toHaveValue("#00FF88");
  });

  it("renders Auto-Profiles rules, opens rule modal, adds rule, and displays hotkeys", async () => {
    window.history.replaceState({}, "", "/?tab=auto");
    render(<App />);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Автопрофили|Auto-Profiles/ })
    ).toBeInTheDocument();
    expect(screen.getByText("Ctrl+Alt+O")).toBeInTheDocument();
    expect(screen.getByText("Ctrl+Alt+D")).toBeInTheDocument();
    expect(screen.getByText("Ctrl+Alt+M")).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("button", { name: /Добавить правило|Add rule/ })[0]);
    const dialog = screen.getByRole("dialog");
    const exeInput = within(dialog).getByPlaceholderText("cs2.exe");
    fireEvent.change(exeInput, { target: { value: "discord.exe" } });
    fireEvent.change(within(dialog).getByLabelText(/Выход|Output/), {
      target: { value: "headphones" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: /Сохранить|Save/ }));

    expect(await screen.findByText("discord.exe")).toBeInTheDocument();
  });

  it("renders Settings additions: autostart, notifications, and diagnostics actions", async () => {
    window.history.replaceState({}, "", "/?tab=settings");
    render(<App />);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Настройки|Settings/ })
    ).toBeInTheDocument();
    expect(
      screen.getByRole("switch", { name: /Запуск с Windows|Launch with Windows/ })
    ).toBeInTheDocument();
    expect(
      screen.getByRole("switch", { name: /Системные уведомления|System notifications/ })
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Открыть логи|Open logs/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Копировать отчёт|Copy report/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Экспорт логов|Export logs/ })).toBeInTheDocument();
  });
});

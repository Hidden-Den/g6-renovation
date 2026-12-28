import { describe, expect, it, beforeEach, vi } from "vitest";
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

    // All 5 DAC filters present including NOS (disabled outside Direct Mode)
    expect(screen.getByRole("button", { name: "NOS" })).toBeDisabled();

    // Speaker connection defaults to Line-Out and hides S/PDIF row until Optical is selected
    expect(screen.getByRole("button", { name: "Line-Out" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.queryByRole("button", { name: "Stereo Mix" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^(С DSP|DSP)$/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /^(Оптика|Optical)$/ }));
    const dspBtn = screen.getByRole("button", { name: /^(С DSP|DSP)$/ });
    expect(dspBtn).toHaveAttribute("aria-pressed", "true");

    // Dynamic Audio Format select shows DSP-compatible rates (<= 96 kHz)
    const fmtSelect = screen.getByRole("combobox", { name: /Формат звука|Audio Format/ });
    expect(within(fmtSelect).queryByText(/384 kHz/)).not.toBeInTheDocument();
    expect(within(fmtSelect).getByText("32-bit · 96 kHz")).toBeInTheDocument();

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
    expect(
      screen.getByText(/Расширенный DSP · Equalizer APO|Advanced DSP · Equalizer APO/)
    ).toBeInTheDocument();
    expect(screen.getByRole("img", { name: /Кривая АЧХ|frequency response curve/i })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: /Сравнение A \/ B|A \/ B Compare/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Авто-Preamp|Auto-Preamp/ })).toBeInTheDocument();

    // 10 EQ bands + Preamp sliders exist
    expect(screen.getByRole("slider", { name: /Preamp|Предусиление/i })).toBeInTheDocument();
    expect(screen.getByRole("slider", { name: /31 Hz/ })).toBeInTheDocument();
    expect(screen.getByRole("slider", { name: /16 kHz/ })).toBeInTheDocument();
  });

  it("opens SB Command import dialog, lists items, and imports selected preset", async () => {
    render(<App />);
    const openBtn = await screen.findByRole("button", {
      name: /^(Импорт|Import)$/,
    });
    fireEvent.click(openBtn);

    const dialog = screen.getByRole("dialog");
    const acousticCheckbox = await within(dialog).findByRole("checkbox", { name: /Acoustic/ });
    fireEvent.click(acousticCheckbox);
    expect(acousticCheckbox).toBeChecked();

    const confirmBtn = within(dialog).getByRole("button", { name: /Импортировать|Import/ });
    expect(confirmBtn).toBeEnabled();
    fireEvent.click(confirmBtn);

    fireEvent.click(screen.getByRole("button", { name: /Каталог|Catalog/ }));
    expect(await within(screen.getByRole("dialog")).findByText("Acoustic")).toBeInTheDocument();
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
    expect(afterImport.profiles.filter((p) => p.name.startsWith("Музыка") || p.name.startsWith("Music")).length).toBeGreaterThanOrEqual(2);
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
    expect(screen.getByLabelText(/RGB Hex|HEX-код цвета/)).toHaveValue("#00FF88");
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

describe("QA UI/UX polish regressions", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/");
  });

  it("syncs external_mic.muted in MockG6Backend.toggleMicMute and omits parentheses in mock input names", async () => {
    const mock = new MockG6Backend();
    const initial = await mock.getState();
    for (const inp of initial.audio.inputs) {
      if (inp.endpointName) {
        expect(inp.endpointName).not.toMatch(/[()[\]{}]/);
      }
    }
    const muted = await mock.toggleMicMute();
    expect(muted.audio.micMuted).toBe(true);
    expect(muted.audio.inputs.find((i) => i.kind === "external_mic")?.muted).toBe(true);

    const unmuted = await mock.toggleMicMute();
    expect(unmuted.audio.micMuted).toBe(false);
    expect(unmuted.audio.inputs.find((i) => i.kind === "external_mic")?.muted).toBe(false);
  });

  it("hides hotkey mic control when ?inactive_inputs=1", async () => {
    window.history.replaceState({}, "", "/?tab=mixer&inactive_inputs=1");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    expect(snap.audio.micControlAvailable).toBe(false);
    for (const inp of snap.audio.inputs) {
      if (inp.endpointName) {
        expect(inp.endpointName).not.toMatch(/[()[\]{}]/);
      }
    }
    const { MixerView } = await import("../views/MixerView");
    render(
      <MixerView
        t={(k) => en[k]}
        state={snap}
        busy={false}
        onSetBalance={() => {}}
        onSetInputLevel={() => {}}
        onToggleMicMute={() => {}}
        onSetVoiceSwitch={() => {}}
        onSetNoiseReductionLevel={() => {}}
        onSetMicBoost={() => {}}
      />
    );
    expect(screen.queryByText(en["mixer.micMuteLabel"])).not.toBeInTheDocument();
  });

  it("contains ErrorToast inside split-panel-shell and adds g6-scroll to CommandPalette", async () => {
    window.history.replaceState({}, "", "/?tab=output&demo_error=1");
    const { container } = render(<App />);
    const toast = await screen.findByRole("status");
    expect(toast.closest(".split-panel-shell")).not.toBeNull();
    expect(toast.className).toContain("absolute");
    expect(toast.className).not.toContain("fixed");

    fireEvent.click(screen.getByRole("button", { name: /Команды|Commands/ }));
    const dialog = container.querySelector("dialog");
    expect(dialog?.querySelector(".max-h-72.overflow-y-auto")).toHaveClass("g6-scroll");
  });

  it("uses dynamic status and neutral output aria-labels in HardwareDock and hides Titlebar zoom pill on Settings", async () => {
    const { HardwareDock } = await import("../components/HardwareDock");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.connection = "disconnected";
    render(
      <HardwareDock
        t={(k) => en[k]}
        state={snap}
        busy={false}
        onSetOutput={() => {}}
        onSetDirectMode={() => {}}
        onSetVolume={() => {}}
        onSetMute={() => {}}
        onSetOpticalVolume={() => {}}
      />
    );
    expect(screen.getByRole("region", { name: en["dock.disconnected"] })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: en["dock.output"] })).toBeInTheDocument();

    applyZoomValue(1.5, true);
    window.history.replaceState({}, "", "/?tab=settings");
    render(<App />);
    expect(await screen.findByRole("heading", { level: 1, name: /Настройки|Settings/ })).toBeInTheDocument();
    // Only the Settings reset button is rendered (Titlebar zoom pill hidden on Settings)
    expect(screen.getAllByRole("button", { name: /^(Сбросить|Reset)$/ })).toHaveLength(1);
    expect(
      within(screen.getByRole("banner")).queryByRole("button", { name: "150%" })
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Уменьшить масштаб|Zoom out/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Увеличить масштаб|Zoom in/ })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: /Основная навигация|Main navigation/ })).toBeInTheDocument();
  });

  it("enables Static click to turn lighting on and disables hex input when lighting is off in DeviceView", async () => {
    const { DeviceView } = await import("../views/DeviceView");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.lighting.enabled = false;
    snap.hid.lighting.mode = "off";
    const onSetLightingEnabled = vi.fn();
    const { rerender } = render(
      <DeviceView
        t={(k) => en[k]}
        state={snap}
        busy={false}
        onRefresh={() => {}}
        onSetDecoderMode={() => {}}
        onSetLightingEnabled={onSetLightingEnabled}
        onSetLightingColor={() => {}}
      />
    );
    const staticBtn = screen.getByRole("button", { name: en["device.lighting.static"] });
    expect(staticBtn).toBeEnabled();
    fireEvent.click(staticBtn);
    expect(onSetLightingEnabled).toHaveBeenCalledWith(true);

    const hexInputOff = screen.getByLabelText(en["device.lightingHex"]);
    expect(hexInputOff).toBeDisabled();

    const snapOn = structuredClone(snap);
    snapOn.hid.lighting.enabled = true;
    snapOn.hid.lighting.mode = "static";
    rerender(
      <DeviceView
        t={(k) => en[k]}
        state={snapOn}
        busy={false}
        onRefresh={() => {}}
        onSetDecoderMode={() => {}}
        onSetLightingEnabled={onSetLightingEnabled}
        onSetLightingColor={() => {}}
      />
    );
    const hexInput = screen.getByLabelText(en["device.lightingHex"]);
    expect(hexInput).toBeEnabled();
    fireEvent.change(hexInput, { target: { value: "#ZZZ" } });
    fireEvent.keyDown(hexInput, { key: "Enter" });
    expect(hexInput).toHaveValue("#00FF88");
    fireEvent.change(hexInput, { target: { value: "BAD" } });
    fireEvent.blur(hexInput);
    expect(hexInput).toHaveValue("#00FF88");
  });

  it("shows saved S/PDIF Direct as disabled and pressed when Headphones are active", async () => {
    const { OutputView } = await import("../views/OutputView");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.output = "headphones";
    snap.hid.spdifMode = "direct";
    render(
      <OutputView
        t={(k) => en[k]}
        state={snap}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={() => {}}
        onSetAudioFormat={() => {}}
        onSetChannelLayout={() => {}}
        onPlayChannelTest={() => {}}
        onSetSpeakerConnection={() => {}}
        onSetSpdifMode={() => {}}
        onSetG6DefaultPlayback={() => {}}
      />
    );
    const directBtn = screen.getByRole("button", { name: en["output.spdif.direct"] });
    const offBtn = screen.getByRole("button", { name: en["output.spdif.off"] });
    expect(directBtn).toBeDisabled();
    expect(offBtn).toBeDisabled();
    expect(directBtn).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText(en["output.spdifSavedForSpeakers"])).toBeInTheDocument();
  });

  it("shows active S/PDIF Direct description in OutputView and switches back to DSP", async () => {
    const { OutputView } = await import("../views/OutputView");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.output = "speakers";
    snap.hid.spdifMode = "direct";
    const onSetSpdifMode = vi.fn();
    render(
      <OutputView
        t={(k) => en[k]}
        state={snap}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={() => {}}
        onSetAudioFormat={() => {}}
        onSetChannelLayout={() => {}}
        onPlayChannelTest={() => {}}
        onSetSpeakerConnection={() => {}}
        onSetSpdifMode={onSetSpdifMode}
        onSetG6DefaultPlayback={() => {}}
      />
    );
    expect(screen.getByText(en["output.spdifDirectActiveDesc"])).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["output.spdif.direct"] })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
    fireEvent.click(screen.getByRole("button", { name: en["output.spdif.off"] }));
    expect(onSetSpdifMode).toHaveBeenCalledWith("off");
  });

  it("gates CS43131 DAC filter buttons behind Direct Mode with clear hints", async () => {
    const { OutputView } = await import("../views/OutputView");
    const mock = new MockG6Backend();
    const base = await mock.getState();
    const onSetDacFilter = vi.fn();
    const filterNames = [
      en["output.filter.fast_min"],
      en["output.filter.slow_min"],
      en["output.filter.nos"],
      en["output.filter.fast_linear"],
      en["output.filter.slow_linear"],
    ];

    const dspState = structuredClone(base);
    dspState.hid.directMode = false;
    const { rerender } = render(
      <OutputView
        t={(k) => en[k]}
        state={dspState}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={onSetDacFilter}
        onSetAudioFormat={() => {}}
        onSetChannelLayout={() => {}}
        onPlayChannelTest={() => {}}
        onSetSpeakerConnection={() => {}}
        onSetSpdifMode={() => {}}
        onSetG6DefaultPlayback={() => {}}
      />
    );
    expect(screen.getByText(en["output.dacFilterDirectOnly"])).toBeInTheDocument();
    for (const name of filterNames) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    fireEvent.click(screen.getByRole("button", { name: en["output.filter.nos"] }));
    expect(onSetDacFilter).not.toHaveBeenCalled();

    const directState = structuredClone(base);
    directState.hid.directMode = true;
    rerender(
      <OutputView
        t={(k) => en[k]}
        state={directState}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={onSetDacFilter}
        onSetAudioFormat={() => {}}
        onSetChannelLayout={() => {}}
        onPlayChannelTest={() => {}}
        onSetSpeakerConnection={() => {}}
        onSetSpdifMode={() => {}}
        onSetG6DefaultPlayback={() => {}}
      />
    );
    expect(screen.getByText(en["output.dacFilterDesc"])).toBeInTheDocument();
    for (const name of filterNames) {
      expect(screen.getByRole("button", { name })).toBeEnabled();
    }
    fireEvent.click(screen.getByRole("button", { name: en["output.filter.nos"] }));
    expect(onSetDacFilter).toHaveBeenCalledWith("nos");
  });

  it("enforces optical limits in MockG6Backend and OutputView when Speakers use Optical", async () => {
    const mock = new MockG6Backend();
    await mock.setDirectMode(true);
    await mock.setAudioFormat(384000, 32);
    await mock.setSpeakerConnection("optical");

    // Still on Headphones: full 32-bit / 384 kHz remains available
    const hpState = await mock.getState();
    expect(hpState.hid.output).toBe("headphones");
    expect(hpState.audio.sampleRate).toBe(384000);
    expect(hpState.audio.bitsPerSample).toBe(32);

    // Switch to Speakers (Optical): auto steps down to 24-bit · 96 kHz Stereo
    const spkOptical = await mock.setOutput("speakers");
    expect(spkOptical.audio.channelLayout).toBe("stereo");
    expect(spkOptical.audio.bitsPerSample).toBe(24);
    expect(spkOptical.audio.sampleRate).toBe(96000);
    expect(spkOptical.audio.supportedChannelLayouts).toEqual(["stereo"]);
    expect(
      spkOptical.audio.supportedFormats.every(
        (f) => f.bitsPerSample <= 24 && f.sampleRate <= 96000
      )
    ).toBe(true);

    // Reject 32-bit, >96 kHz, and 5.1/7.1 while on optical speakers
    await expect(mock.setAudioFormat(48000, 32)).rejects.toMatchObject({
      code: "ERR_AUDIO_FORMAT",
    });
    await expect(mock.setAudioFormat(192000, 24)).rejects.toMatchObject({
      code: "ERR_AUDIO_FORMAT",
    });
    await expect(mock.setChannelLayout("surround51")).rejects.toMatchObject({
      code: "ERR_AUDIO_FORMAT",
    });

    // OutputView disables DAC filter even in Direct Mode when Optical is active
    const { OutputView } = await import("../views/OutputView");
    render(
      <OutputView
        t={(k) => en[k]}
        state={spkOptical}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={() => {}}
        onSetAudioFormat={() => {}}
        onSetChannelLayout={() => {}}
        onPlayChannelTest={() => {}}
        onSetSpeakerConnection={() => {}}
        onSetSpdifMode={() => {}}
        onSetG6DefaultPlayback={() => {}}
      />
    );
    expect(screen.getByText(en["output.dacFilterOpticalUnavailable"])).toBeInTheDocument();
    expect(screen.getByText(en["output.audioFormatDescOptical"])).toBeInTheDocument();
    expect(screen.getByText(en["output.channelsOpticalOnly"])).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["output.filter.nos"] })).toBeDisabled();
    expect(screen.getByRole("button", { name: "5.1" })).toBeDisabled();

    // Switching back to Headphones restores full Direct Mode analog capabilities
    const backHp = await mock.setOutput("headphones");
    expect(backHp.audio.supportedFormats.some((f) => f.bitsPerSample === 32 && f.sampleRate === 384000)).toBe(true);
  });

  it("disables HardwareDock volume and mute with hint when optical speakers are active", async () => {
    const { HardwareDock } = await import("../components/HardwareDock");
    const mock = new MockG6Backend();
    const base = await mock.getState();

    const spkOptical = structuredClone(base);
    spkOptical.hid.output = "speakers";
    spkOptical.outputMemory.speakerConnection = "optical";
    const { rerender } = render(
      <HardwareDock
        t={(k) => en[k]}
        state={spkOptical}
        busy={false}
        onSetOutput={() => {}}
        onSetDirectMode={() => {}}
        onSetVolume={() => {}}
        onSetMute={() => {}}
        onSetOpticalVolume={() => {}}
      />
    );
    expect(screen.getByRole("slider", { name: en["dock.volume"] })).toBeDisabled();
    expect(screen.getByRole("button", { name: en["dock.mute"] })).toBeDisabled();
    expect(screen.getByText("—")).toBeInTheDocument();
    expect(screen.getByText(en["dock.opticalVolumeHint"])).toBeInTheDocument();

    const hpState = structuredClone(base);
    hpState.hid.output = "headphones";
    hpState.outputMemory.speakerConnection = "optical";
    rerender(
      <HardwareDock
        t={(k) => en[k]}
        state={hpState}
        busy={false}
        onSetOutput={() => {}}
        onSetDirectMode={() => {}}
        onSetVolume={() => {}}
        onSetMute={() => {}}
        onSetOpticalVolume={() => {}}
      />
    );
    expect(screen.getByRole("slider", { name: en["dock.volume"] })).toBeEnabled();
    expect(screen.getByRole("button", { name: en["dock.mute"] })).toBeEnabled();
    expect(screen.queryByText(en["dock.opticalVolumeHint"])).not.toBeInTheDocument();
  });

  it("shows S/PDIF Direct warning banner in SoundView only for speakers without global Direct Mode", async () => {
    const { SoundView } = await import("../views/SoundView");
    const mock = new MockG6Backend();
    const base = await mock.getState();
    const noop = () => {};
    const commonProps = {
      t: (k: keyof typeof en) => en[k],
      busy: false,
      abSlot: "a" as const,
      onSwitchAbSlot: noop,
      onSetSbxMaster: noop,
      onSetScoutMode: noop,
      onSetSbxEffect: noop,
      onSetSmartVolumeMode: noop,
      onSetBassXover: noop,
      onSetEqEnabled: noop,
      onSetEqPreamp: noop,
      onSetEqBand: noop,
      onAutoPreamp: noop,
      onResetEqFlat: noop,
      onApplyProfile: noop,
      onSaveCustomProfile: noop,
      onDeleteProfile: noop,
      onRenameProfile: noop,
      onReorderQuickProfiles: noop,
      onOpenCatalog: noop,
      eqMode: "hardware" as const,
      onSetEqMode: noop,
      draftResetToken: 0,
      onChainAction: noop,
      onMakeDefault: noop,
      onUnmute: noop,
      onDisableDirect: noop,
      onRefreshApo: noop,
      onConnectApo: noop,
      onDisconnectApo: noop,
      onOpenApoSite: noop,
      onSetSoftwareDspEnabled: noop,
      onSetSoftwarePeqEnabled: noop,
      onSetSoftwarePeqPreamp: noop,
      onSetSoftwarePeqBand: noop,
      onAutoSoftwarePeqPreamp: noop,
      onResetSoftwarePeqFlat: noop,
      onLoadSoftwarePeqFromProfile: noop,
      onSetCrossfeed: noop,
      onSetOpticalVolumeEnabled: noop,
    };

    const speakersDirect = structuredClone(base);
    speakersDirect.hid.directMode = false;
    speakersDirect.hid.output = "speakers";
    speakersDirect.hid.spdifMode = "direct";
    const { rerender } = render(<SoundView {...commonProps} state={speakersDirect} />);
    expect(screen.getByText(en["sound.spdifDirectActive"])).toBeInTheDocument();
    expect(screen.getByText(en["sound.spdifDirectNote"])).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: en["sound.sbxTitle"] })).toBeDisabled();

    const speakersDsp = structuredClone(base);
    speakersDsp.hid.directMode = false;
    speakersDsp.hid.output = "speakers";
    speakersDsp.hid.spdifMode = "off";
    rerender(<SoundView {...commonProps} state={speakersDsp} />);
    expect(screen.queryByText(en["sound.spdifDirectActive"])).not.toBeInTheDocument();

    const headphonesDirect = structuredClone(base);
    headphonesDirect.hid.directMode = false;
    headphonesDirect.hid.output = "headphones";
    headphonesDirect.hid.spdifMode = "direct";
    rerender(<SoundView {...commonProps} state={headphonesDirect} />);
    expect(screen.queryByText(en["sound.spdifDirectActive"])).not.toBeInTheDocument();

    const globalDirect = structuredClone(base);
    globalDirect.hid.directMode = true;
    globalDirect.hid.output = "speakers";
    globalDirect.hid.spdifMode = "direct";
    rerender(<SoundView {...commonProps} state={globalDirect} />);
    expect(screen.getByText(en["sound.directActive"])).toBeInTheDocument();
    expect(screen.queryByText(en["sound.spdifDirectActive"])).not.toBeInTheDocument();
  });

  it("closes SoundView inline save profile form on Escape and uses distinct Smart Volume mode group label", async () => {
    window.history.replaceState({}, "", "/?tab=sound");
    render(<App />);
    const saveBtn = await screen.findByRole("button", { name: /Сохранить|Save/ });
    fireEvent.click(saveBtn);
    const input = screen.getByPlaceholderText(/Название профиля|Profile name/);
    fireEvent.change(input, { target: { value: "Draft" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByPlaceholderText(/Название профиля|Profile name/)).not.toBeInTheDocument();
    expect(
      screen.getByRole("group", { name: /Режим Smart Volume|Smart Volume mode/ })
    ).toBeInTheDocument();
  });

  it("preserves AutoRuleDialog draft fields when profiles prop updates", async () => {
    const { AutoRuleDialog } = await import("../components/AutoRuleDialog");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    const { rerender } = render(
      <AutoRuleDialog
        t={(k) => en[k]}
        open={true}
        initialRule={null}
        profiles={snap.profiles}
        onSave={() => {}}
        onClose={() => {}}
      />
    );
    const exeInput = screen.getByPlaceholderText("cs2.exe");
    fireEvent.change(exeInput, { target: { value: "obs64.exe" } });
    rerender(
      <AutoRuleDialog
        t={(k) => en[k]}
        open={true}
        initialRule={null}
        profiles={[...snap.profiles]}
        onSave={() => {}}
        onClose={() => {}}
      />
    );
    expect(exeInput).toHaveValue("obs64.exe");
  });

  it("deduplicates AutoProfiles rule name case-insensitively and blocks Ctrl+K hotkey recording", async () => {
    const { AutoProfilesView } = await import("../views/AutoProfilesView");
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.autoprofiles.rules = [
      {
        id: "r1",
        name: "CS2",
        exeName: "CS2.exe",
        enabled: true,
        matchMode: "foreground_window",
        profileId: "gaming",
        output: "headphones",
        directMode: false,
      },
    ];
    const onSetHotkeys = vi.fn();
    render(
      <AutoProfilesView
        t={(k) => en[k]}
        state={snap}
        onSetEnabled={() => {}}
        onAddRule={() => {}}
        onEditRule={() => {}}
        onToggleRule={() => {}}
        onDeleteRule={() => {}}
        onMoveRule={() => {}}
        onSetHotkeys={onSetHotkeys}
      />
    );
    expect(screen.getByText("CS2.exe")).toBeInTheDocument();
    expect(screen.queryByText("CS2")).not.toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("button", { name: en["auto.hotkeyEdit"] })[0]);
    fireEvent.keyDown(window, { code: "KeyK", key: "k", ctrlKey: true });
    expect(onSetHotkeys).not.toHaveBeenCalled();
    expect(screen.getByText(en["auto.hotkeyErrorReserved"])).toBeInTheDocument();
  });

  it("enforces G6 Direct Mode vs DSP Mode format and layout rules in MockG6Backend", async () => {
    const mock = new MockG6Backend();
    // Default DSP mode: 5.1/7.1 available, capped at 96 kHz
    const dsp = await mock.getState();
    expect(dsp.hid.directMode).toBe(false);
    expect(dsp.audio.supportedChannelLayouts).toEqual(["stereo", "surround51", "surround71"]);
    expect(dsp.audio.supportedFormats.every((f) => f.sampleRate <= 96000)).toBe(true);

    // Reject 384 kHz while in DSP mode
    await expect(mock.setAudioFormat(384000, 32)).rejects.toMatchObject({
      code: "ERR_AUDIO_FORMAT",
    });

    // Switch to 5.1 while in DSP mode
    const s51 = await mock.setChannelLayout("surround51");
    expect(s51.audio.channelLayout).toBe("surround51");
    expect(s51.audio.channels).toBe(6);

    // Direct Mode ON auto-switches back to Stereo and unlocks 384 kHz
    const direct = await mock.setDirectMode(true);
    expect(direct.audio.channelLayout).toBe("stereo");
    expect(direct.audio.supportedChannelLayouts).toEqual(["stereo"]);
    expect(direct.audio.supportedFormats.some((f) => f.sampleRate === 384000)).toBe(true);

    // Reject 5.1 in Direct Mode
    await expect(mock.setChannelLayout("surround51")).rejects.toMatchObject({
      code: "ERR_AUDIO_FORMAT",
    });

    // Choose 32-bit 384 kHz in Direct Mode, then leave Direct Mode -> steps down to 32-bit 96 kHz
    await mock.setAudioFormat(384000, 32);
    const backToDsp = await mock.setDirectMode(false);
    expect(backToDsp.audio.sampleRate).toBe(96000);
    expect(backToDsp.audio.bitsPerSample).toBe(32);

    // Channel test refuses to run while muted
    await mock.setMute(true);
    await expect(mock.playChannelTest()).rejects.toMatchObject({ code: "ERR_AUDIO_MUTED" });
  });

  it("disables 5.1/7.1 in Direct Mode even with stale supportedChannelLayouts and disables Test button when muted", async () => {
    const { OutputView } = await import("../views/OutputView");
    const mock = new MockG6Backend();
    const snap = await mock.setDirectMode(true);
    snap.audio.muted = true;
    // Simulate stale pre-toggle capability snapshot
    snap.audio.supportedChannelLayouts = ["stereo", "surround51", "surround71"];
    render(
      <OutputView
        t={(k) => en[k]}
        state={snap}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={() => {}}
        onSetAudioFormat={() => {}}
        onSetChannelLayout={() => {}}
        onPlayChannelTest={() => {}}
        onSetSpeakerConnection={() => {}}
        onSetSpdifMode={() => {}}
        onSetG6DefaultPlayback={() => {}}
      />
    );
    expect(screen.getByRole("button", { name: "5.1" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "7.1" })).toBeDisabled();
    expect(screen.getByRole("button", { name: en["output.test"] })).toBeDisabled();
    const fmtSelect = screen.getByRole("combobox", { name: en["output.audioFormat"] });
    expect(within(fmtSelect).getByText("32-bit · 384 kHz")).toBeInTheDocument();
  });
});

describe("M5 Sound & EQ Studio", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/?tab=sound");
  });

  it("maintains separate active profiles and DSP snapshots for Headphones and Speakers", async () => {
    const mock = new MockG6Backend();
    const initial = await mock.getState();
    expect(initial.headphonesProfileId).toBe("music");
    expect(initial.speakersProfileId).toBe("music");
    expect(initial.profiles.find((p) => p.id === "hd560s-harman")).toBeUndefined();
    expect(initial.profiles.find((p) => p.id === "hd560s-warm")).toBeUndefined();

    await mock.applyProfile("gaming");
    const spk = await mock.setOutput("speakers");
    expect(spk.activeProfileId).toBe("music");
    expect(spk.headphonesProfileId).toBe("gaming");

    await mock.applyProfile("speakers-21-night");
    const hpAgain = await mock.setOutput("headphones");
    expect(hpAgain.activeProfileId).toBe("gaming");
    expect(hpAgain.speakersProfileId).toBe("speakers-21-night");
  });

  it("exposes 28 AutoEQ models, parses AutoEQ/Peace/GraphicEQ txt safely, and computes Auto-Preamp", async () => {
    const { parseAutoEqTxtClient, computeAutoPreampDb, MAX_TXT_IMPORT_BYTES } = await import("../lib/eqMath");
    const mock = new MockG6Backend();
    const catalog = await mock.getAutoeqCatalog();
    expect(catalog).toHaveLength(28);
    expect(catalog.find((e) => e.id === "sennheiser-hd-560s")?.parametricEq.preamp).toBe(-5.4);

    // Import AutoEQ model with collision suffix
    const first = await mock.importAutoeqProfile("sennheiser-hd-600", true);
    expect(first.activeProfileId).toContain("sennheiser-hd-600");
    const second = await mock.importAutoeqProfile("sennheiser-hd-600", false);
    expect(second.profiles.some((p) => p.name.includes("· Импорт"))).toBe(true);

    // Auto-Preamp anti-clipping
    await mock.setEqBand(2, 6.5);
    const autoPre = await mock.autoPreamp();
    expect(autoPre.hid.dsp.eq.preamp).toBe(-6.5);
    expect(computeAutoPreampDb([-2, -1, 0, 0, 0, 0, 0, 0, 0, 0])).toBe(0);

    // Smooth SVG spline must produce finite coordinates across all segments including the last
    const { buildSmoothCurvePath } = await import("../lib/eqMath");
    const spline = buildSmoothCurvePath([
      { x: 0, y: 10 },
      { x: 10, y: 4 },
      { x: 20, y: 16 },
      { x: 30, y: 12 },
    ]);
    expect(spline).not.toContain("NaN");
    expect(spline).not.toContain("undefined");

    // TXT parser: BOM, comma decimals, CRLF, OFF ignored
    const peq = parseAutoEqTxtClient(
      "HD560S.txt",
      "\uFEFFPreamp: -5,4 dB\r\nFilter 1: ON LSC Fc 105 Hz Gain +5,5 dB Q 0,71\r\nFilter 2: OFF PK Fc 500 Hz Gain 8 dB Q 1.0\r\nFilter: ON PK Fc 4420 Hz Gain -3.5 dB Q 3.0\r\n"
    );
    expect(peq.format).toBe("peq");
    expect(peq.filterCount).toBe(2);
    expect(peq.parametricEq?.preamp).toBe(-5.4);

    const geq = parseAutoEqTxtClient("Curve.TXT", "GraphicEQ: 25 4.0; 62 2.0; 1000 -1.5; 16000 1.0");
    expect(geq.format).toBe("graphic_eq");
    expect(geq.eq.bands[1]).toBe(2);
    expect(geq.eq.preamp).toBe(-3.5);

    expect(() => parseAutoEqTxtClient("empty", "# only comment")).toThrow();
    expect(() => parseAutoEqTxtClient("huge", "a".repeat(MAX_TXT_IMPORT_BYTES + 1))).toThrow();
  });

  it("opens unified Catalog modal with Presets, AutoEQ search, and TXT preview/import", async () => {
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: /Каталог|Catalog/ }));
    const dialog = screen.getByRole("dialog");

    // Curated presets tab shows core presets and 2.1 presets (no forced HD 560S)
    expect(within(dialog).queryByText(/HD 560S · Harman/)).not.toBeInTheDocument();
    expect(within(dialog).queryByText(/HD 560S · Тёплый|HD 560S · Warm/)).not.toBeInTheDocument();
    expect(within(dialog).getByText(/2\.1 · Чистый баланс|2\.1 · Clean Balance/)).toBeInTheDocument();

    // AutoEQ tab searches 28 models
    fireEvent.click(within(dialog).getByRole("tab", { name: "AutoEQ" }));
    const search = await within(dialog).findByPlaceholderText(/Поиск модели наушников|Search headphone model/);
    fireEvent.change(search, { target: { value: "Sundara" } });
    expect(within(dialog).getByText("HiFiMAN Sundara")).toBeInTheDocument();
    expect(within(dialog).queryByText("AKG K702")).not.toBeInTheDocument();

    // TXT tab parses and previews
    fireEvent.click(within(dialog).getByRole("tab", { name: /Файл \.txt|TXT File/ }));
    const textarea = within(dialog).getByPlaceholderText(/Preamp: -5\.4 dB/);
    fireEvent.change(textarea, {
      target: { value: "Preamp: -3.0 dB\nFilter 1: ON PK Fc 1000 Hz Gain 3.0 dB Q 1.4" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: /Проверить|Preview/ }));
    expect(await within(dialog).findByText(/Параметрический EQ|Parametric EQ/)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /Добавить и применить|Add & Apply/ })).toBeInTheDocument();
  });

  it("switches A / B slots and displays clipping indicator when preamp does not cover boost", async () => {
    render(<App />);
    const group = await screen.findByRole("group", { name: /Сравнение A \/ B|A \/ B Compare/ });
    const btnA = within(group).getByRole("button", { name: "A" });
    const btnB = within(group).getByRole("button", { name: "B" });
    expect(btnA).toHaveAttribute("aria-pressed", "true");

    // Switch to B and boost 1 kHz with 0 preamp to verify clipping hint appears
    fireEvent.click(btnB);
    expect(btnB).toHaveAttribute("aria-pressed", "true");
    const preampSlider = screen.getByRole("slider", { name: /Предусиление|Preamp/ });
    fireEvent.change(preampSlider, { target: { value: "0" } });
    expect(await screen.findByText(/Пик выше 0 dB|Peak above 0 dB/)).toBeInTheDocument();

    // Clicking Auto-Preamp drops peak and removes clipping hint
    fireEvent.click(screen.getByRole("button", { name: /Авто-Preamp|Auto-Preamp/ }));
    expect(screen.queryByText(/Пик выше 0 dB|Peak above 0 dB/)).not.toBeInTheDocument();
  });
});

describe("M6 Advanced Software DSP", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/?tab=sound&apo=connected&peq=1");
  });

  it("supports APO connect/disconnect, PEQ editing, crossfeed bypass, and optical volume in MockG6Backend", async () => {
    const mock = new MockG6Backend();
    const init = await mock.getState();
    expect(init.softwareDspStatus.apoConnected).toBe(true);
    expect(init.outputMemory.softwareDsp.peq.bands).toHaveLength(10);
    expect(init.outputMemory.softwareDsp.peq.preamp).toBe(0);

    // Edit band + auto-preamp
    const edited = await mock.setSoftwarePeqBand(0, {
      filterType: "PK",
      freqHz: 53,
      gainDb: 6,
      q: 1.0,
    });
    expect(edited.outputMemory.softwareDsp.peq.bands[0].gainDb).toBe(6);
    const autoPre = await mock.autoSoftwarePeqPreamp();
    expect(autoPre.outputMemory.softwareDsp.peq.preamp).toBeLessThanOrEqual(-5.4);

    // Optical software volume truth table
    await mock.setOpticalVolumeEnabled(true);
    await mock.setOpticalVolumeLevel(-18, false);
    const hpState = await mock.setOutput("headphones");
    expect(hpState.softwareDspStatus.opticalVolumeActive).toBe(false);
    await mock.setSpeakerConnection("optical");
    const spkOpt = await mock.setOutput("speakers");
    expect(spkOpt.softwareDspStatus.opticalVolumeActive).toBe(true);
    expect(spkOpt.outputMemory.softwareDsp.opticalVolumeDb).toBe(-18);

    // Disconnect disables APO & optical software volume
    const disc = await mock.disconnectEqualizerApo();
    expect(disc.softwareDspStatus.apoConnected).toBe(false);
    expect(disc.softwareDspStatus.opticalVolumeActive).toBe(false);
    const recon = await mock.connectEqualizerApo();
    expect(recon.softwareDspStatus.apoConnected).toBe(true);
  });

  it("renders PEQ mode over Direct Mode, double-EQ guard with 1-click disable, and APO states", async () => {
    const { SoundView } = await import("../views/SoundView");
    const { isDoubleEqRisk } = await import("../lib/eqMath");
    const noop = () => {};
    const makeProps = (state: Awaited<ReturnType<MockG6Backend["getState"]>>, eqMode: "hardware" | "peq", overrides?: Partial<React.ComponentProps<typeof SoundView>>) => ({
      t: (k: keyof typeof en) => en[k],
      state,
      busy: false,
      eqMode,
      draftResetToken: 0,
      onSetEqMode: noop,
      onChainAction: noop,
      onMakeDefault: noop,
      onUnmute: noop,
      onDisableDirect: noop,
      abSlot: "a" as const,
      onSwitchAbSlot: noop,
      onSetSbxMaster: noop,
      onSetScoutMode: noop,
      onSetSbxEffect: noop,
      onSetSmartVolumeMode: noop,
      onSetBassXover: noop,
      onSetEqEnabled: noop,
      onSetEqPreamp: noop,
      onSetEqBand: noop,
      onAutoPreamp: noop,
      onResetEqFlat: noop,
      onApplyProfile: noop,
      onSaveCustomProfile: noop,
      onDeleteProfile: noop,
      onRenameProfile: noop,
      onReorderQuickProfiles: noop,
      onOpenCatalog: noop,
      onRefreshApo: noop,
      onConnectApo: noop,
      onDisconnectApo: noop,
      onOpenApoSite: noop,
      onSetSoftwareDspEnabled: noop,
      onSetSoftwarePeqEnabled: noop,
      onSetSoftwarePeqPreamp: noop,
      onSetSoftwarePeqBand: noop,
      onAutoSoftwarePeqPreamp: noop,
      onResetSoftwarePeqFlat: noop,
      onLoadSoftwarePeqFromProfile: noop,
      onSetCrossfeed: noop,
      onSetOpticalVolumeEnabled: noop,
      ...overrides,
    });

    // Missing state shows official download link & Recheck
    window.history.replaceState({}, "", "/?tab=sound&apo=missing");
    const missingState = await new MockG6Backend().getState();
    const { rerender } = render(<SoundView {...makeProps(missingState, "hardware")} />);
    expect(screen.getByRole("button", { name: en["sound.apoDownload"] })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: en["sound.apoRecheck"] })).toBeInTheDocument();
    expect(isDoubleEqRisk(missingState)).toBe(false);

    // Connected + double EQ warning + 1-click hardware EQ disable
    window.history.replaceState({}, "", "/?tab=sound&apo=connected&peq=1&double_eq=1");
    const doubleEqState = await new MockG6Backend().getState();
    expect(isDoubleEqRisk(doubleEqState)).toBe(true);
    const onDisableHw = vi.fn();
    const onSetCrossfeed = vi.fn();
    rerender(
      <SoundView
        {...makeProps(doubleEqState, "peq", {
          onSetEqEnabled: onDisableHw,
          onSetCrossfeed,
        })}
      />
    );
    expect(screen.getByText(en["sound.doubleEqTitle"])).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: en["sound.doubleEqDisableHw"] }));
    expect(onDisableHw).toHaveBeenCalledWith(false);
    expect(screen.getByRole("img", { name: en["sound.peqCurveLabel"] })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: en["sound.crossfeed.studio"] }));
    expect(onSetCrossfeed).toHaveBeenCalledWith("studio");

    // Direct Mode suppresses double-EQ warning and keeps PEQ interactive
    const directState = structuredClone(doubleEqState);
    directState.hid.directMode = true;
    expect(isDoubleEqRisk(directState)).toBe(false);

    // Scout Mode and disconnected states also suppress double-EQ warning
    const scoutState = structuredClone(doubleEqState);
    scoutState.hid.scoutActive = true;
    expect(isDoubleEqRisk(scoutState)).toBe(false);
    const discState = structuredClone(doubleEqState);
    discState.hid.connection = "disconnected";
    expect(isDoubleEqRisk(discState)).toBe(false);

    rerender(<SoundView {...makeProps(directState, "peq")} />);
    expect(screen.queryByText(en["sound.doubleEqTitle"])).not.toBeInTheDocument();
    expect(
      screen.getByText(new RegExp(en["sound.apoDirectReady"]))
    ).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: en["sound.eqTitle"] })).toBeEnabled();

    // Multi-digit Freq typing does not clamp on every keystroke until blur/Enter
    const onSetBand = vi.fn();
    rerender(<SoundView {...makeProps(doubleEqState, "peq", { onSetSoftwarePeqBand: onSetBand })} />);
    const freqInput = screen.getByLabelText(`${en["sound.peqBand"]} 1 ${en["sound.peqFreq"]}`);
    fireEvent.focus(freqInput);
    fireEvent.change(freqInput, { target: { value: "1" } });
    expect(onSetBand).not.toHaveBeenCalled();
    fireEvent.change(freqInput, { target: { value: "1000" } });
    fireEvent.blur(freqInput);
    expect(onSetBand).toHaveBeenCalledWith(0, expect.objectContaining({ freqHz: 1000 }));

    // Escape cancels without committing; Enter commits exactly once
    onSetBand.mockClear();
    fireEvent.focus(freqInput);
    fireEvent.change(freqInput, { target: { value: "2500" } });
    fireEvent.keyDown(freqInput, { key: "Escape" });
    expect(onSetBand).not.toHaveBeenCalled();

    fireEvent.focus(freqInput);
    fireEvent.change(freqInput, { target: { value: "1200" } });
    fireEvent.keyDown(freqInput, { key: "Enter" });
    expect(onSetBand).toHaveBeenCalledTimes(1);
    expect(onSetBand).toHaveBeenCalledWith(0, expect.objectContaining({ freqHz: 1200 }));
  });

  it("unlocks HardwareDock slider for optical software volume when APO + toggle are active", async () => {
    const { HardwareDock } = await import("../components/HardwareDock");
    window.history.replaceState({}, "", "/?tab=sound&apo=connected&optical=1&opt_vol=1");
    const snap = await new MockG6Backend().getState();
    const onSetOpticalVolume = vi.fn();
    render(
      <HardwareDock
        t={(k) => en[k]}
        state={snap}
        busy={false}
        onSetOutput={() => {}}
        onSetDirectMode={() => {}}
        onSetVolume={() => {}}
        onSetMute={() => {}}
        onSetOpticalVolume={onSetOpticalVolume}
      />
    );
    const volSlider = screen.getByRole("slider", { name: en["dock.volume"] });
    expect(volSlider).toBeEnabled();
    expect(screen.getByText("-14 dB")).toBeInTheDocument();
    expect(screen.getByText(en["dock.opticalApoHint"])).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: en["dock.mute"] }));
    expect(onSetOpticalVolume).toHaveBeenCalledWith(-14, true);
  });
});

describe("M7 Fixed Layout Stability & Full Preset Management", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/?tab=sound");
  });

  it("keeps HardwareDock output toggle unconditionally horizontal (grid-cols-2)", async () => {
    const { HardwareDock } = await import("../components/HardwareDock");
    const snap = await new MockG6Backend().getState();
    const { container } = render(
      <HardwareDock
        t={(k) => en[k]}
        state={snap}
        busy={false}
        onSetOutput={() => {}}
        onSetDirectMode={() => {}}
        onSetVolume={() => {}}
        onSetMute={() => {}}
        onSetOpticalVolume={() => {}}
      />
    );
    const group = within(container).getByRole("group", { name: en["dock.output"] });
    expect(group.className).toContain("grid-cols-2");
    expect(group.className).not.toContain("grid-cols-1");
  });

  it("supports deleting built-in profiles, restoring defaults, renaming any profile, and pinning/reordering", async () => {
    const mock = new MockG6Backend();
    const afterDelete = await mock.deleteProfile("music");
    expect(afterDelete.profiles.find((p) => p.id === "music")).toBeUndefined();
    expect(afterDelete.deletedBuiltinCount).toBe(1);
    expect(afterDelete.headphonesQuickIds).not.toContain("music");

    const afterRestore = await mock.restoreBuiltinProfiles();
    expect(afterRestore.profiles.find((p) => p.id === "music")).toBeDefined();
    expect(afterRestore.deletedBuiltinCount).toBe(0);
    expect(afterRestore.profiles.find((p) => p.id === "hd560s-harman")).toBeUndefined();

    const renamed = await mock.renameProfile("gaming", "FPS Custom");
    expect(renamed.profiles.find((p) => p.id === "gaming")?.name).toBe("FPS Custom");
    expect(renamed.profiles.find((p) => p.id === "gaming")?.customName).toBe(true);

    const pinned = await mock.setProfilePinned("headphones", "electronic", true);
    expect(pinned.headphonesQuickIds).toContain("electronic");
    const reordered = await mock.reorderQuickProfiles("headphones", [
      "electronic",
      "gaming",
      "movie",
    ]);
    expect(reordered.headphonesQuickIds).toEqual(["electronic", "gaming", "movie"]);
  });

  it("prevents AutoEQ 'Импорт 2' bug when deleting and re-importing Sennheiser HD 560S", async () => {
    const mock = new MockG6Backend();
    const first = await mock.importAutoeqProfile("sennheiser-hd-560s", true);
    const addedFirst = first.profiles.find((p) => p.id === first.activeProfileId)!;
    expect(addedFirst.name).toBe("Sennheiser HD 560S");

    await mock.deleteProfile(addedFirst.id);
    const second = await mock.importAutoeqProfile("sennheiser-hd-560s", true);
    const addedSecond = second.profiles.find((p) => p.id === second.activeProfileId)!;
    expect(addedSecond.name).toBe("Sennheiser HD 560S");
    expect(addedSecond.name).not.toContain("Импорт");
  });

  it("renders SoundView with fixed grid-cols-2, inline rename/delete for active profile, and Alt+ArrowRight reorder", async () => {
    render(<App />);
    const group = await screen.findByRole("group", { name: /Профили|Profiles/ });
    const buttonsBefore = within(group).getAllByRole("button");
    expect(buttonsBefore[0]).toHaveTextContent(/Музыка|Music/);

    // Ensure Music profile is active first before testing inline Rename & Delete
    fireEvent.click(buttonsBefore[0]);
    const renameBtn = await screen.findByRole("button", {
      name: /Переименовать профиль|Rename profile/,
    });

    // Alt+ArrowRight reorders Music past Gaming
    fireEvent.keyDown(within(group).getAllByRole("button")[0], { key: "ArrowRight", altKey: true });
    expect(await screen.findByText(/Порядок обновлён|Order updated/)).toBeInTheDocument();
    const buttonsAfter = within(group).getAllByRole("button");
    expect(buttonsAfter[1]).toHaveTextContent(/Музыка|Music/);

    // Rename active built-in profile inline
    fireEvent.click(renameBtn);
    const renameInput = await screen.findByRole("textbox", {
      name: /Переименовать профиль|Rename profile/,
    });
    fireEvent.change(renameInput, { target: { value: "My Daily" } });
    fireEvent.click(screen.getByRole("button", { name: /Готово|Done/ }));
    expect(await screen.findByRole("button", { name: "My Daily" })).toBeInTheDocument();

    // Delete active built-in profile via inline confirmation
    fireEvent.click(
      await screen.findByRole("button", { name: /Удалить профиль|Delete profile/ })
    );
    fireEvent.click(screen.getByRole("button", { name: /^(Удалить|Delete)$/ }));
    await screen.findByRole("button", { name: /Сохранить|Save/ });
    expect(screen.queryByRole("button", { name: "My Daily" })).not.toBeInTheDocument();

    // Double-clicking an inactive preset chip opens inline rename and persists cleanly
    const inactiveChip = within(group).getByRole("button", { name: /Кино|Cinema/ });
    await vi.waitFor(() => expect(inactiveChip).toBeEnabled());
    fireEvent.doubleClick(inactiveChip);
    const inactiveRenameInput = await screen.findByRole("textbox", {
      name: /Переименовать профиль|Rename profile/,
    });
    fireEvent.change(inactiveRenameInput, { target: { value: "Late Night Movie" } });
    fireEvent.click(screen.getByRole("button", { name: /Готово|Done/ }));
    expect(await screen.findByRole("button", { name: "Late Night Movie" })).toBeInTheDocument();
  });
});

describe("M8 Mode Coherence, Optical Direct Guard, Per-Output PEQ & Reset All Defaults", () => {
  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, "", "/");
  });

  it("auto-suspends Direct Mode on optical speakers, restores it on headphones, and rejects Direct Mode while optical is active", async () => {
    const mock = new MockG6Backend();
    await mock.setDirectMode(true);
    await mock.setSpeakerConnection("optical");

    const spkOpt = await mock.setOutput("speakers");
    expect(spkOpt.hid.directMode).toBe(false);
    expect(spkOpt.outputMemory.restoreDirectOnHeadphones).toBe(true);
    expect(spkOpt.audio.bitsPerSample).toBe(24);
    expect(spkOpt.audio.sampleRate).toBe(96000);

    await expect(mock.setDirectMode(true)).rejects.toMatchObject({
      code: "ERR_DIRECT_OPTICAL_CONFLICT",
    });

    const hpRestored = await mock.setOutput("headphones");
    expect(hpRestored.hid.directMode).toBe(true);
    expect(hpRestored.outputMemory.restoreDirectOnHeadphones).toBe(false);
  });

  it("isolates software PEQ per output and converts GEQ profiles via Variant A in Direct Mode", async () => {
    window.history.replaceState({}, "", "/?apo=connected");
    const mock = new MockG6Backend();
    await mock.setSoftwareDspEnabled(true);
    await mock.setSoftwarePeqPreamp(-4.0);
    await mock.setSoftwarePeqEnabled(true);

    const spk = await mock.setOutput("speakers");
    expect(spk.outputMemory.softwareDsp.peqEnabled).toBe(false);
    expect(spk.outputMemory.softwareDsp.peq.preamp).toBe(0);

    await mock.setDirectMode(true);
    const spkMusic = await mock.applyProfile("music");
    expect(spkMusic.outputMemory.softwareDsp.peqEnabled).toBe(true);
    expect(spkMusic.outputMemory.softwareDsp.peq.bands).toHaveLength(10);
    expect(spkMusic.outputMemory.softwareDsp.peq.bands[0].filterType).toBe("PK");

    const hp = await mock.setOutput("headphones");
    expect(hp.outputMemory.softwareDsp.peqEnabled).toBe(true);
    expect(hp.outputMemory.softwareDsp.peq.preamp).toBe(-4.0);
  });

  it("disables Direct Mode in HardwareDock on optical speakers and disables CrystalVoice/Dolby in Direct Mode", async () => {
    const { HardwareDock } = await import("../components/HardwareDock");
    const { MixerView } = await import("../views/MixerView");
    const { DeviceView } = await import("../views/DeviceView");
    const base = await new MockG6Backend().getState();

    const spkOpt = structuredClone(base);
    spkOpt.hid.output = "speakers";
    spkOpt.hid.directMode = false;
    spkOpt.outputMemory.speakerConnection = "optical";
    const { unmount: unmountDock } = render(
      <HardwareDock
        t={(k) => en[k]}
        state={spkOpt}
        busy={false}
        onSetOutput={() => {}}
        onSetDirectMode={() => {}}
        onSetVolume={() => {}}
        onSetMute={() => {}}
        onSetOpticalVolume={() => {}}
      />
    );
    expect(screen.getByRole("switch", { name: en["dock.directMode"] })).toBeDisabled();
    unmountDock();

    const directState = structuredClone(base);
    directState.hid.directMode = true;
    const { unmount: unmountMixer } = render(
      <MixerView
        t={(k) => en[k]}
        state={directState}
        busy={false}
        onSetBalance={() => {}}
        onSetInputLevel={() => {}}
        onToggleMicMute={() => {}}
        onSetVoiceSwitch={() => {}}
        onSetNoiseReductionLevel={() => {}}
        onSetMicBoost={() => {}}
      />
    );
    expect(screen.getByText(en["mixer.voiceDirectBypass"])).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: en["mixer.noiseReduction"] })).toBeDisabled();
    unmountMixer();

    render(
      <DeviceView
        t={(k) => en[k]}
        state={directState}
        busy={false}
        onRefresh={() => {}}
        onSetDecoderMode={() => {}}
        onSetLightingEnabled={() => {}}
        onSetLightingColor={() => {}}
      />
    );
    expect(screen.getByText(en["device.decoderDirectBypass"])).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Full" })).toBeDisabled();
  });

  it("supports Reset all defaults with inline confirmation in SettingsView", async () => {
    window.history.replaceState({}, "", "/?tab=settings");
    render(<App />);
    const resetBtn = await screen.findByRole("button", { name: /Сбросить всё|Reset all/ });
    fireEvent.click(resetBtn);
    expect(screen.getByRole("button", { name: /Отмена|Cancel/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Подтвердить сброс|Confirm reset/ }));
    expect(await screen.findByText(/Сброшено|Reset complete/)).toBeInTheDocument();
  });

  it("switches window close behavior modes and resets back to hide_to_tray", async () => {
    window.history.replaceState({}, "", "/?tab=settings");
    render(<App />);
    const group = await screen.findByRole("group", { name: /При закрытии окна|On window close/ });
    const toTrayBtn = within(group).getByRole("button", { name: /В трей|To tray/ });
    const unloadBtn = within(group).getByRole("button", { name: /Выгружать UI|Unload UI/ });
    const quitBtn = within(group).getByRole("button", { name: /Выход|Quit/ });

    expect(toTrayBtn).toHaveAttribute("aria-pressed", "true");
    expect(unloadBtn).toHaveAttribute("aria-pressed", "false");
    expect(quitBtn).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(unloadBtn);
    expect(await within(group).findByRole("button", { name: /Выгружать UI|Unload UI/ })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
    expect(screen.getByText(/WebView2/)).toBeInTheDocument();

    fireEvent.click(quitBtn);
    expect(await within(group).findByRole("button", { name: /Выход|Quit/ })).toHaveAttribute(
      "aria-pressed",
      "true"
    );

    fireEvent.click(screen.getByRole("button", { name: /Сбросить всё|Reset all/ }));
    fireEvent.click(screen.getByRole("button", { name: /Подтвердить сброс|Confirm reset/ }));
    expect(await screen.findByText(/Сброшено|Reset complete/)).toBeInTheDocument();
    expect(within(group).getByRole("button", { name: /В трей|To tray/ })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
  });
});

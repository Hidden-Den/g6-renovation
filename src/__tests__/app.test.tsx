import { describe, expect, it, beforeEach } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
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

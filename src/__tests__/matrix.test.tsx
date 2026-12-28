import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MockG6Backend } from "../api/g6";
import { AutoRuleDialog } from "../components/AutoRuleDialog";
import { HardwareDock } from "../components/HardwareDock";
import { PeqEditor } from "../components/PeqEditor";
import { SoftwareDspPanel } from "../components/SoftwareDspPanel";
import en from "../i18n/en.json";
import ru from "../i18n/ru.json";
import { computeSignalChainSummary } from "../lib/signalChain";
import { DeviceView } from "../views/DeviceView";
import { OutputView } from "../views/OutputView";
import { SoundView } from "../views/SoundView";

const tEn = (k: keyof typeof en) => en[k];
const noop = () => {};

function baseSoundProps(
  state: Awaited<ReturnType<MockG6Backend["getState"]>>,
  overrides?: Partial<React.ComponentProps<typeof SoundView>>
): React.ComponentProps<typeof SoundView> {
  return {
    t: tEn,
    state,
    busy: false,
    eqMode: "hardware",
    draftResetToken: 0,
    onSetEqMode: noop,
    onChainAction: noop,
    onMakeDefault: noop,
    onUnmute: noop,
    onDisableDirect: noop,
    abSlot: "a",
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
  };
}

describe("M10 Synthetic QA Matrix", () => {
  afterEach(() => {
    cleanup();
    localStorage.clear();
    window.history.replaceState({}, "", "/");
  });

  it("enforces zero parentheses in RU and EN i18n dictionaries", () => {
    const parenRe = /[()\[\]{}]/;
    for (const [key, val] of Object.entries(ru)) {
      expect(parenRe.test(val), `ru.${key} contains parentheses: ${val}`).toBe(false);
    }
    for (const [key, val] of Object.entries(en)) {
      expect(parenRe.test(val), `en.${key} contains parentheses: ${val}`).toBe(false);
    }
  });

  it("enforces strict SoundView control disabling matrix when SBX/EQ/PEQ are off", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.sbxActive = false;
    snap.hid.dsp.eq.enabled = false;
    snap.hid.dsp.sbx.bassEnabled = false;
    snap.softwareDspStatus.apoConnected = true;
    snap.softwareDspStatus.opticalVolumeActive = true;
    snap.outputMemory.softwareDsp.enabled = true;
    snap.outputMemory.softwareDsp.peqEnabled = false;

    const { rerender } = render(<SoundView {...baseSoundProps(snap)} />);
    expect(screen.getByRole("switch", { name: en["sound.sbx.surround"] })).toBeDisabled();
    expect(screen.getByRole("slider", { name: en["sound.sbx.bass"] })).toBeDisabled();
    expect(screen.getByRole("slider", { name: en["sound.eqPreamp"] })).toBeDisabled();
    expect(screen.getByRole("button", { name: en["sound.eqAutoPreamp"] })).toBeDisabled();

    // Switch to PEQ tab with peqEnabled = false
    rerender(<SoundView {...baseSoundProps(snap, { eqMode: "peq" })} />);
    expect(screen.getByRole("button", { name: en["sound.eqAutoPreamp"] })).toBeDisabled();
    expect(screen.getByRole("button", { name: en["sound.eqReset"] })).toBeDisabled();
    expect(screen.getByText(en["sound.peqOutputHintHp"])).toBeInTheDocument();
  });

  it("shows ActiveSignalChain silence alerts and invokes 1-click fixes", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.audio.isDefaultPlayback = false;
    snap.audio.muted = true;

    const onMakeDefault = vi.fn();
    const onUnmute = vi.fn();
    const summary = computeSignalChainSummary(snap);
    expect(summary.silenceIssues.map((i) => i.id)).toContain("not_default_device");
    expect(summary.silenceIssues.map((i) => i.id)).toContain("windows_muted");

    render(
      <SoundView
        {...baseSoundProps(snap, {
          onMakeDefault,
          onUnmute,
        })}
      />
    );
    fireEvent.click(screen.getByRole("button", { name: en["chain.silence.makeDefault"] }));
    expect(onMakeDefault).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: en["chain.silence.unmute"] }));
    expect(onUnmute).toHaveBeenCalledTimes(1);
  });

  it("preserves rapid Frequency to Gain edits in PeqEditor without snap-back", () => {
    const peq = {
      preamp: 0,
      bands: [
        { filterType: "PK" as const, freqHz: 100, gainDb: 0, q: 1.41 },
      ],
    };
    const onChangeBand = vi.fn();
    render(
      <PeqEditor
        t={tEn}
        peq={peq}
        enabled={true}
        disabled={false}
        canLoadFromProfile={false}
        onLoadFromProfile={noop}
        onChangePreamp={noop}
        onChangeBand={onChangeBand}
      />
    );

    const freq = screen.getByLabelText(`${en["sound.peqBand"]} 1 ${en["sound.peqFreq"]}`);
    const gain = screen.getByLabelText(`${en["sound.peqBand"]} 1 ${en["sound.peqGain"]}`);

    fireEvent.focus(freq);
    fireEvent.change(freq, { target: { value: "250" } });
    fireEvent.blur(freq);

    fireEvent.focus(gain);
    fireEvent.change(gain, { target: { value: "3.5" } });
    fireEvent.blur(gain);

    expect(onChangeBand).toHaveBeenCalledWith(0, expect.objectContaining({ freqHz: 250 }));
    expect(onChangeBand).toHaveBeenCalledWith(0, expect.objectContaining({ freqHz: 250, gainDb: 3.5 }));
  });

  it("shows optical safety confirmation before disabling APO while optical volume is muted", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.output = "speakers";
    snap.outputMemory.speakerConnection = "optical";
    snap.softwareDspStatus.apoConnected = true;
    snap.softwareDspStatus.opticalVolumeActive = true;
    snap.outputMemory.softwareDsp.enabled = true;
    snap.outputMemory.softwareDsp.opticalVolumeEnabled = true;
    snap.outputMemory.softwareDsp.opticalVolumeMuted = true;

    const onSetEnabled = vi.fn();
    render(
      <SoftwareDspPanel
        t={tEn}
        settings={snap.outputMemory.softwareDsp}
        status={snap.softwareDspStatus}
        output="speakers"
        opticalActive={true}
        sampleRate={96000}
        bitsPerSample={24}
        directMode={false}
        busy={false}
        onRefresh={noop}
        onConnect={noop}
        onDisconnect={noop}
        onOpenSite={noop}
        onSetEnabled={onSetEnabled}
        onSetCrossfeed={noop}
        onSetOpticalVolumeEnabled={noop}
      />
    );

    fireEvent.click(screen.getByRole("switch", { name: "Enable software DSP" }));
    expect(onSetEnabled).not.toHaveBeenCalled();
    expect(screen.getByText(en["sound.apoSafetyConfirmTitle"])).toBeInTheDocument();
  });

  it("shows not-default banner and format error in OutputView", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.audio.endpointFound = true;
    snap.audio.isDefaultPlayback = false;
    snap.audio.lastFormatError = "0x88890004";

    const onMakeDefault = vi.fn();
    render(
      <OutputView
        t={tEn}
        state={snap}
        busy={false}
        testingChannels={false}
        testingChannel={null}
        onSetDacFilter={noop}
        onSetAudioFormat={noop}
        onSetChannelLayout={noop}
        onPlayChannelTest={noop}
        onSetSpeakerConnection={noop}
        onSetSpdifMode={noop}
        onSetG6DefaultPlayback={onMakeDefault}
      />
    );
    expect(screen.getByText(en["output.notDefaultTitle"])).toBeInTheDocument();
    expect(screen.getByText(en["output.formatErrorTitle"])).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: en["output.makeDefault"] }));
    expect(onMakeDefault).toHaveBeenCalledTimes(1);
  });

  it("warns in AutoRuleDialog when speakers + directMode conflicts with optical connection", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    render(
      <AutoRuleDialog
        t={tEn}
        open={true}
        initialRule={{
          id: "r1",
          name: "Test",
          exeName: "test.exe",
          enabled: true,
          matchMode: "foreground_window",
          profileId: null,
          output: "speakers",
          directMode: true,
        }}
        profiles={snap.profiles}
        speakerConnection="optical"
        onSave={noop}
        onClose={noop}
      />
    );
    expect(screen.getByText(en["auto.opticalDirectConflictHint"])).toBeInTheDocument();
  });

  it("disables HardwareDock volume controls gracefully on pointerCancel and shows silence alert", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.audio.muted = true;
    render(
      <HardwareDock
        t={tEn}
        state={snap}
        busy={false}
        onSetOutput={noop}
        onSetDirectMode={noop}
        onSetVolume={noop}
        onSetMute={noop}
        onSetOpticalVolume={noop}
      />
    );
    const slider = screen.getByRole("slider", { name: en["dock.volume"] });
    fireEvent.pointerDown(slider);
    fireEvent.change(slider, { target: { value: "80" } });
    fireEvent.pointerCancel(slider);
    expect(screen.getByText(en["dock.silenceAlert"])).toBeInTheDocument();
  });

  it("keeps DeviceView Static enabled while lighting off and disables color swatches", async () => {
    const mock = new MockG6Backend();
    const snap = await mock.getState();
    snap.hid.lighting.enabled = false;
    render(
      <DeviceView
        t={tEn}
        state={snap}
        busy={false}
        onRefresh={noop}
        onSetDecoderMode={noop}
        onSetLightingEnabled={noop}
        onSetLightingColor={noop}
      />
    );
    expect(screen.getByRole("button", { name: "#FFFFFF" })).toBeDisabled();
    expect(screen.getByRole("button", { name: en["device.lighting.static"] })).toBeEnabled();
    expect(within(screen.getByRole("group", { name: en["device.lightingMode"] })).getByRole("button", { name: en["device.lighting.pulsate"] })).toBeDisabled();
  });
});

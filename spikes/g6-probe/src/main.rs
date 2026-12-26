use clap::{Parser, Subcommand, ValueEnum};
use g6_probe::dsp_probe::probe_sbx_and_eq;
use g6_probe::hid_transport::{G6HidDevice, HidApiTransport, TransportError};
use g6_probe::win_audio::run_audio_probe;
use g6_probe::protocol::{
    build_dac_filter_packets, build_dac_filter_read, build_decoder_mode_packets,
    build_device_flags_read, build_direct_mode_packets, build_dsp_write_and_read,
    build_firmware_read, build_global_mode_packets, build_global_mode_read,
    build_lighting_color_packets, build_lighting_enabled_packets, build_lighting_reads,
    build_mic_boost_packets, build_mic_boost_read, build_output_packets, build_output_read,
    build_spdif_packets, format_hex, parse_input_events, parse_input_report, DacFilter,
    DecoderMode, InputEvent, MicSwitch, OutputTarget, SpdifOutMode, DSP_FAMILY_RECORDING,
    FLAG_DIRECT_MODE, FLAG_SPDIF_OUT_DIRECT, GLOBAL_MODE_SCOUT, HID_REPORT_LEN,
};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(name = "g6-probe", about = "M0 hardware protocol spike for Sound BlasterX G6")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List G6 HID interfaces and query baseline device state
    Info,
    /// Listen for incoming HID input reports for N seconds
    Listen {
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// Switch physical output target
    SetOutput { target: OutputArg },
    /// Toggle Direct Mode (triggers USB re-enumeration on G6)
    SetDirect { state: OnOff },
    /// Set DAC digital filter (Cirrus Logic CS43131)
    SetDacFilter { filter: FilterArg },
    /// Set optical S/PDIF output mode
    SetSpdif { mode: SpdifArg },
    /// Probe simultaneous SBX + 10-band EQ support
    TestSbxEq {
        #[arg(long)]
        restore: bool,
    },
    /// Toggle Scout Mode
    SetScout { state: OnOff },
    /// Set Dolby decoder dynamic range mode
    SetDecoder { mode: DecoderArg },
    /// Set X-logo RGB lighting
    SetLighting {
        mode: LightingArg,
        #[arg(long)]
        rgb: Option<String>,
    },
    /// Set CrystalVoice microphone processing flags
    SetVoice {
        #[arg(long)]
        noise_reduction: Option<OnOff>,
        #[arg(long)]
        smart_vol: Option<OnOff>,
        #[arg(long)]
        aec: Option<OnOff>,
        #[arg(long)]
        mic_boost: Option<String>,
    },
    /// Probe Windows Core Audio endpoints, volume, balance, and IPolicyConfig format switching
    AudioProbe {
        #[arg(long)]
        test_tone: bool,
    },
}

#[derive(Clone, ValueEnum)]
enum DecoderArg {
    Normal,
    Full,
    Night,
}

#[derive(Clone, ValueEnum)]
enum LightingArg {
    Off,
    Static,
    Pulsate,
    Cycle,
}

#[derive(Clone, ValueEnum)]
enum OutputArg {
    Hp,
    Speakers,
}

#[derive(Clone, ValueEnum)]
enum OnOff {
    On,
    Off,
}

#[derive(Clone, ValueEnum)]
enum FilterArg {
    FastMin,
    SlowMin,
    Nos,
    FastLin,
    SlowLin,
}

#[derive(Clone, ValueEnum)]
enum SpdifArg {
    Off,
    Direct,
    StereoMix,
}

fn check_sb_command_running() -> Option<String> {
    let out = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Creative.SBCommand.exe", "/NH"])
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.to_ascii_lowercase().contains("creative.sbcommand") {
        Some(stdout.trim().to_string())
    } else {
        None
    }
}

fn send_and_collect(
    dev: &dyn G6HidDevice,
    report: &[u8; HID_REPORT_LEN],
    timeout_ms: u64,
) -> Result<Vec<Vec<u8>>, TransportError> {
    println!("[TX] {}", format_hex(report));
    dev.write_report(report)?;
    let mut replies = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(timeout_ms) {
        match dev.read_report(150)? {
            Some(buf) => {
                println!(
                    "[RX] {} | {:?}",
                    format_hex(&buf),
                    parse_input_events(&buf)
                );
                let evs = parse_input_events(&buf);
                let is_ack_only = evs.len() == 1 && matches!(evs[0], InputEvent::Ack);
                replies.push(buf);
                if !is_ack_only {
                    break;
                }
            }
            None => {
                if !replies.is_empty() {
                    break;
                }
            }
        }
    }
    Ok(replies)
}

fn run_info() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(line) = check_sb_command_running() {
        println!("WARNING: Creative.SBCommand.exe is running: {line}");
    } else {
        println!("Creative.SBCommand.exe: not running");
    }

    let candidates = HidApiTransport::enumerate_g6_candidates()?;
    println!("Found {} G6 HID candidate(s):", candidates.len());
    for c in &candidates {
        println!(
            "  VID={:04X} PID={:04X} MI={:02} UsagePage=0x{:04X} Path={}",
            c.vendor_id, c.product_id, c.interface_number, c.usage_page, c.path
        );
    }

    let dev = HidApiTransport::open_g6()?;
    let (mfg, prod, serial) = dev.device_strings();
    println!("Opened MI_04: {mfg} / {prod} / S/N={serial}");

    let mut queries = vec![
        ("firmware", build_firmware_read()),
        ("output", build_output_read()),
        ("global_mode", build_global_mode_read()),
        ("device_flags", build_device_flags_read()),
        ("dac_filter", build_dac_filter_read()),
        ("mic_boost", build_mic_boost_read()),
    ];
    for (i, r) in build_lighting_reads().into_iter().enumerate() {
        queries.push((if i == 0 { "lighting_on" } else { "lighting_rgb" }, r));
    }

    for (name, pkt) in queries {
        println!("-- Query: {name} --");
        let replies = send_and_collect(&dev, &pkt, 600)?;
        for r in &replies {
            for ev in parse_input_events(r) {
                if let InputEvent::DeviceFlags(flags) = ev {
                    println!(
                        "   Flags decoded: 0x{flags:08X} (DirectMode={}, SpdifOutDirect={})",
                        (flags & (1 << FLAG_DIRECT_MODE)) != 0,
                        (flags & (1 << FLAG_SPDIF_OUT_DIRECT)) != 0
                    );
                }
            }
        }
    }
    Ok(())
}

fn run_listen(seconds: u64) -> Result<(), Box<dyn std::error::Error>> {
    let dev = HidApiTransport::open_g6()?;
    println!("Listening on MI_04 for {seconds}s...");
    let start = Instant::now();
    let deadline = Duration::from_secs(seconds);
    let mut received = 0usize;
    while start.elapsed() < deadline {
        match dev.read_report(200)? {
            Some(buf) => {
                received += 1;
                println!(
                    "[{:>5.2}s] {} | {:?}",
                    start.elapsed().as_secs_f32(),
                    format_hex(&buf),
                    parse_input_report(&buf)
                );
            }
            None => {}
        }
    }
    println!("Done. Received {received} report(s).");
    Ok(())
}

fn write_flag_with_reenum(pkt: &[u8; HID_REPORT_LEN]) -> Result<(), Box<dyn std::error::Error>> {
    let dev = HidApiTransport::open_g6()?;
    println!("[TX] {}", format_hex(pkt));
    if let Err(e) = dev.write_report(pkt) {
        println!("Write returned error (may be expected during USB re-enumeration): {e}");
    } else {
        let _ = dev.read_report(300);
    }
    drop(dev);

    println!("Waiting for G6 USB re-enumeration...");
    let mut last_err = None;
    for attempt in 1..=10 {
        thread::sleep(Duration::from_millis(600));
        match HidApiTransport::open_g6() {
            Ok(reopened) => {
                println!("Re-opened MI_04 on attempt {attempt}");
                let replies = send_and_collect(&reopened, &build_device_flags_read(), 800)?;
                for r in replies {
                    for ev in parse_input_events(&r) {
                        if let InputEvent::DeviceFlags(flags) = ev {
                            println!(
                                "Confirmed flags: 0x{flags:08X} (DirectMode={}, SpdifOutDirect={})",
                                (flags & (1 << FLAG_DIRECT_MODE)) != 0,
                                (flags & (1 << FLAG_SPDIF_OUT_DIRECT)) != 0
                            );
                        }
                    }
                }
                return Ok(());
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }
    Err(format!("Failed to reopen MI_04 after re-enumeration: {last_err:?}").into())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Info => run_info(),
        Cmd::Listen { seconds } => run_listen(seconds),
        Cmd::SetOutput { target } => {
            let dev = HidApiTransport::open_g6()?;
            let t = match target {
                OutputArg::Hp => OutputTarget::Headphones,
                OutputArg::Speakers => OutputTarget::Speakers,
            };
            for pkt in build_output_packets(t) {
                let _ = send_and_collect(&dev, &pkt, 600)?;
            }
            Ok(())
        }
        Cmd::SetDirect { state } => {
            let on = matches!(state, OnOff::On);
            let pkts = build_direct_mode_packets(on);
            write_flag_with_reenum(&pkts[0])
        }
        Cmd::SetDacFilter { filter } => {
            let dev = HidApiTransport::open_g6()?;
            let f = match filter {
                FilterArg::FastMin => DacFilter::FastMin,
                FilterArg::SlowMin => DacFilter::SlowMin,
                FilterArg::Nos => DacFilter::Nos,
                FilterArg::FastLin => DacFilter::FastLinear,
                FilterArg::SlowLin => DacFilter::SlowLinear,
            };
            for pkt in build_dac_filter_packets(f) {
                let _ = send_and_collect(&dev, &pkt, 600)?;
            }
            Ok(())
        }
        Cmd::SetSpdif { mode } => {
            let m = match mode {
                SpdifArg::Off => SpdifOutMode::Off,
                SpdifArg::Direct => SpdifOutMode::Direct,
                SpdifArg::StereoMix => SpdifOutMode::StereoMix,
            };
            let pkts = build_spdif_packets(m);
            if pkts.is_empty() {
                println!("S/PDIF StereoMix has no known MI_04 HID opcode in OSS references.");
                return Ok(());
            }
            write_flag_with_reenum(&pkts[0])
        }
        Cmd::TestSbxEq { restore } => {
            let dev = HidApiTransport::open_g6()?;
            let entries = probe_sbx_and_eq(&dev, restore)?;
            println!("{}", serde_json::to_string_pretty(&entries)?);
            Ok(())
        }
        Cmd::SetScout { state } => {
            let dev = HidApiTransport::open_g6()?;
            let on = matches!(state, OnOff::On);
            for pkt in build_global_mode_packets(GLOBAL_MODE_SCOUT, on) {
                let _ = send_and_collect(&dev, &pkt, 600)?;
            }
            Ok(())
        }
        Cmd::SetDecoder { mode } => {
            let dev = HidApiTransport::open_g6()?;
            let m = match mode {
                DecoderArg::Normal => DecoderMode::Normal,
                DecoderArg::Full => DecoderMode::Full,
                DecoderArg::Night => DecoderMode::Night,
            };
            for pkt in build_decoder_mode_packets(m) {
                let _ = send_and_collect(&dev, &pkt, 600)?;
            }
            Ok(())
        }
        Cmd::SetLighting { mode, rgb } => {
            let dev = HidApiTransport::open_g6()?;
            match mode {
                LightingArg::Off => {
                    for pkt in build_lighting_enabled_packets(false) {
                        let _ = send_and_collect(&dev, &pkt, 600)?;
                    }
                }
                LightingArg::Static => {
                    let hex = rgb.as_deref().unwrap_or("FFFFFF");
                    let hex = hex.trim_start_matches('#');
                    if hex.len() != 6 {
                        return Err("RGB must be 6 hex digits (RRGGBB)".into());
                    }
                    let r = u8::from_str_radix(&hex[0..2], 16)?;
                    let g = u8::from_str_radix(&hex[2..4], 16)?;
                    let b = u8::from_str_radix(&hex[4..6], 16)?;
                    for pkt in build_lighting_color_packets(r, g, b) {
                        let _ = send_and_collect(&dev, &pkt, 600)?;
                    }
                }
                LightingArg::Pulsate | LightingArg::Cycle => {
                    println!("Pulsate/Cycle lighting effects are uncaptured / host-driven in Sound Blaster Command.");
                }
            }
            Ok(())
        }
        Cmd::SetVoice {
            noise_reduction,
            smart_vol,
            aec,
            mic_boost,
        } => {
            let dev = HidApiTransport::open_g6()?;
            for (flag, sw) in [
                (noise_reduction, MicSwitch::NoiseReduction),
                (smart_vol, MicSwitch::SmartVolume),
                (aec, MicSwitch::EchoCancellation),
            ] {
                if let Some(state) = flag {
                    let val = if matches!(state, OnOff::On) { 1.0 } else { 0.0 };
                    for pkt in build_dsp_write_and_read(DSP_FAMILY_RECORDING, sw.dsp_id(), val) {
                        let _ = send_and_collect(&dev, &pkt, 600)?;
                    }
                }
            }
            if let Some(boost) = mic_boost {
                let db: u8 = match boost.as_str() {
                    "off" => 0,
                    "on" => 20,
                    other => other.parse()?,
                };
                for pkt in build_mic_boost_packets(db)? {
                    let _ = send_and_collect(&dev, &pkt, 600)?;
                }
            }
            Ok(())
        }
        Cmd::AudioProbe { test_tone } => {
            let report = run_audio_probe(test_tone)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
    }
}

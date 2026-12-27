import type {
  AppStateSnapshot,
  EqState,
  ParametricEqPreset,
  PeqBand,
  PeqFilterType,
  TxtEqImportPreview,
} from "../api/types";

export const EQ_BAND_FREQUENCIES = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000] as const;
export const MAX_TXT_IMPORT_BYTES = 256 * 1024;
const BIQUAD_SAMPLE_RATE = 96000;

export function clampEqDb(db: number): number {
  if (!Number.isFinite(db)) return 0;
  const rounded = Math.round(Math.max(-12, Math.min(12, db)) * 2) / 2;
  return rounded === 0 ? 0 : rounded;
}

export function computeAutoPreampDb(bands: readonly number[]): number {
  let maxBoost = 0;
  for (const val of bands) {
    if (Number.isFinite(val) && val > maxBoost) maxBoost = val;
  }
  return maxBoost <= 0 ? 0 : clampEqDb(-maxBoost);
}

export function biquadMagnitudeDb(band: PeqBand, freqHz: number): number {
  if (Math.abs(band.gainDb) < 1e-4) return 0;
  const fc = Number.isFinite(band.freqHz) ? Math.max(20, Math.min(20000, band.freqHz)) : 1000;
  const f = Math.max(10, Math.min(24000, freqHz));
  const gain = Number.isFinite(band.gainDb) ? Math.max(-12, Math.min(12, band.gainDb)) : 0;
  const q = Number.isFinite(band.q) ? Math.max(0.1, Math.min(10, band.q)) : 1;

  const a = Math.pow(10, gain / 40);
  const w0 = (2 * Math.PI * fc) / BIQUAD_SAMPLE_RATE;
  const cosW0 = Math.cos(w0);
  const sinW0 = Math.sin(w0);
  const alpha = sinW0 / (2 * q);
  const twoSqrtAAlpha = 2 * Math.sqrt(a) * alpha;

  let b0 = 1, b1 = 0, b2 = 0, a0 = 1, a1 = 0, a2 = 0;
  if (band.filterType === "PK") {
    b0 = 1 + alpha * a;
    b1 = -2 * cosW0;
    b2 = 1 - alpha * a;
    a0 = 1 + alpha / a;
    a1 = -2 * cosW0;
    a2 = 1 - alpha / a;
  } else if (band.filterType === "LSC") {
    b0 = a * ((a + 1) - (a - 1) * cosW0 + twoSqrtAAlpha);
    b1 = 2 * a * ((a - 1) - (a + 1) * cosW0);
    b2 = a * ((a + 1) - (a - 1) * cosW0 - twoSqrtAAlpha);
    a0 = (a + 1) + (a - 1) * cosW0 + twoSqrtAAlpha;
    a1 = -2 * ((a - 1) + (a + 1) * cosW0);
    a2 = (a + 1) + (a - 1) * cosW0 - twoSqrtAAlpha;
  } else {
    b0 = a * ((a + 1) + (a - 1) * cosW0 + twoSqrtAAlpha);
    b1 = -2 * a * ((a - 1) + (a + 1) * cosW0);
    b2 = a * ((a + 1) + (a - 1) * cosW0 - twoSqrtAAlpha);
    a0 = (a + 1) - (a - 1) * cosW0 + twoSqrtAAlpha;
    a1 = 2 * ((a - 1) - (a + 1) * cosW0);
    a2 = (a + 1) - (a - 1) * cosW0 - twoSqrtAAlpha;
  }

  const w = (2 * Math.PI * f) / BIQUAD_SAMPLE_RATE;
  const cw = Math.cos(w);
  const sw = Math.sin(w);
  const c2w = Math.cos(2 * w);
  const s2w = Math.sin(2 * w);

  const numRe = b0 + b1 * cw + b2 * c2w;
  const numIm = -(b1 * sw + b2 * s2w);
  const denRe = a0 + a1 * cw + a2 * c2w;
  const denIm = -(a1 * sw + a2 * s2w);

  const mag2 = (numRe * numRe + numIm * numIm) / Math.max(1e-18, denRe * denRe + denIm * denIm);
  return 10 * Math.log10(Math.max(1e-12, mag2));
}

export function evaluatePeqCurve(peq: ParametricEqPreset, freqs: readonly number[]): number[] {
  return freqs.map((f) => peq.bands.reduce((sum, b) => sum + biquadMagnitudeDb(b, f), 0));
}

export const PEQ_BAND_COUNT = 10;

export function clampPeqBand(band: PeqBand): PeqBand {
  const freqHz = Number.isFinite(band.freqHz)
    ? Math.round(Math.max(20, Math.min(20000, band.freqHz)) * 10) / 10
    : 1000;
  const gainDb = Number.isFinite(band.gainDb)
    ? Math.round(Math.max(-12, Math.min(12, band.gainDb)) * 10) / 10
    : 0;
  const q = Number.isFinite(band.q)
    ? Math.round(Math.max(0.1, Math.min(10, band.q)) * 100) / 100
    : 1.0;
  return {
    filterType: band.filterType,
    freqHz,
    gainDb: gainDb === 0 ? 0 : gainDb,
    q,
  };
}

export function padPeqBands(peq: ParametricEqPreset): ParametricEqPreset {
  const preamp = Number.isFinite(peq.preamp)
    ? Math.round(Math.max(-12, Math.min(12, peq.preamp)) * 10) / 10
    : 0;
  const bands = peq.bands.slice(0, PEQ_BAND_COUNT).map(clampPeqBand);
  while (bands.length < PEQ_BAND_COUNT) {
    const idx = bands.length;
    bands.push({
      filterType: "PK",
      freqHz: EQ_BAND_FREQUENCIES[idx] ?? 1000,
      gainDb: 0,
      q: 1.0,
    });
  }
  return { preamp: preamp === 0 ? 0 : preamp, bands };
}

export function computePeqAutoPreampDb(peq: ParametricEqPreset): number {
  const norm = padPeqBands(peq);
  const freqs: number[] = [];
  const logMin = Math.log(20);
  const logMax = Math.log(20000);
  for (let i = 0; i < 160; i++) {
    freqs.push(Math.exp(logMin + (i / 159) * (logMax - logMin)));
  }
  for (const band of norm.bands) {
    if (Math.abs(band.gainDb) >= 1e-4) freqs.push(band.freqHz);
  }
  const curve = evaluatePeqCurve(norm, freqs);
  let maxPeak = 0;
  for (const val of curve) {
    if (Number.isFinite(val) && val > maxPeak) maxPeak = val;
  }
  if (maxPeak <= 0) return 0;
  const stepped = -(Math.ceil(maxPeak * 10) / 10);
  const clamped = Math.max(-12, Math.min(0, stepped));
  return clamped === 0 ? 0 : clamped;
}

export function isDoubleEqRisk(state: AppStateSnapshot): boolean {
  const opticalDirect =
    state.hid.output === "speakers" && state.hid.spdifMode === "direct";
  return (
    state.hid.connection === "connected" &&
    !state.hid.scoutActive &&
    state.softwareDspStatus.apoConnected &&
    state.outputMemory.softwareDsp.enabled &&
    state.outputMemory.softwareDsp.peqEnabled &&
    !state.hid.directMode &&
    !opticalDirect &&
    state.hid.dsp.eq.enabled
  );
}

export function peqToGeq10(peq: ParametricEqPreset): EqState {
  const curve = evaluatePeqCurve(peq, EQ_BAND_FREQUENCIES);
  const bands = curve.map(clampEqDb);
  const autoPre = computeAutoPreampDb(bands);
  const safePreamp = Math.min(clampEqDb(peq.preamp), autoPre);
  return { enabled: true, preamp: safePreamp, bands };
}

export function flatPeqPreset(): ParametricEqPreset {
  return {
    preamp: 0,
    bands: EQ_BAND_FREQUENCIES.map((freqHz) => ({
      filterType: "PK" as const,
      freqHz,
      gainDb: 0,
      q: 1.41,
    })),
  };
}

export function geq10ToPeq(eq: EqState): ParametricEqPreset {
  return {
    preamp: clampEqDb(eq.preamp),
    bands: EQ_BAND_FREQUENCIES.map((freqHz, idx) => ({
      filterType: "PK" as const,
      freqHz,
      gainDb: clampEqDb(eq.bands[idx] ?? 0),
      q: 1.41,
    })),
  };
}

/** Smooth Fritsch-Carlson monotone cubic interpolation passing through all 10 GEQ points. */
export function buildSmoothCurvePath(points: readonly { x: number; y: number }[]): string {
  const n = points.length;
  if (n === 0) return "";
  if (n === 1) return `M ${points[0].x.toFixed(1)} ${points[0].y.toFixed(1)}`;
  const dx: number[] = [];
  const dy: number[] = [];
  const m: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    dx.push(Math.max(1e-4, points[i + 1].x - points[i].x));
    dy.push(points[i + 1].y - points[i].y);
    m.push(dy[i] / dx[i]);
  }
  const tangents = new Array<number>(n).fill(0);
  tangents[0] = m[0];
  tangents[n - 1] = m[n - 2];
  for (let i = 1; i < n - 1; i++) {
    if (m[i - 1] * m[i] <= 0) {
      tangents[i] = 0;
    } else {
      tangents[i] = (m[i - 1] + m[i]) / 2;
    }
  }
  for (let i = 0; i < n - 1; i++) {
    if (Math.abs(m[i]) < 1e-6) {
      tangents[i] = 0;
      tangents[i + 1] = 0;
    } else {
      const a = tangents[i] / m[i];
      const b = tangents[i + 1] / m[i];
      const sum = a * a + b * b;
      if (sum > 9) {
        const tau = 3 / Math.sqrt(sum);
        tangents[i] = tau * a * m[i];
        tangents[i + 1] = tau * b * m[i];
      }
    }
  }
  let d = `M ${points[0].x.toFixed(1)} ${points[0].y.toFixed(1)}`;
  for (let i = 0; i < n - 1; i++) {
    const h = dx[i];
    const cp1x = points[i].x + h / 3;
    const cp1y = points[i].y + (tangents[i] * h) / 3;
    const cp2x = points[i + 1].x - h / 3;
    const cp2y = points[i + 1].y - (tangents[i + 1] * h) / 3;
    d += ` C ${cp1x.toFixed(1)} ${cp1y.toFixed(1)}, ${cp2x.toFixed(1)} ${cp2y.toFixed(1)}, ${points[i + 1].x.toFixed(1)} ${points[i + 1].y.toFixed(1)}`;
  }
  return d;
}

function parseNum(raw: string): number | null {
  const n = Number(raw.trim().replace(",", "."));
  return Number.isFinite(n) ? n : null;
}

function parseFilterType(tok: string): PeqFilterType | null {
  const u = tok.toUpperCase();
  if (u === "PK" || u === "PEQ") return "PK";
  if (u === "LSC" || u === "LS" || u === "LSQ") return "LSC";
  if (u === "HSC" || u === "HS" || u === "HSQ") return "HSC";
  return null;
}

function interpolateLog(pts: [number, number][], targetHz: number): number {
  if (pts.length === 1 || targetHz <= pts[0][0]) return pts[0][1];
  const last = pts[pts.length - 1];
  if (targetHz >= last[0]) return last[1];
  const logT = Math.log(targetHz);
  for (let i = 0; i < pts.length - 1; i++) {
    const [f0, g0] = pts[i];
    const [f1, g1] = pts[i + 1];
    if (targetHz >= f0 && targetHz <= f1) {
      const span = Math.max(1e-6, Math.log(f1) - Math.log(f0));
      return g0 + (g1 - g0) * ((logT - Math.log(f0)) / span);
    }
  }
  return 0;
}

export function parseAutoEqTxtClient(name: string, raw: string): TxtEqImportPreview {
  if (new TextEncoder().encode(raw).length > MAX_TXT_IMPORT_BYTES) {
    throw new Error("EQ preset file exceeds 256 KiB limit");
  }
  const cleaned = raw.replace(/^\uFEFF/, "");
  let preamp = 0;
  let preampSeen = false;
  const peqBands: PeqBand[] = [];
  let graphicPts: [number, number][] | null = null;

  for (const line of cleaned.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#") || trimmed.startsWith(";")) continue;
    const colon = trimmed.indexOf(":");
    if (colon < 0) continue;
    const key = trimmed.slice(0, colon).trim().toLowerCase();
    const val = trimmed.slice(colon + 1).trim();
    if (key === "preamp") {
      const first = val.split(/\s+/)[0];
      const num = first ? parseNum(first) : null;
      if (num !== null) {
        preamp = Math.max(-12, Math.min(12, num));
        preampSeen = true;
      }
      continue;
    }
    if (key === "graphiceq" && !graphicPts) {
      const pts: [number, number][] = [];
      for (const pair of val.split(";")) {
        const parts = pair.trim().split(/\s+/);
        if (parts.length < 2) continue;
        const f = parseNum(parts[0]);
        const g = parseNum(parts[1]);
        if (f !== null && g !== null && f > 0) pts.push([f, g]);
      }
      if (pts.length > 0) {
        pts.sort((a, b) => a[0] - b[0]);
        graphicPts = pts;
      }
      continue;
    }
    if (key.startsWith("filter")) {
      const toks = val.split(/\s+/);
      if (toks.length < 6 || toks[0].toUpperCase() !== "ON") continue;
      const filterType = parseFilterType(toks[1]);
      if (!filterType) continue;
      let freqHz: number | null = null;
      let gainDb: number | null = null;
      let q: number | null = null;
      for (let i = 2; i + 1 < toks.length; ) {
        const k = toks[i].toLowerCase();
        if (k === "fc") {
          freqHz = parseNum(toks[i + 1]);
          i += 2;
        } else if (k === "gain") {
          gainDb = parseNum(toks[i + 1]);
          i += 2;
        } else if (k === "q") {
          q = parseNum(toks[i + 1]);
          i += 2;
        } else {
          i += 1;
        }
      }
      if (freqHz !== null && gainDb !== null) {
        peqBands.push({
          filterType,
          freqHz: Math.max(20, Math.min(20000, freqHz)),
          gainDb: Math.max(-12, Math.min(12, gainDb)),
          q: q !== null ? Math.max(0.1, Math.min(10, q)) : 0.71,
        });
      }
    }
  }

  const displayName = name.trim().replace(/\.txt$/i, "").trim() || "AutoEQ Preset";
  if (peqBands.length > 0) {
    const parametricEq: ParametricEqPreset = { preamp, bands: peqBands };
    return {
      name: displayName,
      format: "peq",
      filterCount: peqBands.length,
      parametricEq,
      eq: peqToGeq10(parametricEq),
    };
  }
  if (graphicPts) {
    const bands = EQ_BAND_FREQUENCIES.map((hz) => clampEqDb(interpolateLog(graphicPts!, hz)));
    const autoPre = computeAutoPreampDb(bands);
    return {
      name: displayName,
      format: "graphic_eq",
      filterCount: graphicPts.length,
      parametricEq: null,
      eq: {
        enabled: true,
        preamp: preampSeen ? Math.min(clampEqDb(preamp), autoPre) : autoPre,
        bands,
      },
    };
  }
  throw new Error("No valid AutoEQ or Peace EQ filters found");
}

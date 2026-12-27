import { useCallback, useMemo, useRef, useState } from "react";
import type { ParametricEqPreset } from "../api/types";
import { buildSmoothCurvePath, clampEqDb, evaluatePeqCurve } from "../lib/eqMath";

const BAND_SHORT_LABELS = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const DB_RANGE = 12;

interface EqCurveChartProps {
  bands: readonly number[];
  preamp: number;
  enabled: boolean;
  disabled: boolean;
  ariaLabel: string;
  clippingHint: string;
  onChangeBand: (bandIndex: number, db: number) => void;
  onCommitBand: (bandIndex: number) => void;
  onHoverBand?: (bandIndex: number | null) => void;
}

const W = 420;
const H = 112;
const PAD_L = 28;
const PAD_R = 10;
const PAD_T = 12;
const PAD_B = 18;
const PLOT_W = W - PAD_L - PAD_R;
const PLOT_H = H - PAD_T - PAD_B;

function bandX(index: number): number {
  return PAD_L + (index / 9) * PLOT_W;
}

function gainY(db: number): number {
  const clamped = Math.max(-DB_RANGE, Math.min(DB_RANGE, db));
  return PAD_T + ((DB_RANGE - clamped) / (DB_RANGE * 2)) * PLOT_H;
}

function yToGain(ySvg: number): number {
  const ratio = (ySvg - PAD_T) / PLOT_H;
  const raw = DB_RANGE - ratio * DB_RANGE * 2;
  return clampEqDb(raw);
}

export function EqCurveChart({
  bands,
  preamp,
  enabled,
  disabled,
  ariaLabel,
  clippingHint,
  onChangeBand,
  onCommitBand,
  onHoverBand,
}: EqCurveChartProps) {
  const svgRef = useRef<SVGSVGElement>(null);
  const activeBandRef = useRef<number | null>(null);
  const [hoverBand, setHoverBand] = useState<number | null>(null);

  const points = useMemo(
    () =>
      BAND_SHORT_LABELS.map((_, idx) => ({
        x: bandX(idx),
        y: gainY(bands[idx] ?? 0),
        db: bands[idx] ?? 0,
      })),
    [bands]
  );

  const linePath = useMemo(() => buildSmoothCurvePath(points), [points]);
  const yZero = gainY(0);
  const areaPath = useMemo(() => {
    if (points.length === 0) return "";
    return `${linePath} L ${points[points.length - 1].x.toFixed(1)} ${yZero.toFixed(1)} L ${points[0].x.toFixed(1)} ${yZero.toFixed(1)} Z`;
  }, [linePath, points, yZero]);

  const effectivePeak = useMemo(() => {
    let maxVal = -Infinity;
    for (let i = 0; i < 10; i++) {
      const v = (bands[i] ?? 0) + preamp;
      if (v > maxVal) maxVal = v;
    }
    return maxVal;
  }, [bands, preamp]);

  const isClipping = enabled && effectivePeak > 0.05;

  const clientToSvg = useCallback((clientX: number, clientY: number) => {
    const svg = svgRef.current;
    if (!svg) return null;
    const rect = svg.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: ((clientX - rect.left) / rect.width) * W,
      y: ((clientY - rect.top) / rect.height) * H,
    };
  }, []);

  const nearestBand = useCallback((xSvg: number) => {
    const raw = ((xSvg - PAD_L) / PLOT_W) * 9;
    return Math.max(0, Math.min(9, Math.round(raw)));
  }, []);

  const handlePointerDown = (e: React.PointerEvent<SVGSVGElement>) => {
    if (disabled) return;
    const pos = clientToSvg(e.clientX, e.clientY);
    if (!pos) return;
    const idx = nearestBand(pos.x);
    activeBandRef.current = idx;
    setHoverBand(idx);
    onHoverBand?.(idx);
    e.currentTarget.setPointerCapture(e.pointerId);
    onChangeBand(idx, yToGain(pos.y));
  };

  const handlePointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (disabled) return;
    const pos = clientToSvg(e.clientX, e.clientY);
    if (!pos) return;
    if (activeBandRef.current !== null) {
      onChangeBand(activeBandRef.current, yToGain(pos.y));
    } else {
      const idx = nearestBand(pos.x);
      if (idx !== hoverBand) {
        setHoverBand(idx);
        onHoverBand?.(idx);
      }
    }
  };

  const handlePointerUp = () => {
    if (activeBandRef.current !== null) {
      const idx = activeBandRef.current;
      activeBandRef.current = null;
      onCommitBand(idx);
    }
  };

  const handlePointerLeave = () => {
    if (activeBandRef.current === null) {
      setHoverBand(null);
      onHoverBand?.(null);
    }
  };

  const summaryDb = isClipping ? `+${effectivePeak.toFixed(1)} dB` : null;

  return (
    <div className="relative rounded-[8px] border border-hairline bg-panel px-2 py-1.5">
      {isClipping && summaryDb && (
        <div
          role="status"
          className="absolute right-2 top-1.5 z-10 inline-flex items-center gap-1 px-1.5 py-0.5 rounded border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.625rem] font-medium text-[var(--status-warn-text)] tabular-nums pointer-events-none"
        >
          <span>{clippingHint}</span>
          <span>{summaryDb}</span>
        </div>
      )}
      <svg
        ref={svgRef}
        viewBox={`0 0 ${W} ${H}`}
        role="img"
        aria-label={ariaLabel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onPointerLeave={handlePointerLeave}
        className={`block w-full h-auto touch-none select-none ${
          disabled ? "opacity-45 cursor-not-allowed" : "cursor-crosshair"
        } ${!enabled ? "opacity-55" : ""}`}
      >
        {/* Horizontal reference lines */}
        <line x1={PAD_L} y1={gainY(12)} x2={W - PAD_R} y2={gainY(12)} stroke="var(--border-subtle)" strokeWidth="1" />
        <line x1={PAD_L} y1={gainY(6)} x2={W - PAD_R} y2={gainY(6)} stroke="var(--border-subtle)" strokeWidth="0.75" />
        <line x1={PAD_L} y1={yZero} x2={W - PAD_R} y2={yZero} stroke="var(--border-control)" strokeWidth="1" strokeDasharray="3 3" />
        <line x1={PAD_L} y1={gainY(-6)} x2={W - PAD_R} y2={gainY(-6)} stroke="var(--border-subtle)" strokeWidth="0.75" />
        <line x1={PAD_L} y1={gainY(-12)} x2={W - PAD_R} y2={gainY(-12)} stroke="var(--border-subtle)" strokeWidth="1" />

        {/* Y axis labels */}
        <text x={PAD_L - 5} y={gainY(12) + 3} textAnchor="end" fontSize="8" fill="var(--ink-muted)">+12</text>
        <text x={PAD_L - 5} y={yZero + 3} textAnchor="end" fontSize="8" fill="var(--ink-muted)">0</text>
        <text x={PAD_L - 5} y={gainY(-12) + 3} textAnchor="end" fontSize="8" fill="var(--ink-muted)">−12</text>

        {/* Vertical frequency grid + labels */}
        {BAND_SHORT_LABELS.map((label, idx) => {
          const x = bandX(idx);
          const showLabel = idx % 2 === 0 || idx === 9;
          return (
            <g key={label}>
              <line x1={x} y1={PAD_T} x2={x} y2={H - PAD_B} stroke="var(--border-subtle)" strokeWidth="0.75" />
              {showLabel && (
                <text x={x} y={H - 5} textAnchor="middle" fontSize="8" fill="var(--ink-muted)">
                  {label}
                </text>
              )}
            </g>
          );
        })}

        {/* Fill and curve */}
        <path d={areaPath} fill="var(--ink)" fillOpacity="0.08" />
        <path
          d={linePath}
          fill="none"
          stroke="var(--ink)"
          strokeWidth="1.75"
          strokeLinecap="round"
          strokeLinejoin="round"
        />

        {/* Band control dots */}
        {points.map((pt, idx) => {
          const active = hoverBand === idx;
          return (
            <circle
              key={idx}
              cx={pt.x}
              cy={pt.y}
              r={active ? 4.25 : 2.75}
              fill={active ? "var(--ink)" : "var(--bg-panel)"}
              stroke="var(--ink)"
              strokeWidth="1.5"
            />
          );
        })}
      </svg>
    </div>
  );
}

export function MiniEqCurve({ bands }: { bands: readonly number[] }) {
  const w = 72;
  const h = 24;
  const padX = 3;
  const padY = 3;
  const pts = BAND_SHORT_LABELS.map((_, idx) => {
    const db = Math.max(-12, Math.min(12, bands[idx] ?? 0));
    return {
      x: padX + (idx / 9) * (w - padX * 2),
      y: padY + ((12 - db) / 24) * (h - padY * 2),
    };
  });
  const path = buildSmoothCurvePath(pts);
  const y0 = h / 2;
  return (
    <svg viewBox={`0 0 ${w} ${h}`} aria-hidden="true" className="w-[4.5rem] h-6 shrink-0">
      <line x1={padX} y1={y0} x2={w - padX} y2={y0} stroke="var(--border-hairline)" strokeWidth="1" strokeDasharray="2 2" />
      <path d={path} fill="none" stroke="var(--ink)" strokeWidth="1.35" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

const PEQ_LOG_MIN = Math.log(20);
const PEQ_LOG_MAX = Math.log(20000);
const PEQ_GRID_FREQS: { hz: number; label: string }[] = [
  { hz: 20, label: "20" },
  { hz: 50, label: "50" },
  { hz: 100, label: "100" },
  { hz: 200, label: "200" },
  { hz: 500, label: "500" },
  { hz: 1000, label: "1k" },
  { hz: 2000, label: "2k" },
  { hz: 5000, label: "5k" },
  { hz: 10000, label: "10k" },
  { hz: 20000, label: "20k" },
];

function freqToX(hz: number): number {
  const clamped = Math.max(20, Math.min(20000, hz));
  const t = (Math.log(clamped) - PEQ_LOG_MIN) / (PEQ_LOG_MAX - PEQ_LOG_MIN);
  return PAD_L + t * PLOT_W;
}

interface PeqCurveChartProps {
  peq: ParametricEqPreset;
  enabled: boolean;
  disabled: boolean;
  ariaLabel: string;
  clippingHint: string;
  onChangeBandGain: (bandIndex: number, gainDb: number) => void;
  onCommitBandGain?: (bandIndex: number) => void;
}

export function PeqCurveChart({
  peq,
  enabled,
  disabled,
  ariaLabel,
  clippingHint,
  onChangeBandGain,
  onCommitBandGain,
}: PeqCurveChartProps) {
  const svgRef = useRef<SVGSVGElement>(null);
  const activeIdxRef = useRef<number | null>(null);
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  const samples = useMemo(() => {
    const freqs: number[] = [];
    const count = 120;
    for (let i = 0; i < count; i++) {
      freqs.push(Math.exp(PEQ_LOG_MIN + (i / (count - 1)) * (PEQ_LOG_MAX - PEQ_LOG_MIN)));
    }
    const mags = evaluatePeqCurve(peq, freqs);
    return freqs.map((f, i) => ({ hz: f, db: mags[i] ?? 0 }));
  }, [peq]);

  const yZero = gainY(0);
  const linePath = useMemo(
    () =>
      samples
        .map((s, i) => `${i === 0 ? "M" : "L"} ${freqToX(s.hz).toFixed(1)} ${gainY(s.db).toFixed(1)}`)
        .join(" "),
    [samples]
  );
  const areaPath = useMemo(() => {
    if (samples.length === 0) return "";
    const lastX = freqToX(samples[samples.length - 1].hz).toFixed(1);
    const firstX = freqToX(samples[0].hz).toFixed(1);
    return `${linePath} L ${lastX} ${yZero.toFixed(1)} L ${firstX} ${yZero.toFixed(1)} Z`;
  }, [linePath, samples, yZero]);

  const effectivePeak = useMemo(() => {
    let maxVal = -Infinity;
    for (const s of samples) {
      const v = s.db + peq.preamp;
      if (v > maxVal) maxVal = v;
    }
    return maxVal;
  }, [samples, peq.preamp]);
  const isClipping = enabled && effectivePeak > 0.05;

  const clientToSvg = useCallback((clientX: number, clientY: number) => {
    const svg = svgRef.current;
    if (!svg) return null;
    const rect = svg.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: ((clientX - rect.left) / rect.width) * W,
      y: ((clientY - rect.top) / rect.height) * H,
    };
  }, []);

  const nearestNode = useCallback(
    (xSvg: number, ySvg: number) => {
      let best = 0;
      let bestDist = Infinity;
      peq.bands.slice(0, 10).forEach((b, idx) => {
        const dx = freqToX(b.freqHz) - xSvg;
        const dy = gainY(b.gainDb) - ySvg;
        const d = dx * dx + dy * dy;
        if (d < bestDist) {
          bestDist = d;
          best = idx;
        }
      });
      return best;
    },
    [peq.bands]
  );

  const handlePointerDown = (e: React.PointerEvent<SVGSVGElement>) => {
    if (disabled) return;
    const pos = clientToSvg(e.clientX, e.clientY);
    if (!pos) return;
    const idx = nearestNode(pos.x, pos.y);
    activeIdxRef.current = idx;
    setHoverIdx(idx);
    e.currentTarget.setPointerCapture(e.pointerId);
    const nextDb = Math.round(Math.max(-12, Math.min(12, DB_RANGE - ((pos.y - PAD_T) / PLOT_H) * DB_RANGE * 2)) * 10) / 10;
    onChangeBandGain(idx, nextDb === 0 ? 0 : nextDb);
  };

  const handlePointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (disabled) return;
    const pos = clientToSvg(e.clientX, e.clientY);
    if (!pos) return;
    if (activeIdxRef.current !== null) {
      const nextDb = Math.round(Math.max(-12, Math.min(12, DB_RANGE - ((pos.y - PAD_T) / PLOT_H) * DB_RANGE * 2)) * 10) / 10;
      onChangeBandGain(activeIdxRef.current, nextDb === 0 ? 0 : nextDb);
    } else {
      setHoverIdx(nearestNode(pos.x, pos.y));
    }
  };

  const handlePointerUp = () => {
    if (activeIdxRef.current !== null) {
      const idx = activeIdxRef.current;
      activeIdxRef.current = null;
      onCommitBandGain?.(idx);
    }
  };

  return (
    <div className="relative rounded-[8px] border border-hairline bg-panel px-2 py-1.5">
      {isClipping && (
        <div
          role="status"
          className="absolute right-2 top-1.5 z-10 inline-flex items-center gap-1 px-1.5 py-0.5 rounded border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.625rem] font-medium text-[var(--status-warn-text)] tabular-nums pointer-events-none"
        >
          <span>{clippingHint}</span>
          <span>{`+${effectivePeak.toFixed(1)} dB`}</span>
        </div>
      )}
      <svg
        ref={svgRef}
        viewBox={`0 0 ${W} ${H}`}
        role="img"
        aria-label={ariaLabel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onPointerLeave={() => {
          if (activeIdxRef.current === null) setHoverIdx(null);
        }}
        className={`block w-full h-auto touch-none select-none ${
          disabled ? "opacity-45 cursor-not-allowed" : "cursor-crosshair"
        } ${!enabled ? "opacity-55" : ""}`}
      >
        <line x1={PAD_L} y1={gainY(12)} x2={W - PAD_R} y2={gainY(12)} stroke="var(--border-subtle)" strokeWidth="1" />
        <line x1={PAD_L} y1={gainY(6)} x2={W - PAD_R} y2={gainY(6)} stroke="var(--border-subtle)" strokeWidth="0.75" />
        <line x1={PAD_L} y1={yZero} x2={W - PAD_R} y2={yZero} stroke="var(--border-control)" strokeWidth="1" strokeDasharray="3 3" />
        <line x1={PAD_L} y1={gainY(-6)} x2={W - PAD_R} y2={gainY(-6)} stroke="var(--border-subtle)" strokeWidth="0.75" />
        <line x1={PAD_L} y1={gainY(-12)} x2={W - PAD_R} y2={gainY(-12)} stroke="var(--border-subtle)" strokeWidth="1" />
        <text x={PAD_L - 5} y={gainY(12) + 3} textAnchor="end" fontSize="8" fill="var(--ink-muted)">+12</text>
        <text x={PAD_L - 5} y={yZero + 3} textAnchor="end" fontSize="8" fill="var(--ink-muted)">0</text>
        <text x={PAD_L - 5} y={gainY(-12) + 3} textAnchor="end" fontSize="8" fill="var(--ink-muted)">−12</text>
        {PEQ_GRID_FREQS.map((g, idx) => {
          const x = freqToX(g.hz);
          return (
            <g key={g.label}>
              <line x1={x} y1={PAD_T} x2={x} y2={H - PAD_B} stroke="var(--border-subtle)" strokeWidth="0.75" />
              {(idx % 2 === 0 || idx === PEQ_GRID_FREQS.length - 1) && (
                <text x={x} y={H - 5} textAnchor="middle" fontSize="8" fill="var(--ink-muted)">
                  {g.label}
                </text>
              )}
            </g>
          );
        })}
        <path d={areaPath} fill="var(--ink)" fillOpacity="0.08" />
        <path d={linePath} fill="none" stroke="var(--ink)" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" />
        {peq.bands.slice(0, 10).map((b, idx) => {
          const active = hoverIdx === idx;
          return (
            <circle
              key={idx}
              cx={freqToX(b.freqHz)}
              cy={gainY(b.gainDb)}
              r={active ? 4.25 : 2.75}
              fill={active ? "var(--ink)" : "var(--bg-panel)"}
              stroke="var(--ink)"
              strokeWidth="1.5"
            />
          );
        })}
      </svg>
    </div>
  );
}

import { useCallback, useMemo, useRef, useState } from "react";
import { buildSmoothCurvePath, clampEqDb } from "../lib/eqMath";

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

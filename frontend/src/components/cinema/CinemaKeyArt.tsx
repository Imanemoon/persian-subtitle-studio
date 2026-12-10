import { useId } from "react";
import { Film, Tv } from "lucide-react";
import type { CinemaArtworkMotif } from "../../content/cinema/artwork";
import type { CinemaFact } from "../../content/cinema/types";
import { toWesternDigits } from "../../lib/format";

interface KeyArtPalette {
  base: string;
  deep: string;
  accent: string;
  glow: string;
  paper: string;
  line: string;
}

const MOTIF_HUES: Record<
  CinemaArtworkMotif,
  { base: number; accent: number }
> = {
  frame: { base: 205, accent: 168 },
  spotlight: { base: 28, accent: 44 },
  city: { base: 216, accent: 185 },
  orbit: { base: 252, accent: 192 },
  horizon: { base: 22, accent: 38 },
  ocean: { base: 196, accent: 174 },
  forest: { base: 152, accent: 105 },
  crown: { base: 40, accent: 50 },
  keyhole: { base: 222, accent: 350 },
  desert: { base: 30, accent: 20 },
  ruins: { base: 8, accent: 32 },
  clock: { base: 190, accent: 206 },
  relic: { base: 34, accent: 166 },
  chess: { base: 220, accent: 45 },
  sky: { base: 204, accent: 188 },
};

function hashSeed(value: string): number {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

function pseudoRandom(seed: number, index: number): number {
  let value = (seed + Math.imul(index + 1, 0x9e3779b9)) >>> 0;
  value ^= value << 13;
  value >>>= 0;
  value ^= value >>> 17;
  value ^= value << 5;
  value >>>= 0;
  return value / 0xffffffff;
}

function wrapHue(value: number): number {
  return ((value % 360) + 360) % 360;
}

function buildPalette(motif: CinemaArtworkMotif, seed: number): KeyArtPalette {
  const hues = MOTIF_HUES[motif];
  const base = wrapHue(hues.base + (seed % 27) - 13);
  const accent = wrapHue(hues.accent + (Math.floor(seed / 29) % 25) - 12);
  return {
    base: `hsl(${base}, 46%, 15%)`,
    deep: `hsl(${wrapHue(base + 24)}, 55%, 6%)`,
    accent: `hsl(${accent}, 78%, 58%)`,
    glow: `hsl(${accent}, 90%, 72%)`,
    paper: "#f8fafc",
    line: "rgba(248,250,252,0.22)",
  };
}

function Stars({
  seed,
  count,
  color,
  maxY = 120,
}: {
  seed: number;
  count: number;
  color: string;
  maxY?: number;
}) {
  return (
    <g>
      {Array.from({ length: count }, (_, index) => {
        const x = 5 + pseudoRandom(seed, index * 3) * 110;
        const y = 5 + pseudoRandom(seed, index * 3 + 1) * maxY;
        const radius = 0.35 + pseudoRandom(seed, index * 3 + 2) * 0.8;
        return (
          <circle
            key={`star-${index}`}
            cx={x}
            cy={y}
            r={radius}
            fill={color}
            opacity={0.35 + pseudoRandom(seed, index + 90) * 0.55}
          />
        );
      })}
    </g>
  );
}

function KeyArtScene({
  motif,
  palette,
  seed,
  beamId,
}: {
  motif: CinemaArtworkMotif;
  palette: KeyArtPalette;
  seed: number;
  beamId: string;
}) {
  const beam = `url(#${beamId})`;

  switch (motif) {
    case "frame":
      return (
        <g>
          <rect x="6" y="7" width="23" height="166" rx="2" fill="#050507" opacity="0.72" />
          <rect x="17" y="7" width="2" height="166" fill={palette.accent} opacity="0.55" />
          {Array.from({ length: 9 }, (_, index) => (
            <g key={`frame-hole-${index}`}>
              <rect x="10" y={14 + index * 18} width="5" height="4" rx="1" fill={palette.paper} opacity="0.24" />
              <rect x="21" y={14 + index * 18} width="5" height="4" rx="1" fill={palette.paper} opacity="0.24" />
            </g>
          ))}
          <path
            d="M36 50 V35 H51 M104 35 H116 V50 M36 124 V139 H51 M104 139 H116 V124"
            fill="none"
            stroke={palette.line}
            strokeWidth="1.6"
          />
          <circle cx="76" cy="86" r="24" fill={palette.deep} stroke={palette.line} strokeWidth="1.2" />
          <circle cx="76" cy="86" r="13" fill="none" stroke={palette.accent} strokeWidth="1.6" opacity="0.9" />
          <circle cx="76" cy="86" r="6" fill={palette.glow} opacity="0.85" />
          <path d="M76 62 A24 24 0 0 1 100 86" fill="none" stroke={palette.glow} strokeWidth="1.4" opacity="0.8" />
          <path d="M49 153 H104" stroke={palette.accent} strokeWidth="2" opacity="0.45" />
          <path d="M56 159 H96" stroke={palette.line} strokeWidth="1" />
          <Stars seed={seed} count={12} color={palette.paper} maxY={45} />
        </g>
      );
    case "spotlight":
      return (
        <g>
          <path d="M0 0 H30 C20 55 25 120 8 180 H0 Z" fill={palette.deep} />
          <path d="M120 0 H90 C100 55 95 120 112 180 H120 Z" fill={palette.deep} />
          <path d="M60 0 L17 180 H48 Z" fill={beam} opacity="0.62" />
          <path d="M60 0 L103 180 H72 Z" fill={beam} opacity="0.46" />
          <ellipse cx="60" cy="160" rx="58" ry="17" fill={palette.accent} opacity="0.14" />
          <ellipse cx="60" cy="160" rx="40" ry="10" fill="none" stroke={palette.glow} opacity="0.45" />
          <circle cx="60" cy="120" r="7" fill={palette.paper} opacity="0.82" />
          <path d="M52 158 Q60 128 68 158 Z" fill={palette.paper} opacity="0.72" />
          <Stars seed={seed} count={18} color={palette.glow} maxY={125} />
        </g>
      );
    case "city": {
      const buildings = [
        [2, 15, 62],
        [20, 10, 84],
        [32, 18, 69],
        [52, 9, 96],
        [63, 17, 75],
        [82, 12, 88],
        [96, 21, 66],
      ] as const;
      return (
        <g>
          <circle cx="30" cy="40" r="12" fill={palette.glow} opacity="0.82" />
          <circle cx="30" cy="40" r="19" fill={palette.glow} opacity="0.1" />
          <path d="M72 8 L25 180 H48 Z" fill={beam} opacity="0.22" />
          <path d="M72 8 L108 180 H88 Z" fill={beam} opacity="0.16" />
          {buildings.map(([x, width, height], index) => (
            <g key={`building-${index}`}>
              <rect x={x} y={180 - height} width={width} height={height} fill={palette.deep} />
              {Array.from({ length: Math.max(2, Math.floor(height / 18)) }, (_, row) => (
                <rect
                  key={`window-${index}-${row}`}
                  x={x + 3}
                  y={180 - height + 6 + row * 13}
                  width={Math.max(2, width - 6)}
                  height="2"
                  fill={palette.accent}
                  opacity={0.18 + pseudoRandom(seed, index * 7 + row) * 0.42}
                />
              ))}
            </g>
          ))}
          <path d="M0 154 H120" stroke={palette.line} opacity="0.45" />
          <Stars seed={seed} count={12} color={palette.paper} maxY={52} />
        </g>
      );
    }
    case "orbit":
      return (
        <g>
          <circle cx="70" cy="78" r="28" fill={palette.deep} stroke={palette.accent} strokeWidth="1.2" />
          <path d="M45 66 Q70 45 95 66 Q88 96 70 106 Q50 98 45 66 Z" fill={palette.accent} opacity="0.24" />
          <ellipse
            cx="70"
            cy="78"
            rx="46"
            ry="11"
            transform="rotate(-18 70 78)"
            fill="none"
            stroke={palette.glow}
            strokeWidth="1.2"
            opacity="0.78"
          />
          <ellipse
            cx="70"
            cy="78"
            rx="36"
            ry="7"
            transform="rotate(-18 70 78)"
            fill="none"
            stroke={palette.line}
            strokeWidth="0.8"
          />
          <circle cx="28" cy="39" r="3" fill={palette.glow} />
          <path d="M27 43 L23 51 L28 48 L31 51 Z" fill={palette.paper} opacity="0.7" />
          <path d="M6 132 Q40 118 68 132 T118 126" fill="none" stroke={palette.line} strokeWidth="0.8" opacity="0.5" />
          <Stars seed={seed} count={28} color={palette.paper} maxY={150} />
        </g>
      );
    case "horizon":
      return (
        <g>
          <circle cx="76" cy="55" r="23" fill={palette.glow} opacity="0.88" />
          <circle cx="76" cy="55" r="32" fill={palette.glow} opacity="0.12" />
          <path d="M0 116 L22 76 L42 112 L61 84 L82 118 L103 88 L120 110 V180 H0 Z" fill={palette.deep} />
          <path d="M0 132 L24 104 L44 128 L66 102 L88 132 L108 110 L120 124 V180 H0 Z" fill={palette.base} />
          <path d="M52 180 L58 124 M68 180 L64 124" stroke={palette.line} strokeWidth="0.8" />
          <path d="M34 65 Q42 60 50 65 M88 68 Q94 64 100 68" fill="none" stroke={palette.line} strokeWidth="0.9" />
          <Stars seed={seed} count={10} color={palette.paper} maxY={60} />
        </g>
      );
    case "ocean":
      return (
        <g>
          <circle cx="82" cy="47" r="16" fill={palette.glow} opacity="0.88" />
          <circle cx="82" cy="47" r="24" fill={palette.glow} opacity="0.12" />
          <path d="M0 116 Q20 108 40 116 T80 116 T120 116 V180 H0 Z" fill={palette.deep} opacity="0.9" />
          <path d="M0 132 Q22 123 44 132 T88 132 T120 130" fill="none" stroke={palette.accent} strokeWidth="1.2" opacity="0.7" />
          <path d="M0 151 Q18 143 36 151 T72 151 T108 151 T120 149" fill="none" stroke={palette.line} strokeWidth="0.8" />
          <path d="M84 52 V108" stroke={palette.glow} strokeWidth="1" opacity="0.4" />
          <path d="M26 108 H52 L47 116 H30 Z" fill={palette.deep} />
          <path d="M38 108 V78 M38 82 L52 100" fill="none" stroke={palette.paper} strokeWidth="1.1" opacity="0.7" />
          <Stars seed={seed} count={16} color={palette.paper} maxY={72} />
        </g>
      );
    case "forest":
      return (
        <g>
          <circle cx="28" cy="38" r="14" fill={palette.glow} opacity="0.74" />
          <path d="M0 144 Q28 136 52 144 T108 142 T120 145 V180 H0 Z" fill={palette.deep} opacity="0.92" />
          {[
            [18, 158, 76, 15],
            [38, 164, 96, 18],
            [61, 160, 84, 16],
            [84, 168, 108, 20],
            [105, 162, 88, 17],
          ].map(([x, bottom, height, width], index) => (
            <g key={`tree-${index}`}>
              <path
                d={`M${x} ${bottom - height} L${x - width} ${bottom} H${x + width} Z`}
                fill={palette.deep}
              />
              <path
                d={`M${x} ${bottom - height + 16} L${x - width + 4} ${bottom - 8} H${x + width - 4} Z`}
                fill={palette.base}
                opacity="0.8"
              />
              <rect x={x - 1.2} y={bottom - 7} width="2.4" height="10" fill={palette.deep} />
            </g>
          ))}
          <path d="M0 116 H120 M0 128 H120" stroke={palette.paper} strokeWidth="3" opacity="0.06" />
          <rect x="84" y="129" width="16" height="13" fill={palette.deep} stroke={palette.line} strokeWidth="0.7" />
          <path d="M82 130 L92 121 L102 130 Z" fill={palette.deep} />
          <rect x="89" y="133" width="5" height="5" fill={palette.glow} opacity="0.9" />
          <Stars seed={seed} count={14} color={palette.paper} maxY={58} />
        </g>
      );
    case "crown":
      return (
        <g>
          {Array.from({ length: 12 }, (_, index) => (
            <path
              key={`ray-${index}`}
              d="M60 72 L52 0 H68 Z"
              fill={palette.glow}
              opacity="0.08"
              transform={`rotate(${index * 30} 60 72)`}
            />
          ))}
          <path
            d="M28 106 L38 66 L52 86 L60 54 L68 86 L82 66 L92 106 Z"
            fill={palette.accent}
            stroke={palette.glow}
            strokeWidth="1.2"
          />
          <rect x="28" y="106" width="64" height="8" rx="2" fill={palette.glow} opacity="0.9" />
          <circle cx="41" cy="97" r="2.8" fill={palette.deep} />
          <circle cx="60" cy="90" r="3" fill={palette.paper} opacity="0.85" />
          <circle cx="79" cy="97" r="2.8" fill={palette.deep} />
          <path d="M18 130 Q34 112 50 118 M102 130 Q86 112 70 118" fill="none" stroke={palette.line} strokeWidth="1" />
          <path d="M34 140 H86" stroke={palette.accent} strokeWidth="1.4" opacity="0.55" />
          <Stars seed={seed} count={20} color={palette.glow} maxY={55} />
        </g>
      );
    case "keyhole":
      return (
        <g>
          <path d="M24 154 V78 Q60 32 96 78 V154 Z" fill={palette.deep} stroke={palette.line} strokeWidth="1" />
          <path d="M34 150 V81 Q60 44 86 81 V150 Z" fill="none" stroke={palette.accent} strokeWidth="0.8" opacity="0.45" />
          <path d="M60 67 A17 17 0 0 1 69 98 L66 120 H54 L51 98 A17 17 0 0 1 60 67 Z" fill={palette.glow} opacity="0.9" />
          <path d="M60 67 L10 0 H110 Z" fill={beam} opacity="0.2" />
          <circle cx="60" cy="84" r="26" fill="none" stroke={palette.line} strokeWidth="0.7" opacity="0.55" />
          <circle cx="60" cy="84" r="34" fill="none" stroke={palette.line} strokeWidth="0.5" opacity="0.32" />
          <path d="M12 154 H108" stroke={palette.line} strokeWidth="1.2" />
          <Stars seed={seed} count={9} color={palette.paper} maxY={40} />
        </g>
      );
    case "desert":
      return (
        <g>
          <circle cx="78" cy="47" r="19" fill={palette.glow} opacity="0.9" />
          <circle cx="97" cy="35" r="8" fill={palette.accent} opacity="0.75" />
          <circle cx="78" cy="47" r="29" fill={palette.glow} opacity="0.1" />
          <path d="M0 126 Q28 106 54 128 T120 122 V180 H0 Z" fill={palette.deep} />
          <path d="M0 145 Q32 121 66 148 T120 142 V180 H0 Z" fill={palette.base} opacity="0.92" />
          <path d="M0 161 Q30 145 60 163 T120 157 V180 H0 Z" fill={palette.deep} opacity="0.9" />
          <path d="M31 151 V133 M28 151 H34" stroke={palette.paper} strokeWidth="1.1" opacity="0.7" />
          <circle cx="31" cy="129" r="2.2" fill={palette.paper} opacity="0.8" />
          <path d="M96 154 L99 123 L102 154 Z" fill={palette.deep} stroke={palette.line} strokeWidth="0.6" />
          <path d="M12 87 Q26 82 40 87 M62 92 Q74 87 86 92" fill="none" stroke={palette.line} strokeWidth="0.7" opacity="0.55" />
          <Stars seed={seed} count={8} color={palette.paper} maxY={45} />
        </g>
      );
    case "ruins":
      return (
        <g>
          <circle cx="84" cy="48" r="17" fill={palette.glow} opacity="0.82" />
          <path d="M0 150 L18 92 L30 150 M42 150 V112 L56 104 V150 M70 150 V84 L88 92 V150 M98 150 V120 L112 106 V150" fill={palette.deep} stroke={palette.line} strokeWidth="0.6" />
          <path d="M18 92 L12 82 L20 86 L24 78 L30 88" fill={palette.deep} />
          <path d="M62 0 L20 180 H55 Z" fill={beam} opacity="0.18" />
          <ellipse cx="36" cy="94" rx="15" ry="7" fill={palette.paper} opacity="0.08" />
          <ellipse cx="49" cy="81" rx="20" ry="9" fill={palette.paper} opacity="0.06" />
          <path d="M0 155 H120" stroke={palette.line} strokeWidth="1" />
          <path d="M8 166 H32 M46 171 H76 M88 164 H116" stroke={palette.accent} strokeWidth="1.2" opacity="0.38" />
          <Stars seed={seed} count={7} color={palette.paper} maxY={42} />
        </g>
      );
    case "clock":
      return (
        <g>
          <circle cx="60" cy="82" r="38" fill={palette.deep} stroke={palette.accent} strokeWidth="1.5" />
          <circle cx="60" cy="82" r="32" fill="none" stroke={palette.line} strokeWidth="0.8" />
          {Array.from({ length: 12 }, (_, index) => (
            <path
              key={`tick-${index}`}
              d="M60 48 V56"
              stroke={palette.paper}
              strokeWidth={index % 3 === 0 ? "1.8" : "0.8"}
              opacity={index % 3 === 0 ? "0.9" : "0.42"}
              transform={`rotate(${index * 30} 60 82)`}
            />
          ))}
          <path d="M60 82 V57 M60 82 L80 94" stroke={palette.glow} strokeWidth="2" strokeLinecap="round" />
          <circle cx="60" cy="82" r="3" fill={palette.paper} />
          <circle cx="60" cy="82" r="49" fill="none" stroke={palette.line} strokeWidth="0.6" strokeDasharray="3 7" opacity="0.55" />
          <circle cx="60" cy="82" r="57" fill="none" stroke={palette.line} strokeWidth="0.5" strokeDasharray="1 9" opacity="0.32" />
          <Stars seed={seed} count={16} color={palette.paper} maxY={170} />
        </g>
      );
    case "relic":
      return (
        <g>
          <path d="M20 154 V82 Q60 25 100 82 V154 Z" fill={palette.deep} stroke={palette.line} strokeWidth="1" />
          <path d="M31 154 V86 Q60 42 89 86 V154 Z" fill="none" stroke={palette.accent} strokeWidth="0.8" opacity="0.55" />
          <circle cx="60" cy="91" r="15" fill={palette.glow} opacity="0.24" />
          <circle cx="60" cy="91" r="10" fill="none" stroke={palette.glow} strokeWidth="1.4" />
          <path d="M60 63 A28 28 0 1 0 60 119 A28 28 0 0 0 60 63" fill="none" stroke={palette.line} strokeWidth="0.7" strokeDasharray="2 4" />
          <path d="M40 154 H80 M30 162 H90 M20 170 H100" stroke={palette.accent} strokeWidth="1.2" opacity="0.4" />
          <path d="M60 91 L20 0 H100 Z" fill={beam} opacity="0.14" />
          <Stars seed={seed} count={18} color={palette.glow} maxY={65} />
        </g>
      );
    case "chess":
      return (
        <g>
          <path d="M60 0 L8 180 H34 Z" fill={beam} opacity="0.35" />
          {Array.from({ length: 4 }, (_, row) => (
            <g key={`floor-${row}`}>
              {Array.from({ length: 8 }, (_, column) => (
                <polygon
                  key={`tile-${row}-${column}`}
                  points={
                    row === 0
                      ? `${column * 15},${150 + row * 7} ${column * 15 + 15},${150 + row * 7} ${column * 15 + 17},${157 + row * 7} ${column * 15 - 2},${157 + row * 7}`
                      : `${column * 15 - (row - 1) * 2},${150 + row * 7} ${column * 15 + 15 + (row - 1) * 2},${150 + row * 7} ${column * 15 + 15 + row * 2},${157 + row * 7} ${column * 15 - row * 2},${157 + row * 7}`
                  }
                  fill={(row + column) % 2 === 0 ? palette.paper : palette.deep}
                  opacity={(row + column) % 2 === 0 ? 0.16 : 0.72}
                />
              ))}
            </g>
          ))}
          <g fill={palette.deep} stroke={palette.line} strokeWidth="0.8">
            <path d="M38 142 V126 H42 L44 116 H34 L36 126 H40" />
            <circle cx="39" cy="108" r="6" />
            <path d="M33 142 H45 L43 134 H35 Z" />
          </g>
          <g fill={palette.deep} stroke={palette.accent} strokeWidth="0.9">
            <path d="M78 142 V122 H82 L84 110 H72 L74 122 H78" />
            <path d="M70 110 L72 101 L76 106 L79 98 L82 106 L86 101 L88 110 Z" />
            <circle cx="79" cy="93" r="4" />
            <path d="M72 142 H86 L84 132 H74 Z" />
          </g>
          <Stars seed={seed} count={10} color={palette.paper} maxY={45} />
        </g>
      );
    case "sky":
      return (
        <g>
          <circle cx="28" cy="42" r="16" fill={palette.glow} opacity="0.8" />
          <ellipse cx="33" cy="92" rx="28" ry="9" fill={palette.paper} opacity="0.1" />
          <ellipse cx="82" cy="72" rx="35" ry="11" fill={palette.paper} opacity="0.08" />
          <ellipse cx="60" cy="116" rx="48" ry="8" fill={palette.paper} opacity="0.06" />
          <path d="M8 150 Q30 138 55 148 T112 142" fill="none" stroke={palette.line} strokeWidth="0.8" opacity="0.6" />
          <path d="M22 62 Q50 54 82 65 M88 91 Q101 84 113 91" fill="none" stroke={palette.paper} strokeWidth="0.8" opacity="0.18" />
          <path d="M81 44 L96 39 L91 47 Z" fill={palette.paper} opacity="0.7" />
          <path d="M80 44 L64 48" stroke={palette.paper} strokeWidth="0.6" opacity="0.35" />
          <path d="M56 84 L74 79 L68 88 Z" fill={palette.accent} opacity="0.72" />
          <path d="M55 84 L35 91" stroke={palette.accent} strokeWidth="0.7" opacity="0.4" />
          <Stars seed={seed} count={12} color={palette.paper} maxY={100} />
        </g>
      );
  }
}

/**
 * اثر هنری محلی و اصیل برای کارت‌های بدون پوستر دارای مجوز.
 *
 * این تصویر «پوستر رسمی» هیچ فیلمی نیست؛ ترکیبی برداری، الهام‌گرفته از
 * درون‌مایهٔ اثر است تا هر فکت بدون وابستگی شبکه‌ای، تصویری مخصوص خود داشته
 * باشد. عنوان و سال روی خود تصویر هم دیده می‌شوند.
 */
export function CinemaKeyArt({
  fact,
  motif,
}: {
  fact: CinemaFact;
  motif: CinemaArtworkMotif;
}) {
  const rawUid = useId();
  const uid = rawUid.replace(/[^a-zA-Z0-9_-]/g, "");
  const seed = hashSeed(fact.id);
  const palette = buildPalette(motif, seed);
  const bgId = `cinema-bg-${uid}`;
  const glowId = `cinema-glow-${uid}`;
  const beamId = `cinema-beam-${uid}`;
  const vignetteId = `cinema-vignette-${uid}`;

  return (
    <div
      data-testid="cinema-key-art"
      data-motif={motif}
      className="absolute inset-0 overflow-hidden"
      aria-hidden
    >
      <svg
        viewBox="0 0 120 180"
        preserveAspectRatio="xMidYMid slice"
        className="size-full"
        focusable="false"
        aria-hidden
      >
        <defs>
          <linearGradient id={bgId} x1="0" y1="0" x2="0.9" y2="1">
            <stop offset="0%" stopColor={palette.base} />
            <stop offset="62%" stopColor={palette.deep} />
            <stop offset="100%" stopColor="#050507" />
          </linearGradient>
          <radialGradient id={glowId}>
            <stop offset="0%" stopColor={palette.glow} stopOpacity="0.72" />
            <stop offset="55%" stopColor={palette.glow} stopOpacity="0.2" />
            <stop offset="100%" stopColor={palette.glow} stopOpacity="0" />
          </radialGradient>
          <linearGradient id={beamId} x1="0.5" y1="0" x2="0.5" y2="1">
            <stop offset="0%" stopColor={palette.glow} stopOpacity="0.85" />
            <stop offset="100%" stopColor={palette.glow} stopOpacity="0" />
          </linearGradient>
          <radialGradient id={vignetteId} cx="50%" cy="38%" r="72%">
            <stop offset="55%" stopColor="#000000" stopOpacity="0" />
            <stop offset="100%" stopColor="#000000" stopOpacity="0.62" />
          </radialGradient>
        </defs>

        <rect width="120" height="180" fill={`url(#${bgId})`} />
        <ellipse cx="82" cy="43" rx="58" ry="45" fill={`url(#${glowId})`} opacity="0.55" />
        <KeyArtScene
          motif={motif}
          palette={palette}
          seed={seed}
          beamId={beamId}
        />
        <rect width="120" height="180" fill={`url(#${vignetteId})`} />
      </svg>

      <div className="absolute inset-0 flex flex-col justify-between p-1.5 text-white">
        <div className="flex items-start justify-between">
          <span className="flex size-4 items-center justify-center rounded-full border border-white/20 bg-black/35">
            {fact.kind === "series" ? (
              <Tv className="size-2.5" aria-hidden />
            ) : (
              <Film className="size-2.5" aria-hidden />
            )}
          </span>
          <span className="text-[4px] font-semibold uppercase tracking-[0.18em] text-white/45">
            CINEMA
          </span>
        </div>
        <div className="relative">
          <div className="pointer-events-none absolute inset-x-0 bottom-0 h-14 bg-gradient-to-t from-black/90 via-black/55 to-transparent" />
          <h4 className="relative line-clamp-3 break-words text-[7px] font-extrabold leading-[1.2] drop-shadow-[0_1px_2px_rgba(0,0,0,0.95)]">
            {toWesternDigits(fact.title)}
          </h4>
          <span className="relative mt-0.5 block text-[5px] font-medium tracking-[0.12em] text-white/60">
            {fact.year}
          </span>
        </div>
      </div>
    </div>
  );
}

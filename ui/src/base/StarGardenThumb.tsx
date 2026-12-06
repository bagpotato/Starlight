import { useMemo } from 'react';
import type { BloomSpecies, GardenMotif, StarGardenScene, StarVidItem } from '../theme/starVids';
import { mulberry32 } from './starGardenEngine';

export interface StarGardenThumbProps {
  item: StarVidItem;
  className?: string;
}

function starPolygonPoints(cx: number, cy: number, points: number, outerR: number, innerR: number): string {
  const coords: string[] = [];
  const total = points * 2;
  for (let i = 0; i < total; i++) {
    const ang = (i * Math.PI) / points - Math.PI / 2;
    const r = i % 2 === 0 ? outerR : innerR;
    coords.push(`${(cx + Math.cos(ang) * r).toFixed(1)},${(cy + Math.sin(ang) * r).toFixed(1)}`);
  }
  return coords.join(' ');
}

function renderThumbBloom(
  cx: number,
  cy: number,
  r: number,
  species: BloomSpecies,
  scene: StarGardenScene,
  key: string,
) {
  switch (species) {
    case 'orchid':
      return (
        <g key={key} transform={`translate(${cx} ${cy})`}>
          <ellipse cx="0" cy={-r * 0.62} rx={r * 0.28} ry={r * 0.65} fill={scene.bloomPrimary} />
          <ellipse cx={-r * 0.65} cy={r * 0.12} rx={r * 0.62} ry={r * 0.36} transform="rotate(-18)" fill={scene.bloomInner} />
          <ellipse cx={r * 0.65} cy={r * 0.12} rx={r * 0.62} ry={r * 0.36} transform="rotate(18)" fill={scene.bloomInner} />
          <path
            d={`M0,-2 C${r * 0.52},${r * 0.15} ${r * 0.38},${r * 0.85} 0,${r * 0.95} C${-r * 0.38},${r * 0.85} ${-r * 0.52},${r * 0.15} 0,-2 Z`}
            fill={scene.bloomHighlight}
          />
        </g>
      );
    case 'sakura':
      return (
        <g key={key} transform={`translate(${cx} ${cy})`}>
          {[0, 72, 144, 216, 288].map((deg) => (
            <path
              key={deg}
              transform={`rotate(${deg})`}
              d={`M0,0 C${r * 0.35},${-r * 0.4} ${r * 0.82},${-r * 0.36} ${r},${-r * 0.12} L${r * 0.82},0 L${r},${r * 0.12} C${r * 0.82},${r * 0.36} ${r * 0.35},${r * 0.4} 0,0 Z`}
              fill={scene.bloomPrimary}
            />
          ))}
          <circle cx="0" cy="0" r={r * 0.24} fill={scene.bloomHighlight} />
        </g>
      );
    case 'buttercup':
      return (
        <g key={key} transform={`translate(${cx} ${cy})`}>
          {[0, 60, 120, 180, 240, 300].map((deg) => (
            <ellipse
              key={deg}
              transform={`rotate(${deg})`}
              cx={r * 0.48}
              cy="0"
              rx={r * 0.46}
              ry={r * 0.36}
              fill={scene.bloomPrimary}
            />
          ))}
          <circle cx="0" cy="0" r={r * 0.38} fill={scene.bloomInner} />
          <circle cx="0" cy="0" r={r * 0.2} fill={scene.bloomHighlight} />
        </g>
      );
    case 'peony':
      return (
        <g key={key} transform={`translate(${cx} ${cy})`}>
          {[0, 45, 90, 135, 180, 225, 270, 315].map((deg) => (
            <ellipse
              key={deg}
              transform={`rotate(${deg})`}
              cx={r * 0.45}
              cy="0"
              rx={r * 0.5}
              ry={r * 0.36}
              fill={scene.bloomPrimary}
            />
          ))}
          <circle cx="0" cy="0" r={r * 0.52} fill={scene.bloomInner} />
          <circle cx="0" cy="0" r={r * 0.24} fill={scene.bloomHighlight} />
        </g>
      );
    case 'silver-rose':
    case 'rose':
    default:
      return (
        <g key={key} transform={`translate(${cx} ${cy})`}>
          {[0, 60, 120, 180, 240, 300].map((deg) => (
            <ellipse
              key={deg}
              transform={`rotate(${deg})`}
              cx={r * 0.42}
              cy="0"
              rx={r * 0.52}
              ry={r * 0.42}
              fill={scene.bloomPrimary}
              stroke={species === 'silver-rose' ? scene.bloomHighlight : 'none'}
              strokeWidth={species === 'silver-rose' ? 0.5 : 0}
            />
          ))}
          <circle cx="0" cy="0" r={r * 0.52} fill={scene.bloomInner} />
          <circle cx="0" cy="0" r={r * 0.24} fill={scene.bloomHighlight} />
        </g>
      );
  }
}

function renderThumbMotif(motif: GardenMotif, scene: StarGardenScene) {
  switch (motif) {
    case 'wordmark':
      return (
        <g>
          <circle cx="120" cy="66" r="46" fill="none" stroke={scene.heroStroke} strokeWidth="0.7" opacity="0.5" />
          <text
            x="120"
            y="72"
            textAnchor="middle"
            fontFamily='Georgia, "Times New Roman", serif'
            fontStyle="italic"
            fontWeight="600"
            fontSize="28"
            fill={scene.heroFill}
          >
            Starlight
          </text>
          <path
            d="M82,81 C104,86 136,77 158,82"
            fill="none"
            stroke={scene.vineColor}
            strokeWidth="1.2"
            strokeLinecap="round"
            opacity="0.7"
          />
          <polygon points={starPolygonPoints(162, 52, 4, 6, 1.6)} fill={scene.bloomPrimary} />
        </g>
      );
    case 'polar-star':
      return (
        <g>
          <circle cx="120" cy="67" r="36" fill="none" stroke={scene.heroStroke} strokeWidth="0.8" opacity="0.5" />
          <polygon
            points={starPolygonPoints(120, 67, 8, 30, 8)}
            fill={scene.heroFill}
            stroke={scene.heroStroke}
            strokeWidth="0.8"
          />
          <polygon points={starPolygonPoints(120, 67, 4, 34, 6.5)} fill={scene.heroFill} />
          <circle cx="120" cy="67" r="3.2" fill={scene.bloomHighlight} />
        </g>
      );
    case 'compass-star':
      return (
        <g>
          <circle cx="120" cy="67" r="36" fill="none" stroke={scene.heroStroke} strokeWidth="0.8" strokeDasharray="2 3" opacity="0.65" />
          <polygon
            points={starPolygonPoints(120, 67, 4, 24, 6)}
            transform="rotate(45 120 67)"
            fill={scene.heroFill}
            opacity="0.6"
          />
          <polygon
            points={starPolygonPoints(120, 67, 4, 35, 7.5)}
            fill={scene.heroFill}
            stroke={scene.heroStroke}
            strokeWidth="0.8"
          />
          <circle cx="120" cy="67" r="4" fill={scene.bloomPrimary} />
          <circle cx="120" cy="67" r="1.8" fill={scene.bloomHighlight} />
        </g>
      );
    case 'petal-star':
      return (
        <g transform="translate(120 67)">
          <circle cx="0" cy="0" r="35" fill="none" stroke={scene.heroStroke} strokeWidth="0.7" opacity="0.45" />
          {[0, 45, 90, 135, 180, 225, 270, 315].map((deg, idx) => {
            const len = idx % 2 === 0 ? 31 : 22;
            const w = idx % 2 === 0 ? 5.5 : 4;
            return (
              <path
                key={deg}
                transform={`rotate(${deg})`}
                d={`M0,0 C${len * 0.25},${-w} ${len * 0.72},${-w * 0.55} ${len},0 C${len * 0.72},${w * 0.55} ${len * 0.25},${w} 0,0 Z`}
                fill={scene.heroFill}
                opacity={idx % 2 === 0 ? 0.96 : 0.68}
                stroke={scene.heroStroke}
                strokeWidth="0.5"
              />
            );
          })}
          <circle cx="0" cy="0" r="4.2" fill={scene.bloomPrimary} />
          <circle cx="0" cy="0" r="1.9" fill={scene.bloomHighlight} />
        </g>
      );
    case 'botanical-star':
      return (
        <g>
          <circle cx="120" cy="67" r="31" fill="none" stroke={scene.vineColor} strokeWidth="1.4" opacity="0.85" />
          {[0, 60, 120, 180, 240, 300].map((deg) => (
            <ellipse
              key={deg}
              transform={`translate(120 67) rotate(${deg}) translate(31 0) rotate(28)`}
              cx="0"
              cy="0"
              rx="6"
              ry="2.6"
              fill={scene.leafColor}
            />
          ))}
          <polygon
            points={starPolygonPoints(120, 67, 6, 25, 8.5)}
            fill={scene.heroFill}
            stroke={scene.heroStroke}
            strokeWidth="0.8"
          />
          <polygon points={starPolygonPoints(120, 67, 4, 6, 1.8)} fill={scene.bloomHighlight} />
        </g>
      );
  }
}

export function StarGardenThumb({ item, className }: StarGardenThumbProps) {
  const { scene } = item;
  const safeId = item.id.replace(/[^a-z0-9_-]/gi, '');
  const bgId = `sl-thumb-bg-${safeId}`;
  const aura1Id = `sl-thumb-a1-${safeId}`;
  const aura2Id = `sl-thumb-a2-${safeId}`;

  const particles = useMemo(() => {
    const rand = mulberry32(scene.seed ^ 0x51a7);
    return Array.from({ length: 10 }, () => ({
      x: 14 + rand() * 212,
      y: 12 + rand() * 111,
      r: 1.1 + rand() * 1.9,
      sparkle: rand() > 0.55,
      opacity: 0.4 + rand() * 0.5,
    }));
  }, [scene.seed]);

  return (
    <svg
      viewBox="0 0 240 135"
      preserveAspectRatio="xMidYMid slice"
      className={className}
      aria-hidden="true"
      data-garden-thumb={item.id}
    >
      <defs>
        <linearGradient id={bgId} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={scene.bgStops[0]} />
          <stop offset="52%" stopColor={scene.bgStops[1]} />
          <stop offset="100%" stopColor={scene.bgStops[2]} />
        </linearGradient>
        <radialGradient id={aura1Id} cx="50%" cy="48%" r="54%">
          <stop offset="0%" stopColor={scene.auraColor} />
          <stop offset="100%" stopColor={scene.auraColor} stopOpacity="0" />
        </radialGradient>
        <radialGradient id={aura2Id} cx="84%" cy="22%" r="42%">
          <stop offset="0%" stopColor={scene.auraSecondary} />
          <stop offset="100%" stopColor={scene.auraSecondary} stopOpacity="0" />
        </radialGradient>
      </defs>

      {/* Atmospheric widescreen backdrop */}
      <rect width="240" height="135" fill={`url(#${bgId})`} />
      <rect width="240" height="135" fill={`url(#${aura1Id})`} />
      <rect width="240" height="135" fill={`url(#${aura2Id})`} />

      {/* Ambient particles */}
      {particles.map((p, idx) =>
        p.sparkle ? (
          <polygon
            key={idx}
            points={starPolygonPoints(p.x, p.y, 4, p.r * 2.1, p.r * 0.5)}
            fill={scene.particleColor}
            opacity={p.opacity}
          />
        ) : (
          <circle
            key={idx}
            cx={p.x}
            cy={p.y}
            r={p.r}
            fill={scene.particleColor}
            opacity={p.opacity}
          />
        ),
      )}

      {/* Corner framing botanical vines */}
      <g fill="none" stroke={scene.vineColor} strokeWidth="2.1" strokeLinecap="round">
        <path d="M-4,16 C22,12 36,34 56,42" />
        <path d="M244,18 C216,14 202,36 184,42" />
        <path d="M8,139 C18,108 38,104 54,88" />
        <path d="M232,139 C220,108 202,104 186,88" />
      </g>

      {/* Miniature corner leaves */}
      <g fill={scene.leafColor}>
        <ellipse cx="26" cy="24" rx="7" ry="3.2" transform="rotate(-24 26 24)" />
        <ellipse cx="38" cy="36" rx="6.5" ry="3" transform="rotate(32 38 36)" />
        <ellipse cx="212" cy="26" rx="7" ry="3.2" transform="rotate(24 212 26)" />
        <ellipse cx="200" cy="38" rx="6.5" ry="3" transform="rotate(-30 200 38)" />
        <ellipse cx="26" cy="112" rx="7.5" ry="3.3" transform="rotate(-48 26 112)" />
        <ellipse cx="42" cy="100" rx="6.5" ry="3" transform="rotate(14 42 100)" />
        <ellipse cx="214" cy="112" rx="7.5" ry="3.3" transform="rotate(48 214 112)" />
        <ellipse cx="198" cy="100" rx="6.5" ry="3" transform="rotate(-14 198 100)" />
      </g>

      {/* Hero celestial or typographic motif */}
      {renderThumbMotif(scene.motif, scene)}

      {/* Corner species blossoms */}
      {renderThumbBloom(56, 42, 9.5, scene.bloomSpecies, scene, 'b-tl')}
      {renderThumbBloom(184, 42, 8.8, scene.bloomSpecies, scene, 'b-tr')}
      {renderThumbBloom(54, 88, 10.2, scene.bloomSpecies, scene, 'b-bl')}
      {renderThumbBloom(186, 88, 9.2, scene.bloomSpecies, scene, 'b-br')}

      {/* Miniature butterfly */}
      <g transform="translate(166 28) rotate(-22) scale(0.62)">
        <path d="M0,-1 C8,-12 19,-10 16,-1 C14,4 6,4 0,1 Z" fill={scene.butterflyPrimary} />
        <path d="M0,-1 C-8,-12 -19,-10 -16,-1 C-14,4 -6,4 0,1 Z" fill={scene.butterflyPrimary} />
        <path d="M0,1 C9,2 13,8 9,12 C5,14 2,9 0,5 Z" fill={scene.butterflyPrimary} />
        <path d="M0,1 C-9,2 -13,8 -9,12 C-5,14 -2,9 0,5 Z" fill={scene.butterflyPrimary} />
        <circle cx="8" cy="-3" r="2.5" fill={scene.butterflyAccent} />
        <circle cx="-8" cy="-3" r="2.5" fill={scene.butterflyAccent} />
      </g>
    </svg>
  );
}

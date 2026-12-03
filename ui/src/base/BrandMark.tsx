import { useId } from 'react';

export interface BrandMarkProps {
  size?: number;
  className?: string;
}

/** 2.5D faceted Starlight four-point mark matching brand/web/mark-16.svg. */
export function BrandMark({ size = 16, className }: BrandMarkProps) {
  const uid = useId().replace(/:/g, '');
  const bodyId = `sl-m16-body-${uid}`;
  const hlId = `sl-m16-hl-${uid}`;

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={bodyId} x1="2.5" y1="2.5" x2="13.5" y2="13.5" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#4E7FFF" />
          <stop offset="100%" stopColor="#2F66F5" />
        </linearGradient>
        <linearGradient id={hlId} x1="4" y1="2" x2="9" y2="9" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#DCE7FA" />
          <stop offset="100%" stopColor="#7AA4FF" />
        </linearGradient>
      </defs>
      <path
        fill={`url(#${bodyId})`}
        d="M 7.8 2 Q 8 1 8.2 2 C 8.5 3.5 9 5 10 6 C 11 7 12.5 7.5 14 7.8 Q 15 8 14 8.2 C 12.5 8.5 11 9 10 10 C 9 11 8.5 12.5 8.2 14 Q 8 15 7.8 14 C 7.5 12.5 7 11 6 10 C 5 9 3.5 8.5 2 8.2 Q 1 8 2 7.8 C 3.5 7.5 5 7 6 6 C 7 5 7.5 3.5 7.8 2 Z"
      />
      <path
        fill="#8BB2FF"
        fillOpacity="0.85"
        d="M 8 8 L 1.5 8 Q 1.5 7.9 2 7.8 C 3.5 7.5 5 7 6 6 C 7 5 7.5 3.5 7.8 2 Q 7.9 1.5 8 1.5 Z"
      />
      <path fill={`url(#${hlId})`} d="M 8 8 L 6 6 C 7 5 7.5 3.5 7.8 2 Q 7.9 1.5 8 1.5 Z" />
      <path
        fill="#1D45B8"
        fillOpacity="0.55"
        d="M 8 8 L 14.5 8 Q 14.5 8.1 14 8.2 C 12.5 8.5 11 9 10 10 C 9 11 8.5 12.5 8.2 14 Q 8.1 14.5 8 14.5 Z"
      />
    </svg>
  );
}

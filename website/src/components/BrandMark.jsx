import { useId } from 'react';

export function BrandMark({ size = 24, className = '' }) {
  const uid = useId().replace(/:/g, '');
  const bodyId = `sl-site-body-${uid}`;
  const hlTopId = `sl-site-hl-top-${uid}`;
  const hlLeftId = `sl-site-hl-left-${uid}`;

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={bodyId} x1="4" y1="3.5" x2="20" y2="21" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#4E7FFF" />
          <stop offset="55%" stopColor="#2F66F5" />
          <stop offset="100%" stopColor="#2352D1" />
        </linearGradient>
        <linearGradient id={hlTopId} x1="8" y1="2.5" x2="12.5" y2="12.5" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#DCE7FA" />
          <stop offset="100%" stopColor="#8BB2FF" />
        </linearGradient>
        <linearGradient id={hlLeftId} x1="2.5" y1="9.5" x2="12.5" y2="12.5" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#BDD4FF" />
          <stop offset="100%" stopColor="#6E9AFF" />
        </linearGradient>
      </defs>
      <path
        fill={`url(#${bodyId})`}
        d="M 11.8 2.6 Q 12 1.4 12.2 2.6 C 12.6 5 13.2 7.8 14.7 9.3 C 16.2 10.8 19 11.4 21.4 11.8 Q 22.6 12 21.4 12.2 C 19 12.6 16.2 13.2 14.7 14.7 C 13.2 16.2 12.6 19 12.2 21.4 Q 12 22.6 11.8 21.4 C 11.4 19 10.8 16.2 9.3 14.7 C 7.8 13.2 5 12.6 2.6 12.2 Q 1.4 12 2.6 11.8 C 5 11.4 7.8 10.8 9.3 9.3 C 10.8 7.8 11.4 5 11.8 2.6 Z"
      />
      <path
        fill={`url(#${hlLeftId})`}
        d="M 12 12 L 2 12 Q 2 11.9 2.6 11.8 C 5 11.4 7.8 10.8 9.3 9.3 C 10.8 7.8 11.4 5 11.8 2.6 Q 11.9 2 12 2 Z"
      />
      <path
        fill={`url(#${hlTopId})`}
        d="M 12 12 L 9.3 9.3 C 10.8 7.8 11.4 5 11.8 2.6 Q 11.9 2 12 2 Z"
      />
      <path
        fill="#1D45B8"
        fillOpacity="0.54"
        d="M 12 12 L 22 12 Q 22 12.1 21.4 12.2 C 19 12.6 16.2 13.2 14.7 14.7 C 13.2 16.2 12.6 19 12.2 21.4 Q 12.1 22 12 22 Z"
      />
      <path
        fill="#172033"
        fillOpacity="0.2"
        d="M 12 12 L 14.7 14.7 C 13.2 16.2 12.6 19 12.2 21.4 Q 12.1 22 12 22 Z"
      />
    </svg>
  );
}

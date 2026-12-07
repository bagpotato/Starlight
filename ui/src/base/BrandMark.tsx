export interface BrandMarkProps {
  size?: number;
  className?: string;
}

/** Botanical five-point star & rose Starlight emblem matching brand/web/mark-24.svg. */
export function BrandMark({ size = 16, className }: BrandMarkProps) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 100 100"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <rect
        x="4"
        y="4"
        width="92"
        height="92"
        rx="22"
        fill="#F2EEE4"
        stroke="#16228A"
        strokeOpacity="0.16"
        strokeWidth="1.8"
      />
      <polygon
        fill="#121210"
        points="54.7,37.8 58.6,49.0 70.7,49.0 60.9,56.5 64.5,68.0 54.7,61.0 44.9,68.0 48.5,56.5 38.8,49.0 50.8,49.0"
      />
      <g stroke="#192C98" strokeLinecap="round" strokeLinejoin="round" fill="none">
        <path
          d="M 45.2 49.8 C 39.2 53.6, 33.4 55.6, 26.2 55.0 C 21.8 54.6, 17.6 55.4, 13.8 58.2"
          strokeWidth="2.4"
        />
        <path
          d="M 22.8 54.8 C 19.8 52.8, 17.2 49.8, 18.0 46.8 C 18.8 44.2, 22.4 44.5, 22.4 47.4 C 22.4 48.8, 21.2 49.4, 20.2 48.8"
          strokeWidth="2.0"
        />
        <path d="M 32.8 54.8 C 31.4 59.4, 29.8 63.6, 29.6 69.2" strokeWidth="2.1" />
        <path
          d="M 65.0 60.5 C 62.2 55.4, 62.2 49.6, 65.2 44.6 C 67.6 40.6, 71.0 37.8, 72.8 34.8"
          strokeWidth="2.4"
        />
        <path
          d="M 62.6 54.8 C 67.4 55.2, 72.4 54.4, 77.6 52.0 C 82.4 49.8, 86.2 47.4, 88.6 49.6 C 90.6 51.4, 89.2 55.4, 85.8 55.0 C 83.8 54.7, 83.4 52.6, 84.8 51.6"
          strokeWidth="2.2"
        />
        <path d="M 69.4 39.2 L 71.8 40.2" strokeWidth="1.6" />
        <path d="M 76.8 52.2 L 78.0 54.4" strokeWidth="1.6" />
      </g>
      <path
        fill="#192C98"
        d="M 24.4 54.6 C 19.6 54.2, 13.8 56.6, 10.6 61.6 C 15.8 61.8, 21.6 59.6, 24.4 54.6 Z"
      />
      <path
        d="M 22.4 55.8 C 18.8 57.2, 15.6 58.8, 12.6 60.5"
        stroke="#F2EEE4"
        strokeWidth="1.05"
        strokeLinecap="round"
      />
      <path
        fill="#192C98"
        d="M 29.5 67.2 C 26.2 71.2, 26.4 76.8, 29.8 80.6 C 32.6 76.2, 32.6 70.6, 29.5 67.2 Z"
      />
      <path
        d="M 29.6 69.2 C 29.4 72.8, 29.4 75.8, 29.7 78.4"
        stroke="#F2EEE4"
        strokeWidth="0.95"
        strokeLinecap="round"
      />
      <path
        fill="#F23018"
        d="M 74.2 24.4 C 76.4 23.8, 78.8 25.0, 79.4 27.0 C 81.2 28.0, 81.4 30.8, 79.8 32.4 C 80.0 34.4, 77.8 36.2, 75.6 35.8 C 73.6 36.8, 70.6 35.8, 69.8 34.0 C 67.6 33.4, 67.2 30.6, 68.4 28.8 C 68.2 26.6, 70.4 24.4, 72.6 25.0 C 73.2 24.5, 73.8 24.4, 74.2 24.4 Z"
      />
      <path
        d="M 74.4 29.9 C 75.1 29.7, 75.4 30.6, 74.7 31.1 C 73.6 31.7, 72.2 30.7, 72.5 29.4 C 72.9 27.8, 75.1 27.4, 76.4 28.5 C 77.9 29.8, 77.2 32.4, 75.2 33.1 C 72.8 33.9, 70.2 32.5, 70.0 30.2 M 70.2 33.2 C 71.8 34.5, 75.6 34.7, 77.8 33.2"
        stroke="#F2EEE4"
        strokeWidth="1.15"
        strokeLinecap="round"
        fill="none"
      />
    </svg>
  );
}

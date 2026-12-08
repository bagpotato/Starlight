/** The visitor's system, to preselect its download. Android is not desktop Linux. */
export function detectPlatform() {
  const ua = typeof navigator === 'undefined' ? '' : navigator.userAgent;
  return /Linux/.test(ua) && !/Android/.test(ua) ? 'linux' : 'windows';
}

// Applies a stored color-scheme before first paint. External (not inline) so the pages work under a
// CSP without script-src 'unsafe-inline'; loaded as a classic blocking script in <head>.
try {
  var s = localStorage.getItem('color-scheme');
  if (s === 'light' || s === 'dark') {
    document.querySelector('meta[name="color-scheme"]').content = s;
  }
} catch (e) {}

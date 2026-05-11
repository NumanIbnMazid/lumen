/* Runs before the app bundle so :root[data-theme] tokens exist on first paint (extra webviews on Windows). */
(() => {
  try {
    const m = window.matchMedia('(prefers-color-scheme: dark)');
    document.documentElement.setAttribute('data-theme', m.matches ? 'midnight' : 'daybreak');
  } catch {
    document.documentElement.setAttribute('data-theme', 'midnight');
  }
})();

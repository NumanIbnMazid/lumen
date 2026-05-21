/* Runs before the app bundle so :root[data-theme] tokens exist on first paint (extra webviews on Windows). */
(() => {
  const applyBootTheme = (theme) => {
    document.documentElement.setAttribute('data-theme', theme);
    const bg = theme === 'daybreak' ? '#f7f5f0' : theme === 'eclipse' ? '#000000' : '#07070b';
    document.documentElement.style.backgroundColor = bg;
    document.documentElement.style.colorScheme = theme === 'daybreak' ? 'light' : 'dark';
    if (document.body) {
      document.body.style.backgroundColor = bg;
      document.body.style.margin = '0';
    }
  };
  try {
    const m = window.matchMedia('(prefers-color-scheme: dark)');
    applyBootTheme(m.matches ? 'midnight' : 'daybreak');
  } catch {
    applyBootTheme('midnight');
  }
})();

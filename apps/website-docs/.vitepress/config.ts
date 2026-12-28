import { defineConfig } from 'vitepress';

export default defineConfig({
  title: 'Lumen',
  description: 'Privacy-first AI meeting companion',
  // GitHub Pages serves this project under /lumen/.
  base: '/lumen/',
  themeConfig: {
    nav: [
      { text: 'Home', link: '/' },
      { text: 'Setup guide', link: '/quickstart' },
      { text: 'Download', link: 'https://github.com/NumanIbnMazid/lumen/releases/latest' },
    ],
    sidebar: [
      {
        text: 'Getting Started',
        items: [
          { text: 'Welcome', link: '/' },
          { text: 'Setup guide', link: '/quickstart' },
          { text: 'Providers', link: '/providers' },
          { text: 'Data and backup', link: '/data-and-backup' },
        ],
      },
    ],
    socialLinks: [{ icon: 'github', link: 'https://github.com/NumanIbnMazid/lumen' }],
    footer: {
      message: 'Released under the AGPL-3.0 License.',
      copyright: 'Copyright © 2024 Numan Ibn Mazid',
    },
  },
});

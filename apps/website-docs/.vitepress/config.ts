import { defineConfig } from 'vitepress';

export default defineConfig({
  title: 'Lumen',
  description: 'Privacy-first AI meeting companion',
  themeConfig: {
    nav: [
      { text: 'Home', link: '/' },
      { text: 'Quickstart', link: '/quickstart' },
    ],
    sidebar: [
      {
        text: 'Getting Started',
        items: [
          { text: 'Welcome', link: '/' },
          { text: 'Quickstart', link: '/quickstart' },
          { text: 'Providers', link: '/providers' },
          { text: 'Data and backup', link: '/data-and-backup' },
        ],
      },
    ],
    socialLinks: [{ icon: 'github', link: 'https://github.com/numanibnmazid/lumen' }],
    footer: {
      message: 'Released under the AGPL-3.0 License.',
      copyright: 'Copyright © 2024 Numan Ibn Mazid',
    },
  },
});

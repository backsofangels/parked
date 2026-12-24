import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://backsofangels.github.io',
  base: '/parked',
  // The banner, the screenshots and the fonts live in the repository, one level up.
  vite: { server: { fs: { allow: ['..'] } } },
});

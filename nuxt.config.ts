export default defineNuxtConfig({
  compatibilityDate: '2025-11-01',
  ssr: false,
  devtools: { enabled: false },
  telemetry: false,
  app: {
    head: {
      title: 'Imbuss-bude · Demomodus',
      htmlAttrs: { lang: 'de-AT' },
      link: [{ rel: 'icon', href: '/stand.svg' }],
    },
  },
  experimental: { appManifest: false },
})

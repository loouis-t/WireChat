export default defineNuxtConfig({
  compatibilityDate: '2026-12-01',
  ssr: false,
  modules: ['@nuxt/ui'],
  css: ['~/assets/css/main.css'],
  devtools: { enabled: false },
  telemetry: false,
  app: {
    head: {
      title: 'WireChat',
      link: [{ rel: 'icon', type: 'image/svg+xml', href: '/logo.svg' }]
    }
  },
  router: { options: { hashMode: true } },
  icon: {
    fallbackToApi: false,
    clientBundle: { scan: true }
  },
  devServer: {
    host: process.env.TAURI_DEV_HOST || 'localhost',
    port: 3000
  },
  vite: {
    clearScreen: false,
    server: { strictPort: true }
  }
})

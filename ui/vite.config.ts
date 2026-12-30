/// <reference types="vitest/config" />
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { svelteTesting } from '@testing-library/svelte/vite'
import { defineConfig, type Plugin } from 'vite'

// A window left from an earlier dev server can ask for a component's styles
// before the component. The Svelte plugin only has them once the component is
// compiled, and otherwise fails with "Unknown word", so compile it first.
const stylesAfterComponent: Plugin = {
  name: 'styles-after-component',
  apply: 'serve',
  configureServer(server) {
    server.middlewares.use(async (req, _res, next) => {
      const [path, query = ''] = (req.url ?? '').split('?')
      if (path.endsWith('.svelte') && query.includes('type=style')) {
        // A component that does not compile is reported by its own request.
        await server.transformRequest(path).catch(() => {})
      }
      next()
    })
  },
}

// https://vite.dev/config/
export default defineConfig({
  plugins: [stylesAfterComponent, svelte(), svelteTesting()],
  server: {
    // tauri.conf.json devUrl points here.
    port: 1420,
    strictPort: true,
  },
  // The MapLibre worker is an ES module.
  worker: { format: 'es' },
  build: {
    // Tauri serves assets from disk, not a network, so chunk size has no
    // load-time cost. maplibre-gl is ~1 MB minified on its own and cannot
    // be shrunk further, so the default 500 kB warning is noise here.
    chunkSizeWarningLimit: 1050,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            // Keep the big map library in its own chunk so app changes
            // don't rebuild/reparse it.
            { name: 'maplibre', test: /node_modules[\\/]maplibre-gl/ },
          ],
        },
      },
    },
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
  },
})
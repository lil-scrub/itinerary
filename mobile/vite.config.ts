import { fileURLToPath } from 'node:url'
import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'

const webPlatform = fileURLToPath(new URL('../frontend/src/platform.ts', import.meta.url))
const appPlatform = fileURLToPath(new URL('src/platform.ts', import.meta.url))
const frontendModules = fileURLToPath(new URL('../frontend/node_modules/', import.meta.url))

/** Wherever the frontend imports its platform.ts, it gets the apps' one instead. */
function appPlatformPlugin(): Plugin {
  return {
    name: 'app-platform',
    enforce: 'pre',
    async resolveId(source, importer, options) {
      if (!importer || importer === appPlatform) return null
      const resolved = await this.resolve(source, importer, { ...options, skipSelf: true })
      return resolved?.id === webPlatform ? appPlatform : null
    },
  }
}

export default defineConfig({
  plugins: [appPlatformPlugin(), react()],
  // React comes from the frontend's own install, so there's one copy and one version to keep.
  resolve: { alias: [{ find: /^(react|react-dom)(\/.*)?$/, replacement: `${frontendModules}$1$2` }] },
  server: { fs: { allow: ['..'] } },
})

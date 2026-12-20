import { defineConfig } from 'vitest/config'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  // Keep public URLs like /stand.svg out of the Windows file resolver.
  plugins: [vue({ template: { transformAssetUrls: false } })],
  test: { include: ['tests/**/*.test.ts'] },
})

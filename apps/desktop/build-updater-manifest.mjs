import { readFileSync } from 'node:fs'
import { basename } from 'node:path'

const [version, archive, assetBase] = process.argv.slice(2)
if (!version || !archive?.endsWith('.app.tar.gz') || !assetBase) {
  throw new Error('Usage: node build-updater-manifest.mjs VERSION UNIVERSAL.app.tar.gz RELEASE_ASSET_BASE_URL')
}

const base = new URL(assetBase.endsWith('/') ? assetBase : `${assetBase}/`)
if (base.protocol !== 'https:' || base.search || base.hash) {
  throw new Error('The release asset base must be an HTTPS directory URL')
}

const signature = readFileSync(`${archive}.sig`, 'utf8').trim()
if (!signature) throw new Error('The updater archive signature is empty')

const url = new URL(encodeURIComponent(basename(archive)), base).href
const entry = { signature, url }
const manifest = {
  version,
  platforms: {
    'darwin-aarch64': entry,
    'darwin-x86_64': entry,
  },
}
process.stdout.write(`${JSON.stringify(manifest, null, 2)}\n`)

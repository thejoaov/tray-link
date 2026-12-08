import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { mkdtempSync, rmdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const version = '3.0.3'
const base = 'https://example.test/releases/download/v3.0.3'
const generator = fileURLToPath(new URL('../apps/desktop/build-updater-manifest.mjs', import.meta.url))
const dir = mkdtempSync(join(tmpdir(), 'tray-link-windows-updater-'))
const setup = join(dir, `Tray.Link-${version}.Setup.exe`)
const bytes = Buffer.from('fixture Windows installer')
const keyId = Buffer.from('trialKey')
const { privateKey, publicKey } = generateKeyPairSync('ed25519')

function minisignKey(key) {
  const raw = key.export({ format: 'der', type: 'spki' }).subarray(-32)
  return Buffer.from(`untrusted comment: test key\n${Buffer.concat([Buffer.from('Ed'), keyId, raw]).toString('base64')}\n`).toString('base64')
}

function signPackage(signedVersion) {
  const hash = createHash('blake2b512').update(bytes).digest()
  const signature = sign(null, hash, privateKey)
  const comment = `timestamp:1\tversion:${signedVersion}`
  const global = sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey)
  const encoded = Buffer.concat([Buffer.from('ED'), keyId, signature]).toString('base64')
  const packet = Buffer.from(`untrusted comment: test signature\n${encoded}\ntrusted comment: ${comment}\n${global.toString('base64')}\n`).toString('base64')
  writeFileSync(`${setup}.sig`, packet)
  return packet
}

function manifest(key = publicKey, url = base) {
  const result = spawnSync(process.execPath, [generator, version, setup, url], {
    encoding: 'utf8',
    env: { ...process.env, TAURI_UPDATER_PUBLIC_KEY: minisignKey(key) },
  })
  assert.ifError(result.error)
  return result
}

try {
  writeFileSync(setup, bytes)
  const signature = signPackage(version)
  const good = manifest()
  assert.equal(good.status, 0, good.stderr)
  assert.deepEqual(JSON.parse(good.stdout), {
    version,
    platforms: { 'windows-x86_64': { signature, url: `${base}/Tray.Link-${version}.Setup.exe` } },
  })
  assert.notEqual(manifest(generateKeyPairSync('ed25519').publicKey).status, 0)
  assert.notEqual(manifest(publicKey, base.replace('https:', 'http:')).status, 0)
  writeFileSync(setup, Buffer.concat([bytes, Buffer.from('altered')]))
  assert.notEqual(manifest().status, 0)
  writeFileSync(setup, bytes)
  signPackage('3.0.2')
  assert.notEqual(manifest().status, 0)
  console.log('PASS Windows manifest binds the release asset URL to the signed NSIS package and rejects tampering, wrong keys and wrong versions')
} finally {
  rmSync(`${setup}.sig`, { force: true })
  rmSync(setup, { force: true })
  rmdirSync(dir)
}

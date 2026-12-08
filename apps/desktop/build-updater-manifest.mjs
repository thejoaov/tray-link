import { createHash, createPublicKey, verify } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { basename } from 'node:path'

const [version, archive, assetBase] = process.argv.slice(2)
const windows = archive && basename(archive) === `Tray.Link-${version}.Setup.exe`
if (!version || !(windows || archive?.endsWith('.app.tar.gz')) || !assetBase) {
  throw new Error('Usage: node build-updater-manifest.mjs VERSION RELEASE_PACKAGE RELEASE_ASSET_BASE_URL')
}

const base = new URL(assetBase.endsWith('/') ? assetBase : `${assetBase}/`)
if (base.protocol !== 'https:' || base.search || base.hash) {
  throw new Error('The release asset base must be an HTTPS directory URL')
}

const signature = readFileSync(`${archive}.sig`, 'utf8').trim()
if (!signature) throw new Error('The updater archive signature is empty')
if (windows) verifyWindowsSignature()

const url = new URL(encodeURIComponent(basename(archive)), base).href
const entry = { signature, url }
const manifest = {
  version,
  platforms: windows ? { 'windows-x86_64': entry } : { 'darwin-aarch64': entry, 'darwin-x86_64': entry },
}
process.stdout.write(`${JSON.stringify(manifest, null, 2)}\n`)

function verifyWindowsSignature() {
  const publicKey = process.env.TAURI_UPDATER_PUBLIC_KEY?.trim()
  if (!publicKey) throw new Error('The Windows updater public key is empty')
  const decode = (value) => Buffer.from(value, 'base64')
  const [, encodedKey] = decode(publicKey).toString('utf8').trim().split(/\r?\n/)
  const [, encodedSignature, comment, encodedGlobalSignature] = decode(signature).toString('utf8').trimEnd().split(/\r?\n/)
  const key = decode(encodedKey ?? '')
  const signed = decode(encodedSignature ?? '')
  const globalSignature = decode(encodedGlobalSignature ?? '')
  const prefix = 'trusted comment: '
  if (key.length !== 42 || key.toString('ascii', 0, 2) !== 'Ed' || signed.length !== 74 ||
      signed.toString('ascii', 0, 2) !== 'ED' || !key.subarray(2, 10).equals(signed.subarray(2, 10)) ||
      !comment?.startsWith(prefix) || globalSignature.length !== 64) {
    throw new Error('The Windows updater signature does not match the configured public key or format')
  }
  const spki = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), key.subarray(10)])
  const verifier = createPublicKey({ key: spki, format: 'der', type: 'spki' })
  const payloadSignature = signed.subarray(10)
  const trustedComment = comment.slice(prefix.length)
  const hash = createHash('blake2b512').update(readFileSync(archive)).digest()
  if (!verify(null, hash, verifier, payloadSignature) ||
      !verify(null, Buffer.concat([payloadSignature, Buffer.from(trustedComment)]), verifier, globalSignature)) {
    throw new Error('The Windows updater signature is invalid')
  }
  if (!trustedComment.split('\t').includes(`version:${version}`)) {
    throw new Error('The Windows updater signature does not bind the release version')
  }
}

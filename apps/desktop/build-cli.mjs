import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const desktop = dirname(fileURLToPath(import.meta.url))
const cli = resolve(desktop, '../cli-rust')
const [target, profile, ...extra] = process.argv.slice(2)
if (extra.length || (profile && profile !== '--installed-profile')) {
  throw new Error('Usage: node build-cli.mjs [TARGET [--installed-profile]]')
}
const triple = target ?? execFileSync('rustc', ['--print', 'host-tuple'], { encoding: 'utf8' }).trim()
if (!/^[a-z0-9_]+(?:-[a-z0-9_]+)+$/.test(triple)) throw new Error(`Invalid Rust target: ${triple}`)

const targetDirectory = join(cli, 'target')
const binaries = join(desktop, 'src-tauri', 'binaries', profile ? 'installed' : '')
const features = profile ? ['--features', 'installed-profile'] : []
const targets = triple === 'universal-apple-darwin' ? ['aarch64-apple-darwin', 'x86_64-apple-darwin'] : [triple]
mkdirSync(binaries, { recursive: true })

const sidecars = targets.map((target) => {
  execFileSync(
    'cargo',
    ['build', '--locked', '--release', '--target', target, '--target-dir', targetDirectory, '--manifest-path', join(cli, 'Cargo.toml'), ...features],
    { stdio: 'inherit' },
  )
  const extension = target.split('-').includes('windows') ? '.exe' : ''
  const output = join(binaries, `tlink-${target}${extension}`)
  copyFileSync(join(targetDirectory, target, 'release', `tlink-preview${extension}`), output)
  return output
})

if (triple === 'universal-apple-darwin') {
  execFileSync('lipo', ['-create', ...sidecars, '-output', join(binaries, 'tlink-universal-apple-darwin')], {
    stdio: 'inherit',
  })
}

if (triple.split('-').includes('linux')) {
  // A system package puts sidecars in /usr/bin. Keep tlink private until
  // the user installs the command from Settings.
  const resources = { [`binaries/${profile ? 'installed/' : ''}tlink-${triple}`]: 'cli/tlink' }
  if (profile) resources['../electron-tlink-compat.cjs'] = 'resources/app/.vite/build/cli/index.js'
  const config = {
    bundle: {
      active: true,
      resources,
      linux: {
        deb: { depends: ['pkexec | policykit-1'] },
        rpm: { depends: ['polkit'] },
      },
    },
  }
  writeFileSync(join(binaries, 'tlink-linux.conf.json'), `${JSON.stringify(config, null, 2)}\n`)
}

import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const desktop = dirname(fileURLToPath(import.meta.url))
const cli = resolve(desktop, '../cli-rust')
const triple = process.argv[2] ?? execFileSync('rustc', ['--print', 'host-tuple'], { encoding: 'utf8' }).trim()
if (!/^[a-z0-9_]+(?:-[a-z0-9_]+)+$/.test(triple)) throw new Error(`Invalid Rust target: ${triple}`)

const targetDirectory = join(cli, 'target')
execFileSync(
  'cargo',
  ['build', '--locked', '--release', '--target', triple, '--target-dir', targetDirectory, '--manifest-path', join(cli, 'Cargo.toml')],
  { stdio: 'inherit' },
)

const binaries = join(desktop, 'src-tauri', 'binaries')
const extension = triple.split('-').includes('windows') ? '.exe' : ''
mkdirSync(binaries, { recursive: true })
copyFileSync(
  join(targetDirectory, triple, 'release', `tlink-preview${extension}`),
  join(binaries, `tlink-${triple}${extension}`),
)

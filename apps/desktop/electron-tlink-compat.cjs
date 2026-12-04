const { spawnSync } = require('node:child_process')
const { resolve } = require('node:path')

const binary = resolve(__dirname, '../../../../..', process.platform === 'darwin' ? 'MacOS/tlink' : 'cli/tlink')
const result = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' })
if (result.error) console.error(result.error.message)
process.exitCode = result.status ?? 1

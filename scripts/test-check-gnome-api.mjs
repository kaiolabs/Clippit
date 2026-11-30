#!/usr/bin/env node
import {spawnSync} from 'node:child_process';
import {writeFileSync, readFileSync, mkdirSync, rmSync} from 'node:fs';
import {join, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const checker = join(root, 'scripts/check-gnome-api.mjs');
const extDir = join(root, 'gnome-extension/clippit-corretor@clippit');
const fixtureRoot = join(root, 'scripts/tests/gnome/fixture-bad-api');

function runLint(extDir) {
    return spawnSync(process.execPath, [checker], {
        encoding: 'utf8',
        cwd: root,
        env: {...process.env, GNOME_API_LINT_EXT_DIR: extDir},
    });
}

function assert(cond, msg) {
    if (!cond)
        throw new Error(msg);
}

assert(runLint(extDir).status === 0, 'projeto real deve passar no lint');

rmSync(fixtureRoot, {recursive: true, force: true});
mkdirSync(fixtureRoot, {recursive: true});
writeFileSync(join(fixtureRoot, 'extension.js'),
    readFileSync(join(extDir, 'extension.js'), 'utf8'));
writeFileSync(join(fixtureRoot, 'core.js'), `
// fixture propositalmente com APIs removidas
function foo(w) { return w.get_maximized(); }
function bar(w) { w.maximize(Meta.MaximizeFlags.BOTH); w.unmaximize(Meta.MaximizeFlags.BOTH); }
const x = new St.BoxLayout({vertical: true, style: 'spacing: 1px;'});
const y = new St.BoxLayout({style: 'color: red;', spacing: 8});
const z = new St.BoxLayout({spacing: 8});
const ok = new St.BoxLayout({style: 'spacing: 8px;'});
`);

const fail = runLint(fixtureRoot);
assert(fail.status !== 0, 'fixture com APIs removidas deve falhar no lint');
assert(/get_maximized|st_vertical|maximize_flags/.test(fail.stderr + fail.stdout),
    'saída deve citar regras violadas');
const saida = fail.stderr + fail.stdout;
assert((saida.match(/st_spacing_prop/g) ?? []).length === 2,
    'a propriedade spacing (2 usos) deve ser acusada, e o spacing dentro do style não');

rmSync(fixtureRoot, {recursive: true, force: true});
console.log('test-check-gnome-api: OK');
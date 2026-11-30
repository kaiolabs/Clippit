#!/usr/bin/env node
// Regressão proposital: o lançador volta a lembrar, por 5 minutos, o texto que estava digitado na tela do cofre.
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/if \(this\._view === 'cofre'\) \{\n            this\._saved = null;\n        \} else if \(this\._panel/, 'if (this._panel'],
]);

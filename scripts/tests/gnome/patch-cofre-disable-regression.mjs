#!/usr/bin/env node
// Regressão proposital: desligar a extensão (disable) deixa de travar o cofre.
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/\n        void cofreCli\(\['travar'\], null, 3\)\.catch\(\(\) => \{\}\);\n        this\._desligado = true;/,
        '\n        this._desligado = true; /* regressão proposital: não trava mais ao desligar */'],
]);

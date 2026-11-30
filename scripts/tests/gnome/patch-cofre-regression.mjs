#!/usr/bin/env node
// Regressão proposital: a fonte da cópia deixa de marcar o segredo (o daemon passaria a guardar a cópia do cofre).
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    ['segredo: !!segredo,', 'segredo: false, /* regressão proposital */'],
]);

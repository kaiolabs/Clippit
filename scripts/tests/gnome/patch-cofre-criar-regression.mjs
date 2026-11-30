#!/usr/bin/env node
// Regressão proposital: a resposta {"erro": …} da CLI do cofre deixa de lançar (senha errada pareceria sucesso).
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/if \(j\?\.erro\) \{[\s\S]*?throw err;\s*\}/, 'if (j?.erro) { return j; /* regressão proposital */ }'],
]);

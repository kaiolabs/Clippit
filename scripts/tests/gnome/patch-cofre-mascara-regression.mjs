#!/usr/bin/env node
// Regressão proposital: sair da tela do cofre deixa a máscara de senha e o que foi digitado no campo.
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/\n        \/\/ Saindo do cofre:[^\n]*\n        if \(this\._view === 'cofre' && view !== 'cofre'\)\n            this\._cofreAoFechar\?\.\(\);/, ''],
]);

#!/usr/bin/env node
// Regressão proposital: o que se digita no cofre volta a virar argumento de busca (histórico e arquivos).
// As duas defesas (no _onQuery e no _searchAsync) são redundantes de propósito: para o vazamento voltar, as duas caem.
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/\n        \/\/ Cofre: o campo guarda senha, segredo ou caminho\.[\s\S]*?\n        if \(this\._view === 'cofre'\) \{[\s\S]*?\n            return;\n        \}\n/, '\n'],
    ["this._view === 'emoji' || this._view === 'cofre')", "this._view === 'emoji')"],
]);

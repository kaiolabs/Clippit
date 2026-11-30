// Ajuda dos scripts de regressão proposital: aplica as trocas no core.js e SAI COM ERRO se alguma não casar.
// Sem isso, um padrão que deixou de casar viraria um "patch" que não muda nada, e o teste de regressão passaria
// sem provar coisa alguma.
import {readFileSync, writeFileSync} from 'node:fs';

export function aplicarPatch(argv, trocas) {
    const [src, dest] = argv;
    if (!src || !dest) {
        console.error('uso: patch-*.mjs <core.js de origem> <core.js quebrado de destino>');
        process.exit(2);
    }
    let core = readFileSync(src, 'utf8');
    for (const [padrao, novo] of trocas) {
        const antes = core;
        core = core.replace(padrao, () => novo);
        if (core === antes) {
            console.error(`patch: o padrão ${padrao} não casou com o core.js: o código mudou e este teste de regressão precisa acompanhar.`);
            process.exit(2);
        }
    }
    writeFileSync(dest, core);
}

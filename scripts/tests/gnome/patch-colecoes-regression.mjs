#!/usr/bin/env node
// Regressão proposital: as coleções do histórico voltam a ficar numa linha só, sem quebrar: os últimos chips passam
// da borda do lançador (era o "G…" cortado, com uma barra de rolagem de lado para alcançá-los).
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/if \(linhas\.length && usado \+ folga \+ largura <= disponivel\) \{/, 'if (linhas.length) { /* regressão proposital: nunca quebra a linha */'],
]);

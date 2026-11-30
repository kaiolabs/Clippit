#!/usr/bin/env node
// Regressão proposital: o canto onde o arrasto do OCR começou perde o X (a região sai 500x150+0+200 em vez de
// 300x150+200+200), que é o que o GNOME 49 entregava ao ponteiro virtual da fumaça. Serve para provar, no modo
// "continuar" dos canários, que a seção do OCR reprova e que o cofre ainda roda e passa depois dela.
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [
        /this\._arrastando = true;\n        this\._origem = \{x: gx, y: gy\};/,
        'this._arrastando = true;\n        this._origem = {x: 0, y: gy};',
    ],
]);

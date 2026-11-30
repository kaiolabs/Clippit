#!/usr/bin/env node
// Regressão proposital: usa a propriedade `orientation` do St.BoxLayout mesmo onde ela não existe (GNOME 46).
import {aplicarPatch} from './patch-util.mjs';

aplicarPatch(process.argv.slice(2), [
    [/const BOX_USA_ORIENTATION = \(\(\) => \{[\s\S]*?\}\)\(\);/, 'const BOX_USA_ORIENTATION = true; /* regressão proposital */'],
]);

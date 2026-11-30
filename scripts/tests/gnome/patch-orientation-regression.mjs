#!/usr/bin/env node
import {readFileSync, writeFileSync} from 'node:fs';

const [src, dest] = process.argv.slice(2);
const core = readFileSync(src, 'utf8');
const bad = core.replace(
    /const BOX_USA_ORIENTATION = \(\(\) => \{[\s\S]*?\}\)\(\);/,
    'const BOX_USA_ORIENTATION = true; /* regressão proposital */');
writeFileSync(dest, bad);
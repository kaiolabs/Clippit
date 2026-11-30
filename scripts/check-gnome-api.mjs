#!/usr/bin/env node
/**
 * Lint estático: APIs do GNOME Shell removidas em 47–50 sem guarda de compatibilidade.
 * Rápido, sem GNOME. Rodado no CI (job scripts).
 */
import {readFileSync} from 'node:fs';
import {join, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const EXT = process.env.GNOME_API_LINT_EXT_DIR
    ?? join(root, 'gnome-extension/clippit-corretor@clippit');

const FILES = ['core.js', 'extension.js'].map(f => join(EXT, f));

/** Uma regra por mudança de API (comentário cita a versão GNOME). */
const RULES = [
    // GNOME 49 — Meta.Window.get_maximized() removido
    {
        id: 'get_maximized',
        shell: 49,
        pattern: /\b\w+\.get_maximized\s*\(/g,
        allow: /compat\.estaMaximizada/,
        hint: 'Use compat.estaMaximizada(w) em vez de w.get_maximized().',
    },
    // GNOME 49 — maximize/unmaximize sem flags
    {
        id: 'maximize_flags',
        shell: 49,
        pattern: /\.\s*(maximize|unmaximize)\s*\(\s*Meta\.MaximizeFlags/g,
        allow: /compat\.(maximizar|desmaximizar)/,
        hint: 'Use compat.maximizar(w) ou compat.desmaximizar(w).',
    },
    // GNOME 48 — vertical obsoleto em St.BoxLayout
    {
        id: 'st_vertical',
        shell: 48,
        pattern: /new\s+St\.BoxLayout\s*\(\s*\{[^}]*\bvertical\s*:/g,
        allow: /compat\.box\s*\(/,
        hint: 'Use compat.box({vertical: …}) ou compat.boxProps().',
    },
    // GNOME 46 — St.BoxLayout não tem a propriedade "spacing" (só o CSS `spacing: 8px;`); passar a
    // propriedade lança "No property spacing on StBoxLayout" e derruba a tela inteira.
    {
        id: 'st_spacing_prop',
        shell: 46,
        pattern: /(?:new\s+St\.BoxLayout|compat\.box)\s*\(\s*\{(?:[^}]*,)?\s*spacing\s*:/g,
        allow: null,
        hint: "Use style: 'spacing: 8px;' em vez da propriedade spacing.",
    },
    // GNOME 47 — Clutter.Color removido
    {
        id: 'clutter_color',
        shell: 47,
        pattern: /\bnew\s+Clutter\.Color\b|\bClutter\.Color\.[A-Z_]+/g,
        allow: /Cogl\.Color/,
        hint: 'Use Cogl.Color.',
    },
    // GNOME 48 — Clutter.Image removido
    {
        id: 'clutter_image',
        shell: 48,
        pattern: /\bnew\s+Clutter\.Image\b|\bClutter\.Image\./g,
        allow: null,
        hint: 'Substitua Clutter.Image (removido no Shell 48).',
    },
    // GNOME 48 — Meta.get_window_actors mudou
    {
        id: 'meta_get_window_actors',
        shell: 48,
        pattern: /\bMeta\.get_window_actors\s*\(/g,
        allow: null,
        hint: 'Meta.get_window_actors mudou de lugar no Shell 48.',
    },
    // GNOME 49 — Meta.Rectangle → Mtk.Rectangle
    {
        id: 'meta_rectangle',
        shell: 49,
        pattern: /\bnew\s+Meta\.Rectangle\b|\bMeta\.Rectangle\b/g,
        allow: /Mtk\.Rectangle/,
        hint: 'Use Mtk.Rectangle no Shell 49+.',
    },
    // GNOME 49 — ClickAction / TapAction removidos
    {
        id: 'clutter_click_action',
        shell: 49,
        pattern: /\bnew\s+Clutter\.(Click|Tap)Action\b/g,
        allow: /Clutter\.(Click|Tap)Gesture/,
        hint: 'Use Clutter.ClickGesture / Clutter.TapGesture.',
    },
    // GNOME 46 (GJS 1.80) — o Shell não define as APIs de navegador. Usá-las lança ReferenceError dentro do
    // Shell e, em try/catch, a função falha sem aviso (foi assim com o Base64 e o filtro de URL do Navegador).
    {
        id: 'web_api_ausente',
        shell: 46,
        pattern: /(?<![.\w$'"`])(?:btoa|atob|structuredClone|queueMicrotask|fetch)\s*\(|\bnew\s+(?:URL|URLSearchParams|AbortController|Blob|FormData|Headers|Request|Response|WebSocket|Worker)\b/g,
        allow: null,
        hint: 'O Shell 46 (GJS 1.80) não define btoa/atob/URL/URLSearchParams/structuredClone/fetch: use GLib/Gio ou código próprio.',
    },
    // GNOME 46 — SpiderMonkey 115 não tem estes recursos de ECMAScript mais novos
    {
        id: 'es_novo_demais',
        shell: 46,
        pattern: /\b(?:Promise\.withResolvers|Object\.groupBy|Map\.groupBy|Array\.fromAsync)\b/g,
        allow: null,
        hint: 'O SpiderMonkey 115 do Shell 46 não tem este recurso: escreva a versão manual.',
    },
    // GNOME 50 — Meta.is_wayland_compositor removido
    {
        id: 'is_wayland_compositor',
        shell: 50,
        pattern: /\bMeta\.is_wayland_compositor\s*\(/g,
        allow: null,
        hint: 'Trate como Wayland (Meta.is_wayland_compositor removido no 50).',
    },
];

function lineOf(text, index) {
    let line = 1;
    for (let i = 0; i < index && i < text.length; i++)
        if (text[i] === '\n')
            line++;
    return line;
}

/** Trecho `const compat = { … };` no topo do core.js (única cópia permitida das APIs antigas). */
function compatShimRange(text) {
    const mark = 'const compat = {';
    const start = text.indexOf(mark);
    if (start < 0)
        return null;
    let depth = 0;
    let started = false;
    for (let i = start + mark.length - 1; i < text.length; i++) {
        const c = text[i];
        if (c === '{') {
            depth++;
            started = true;
        } else if (c === '}') {
            depth--;
            if (started && depth === 0) {
                let end = i + 1;
                while (end < text.length && text[end] !== ';')
                    end++;
                return [start, end + 1];
            }
        }
    }
    return null;
}

function checkFile(path, text) {
    const shim = compatShimRange(text);
    const issues = [];
    for (const rule of RULES) {
        rule.pattern.lastIndex = 0;
        let m;
        while ((m = rule.pattern.exec(text)) !== null) {
            if (shim && m.index >= shim[0] && m.index < shim[1])
                continue;
            const start = Math.max(0, m.index - 120);
            const ctx = text.slice(start, m.index + m[0].length + 40);
            if (rule.allow && rule.allow.test(ctx))
                continue;
            if (rule.id === 'st_vertical' && /compat\.boxProps/.test(ctx))
                continue;
            issues.push({
                file: path,
                line: lineOf(text, m.index),
                rule: rule.id,
                shell: rule.shell,
                hint: rule.hint,
                match: m[0].slice(0, 60),
            });
        }
    }
    return issues;
}

function main() {
    let all = [];
    for (const path of FILES) {
        const text = readFileSync(path, 'utf8');
        all = all.concat(checkFile(path, text));
    }
    if (all.length) {
        for (const i of all) {
            console.error(`${i.file}:${i.line}: [GNOME ${i.shell}] ${i.rule}: ${i.hint} (achado: ${i.match})`);
        }
        process.exit(1);
    }
    console.log('check-gnome-api: OK');
}

main();
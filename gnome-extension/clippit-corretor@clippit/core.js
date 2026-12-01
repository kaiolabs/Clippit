// Clippit Corretor
//
// Verifica o texto do campo focado (em qualquer app Wayland que fale
// text-input-v3 com o GNOME Shell) e mostra um selo ao lado do cursor com o
// número de sugestões. Clicando no selo abre um painel, no visual do Clippit,
// com uma linha por sugestão: aceitar, ignorar ou corrigir tudo.
//
// Como o texto é alterado:
//  - Erros na linha do cursor: troca só o trecho, pelo método de entrada
//    (delete_surrounding + commit). Nunca escreve quebra de linha, porque
//    editores ricos (Slack, Claude) duplicam linhas vazias quando recebem "\n".
//  - Erros em outras linhas: o protocolo só apaga texto colado ao cursor, então
//    cola o texto inteiro (Ctrl+A, Ctrl+V por um teclado virtual do Shell) e
//    devolve a área de transferência anterior. O app monta os parágrafos como
//    numa colagem normal.
//
// A correção vem do `clippit-correct` (modelo local, stdin → stdout).
// Diagnóstico: journalctl --user -b -o cat | grep clippit-corretor
// O conteúdo do texto NUNCA é registrado no log, só tamanhos e posições.

import Clutter from 'gi://Clutter';
import GObject from 'gi://GObject';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import IBus from 'gi://IBus';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import GdkPixbuf from 'gi://GdkPixbuf';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getLoginManager} from 'resource:///org/gnome/shell/misc/loginManager.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import System from 'system';

const TAG = '[clippit-corretor]';

// Compatibilidade GNOME Shell 46–50 (detecção por recurso, não por versão fixa).
// St.BoxLayout troca `vertical` por `orientation` só nas versões novas (48+). No 46/47 a propriedade
// `orientation` NÃO existe e passar ela estoura "No property orientation on StBoxLayout" (o lançador nem abria).
// Por isso a detecção é por recurso: tenta criar uma caixa de teste com `orientation`.
const BOX_USA_ORIENTATION = (() => {
    try {
        const teste = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL});
        const ok = teste.orientation === Clutter.Orientation.VERTICAL;
        teste.destroy();
        return ok;
    } catch (_e) {
        return false;
    }
})();

const compat = {
    boxProps(props = {}) {
        const out = {...props};
        if (BOX_USA_ORIENTATION && 'vertical' in out) {
            out.orientation = out.vertical ? Clutter.Orientation.VERTICAL : Clutter.Orientation.HORIZONTAL;
            delete out.vertical;
        }
        return out;
    },
    box(props = {}) {
        return new St.BoxLayout(compat.boxProps(props));
    },
    estaMaximizada(w) {
        if (typeof w?.is_maximized === 'function')
            return w.is_maximized();
        if (typeof w?.get_maximized === 'function')
            return w.get_maximized();
        return false;
    },
    desmaximizar(w) {
        if (!w?.unmaximize)
            return;
        if (typeof Meta?.MaximizeFlags !== 'undefined')
            w.unmaximize(Meta.MaximizeFlags.BOTH);
        else
            w.unmaximize();
    },
    maximizar(w) {
        if (!w?.maximize)
            return;
        if (typeof Meta?.MaximizeFlags !== 'undefined')
            w.maximize(Meta.MaximizeFlags.BOTH);
        else
            w.maximize();
    },
};

const CONTEXT_WORDS = 6;        // palavras do trecho anterior mandadas como contexto
// Opções do painel do Clippit (seção Escrita), em ~/.config/clippit/corretor.conf:
//   ativo = true|false              mostra o selo nos campos
//   mostrar_indicador = true|false  ícone do Clippit na barra superior
//   verificar_sozinho = true|false  false = só verifica ao clicar no selo
const CONF_PATH = GLib.build_filenamev([GLib.get_user_config_dir(), 'clippit', 'corretor.conf']);
let _confCache = {stamp: null, values: {}};
let _confLastStatUs = 0;
const CONF_STAT_MIN_US = 250 * 1000;

function confValue(key, fallback) {
    const nowUs = GLib.get_monotonic_time();
    if (_confCache.stamp != null && nowUs - _confLastStatUs < CONF_STAT_MIN_US)
        return _confCache.values[key] ?? fallback;
    const file = Gio.File.new_for_path(CONF_PATH);
    let stamp = null;
    _confLastStatUs = nowUs;
    try {
        const info = file.query_info('time::modified,time::modified-usec', Gio.FileQueryInfoFlags.NONE, null);
        stamp = `${info.get_attribute_uint64('time::modified')}.${info.get_attribute_uint32('time::modified-usec')}`;
    } catch (_e) {
        return fallback;
    }
    if (stamp !== _confCache.stamp) {
        const values = {};
        try {
            const text = new TextDecoder().decode(GLib.file_get_contents(CONF_PATH)[1]);
            for (const line of text.split('\n')) {
                const bare = line.split('#')[0];
                const i = bare.indexOf('=');
                if (i > 0)
                    values[bare.slice(0, i).trim()] = bare.slice(i + 1).trim();
            }
        } catch (_e) {}
        _confCache = {stamp, values};
    }
    return _confCache.values[key] ?? fallback;
}

// Atalhos globais. O usuário troca no painel (Atalhos); ficam no corretor.conf
// como atalho_<nome> = <Alt>space (formato do GTK). "desligado" tira o atalho.
// @shortcuts:begin (o scripts/test-shortcuts.mjs testa este trecho)
const SHORTCUTS = {
    lancador: '<Alt>space', ia: '<Alt>i', acoes: '<Alt>a', assistente: '<Alt>k', modo_jogo: '<Control><Shift>e',
    ocr_regiao: '<Control><Alt>r', captura: '<Alt>p',
    sugestoes: '<Alt>o', aplicar: '<Alt>s', ajuste: '<Alt>f', emoji: '<Alt>e', snippets: '<Alt>semicolon',
    fila_modo: '<Alt>q', fila_proximo: '<Alt>n',
    ditado_global: '<Control><Alt>v', ditar_ia: 'desligado',
    cofre: 'desligado',
};
// Atalhos de dentro do lançador (só valem com ele aberto). Mesmo arquivo, mesma troca no painel.
// Formato do GTK; "desligado" tira o atalho. Em `copiar` só os modificadores contam (Enter + eles).
const INNER_SHORTCUTS = {
    fechar: 'Escape', parar: '<Shift>Escape', ditado: '<Alt>v', lado: '<Alt>c', nova_conversa: '<Control>n', conversas: '<Control>h',
    transformar: 'Tab', fixar: '<Control>p', apagar: '<Control>Delete', ampliar: '<Control>space',
    copiar: '<Control>Return', voltar: 'BackSpace', categoria: 'Tab',
    colar_texto: '<Control><Shift>t', colar_html: '<Control><Shift>h',
    cor_hex: '<Control>1', cor_rgb: '<Control>2', cor_hsl: '<Control>3',
    copiar_caminhos: '<Control><Shift>c', fila_adicionar: '<Control><Shift>q',
    colecao_ant: '<Control>bracketleft', colecao_prox: '<Control>bracketright',
    fila_subir: '<Alt>Up', fila_descer: '<Alt>Down', fila_limpar: '<Control><Shift>Delete',
    fila_colar_todos: '<Control><Shift>Return', menu_acoes: '<Control>k',
};
const DEFAULT_KEYS = {...INNER_SHORTCUTS, ...SHORTCUTS};
const _MOD_BITS = {control: 1, primary: 1, ctrl: 1, alt: 2, mod1: 2, shift: 4, super: 8, mod4: 8, meta: 8};
const _KEY_ALIASES = {iso_left_tab: 'tab', kp_enter: 'return', iso_enter: 'return', kp_delete: 'delete'};
const _accelCache = new Map();

// "<Control><Shift>e" → {mods, key}. null se não entender (inclusive modificador desconhecido, como
// <Hyper> ou <Mod2>: tratar como "sem modificador" faria o atalho disparar enquanto você digita).
function parseAccel(accel) {
    if (_accelCache.has(accel))
        return _accelCache.get(accel);
    let rest = String(accel).trim(), mods = 0, m, ok = true;
    while ((m = rest.match(/^<(\w+)>/))) {
        const bit = _MOD_BITS[m[1].toLowerCase()];
        if (bit === undefined)
            ok = false;
        mods |= bit ?? 0;
        rest = rest.slice(m[0].length);
    }
    const key = rest.toLowerCase();
    const parsed = ok && key ? {mods, key: _KEY_ALIASES[key] ?? key} : null;
    _accelCache.set(accel, parsed);
    return parsed;
}

// O valor de `atalho_<id>` no corretor.conf (ou o padrão). `copiar` só vale com Enter: qualquer
// outra tecla volta para o padrão, para a tela mostrar o mesmo que o lançador realmente usa.
function keyOf(id) {
    const value = confValue(`atalho_${id}`, DEFAULT_KEYS[id]) || DEFAULT_KEYS[id];
    if (id === 'copiar' && value !== 'desligado' && parseAccel(value)?.key !== 'return')
        return DEFAULT_KEYS[id];
    return value;
}

function _heldMods(ev) {
    const st = ev.get_state();
    return (st & Clutter.ModifierType.CONTROL_MASK ? 1 : 0) | (st & Clutter.ModifierType.MOD1_MASK ? 2 : 0) |
        (st & Clutter.ModifierType.SHIFT_MASK ? 4 : 0) |
        (st & (Clutter.ModifierType.SUPER_MASK | Clutter.ModifierType.MOD4_MASK) ? 8 : 0);
}

// Como mostrar o atalho `id` na tela: 'Ctrl P' (rodapés, sep ' ') ou 'Ctrl+P' (textos, sep '+').
function keyLabel(id, sep = ' ') {
    const accel = keyOf(id);
    if (accel === 'desligado')
        return '—';
    const p = parseAccel(accel);
    if (!p)
        return accel;
    const names = {return: '↵', delete: 'Del', space: 'Espaço', escape: 'Esc', backspace: '⌫', tab: 'Tab',
        semicolon: ';', colon: ':', period: '.', comma: ',', slash: '/'};
    const parts = [];
    if (p.mods & 1) parts.push('Ctrl');
    if (p.mods & 4) parts.push('Shift');
    if (p.mods & 2) parts.push('Alt');
    if (p.mods & 8) parts.push('Super');
    parts.push(names[p.key] ?? (p.key.length === 1 ? p.key.toUpperCase() : p.key[0].toUpperCase() + p.key.slice(1)));
    return parts.join(sep);
}

// A tecla apertada é o atalho `id` (o que o usuário escolheu no painel, ou o padrão)? Os modificadores
// têm que ser exatamente os do atalho (Ctrl+Shift+N não é Ctrl+N). `ignoreShift`: Shift só inverte
// o sentido (Tab / Shift+Tab).
function keyIs(ev, id, ignoreShift = false) {
    const accel = keyOf(id);
    if (accel === 'desligado')
        return false;
    const p = parseAccel(accel);
    if (!p)
        return false;
    const name = Clutter.keyval_name(ev.get_key_symbol())?.toLowerCase();
    let held = _heldMods(ev), want = p.mods;
    // Shift+Tab chega como outra tecla (ISO_Left_Tab) com o Shift apertado.
    if (name === 'iso_left_tab' || ignoreShift) {
        held &= ~4;
        want &= ~4;
    }
    return held === want && (_KEY_ALIASES[name] ?? name) === p.key;
}

// O atalho `id` usa Ctrl/Alt/Shift/Super? (sem eles, só vale com o campo vazio, para não atrapalhar a digitação)
function hasMods(id) {
    const p = parseAccel(keyOf(id));
    return !!p && p.mods !== 0;
}

// Enter com os modificadores do atalho `id` (ex.: Ctrl+Enter = só copiar).
function modIs(ev, id) {
    const accel = keyOf(id);
    const p = accel === 'desligado' ? null : parseAccel(accel);
    return !!p && p.mods !== 0 && _heldMods(ev) === p.mods;
}
// @shortcuts:end

// Carimbo (ms, 32 bits, relógio monotônico) do último atalho global que o Shell entregou: o momento em que a tecla foi
// apertada de verdade. A captura o usa na linha do tempo da depuração, para contar o tempo desde a tecla.
let ultimoAtalhoMs = 0;

// Reserva (want) ou solta uma tecla global para `owner`. Vários atalhos podem usar a mesma tecla:
// cada um entra com o seu `id` e a tecla só é solta quando o último sai (sem `id`, solta de vez).
// Devolve false se o GNOME não deixou reservar (quem chamou tenta de novo depois).
function setGrab(owner, field, accel, want, fn, id, tag, quiet = false) {
    const grabs = owner[field] ??= new Map();
    let grab = grabs.get(accel);
    if (want) {
        if (!grab) {
            const action = global.display.grab_accelerator(accel, Meta.KeyBindingFlags.NONE);
            if (action === Meta.KeyBindingAction.NONE) {
                if (!quiet)
                    console.log(`${TAG} ${tag}não consegui reservar ${accel}`);
                return false;
            }
            const name = Meta.external_binding_name_for_action(action);
            Main.wm.allowKeybinding(name, Shell.ActionMode.ALL);
            grab = {action, name, fns: new Map()};
            grabs.set(accel, grab);
        }
        grab.fns.set(id ?? accel, fn);
    } else if (grab) {
        if (id === null || id === undefined)
            grab.fns.clear();
        else
            grab.fns.delete(id);
        if (!grab.fns.size) {
            global.display.ungrab_accelerator(grab.action);
            Main.wm.allowKeybinding(grab.name, Shell.ActionMode.NONE);
            grabs.delete(accel);
        }
    }
    if (!owner._accelId && grabs.size) {
        owner._accelId = global.display.connect('accelerator-activated', (_d, action, _device, carimbo) => {
            ultimoAtalhoMs = carimbo;
            for (const g of owner[field].values()) {
                if (g.action === action) {
                    for (const f of [...g.fns.values()])
                        f();
                }
            }
        });
    }
    return true;
}

// Registra atalhos que podem mudar com o painel aberto: confere a cada 2 s e
// troca na hora (sem precisar religar nada). Se o GNOME não deixou reservar (a tecla
// estava com outro programa), tenta de novo na próxima conferida.
// Um terceiro item opcional, `ativo()`, deixa o atalho solto enquanto devolver false: a tecla só é
// reservada com o recurso ligado e continua livre para os outros programas com ele desligado.
function bindShortcuts(owner, list) {
    const cur = {}, warned = {};
    const apply = () => {
        for (const [id, fn, ativo] of list) {
            const want = ativo && !ativo() ? 'desligado' : keyOf(id);
            if (cur[id] === want)
                continue;
            if (cur[id] && cur[id] !== 'desligado')
                owner._setKey(cur[id], false, undefined, id);
            if (want !== 'desligado' && !owner._setKey(want, true, fn, id, warned[id] === want)) {
                warned[id] = want;
                cur[id] = undefined;
                continue;
            }
            if (cur[id])
                console.log(`${TAG} atalho ${id}: ${cur[id]} → ${want}`);
            cur[id] = want;
        }
        return GLib.SOURCE_CONTINUE;
    };
    apply();
    (owner._keyWatchIds ??= []).push(GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 2, apply));
}

function unbindShortcuts(owner) {
    for (const id of owner._keyWatchIds ?? [])
        GLib.source_remove(id);
    owner._keyWatchIds = [];
}

// Rede de segurança do desligamento. Quando o `disable()` de um componente falha no meio, as teclas globais dele
// continuam reservadas, os temporizadores que as conferem a cada 2 s as reservam de novo e o nome no D-Bus continua
// dele: o código velho fica preso nelas e responde no lugar da versão nova (um Alt+P atendido por uma cópia antiga,
// com os defeitos dela) até a pessoa sair da sessão. Solta tudo isso à força, sem depender de nada que o `disable()`
// do componente faria antes de falhar.
function soltarRecursosGlobais(dono) {
    for (const campo of ['_keyWatchIds', '_watchIds']) {
        for (const id of dono[campo] ?? []) {
            try {
                GLib.source_remove(id);
            } catch (_e) {}
        }
        dono[campo] = [];
    }
    for (const accel of [...(dono._grabs?.keys() ?? [])]) {
        try {
            dono._setKey(accel, false);
        } catch (_e) {}
    }
    if (dono._accelId) {
        try {
            global.display.disconnect(dono._accelId);
        } catch (_e) {}
        dono._accelId = 0;
    }
    try {
        dono._dbus?.unexport();
    } catch (_e) {}
    if (dono._nameId) {
        try {
            Gio.bus_unown_name(dono._nameId);
        } catch (_e) {}
        dono._nameId = 0;
    }
}

// IA: "ia = false" desliga tudo; "ia_<tarefa> = false" só aquela função.
const aiOn = task => confOn('ia') && confOn(`ia_${task}`);
function aiOffNotice(what) {
    Main.notify('Clippit', `${what} está desligado. Para ligar: Configurações do Clippit → Inteligência artificial.`);
}

const _CONF_OFF = new Set(['false', '0', 'nao', 'não', 'off', 'desligado', 'no']);
const confOn = (key, fallback = true) => !_CONF_OFF.has(String(confValue(key, fallback)).trim().toLowerCase());

// @corretorconf:begin
const CHECK_DELAY_MS = 500;     // padrão de pausa_ms (corretorPausaMs)
const CHUNK_WORDS = 16;         // padrão de trecho_palavras (corretorChunkWords)
const _CORRETOR_RESULT_KEYS = [
    'corrigir_ortografia', 'corrigir_acentos', 'corrigir_pontuacao', 'corrigir_maiusculas', 'corrigir_girias', 'idiomas_corretor',
];

function corretorClampInt(raw, min, max, def) {
    const n = parseInt(String(raw ?? '').trim(), 10);
    if (!Number.isFinite(n))
        return def;
    return Math.min(max, Math.max(min, n));
}

function corretorPausaMs() {
    return corretorClampInt(confValue('pausa_ms', CHECK_DELAY_MS), 150, 3000, CHECK_DELAY_MS);
}

function corretorChunkWords() {
    return corretorClampInt(confValue('trecho_palavras', CHUNK_WORDS), 6, 40, CHUNK_WORDS);
}

function corretorVerificarModo() {
    if (!confOn('verificar_sozinho', true))
        return 'manual';
    const raw = String(confValue('verificar_modo', '') ?? '').trim().toLowerCase();
    if (!raw)
        return 'digitando';
    if (raw === 'digitando' || raw === 'frase' || raw === 'manual')
        return raw;
    return 'digitando';
}

function corretorModoAuto() {
    const m = corretorVerificarModo();
    return m === 'digitando' || m === 'frase';
}

function corretorChunkFrasePronta(ch, line, isCurrent) {
    if (!isCurrent)
        return true;
    const t = ch.text.replace(/\s+$/, '');
    if (/[.!?…]$/.test(t))
        return true;
    if (ch.e >= line.e)
        return true;
    return false;
}

function corretorAppsIgnorados() {
    const raw = String(confValue('apps_ignorados', '') ?? '');
    return raw.split(',').map(s => s.trim().toLowerCase()).filter(Boolean);
}

function corretorAppIgnorado(focusDesktop, focusWmClass) {
    const list = corretorAppsIgnorados();
    if (!list.length)
        return false;
    const id = String(focusDesktop ?? '').trim().toLowerCase();
    const wm = String(focusWmClass ?? '').trim().toLowerCase();
    return list.some(a => a === id || a === wm);
}

function corretorResultSignature() {
    const base = _CORRETOR_RESULT_KEYS.map(k => String(confValue(k, ''))).join('\u0001');
    return base + '\u0001' + String(corretorChunkWords());
}

function corretorSeloTamanho() {
    const raw = String(confValue('selo_tamanho', '') ?? '').trim().toLowerCase();
    if (raw === 'compacto' || raw === 'grande')
        return raw;
    return 'normal';
}

function corretorSeloPosicao() {
    const raw = String(confValue('selo_posicao', '') ?? '').trim().toLowerCase();
    return raw === 'acima' ? 'acima' : 'abaixo';
}

function corretorSeloSomeOkMs() {
    return corretorClampInt(confValue('selo_some_ok', 0), 0, 60, 0) * 1000;
}

function corretorBadgeScale() {
    const t = corretorSeloTamanho();
    return t === 'grande' ? 1.25 : 1;
}

function corretorBadgeLabelText(state, fullText) {
    if (corretorSeloTamanho() === 'compacto') {
        const icon = {idle: '✎', checking: '…', ok: '✓', issues: '!', error: '⚠'}[state] ?? '✎';
        return icon;
    }
    return fullText;
}
// @corretorconf:end

const WATCH_INTERVAL_MS = 300;  // checa se o campo perdeu o foco
const CORRECT_TIMEOUT_S = 25;
const MIN_CHARS = 8;
const PANEL_WIDTH = 440;
const CACHE_SIZE = 30;
const CHUNK_CACHE_SIZE = 500;
// Apps onde Ctrl+S é "salvar": o atalho só vale lá com o painel aberto.
const SAVE_APPS = /^(cursor|code|code-oss|vscodium|codium|gnome-text-editor|org\.gnome\.TextEditor|gedit|org\.gnome\.gedit|sublime_text|jetbrains-.*|libreoffice.*|soffice|gimp.*|inkscape|org\.inkscape\.Inkscape|blender|kdenlive|org\.kde\.kdenlive|obs|com\.obsproject\.Studio|resolve|zed|dev\.zed\.Zed)$/i;
const MAX_PASTE_CHARS = 4000;   // acima disso o texto pode vir cortado pelo app
// O PATH do gnome-shell nem sempre inclui ~/.local/bin (onde o install.sh põe
// os programas); sem cópia lá (pacote do Nix, por exemplo), vale a do PATH.
const clippitTool = name => {
    const local = GLib.build_filenamev([GLib.get_home_dir(), '.local', 'bin', name]);
    if (GLib.file_test(local, GLib.FileTest.IS_EXECUTABLE))
        return local;
    return GLib.find_program_in_path(name) ?? local;
};
const CORRECTOR_CMD = clippitTool('clippit-correct');

// ---- Visual (mesmas cores do popup do Clippit) --------------------------
// Fica aqui, e não no stylesheet.css, porque o GNOME só relê o CSS ao entrar
// na sessão; assim o visual também recarrega na hora.
const C = {
    bg: '#1e1e1e', card: '#262626', cardHover: '#2c2c2c', border: '#333333', borderStrong: '#424242',
    text: '#f2f2f2', muted: '#9a9aa0', faint: '#6e6e74', accent: '#4c9dff', accentBg: '#1c2f45',
    danger: '#ff6b6b', dangerBg: '#3a1f22', ok: '#4ade80', accentHover: '#6aafff',
};
const FONT = 'font-family: Inter, Cantarell, sans-serif;';

// ============================================================================
// PADRÃO VISUAL ÚNICO — todo componente (lançador, painel ao lado, corretor,
// assistente) usa só isto. Nada de tamanho, cor ou canto solto no código.
// ============================================================================
const T = {
    // Texto: só 4 tamanhos.
    input: '12pt', body: '10pt', small: '9pt', tiny: '8pt',
    // Cores de texto: principal, secundária, apagada.
    text: C.text, text2: C.muted, text3: C.faint,
    // Superfícies sobre o vidro.
    glass: 'rgba(30,30,34,0.74)', glassBorder: 'rgba(255,255,255,0.10)', shadow: '0 24px 64px rgba(0,0,0,0.6)',
    surface: 'rgba(255,255,255,0.04)', hover: 'rgba(255,255,255,0.08)', line: 'rgba(255,255,255,0.08)',
    accentSoft: 'rgba(76,157,255,0.16)', code: 'rgba(0,0,0,0.30)',
    // Cantos: tecla, botão/ícone, linha/cartão, janela.
    r1: '4px', r2: '6px', r3: '8px', r4: '12px',
    // Margem lateral do conteúdo (busca, lista e chat alinhados).
    pad: 18,
};
// Estilos de texto prontos.
const TX = {
    input: `${FONT} font-size: ${T.input}; color: ${T.text};`,
    body: `${FONT} font-size: ${T.body}; color: ${T.text};`,
    bodyStrong: `${FONT} font-size: ${T.body}; color: ${T.text}; font-weight: 600;`,
    small: `${FONT} font-size: ${T.small}; color: ${T.text2};`,
    smallStrong: `${FONT} font-size: ${T.small}; color: ${T.text}; font-weight: 600;`,
    tiny: `${FONT} font-size: ${T.tiny}; color: ${T.text3};`,
    label: `${FONT} font-size: ${T.tiny}; color: ${T.text3}; font-weight: 600;`,
    mono: `font-family: monospace; font-size: ${T.small}; color: #c8c8cc;`,
};
// Componentes prontos.
const UI = {
    panel: `${FONT} background-color: ${T.glass}; border: 1px solid ${T.glassBorder}; border-radius: ${T.r4};
        padding: 0; box-shadow: ${T.shadow};`,
    row: `border-radius: ${T.r3}; padding: 7px 10px; spacing: 12px; min-height: 26px;`,
    rowOn: `border-radius: ${T.r3}; padding: 7px 10px; spacing: 12px; min-height: 26px; background-color: ${T.hover};`,
    card: `border-radius: ${T.r3}; padding: 8px 10px; spacing: 6px; background-color: ${T.surface};`,
    cardOn: `border-radius: ${T.r3}; padding: 8px 10px; spacing: 6px; background-color: ${T.accentSoft};`,
    code: `border-radius: ${T.r3}; padding: 8px 10px; spacing: 4px; background-color: ${T.code};`,
    key: `${FONT} font-size: ${T.tiny}; color: ${T.text2}; font-weight: 600; background-color: ${T.hover};
        border-radius: ${T.r1}; padding: 1px 6px;`,
    btnPrimary: `${FONT} font-size: ${T.small}; font-weight: 600; color: #ffffff; background-color: ${C.accent};
        border-radius: ${T.r2}; padding: 5px 12px;`,
    btnPrimaryHover: `${FONT} font-size: ${T.small}; font-weight: 600; color: #ffffff; background-color: ${C.accentHover};
        border-radius: ${T.r2}; padding: 5px 12px;`,
    btn: `${FONT} font-size: ${T.small}; color: ${T.text}; background-color: ${T.hover}; border-radius: ${T.r2}; padding: 5px 12px;`,
    btnHover: `${FONT} font-size: ${T.small}; color: ${T.text}; background-color: rgba(255,255,255,0.14);
        border-radius: ${T.r2}; padding: 5px 12px;`,
    iconBtn: `width: 28px; height: 28px; padding: 0; border-radius: ${T.r2}; background-color: ${T.surface};
        border: 1px solid ${T.line};`,
    iconBtnHover: `width: 28px; height: 28px; padding: 0; border-radius: ${T.r2}; background-color: ${T.hover};
        border: 1px solid rgba(255,255,255,0.14);`,
    sep: `background-color: ${T.line}; height: 1px;`,
    vsep: `background-color: ${T.line}; width: 1px;`,
    header: `padding: 14px ${T.pad}px 12px ${T.pad}px; spacing: 10px; min-height: 30px;`,
    footer: `padding: 10px 12px 12px ${T.pad}px; spacing: 8px; min-height: 22px;`,
};

// Foto de um pedaço da tela (só para os autotestes conferirem o visual).
function shootActor(actor, path) {
    return new Promise(res => {
        const [x, y] = actor.get_transformed_position();
        const [w, h] = actor.get_transformed_size();
        const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
        new Shell.Screenshot().screenshot_area(x, y, w, h, stream, (o, r) => {
            try {
                o.screenshot_area_finish(r);
            } catch (_e) {}
            stream.close(null);
            res();
        });
    });
}

// Tela vazia (o mesmo desenho em todo lugar): ícone, título e explicação.
function emptyState(icon, color, title, sub = '') {
    const box = compat.box({vertical: true, x_expand: true, y_expand: true, style: 'spacing: 8px; padding: 36px 24px;',
        x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER});
    const tile = iconTile(icon, color, 36);
    tile.x_align = Clutter.ActorAlign.CENTER;
    box.add_child(tile);
    const t = new St.Label({text: title, style: `${TX.bodyStrong} text-align: center; padding-top: 4px;`,
        x_align: Clutter.ActorAlign.CENTER});
    box.add_child(t);
    if (sub) {
        const l = new St.Label({text: sub, style: `${TX.small} text-align: center;`, x_align: Clutter.ActorAlign.CENTER});
        l.clutter_text.line_wrap = true;
        l.clutter_text.line_alignment = Pango.Alignment.CENTER;
        box.add_child(l);
    }
    return box;
}

// Tecla (atalho) com o mesmo desenho em todo lugar.
function keycap(text) {
    return new St.Label({text, style: UI.key, y_align: Clutter.ActorAlign.CENTER});
}

// Rodapé padrão: à esquerda onde você está; à direita as ações com as teclas.
// actions: [{label, key}] — a primeira é a principal (Enter).
function makeFooter() {
    const bar = new St.BoxLayout({style: UI.footer});
    const icon = new St.Icon({icon_size: 14, y_align: Clutter.ActorAlign.CENTER});
    const where = new St.Label({style: TX.small, y_align: Clutter.ActorAlign.CENTER});
    // Nome comprido ("Codex · gpt-6-luna · esforço Baixo") encolhe com "…" em vez de empurrar as ações para fora.
    where.clutter_text.ellipsize = Pango.EllipsizeMode.END;
    // Limite da assinatura, como no Orca: "5h ▬▬ 1% 4h 40m · sem ▬▬ 80% 1d 21h" (barra, porcentagem e tempo que falta).
    const uso = new St.BoxLayout({style: 'spacing: 10px;', y_align: Clutter.ActorAlign.CENTER, visible: false});
    const right = new St.BoxLayout({style: 'spacing: 8px;', x_expand: true, x_align: Clutter.ActorAlign.END});
    bar.add_child(icon);
    bar.add_child(where);
    bar.add_child(uso);
    bar.add_child(right);
    const api = {
        actor: bar, primary: '',
        set(whereText, iconName, actions = [], limites = []) {
            where.text = whereText;
            uso.destroy_all_children();
            for (const lim of limites ?? []) {
                const pct = Math.max(0, Math.min(100, Number(lim.usado_pct) || 0));
                const item = new St.BoxLayout({style: 'spacing: 5px;', y_align: Clutter.ActorAlign.CENTER});
                item.add_child(new St.Label({text: lim.nome, style: TX.small, y_align: Clutter.ActorAlign.CENTER}));
                const trilho = new St.Bin({style: `background-color: ${C.border}; border-radius: 2px;`,
                    y_align: Clutter.ActorAlign.CENTER, x_align: Clutter.ActorAlign.START});
                trilho.set_size(36, 4);
                const enchimento = new St.Widget({style: `background-color: ${pct >= 80 ? C.danger : C.accent}; border-radius: 2px;`});
                enchimento.set_size(Math.max(2, Math.round(36 * pct / 100)), 4);
                trilho.set_child(enchimento);
                item.add_child(trilho);
                item.add_child(new St.Label({text: `${Math.round(pct)}%`, style: TX.smallStrong, y_align: Clutter.ActorAlign.CENTER}));
                const tempo = iaTempoCurto(lim.reinicia_em);
                if (tempo)
                    item.add_child(new St.Label({text: tempo, style: TX.small, y_align: Clutter.ActorAlign.CENTER}));
                uso.add_child(item);
            }
            uso.visible = uso.get_n_children() > 0;
            where.visible = icon.visible = Boolean(whereText);
            const map = ICON_MAP[iconName];
            const gi = map ? lucide(map[0], 'g') : null;
            if (gi)
                icon.gicon = gi;
            else
                icon.icon_name = iconName;
            right.destroy_all_children();
            const list = actions.filter(a => a && a.label);
            api.primary = list[0]?.label ?? '';
            list.forEach((a, i) => {
                if (i > 0)
                    right.add_child(new St.Widget({style: `${UI.vsep} height: 14px; margin: 0 4px;`, y_align: Clutter.ActorAlign.CENTER}));
                const label = new St.Label({text: a.label, style: i === 0 ? TX.smallStrong : TX.small,
                    y_align: Clutter.ActorAlign.CENTER});
                if (a.run) {
                    // Ação clicável (ex.: Parar): rótulo + tecla num botão só.
                    const box = new St.BoxLayout({style: 'spacing: 8px;'});
                    box.add_child(label);
                    if (a.key)
                        box.add_child(keycap(a.key));
                    const btn = new St.Button({child: box, style: `border-radius: ${T.r2}; padding: 2px 6px;`,
                        reactive: true, track_hover: true, y_align: Clutter.ActorAlign.CENTER});
                    btn.connect('notify::hover', () => (btn.style = `border-radius: ${T.r2}; padding: 2px 6px;` +
                        (btn.hover ? ` background-color: ${T.hover};` : '')));
                    btn.connect('clicked', () => a.run());
                    right.add_child(btn);
                    return;
                }
                right.add_child(label);
                if (a.key)
                    right.add_child(keycap(a.key));
            });
        },
    };
    return api;
}
// As 3 peças do selo têm a mesma altura (24px) e a mesma borda de 1px, para alinhar exato.
const BADGE_H = 24;
const badgeBase = `${FONT} font-size: ${T.small}; font-weight: 600; border-radius: ${T.r2}; padding: 0 9px;
    box-shadow: 0 2px 8px rgba(0,0,0,0.35);`;
const STYLE = {
    badge: {
        idle: `${badgeBase} background-color: rgba(30,30,34,0.85); color: ${C.muted}; border: 1px solid rgba(255,255,255,0.12);`,
        checking: `${badgeBase} background-color: rgba(30,30,34,0.85); color: ${C.muted}; border: 1px solid rgba(255,255,255,0.12);`,
        ok: `${badgeBase} background-color: rgba(30,30,34,0.85); color: ${C.ok}; border: 1px solid rgba(255,255,255,0.12);`,
        issues: `${badgeBase} background-color: rgba(30,30,34,0.85); color: ${C.danger}; border: 1px solid rgba(255,255,255,0.12);`,
        error: `${badgeBase} background-color: rgba(30,30,34,0.85); color: ${C.danger}; border: 1px solid rgba(255,255,255,0.12);`,
    },
    badgeHover: `border-color: ${C.borderStrong}; background-color: ${C.cardHover};`,
    // ✓ no azul do Clippit; tamanho fixo no código (set_size) para alinhar exato.
    fix: `background-color: ${C.accent}; color: #ffffff; border-radius: ${T.r2}; padding: 0;
        box-shadow: 0 2px 8px rgba(0,0,0,0.35);`,
    fixHover: `background-color: #6cb0ff; color: #ffffff; border-radius: ${T.r2}; padding: 0;
        box-shadow: 0 2px 8px rgba(0,0,0,0.35);`,
    ring: `background-color: ${C.bg}; border: 1px solid ${C.border}; border-radius: ${T.r2}; padding: 0;
        box-shadow: 0 2px 8px rgba(0,0,0,0.35);`,
    // Painel de correções: mesmo vidro, textos e componentes do lançador.
    panel: UI.panel,
    header: UI.header,
    title: TX.bodyStrong,
    count: `${UI.key} color: ${C.accent}; background-color: ${T.accentSoft}; margin-left: 4px;`,
    list: `padding: 0 12px 4px 12px; spacing: 6px;`,
    item: `${UI.card} spacing: 10px;`,
    itemHover: `${UI.card} spacing: 10px; background-color: ${T.hover};`,
    kind: `${TX.label} padding-bottom: 3px;`,
    context: `${TX.body} color: ${T.text2};`,
    iconBtn: `background-color: ${T.hover}; border-radius: ${T.r2}; padding: 7px; color: ${T.text2};`,
    iconBtnOk: `background-color: rgba(74,222,128,0.16); border-radius: ${T.r2}; padding: 7px; color: ${C.ok};`,
    iconBtnNo: `background-color: ${C.dangerBg}; border-radius: ${T.r2}; padding: 7px; color: ${C.danger};`,
    fixAll: UI.btnPrimary,
    fixAllHover: UI.btnPrimaryHover,
    close: `border-radius: ${T.r2}; padding: 6px; color: ${T.text2};`,
    closeHover: `border-radius: ${T.r2}; padding: 6px; color: ${T.text}; background-color: ${T.hover};`,
    footer: `${UI.footer} margin-top: 4px;`,
    key: UI.key,
    keyHint: `${TX.small} margin-right: 8px;`,
};

// Desfoca o que está atrás do painel (efeito de vidro do GNOME Shell).
function addGlass(actor) {
    try {
        actor.add_effect(new Shell.BlurEffect({radius: 36, brightness: 0.62, mode: Shell.BlurMode.BACKGROUND}));
    } catch (_e) {}
}

function iconButton(iconName, normal, hover, onClick) {
    const b = new St.Button({
        can_focus: false, track_hover: true, reactive: true,
        child: new St.Icon({icon_name: iconName, icon_size: 16}),
        y_align: Clutter.ActorAlign.CENTER,
    });
    b.style = normal;
    b.connect('notify::hover', () => {
        b.style = b.hover ? hover : normal;
    });
    b.connect('clicked', onClick);
    return b;
}

const esc = s => GLib.markup_escape_text(s, -1);

// @sugestoes:begin
// Sugestões da tela inicial do lançador: só as que existem agora. Com a IA desligada o comando da IA some da lista de
// comandos; antes um id ausente virava um item sem título e o lançador quebrava ao desenhar (nem abria).
function sugestoesDeComandos(cmds, ids) {
    return ids.map(id => cmds.find(c => c.id === id)).filter(Boolean)
        .map(c => ({...c, section: 'Sugestões', score: 0}));
}
// @sugestoes:end

// @atividade:begin
function formatAtividadeQuando(tsMs) {
    if (!tsMs)
        return '';
    const min = Math.round((Date.now() - tsMs) / 60000);
    if (min < 1)
        return 'agora';
    if (min < 60)
        return `há ${min} min`;
    if (min < 1440)
        return `há ${Math.round(min / 60)} h`;
    return new Date(tsMs).toLocaleString(undefined, {day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit'});
}

function atividadeEstadoLabel(ent) {
    if (ent.desfeito)
        return 'Desfeito';
    if (ent.ok === false)
        return 'Falhou';
    return 'Feito';
}

function atividadePodeDesfazer(ent) {
    return !!(ent.desfazer && !ent.desfeito && ent.ok !== false);
}

function atividadeIcone(acao) {
    const m = {
        mover_arquivos: 'folder-input',
        criar_nota: 'sticky-note',
        criar_lembrete: 'bell',
        criar_snippet: 'text-cursor-input',
        volume: 'volume-2',
        brilho: 'sun',
        modo_energia: 'battery-charging',
        janela: 'app-window',
        abrir_app: 'external-link',
        comando: 'terminal',
        encerrar_programa: 'x-circle',
        tarefa_longa: 'timer',
    };
    return m[acao] || 'sparkles';
}

// O servidor acrescenta ao comando uma linha "# clippit-auditoria:<token>" para ligar o "Rodar" ao registro de
// atividade; ela volta junto na confirmação, mas não é para a pessoa ler no cartão.
function comandoVisivel(cmd) {
    return String(cmd ?? '').split('\n').filter(l => !l.startsWith('# clippit-auditoria:')).join('\n').trimEnd();
}
// @atividade:end

const COFRE_CMD = clippitTool('clippit-cofre');

// @cofre:begin (scripts/test-cofre.mjs)
const COFRE_SENHA_MIN = 8;

function cofreValidarCriacao(s1, s2) {
    if (!s1 || s1.length < COFRE_SENHA_MIN)
        return {ok: false, codigo: 'weak_passphrase', mensagem: `A senha precisa ter pelo menos ${COFRE_SENHA_MIN} caracteres.`};
    if (s1 !== s2)
        return {ok: false, codigo: 'mismatch', mensagem: 'As senhas não coincidem.'};
    return {ok: true};
}

function cofreFaseDoEstado(est) {
    if (!est?.existe)
        return 'sem';
    if (!est.destravado)
        return 'travado';
    return 'aberto';
}

function cofreFormatarQuando(ms) {
    if (!ms)
        return '';
    try {
        return new Date(ms).toLocaleString(undefined, {day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit'});
    } catch (_e) {
        return '';
    }
}

function cofreRotuloOrigem(o) {
    const m = {manual: 'Digitado', historico: 'Histórico', fixado: 'Fixado', importado: 'Importado'};
    return m[o] ?? (o || '');
}

function cofreFiltrarItens(itens, q) {
    const f = String(q ?? '').trim().normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
    if (!f)
        return itens ?? [];
    return (itens ?? []).filter(i => {
        const r = String(i.rotulo ?? '').normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
        return r.includes(f);
    });
}

// Limpa só se a área de transferência ainda tem exatamente o segredo (se a pessoa copiou outra coisa, fica).
// Não olha o relógio: um timer atrasado pela suspensão tem que limpar do mesmo jeito.
function cofreDeveLimparClipboard(atual, esperado, prazoS) {
    if (!prazoS || prazoS <= 0 || !esperado)
        return false;
    return String(atual ?? '') === String(esperado);
}

function cofreParseRespostaCli(linha) {
    try {
        const j = JSON.parse(String(linha ?? '').trim());
        if (j?.erro)
            return {codigo: j.erro.codigo ?? 'io', mensagem: j.erro.mensagem ?? 'Falhou.', id: j.erro.id};
        return null;
    } catch (_e) {
        return {codigo: 'io', mensagem: 'Resposta inválida.'};
    }
}

function cofreParseJsonResposta(linha) {
    const bruto = String(linha ?? '').trim();
    if (!bruto)
        throw Object.assign(new Error('Resposta vazia.'), {codigo: 'io', cofreCli: true});
    let j;
    try {
        j = JSON.parse(bruto);
    } catch (_e) {
        throw Object.assign(new Error('Resposta inválida.'), {codigo: 'io', cofreCli: true});
    }
    if (j?.erro) {
        const err = Object.assign(new Error(j.erro.mensagem ?? 'Falhou.'), {
            codigo: j.erro.codigo ?? 'io',
            cofreCli: true,
            cofreId: j.erro.id,
        });
        throw err;
    }
    return j;
}

function cofreInterpretarResposta(linha) {
    try {
        return {ok: true, dados: cofreParseJsonResposta(linha)};
    } catch (e) {
        return {ok: false, codigo: e.codigo ?? 'io', mensagem: e.message ?? 'Falhou.', id: e.cofreId};
    }
}

function cofreMensagemErro(err) {
    if (!err)
        return '';
    return err.mensagem || err.message || 'Não foi possível.';
}

function cofreRotuloPadraoManual(agoraMs = Date.now()) {
    const d = new Date(agoraMs);
    const pad = n => String(n).padStart(2, '0');
    return `Segredo ${pad(d.getDate())}/${pad(d.getMonth() + 1)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function cofreRotuloPadraoHistorico(agoraMs = Date.now()) {
    const d = new Date(agoraMs);
    const pad = n => String(n).padStart(2, '0');
    return `Do histórico ${pad(d.getDate())}/${pad(d.getMonth() + 1)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

// Campos mascarados: senhas e o próprio texto secreto que está sendo guardado.
const COFRE_MODOS_SENHA = new Set(['criar1', 'criar2', 'desbloquear', 'trocar1', 'trocar2', 'trocar3', 'exportar-senha',
    'importar-senha', 'novo-texto']);

function cofreModoSenha(modo) {
    return COFRE_MODOS_SENHA.has(modo);
}

function cofreModoTextoClaro(modo) {
    return ['novo-rotulo', 'renomear', 'mover-rotulo', 'exportar-path', 'importar-path'].includes(modo);
}

function cofreModoConfirmacao(modo) {
    return modo === 'apagar-confirm' || modo === 'mover-confirm';
}

function cofreProximoModoCriar(atual) {
    if (atual === 'criar1')
        return 'criar2';
    return 'lista';
}

// Uma ação do cofre por vez: um segundo Enter (ou Enter e depois o clique no item) enquanto o daemon ainda responde
// não repete o pedido (destravar, guardar, importar, apagar, mover). `trava` é um objeto `{ocupado}` que a tela guarda.
// Devolve o que a ação devolver, ou `undefined` sem rodar nada se já havia outra em andamento.
async function cofreExclusivo(trava, acao) {
    if (trava.ocupado)
        return undefined;
    trava.ocupado = true;
    try {
        return await acao();
    } finally {
        trava.ocupado = false;
    }
}

// O id de um fixado já é "p<número>" (o que o clippit-busca grava e o daemon devolve nos candidatos);
// a linha do histórico é só o número, e a referência dela é "h<número>".
function cofreRefHistorico(h) {
    if (h?.fixado)
        return String(h.id);
    return `h${h.id}`;
}
// @cofre:end

function cofreSugerirExportPath() {
    const d = new Date();
    const pad = n => String(n).padStart(2, '0');
    return `${GLib.get_home_dir()}/clippit-cofre-${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}.cofre`;
}

async function cofreCli(argv, stdin = null, timeoutS = 20) {
    const saida = (await runProcess([COFRE_CMD, ...argv], stdin, timeoutS)).trim();
    return cofreParseJsonResposta(saida);
}


// ---- Texto --------------------------------------------------------------
// Todas as posições são em code points (o mesmo que o Shell usa no cursor).

function utf8Length(str) {
    return new TextEncoder().encode(str).length;
}

function byteToCharOffset(str, byteOffset) {
    let bytes = 0;
    let chars = 0;
    for (const ch of str) {
        if (bytes >= byteOffset)
            break;
        bytes += utf8Length(ch);
        chars++;
    }
    return chars;
}

// Palavras de uma linha com posição: [{t, s, e}].
function wordsWithPos(cps, from, to) {
    const out = [];
    let i = from;
    while (i < to) {
        while (i < to && /\s/.test(cps[i]))
            i++;
        if (i >= to)
            break;
        const s = i;
        while (i < to && !/\s/.test(cps[i]))
            i++;
        out.push({t: cps.slice(s, i).join(''), s, e: i});
    }
    return out;
}

// Linhas com posição: [{s, e}] (e = índice do "\n" ou fim).
function linesWithPos(cps) {
    const lines = [];
    let s = 0;
    for (let i = 0; i <= cps.length; i++) {
        if (i === cps.length || cps[i] === '\n') {
            lines.push({s, e: i});
            s = i + 1;
        }
    }
    return lines;
}

// LCS entre duas listas de strings → pares de operações.
function lcsOps(a, b) {
    const n = a.length, m = b.length;
    const dp = Array.from({length: n + 1}, () => new Array(m + 1).fill(0));
    for (let i = n - 1; i >= 0; i--) {
        for (let j = m - 1; j >= 0; j--)
            dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
    const ops = [];
    let i = 0, j = 0;
    while (i < n || j < m) {
        if (i < n && j < m && a[i] === b[j]) {
            ops.push({op: 'same', i: i++, j: j++});
        } else if (j < m && (i >= n || dp[i][j + 1] >= dp[i + 1][j])) {
            ops.push({op: 'ins', j: j++, i});
        } else {
            ops.push({op: 'del', i: i++});
        }
    }
    return ops;
}

// Sugestões palavra a palavra, linha a linha. Cada sugestão vira uma edição
// {s, e, rep} sobre o texto original, mais o que mostrar no painel.
function suggestions(original, corrected) {
    const cps = [...original];
    const oLines = linesWithPos(cps);
    let cLines = corrected.split('\n');
    if (cLines.length !== oLines.length) {
        // O modelo mexeu nas quebras: alinha só as linhas com conteúdo.
        const nonEmpty = oLines.filter(l => cps.slice(l.s, l.e).join('').trim());
        const cNon = cLines.filter(l => l.trim());
        if (nonEmpty.length !== cNon.length)
            return null;
        const map = new Map(nonEmpty.map((l, k) => [l, cNon[k]]));
        cLines = oLines.map(l => map.get(l) ?? cps.slice(l.s, l.e).join(''));
    }

    const out = [];
    oLines.forEach((line, li) => {
        const a = wordsWithPos(cps, line.s, line.e);
        const b = cLines[li].split(/\s+/).filter(Boolean);
        const ops = lcsOps(a.map(w => w.t), b);
        let k = 0;
        while (k < ops.length) {
            if (ops[k].op === 'same') {
                k++;
                continue;
            }
            const from = [], to = [];
            const firstI = ops[k].i;
            while (k < ops.length && ops[k].op !== 'same') {
                if (ops[k].op === 'del')
                    from.push(ops[k].i);
                else
                    to.push(b[ops[k].j]);
                k++;
            }
            // N palavras por N palavras viram N sugestões.
            if (from.length === to.length && from.length > 1) {
                from.forEach((wi, x) => out.push(makeSug(cps, a, [wi], [to[x]], wi, line)));
            } else {
                out.push(makeSug(cps, a, from, to, firstI, line));
            }
        }
    });
    return out;
}

function makeSug(cps, words, fromIdx, to, anchorIdx, line) {
    const fromWords = fromIdx.map(i => words[i]);
    const from = fromWords.map(w => w.t).join(' ');
    const rep = to.join(' ');
    let s, e, r;
    if (fromWords.length) {
        s = fromWords[0].s;
        e = fromWords.at(-1).e;
        r = rep;
        if (!rep) {
            // Remoção: leva junto o espaço anterior (ou o seguinte).
            const prev = words[fromIdx[0] - 1];
            const next = words[fromIdx.at(-1) + 1];
            if (prev)
                s = prev.e;
            else if (next)
                e = next.s;
        }
    } else {
        // Inserção depois da palavra anterior (ou no começo da linha).
        const prev = words[anchorIdx - 1];
        s = e = prev ? prev.e : line.s;
        r = prev ? ` ${rep}` : `${rep} `;
    }
    // Contexto: até 3 palavras de cada lado.
    const first = fromIdx.length ? fromIdx[0] : anchorIdx;
    const last = fromIdx.length ? fromIdx.at(-1) : anchorIdx - 1;
    const before = words.slice(Math.max(0, first - 3), first).map(w => w.t).join(' ');
    const after = words.slice(last + 1, last + 4).map(w => w.t).join(' ');
    return {
        s, e, rep: r, from, to: rep,
        key: `${from}→${rep}`,
        before: (first > 3 ? '…' : '') + before,
        after: after + (last + 4 < words.length ? '…' : ''),
    };
}

// Aplica edições (de trás para frente) sobre um array de code points.
function applyEdits(cps, edits) {
    const out = cps.slice();
    for (const ed of [...edits].sort((x, y) => y.s - x.s))
        out.splice(ed.s, ed.e - ed.s, ...ed.rep);
    return out.join('');
}

const flat = text => (text ?? '').split(/\s+/).filter(Boolean).join(' ');

const stripAccents = s => s.normalize('NFD').replace(/[̀-ͯ]/g, '');
const stripPunct = s => s.replace(/[.,;:!?…"'“”()\-]/g, '');

function kindOf(sug) {
    const a = sug.from, b = sug.to;
    if (!a)
        return 'ADIÇÃO';
    if (!b)
        return 'REMOÇÃO';
    const pa = stripPunct(a), pb = stripPunct(b);
    if (pa === pb)
        return 'PONTUAÇÃO';
    if (pa.toLowerCase() === pb.toLowerCase())
        return 'MAIÚSCULA';
    if (stripAccents(pa).toLowerCase() === stripAccents(pb).toLowerCase())
        return 'ACENTUAÇÃO';
    return 'ORTOGRAFIA';
}

// ---- Trechos ------------------------------------------------------------
// O texto é dividido em trechos estáveis (até trecho_palavras palavras, ou até
// um ponto final). Cada trecho é corrigido uma vez e fica em cache: enquanto
// você digita no fim, só o último trecho é verificado de novo, e os trechos
// que já ficaram para trás são verificados sem esperar a pausa.

function chunksOf(text) {
    const chunkWords = corretorChunkWords();
    const cps = [...text];
    return linesWithPos(cps).map(line => {
        const words = wordsWithPos(cps, line.s, line.e);
        const chunks = [];
        let group = [];
        const close = () => {
            if (group.length) {
                const s = group[0].s, e = group.at(-1).e;
                const text = cps.slice(s, e).join('');
                // Contexto: últimas palavras do trecho anterior da mesma linha.
                const prev = chunks.at(-1);
                const ctx = prev ? prev.words.slice(-CONTEXT_WORDS).join(' ') : '';
                const body = ctx ? `${ctx}\u0001${text}` : text;
                chunks.push({s, e, text, ctx, key: `${chunkWords}\u0002${body}`, words: group.map(w => w.t), lineS: line.s, lineE: line.e});
            }
            group = [];
        };
        for (const w of words) {
            group.push(w);
            if (group.length >= chunkWords || (group.length >= 4 && /[.!?…]$/.test(w.t)))
                close();
        }
        close();
        return {...line, chunks};
    });
}

// O modelo corrige "contexto + trecho"; aqui fica só a parte do trecho,
// alinhando as palavras da saída com as da entrada.
function takeChunkPart(ctx, text, out) {
    if (!ctx)
        return out;
    const inWords = `${ctx} ${text}`.split(/\s+/).filter(Boolean);
    const outWords = out.split(/\s+/).filter(Boolean);
    const b = ctx.split(/\s+/).filter(Boolean).length;
    const kept = [];
    for (const op of lcsOps(inWords, outWords)) {
        if (op.op === 'del')
            continue;
        // Substituições aparecem como 'ins' antes do 'del' da mesma posição.
        if (op.i >= b)
            kept.push(outWords[op.j]);
    }
    return kept.length ? kept.join(' ') : text;
}

// Junta as correções dos trechos (ou o original, se ainda não verificado),
// ajustando as emendas: o modelo trata cada trecho como frase própria.
function assemble(lines, cache) {
    return lines.map(line => {
        const parts = [];
        line.chunks.forEach((ch, i) => {
            let out = cache.get(ch.key);
            const checked = out !== undefined;
            out = checked ? out : ch.text;
            if (checked && i > 0 && !/[.!?…]$/.test(parts[i - 1]) && /^[a-zà-ÿ]/.test(ch.text))
                out = out.charAt(0).toLowerCase() + out.slice(1);
            const next = line.chunks[i + 1];
            // Num corte no meio da frase o modelo costuma fechar com . ? ou ...
            if (checked && next && !/[.!?…,;:]$/.test(ch.text) && /^[a-zà-ÿ]/.test(next.text))
                out = out.replace(/\s*(\.\.\.|…|[.?!])$/, '');
            parts.push(out);
        });
        return parts.join(' ');
    }).join('\n');
}

const sleep = ms => new Promise(r => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    r();
    return GLib.SOURCE_REMOVE;
}));

// ---- Extensão -----------------------------------------------------------

// ---- Assistente de resposta (Alt+K) -------------------------------------
// Alt+K tira um print só da janela em foco, lê a conversa (OCR, local),
// e o modelo local sugere a sua próxima mensagem. No painel dá para inserir
// no campo, pedir outra, copiar, conversar para ajustar ("mais curta") e
// trocar o contexto (arquivos em ~/.config/clippit/contextos/*.md, com uma
// primeira linha opcional "apps: whatsapp, slack" para escolher sozinho).

const CONTEXT_DIR = GLib.build_filenamev([GLib.get_home_dir(), '.config', 'clippit', 'contextos']);
const ASSIST_WIDTH = 580;

const ASTYLE = {
    title: TX.bodyStrong,
    ctxBtn: `${UI.key} color: ${C.accent}; background-color: ${T.accentSoft}; margin-left: 6px;`,
    ctxBtnHover: `${UI.key} color: #ffffff; background-color: rgba(76,157,255,0.32); margin-left: 6px;`,
    body: `padding: 0 ${T.pad}px; spacing: 8px;`,
    reply: `${TX.body} background-color: ${T.surface}; border-radius: ${T.r3}; padding: 12px 14px; min-height: 60px;`,
    ctxList: `margin: 0 ${T.pad}px 10px ${T.pad}px; padding: 4px; spacing: 2px; background-color: ${T.surface};
        border-radius: ${T.r3};`,
    ctxItem: `${TX.body} border-radius: ${T.r2}; padding: 6px 10px;`,
    ctxItemHover: `${TX.body} border-radius: ${T.r2}; padding: 6px 10px; background-color: ${T.hover};`,
    ctxItemOn: `${TX.bodyStrong} color: ${C.accent}; border-radius: ${T.r2}; padding: 6px 10px; background-color: ${T.accentSoft};`,
    opt: `${UI.card} spacing: 10px;`,
    optOn: `${UI.cardOn} spacing: 10px;`,
    optName: TX.label,
    optText: `${TX.body} background-color: transparent; border: none; padding: 0; caret-color: ${C.accent}; selected-color: #ffffff;`,
    srcWrap: `padding: 10px ${T.pad}px 0 ${T.pad}px; spacing: 6px;`,
    srcToggle: `${TX.small} padding: 2px 0;`,
    srcToggleHover: `${TX.small} color: ${T.text}; padding: 2px 0;`,
    srcBox: `${UI.code} spacing: 8px;`,
    srcSummary: `${TX.small} color: ${T.text};`,
    srcText: TX.mono,
    ctxRow: `border-radius: ${T.r2}; padding: 6px 6px 6px 10px; spacing: 8px;`,
    ctxRowHover: `border-radius: ${T.r2}; padding: 6px 6px 6px 10px; spacing: 8px; background-color: ${T.hover};`,
    ctxRowOn: `border-radius: ${T.r2}; padding: 6px 6px 6px 10px; spacing: 8px; background-color: ${T.accentSoft};`,
    ctxName: TX.bodyStrong,
    ctxNameOn: `${TX.bodyStrong} color: ${C.accent};`,
    ctxApps: TX.tiny,
    ctxFoot: `spacing: 6px; padding: 8px 2px 2px 2px;`,
    edBox: `padding: 0 ${T.pad}px; spacing: 6px;`,
    edLabel: `${TX.label} padding-top: 4px;`,
    edArea: `${TX.body} background-color: ${T.surface}; border-radius: ${T.r3}; padding: 8px 10px; caret-color: ${C.accent};
        min-height: 180px;`,
    edHint: TX.tiny,
    status: TX.small,
    ask: `${TX.small} font-style: italic;`,
    actions: `spacing: 6px; padding: 10px ${T.pad}px 0 ${T.pad}px;`,
    btn: UI.btn,
    btnHover: UI.btnHover,
    entry: `${TX.body} background-color: ${T.surface}; border-radius: ${T.r3}; padding: 7px 10px; caret-color: ${C.accent};
        selected-color: #ffffff;`,
    entryWrap: `padding: 10px ${T.pad}px 0 ${T.pad}px;`,
};

function textButton(label, normal, hover, onClick) {
    const b = new St.Button({label, can_focus: false, track_hover: true, reactive: true});
    b.style = normal;
    b.connect('notify::hover', () => {
        b.style = b.hover ? hover : normal;
    });
    b.connect('clicked', onClick);
    return b;
}

// Anel de carregando (o mesmo desenho do selo).
function makeRing(size = 14) {
    const ring = new St.DrawingArea({width: size, height: size, y_align: Clutter.ActorAlign.CENTER});
    ring.connect('repaint', area => {
        const cr = area.get_context();
        const [w, h] = area.get_surface_size();
        const r = Math.min(w, h) / 2 - 1.5;
        cr.setLineWidth(2);
        cr.setSourceRGBA(1, 1, 1, 0.12);
        cr.arc(w / 2, h / 2, r, 0, 2 * Math.PI);
        cr.stroke();
        cr.setSourceRGBA(0.298, 0.616, 1, 1);
        cr.arc(w / 2, h / 2, r, -Math.PI / 2, Math.PI / 4);
        cr.stroke();
        cr.$dispose();
    });
    ring.set_pivot_point(0.5, 0.5);
    return {
        actor: ring,
        start() {
            // Só gira depois de estar na tela (antes disso o GNOME reclama).
            const go = () => {
                if (ring.get_transition('spin'))
                    return;
                const spin = new Clutter.PropertyTransition({property_name: 'rotation-angle-z', duration: 800, repeat_count: -1});
                spin.set_from(0);
                spin.set_to(360);
                ring.add_transition('spin', spin);
            };
            if (ring.mapped) {
                go();
            } else {
                const id = ring.connect('notify::mapped', () => {
                    if (ring.mapped) {
                        ring.disconnect(id);
                        go();
                    }
                });
            }
        },
        stop() {
            ring.remove_transition('spin');
        },
    };
}

// ---- Movimento do chat ---------------------------------------------------------
// Respeita o "reduzir animações" do GNOME: sem ele, tudo aparece de uma vez.
function animacoesLigadas() {
    try {
        return St.Settings.get().enable_animations !== false;
    } catch (_e) {
        return true;
    }
}

// Entra suave: sobe `dy` px e aparece. Só o que é novo na tela usa isto (o que já estava lá não pisca de novo).
function animEntrada(actor, {dy = 10, duration = 260, delay = 0} = {}) {
    if (!animacoesLigadas())
        return;
    actor.opacity = 0;
    actor.translation_y = dy;
    actor.ease({opacity: 255, translation_y: 0, duration, delay, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
}

// Estoura de leve (o ✓ que acaba de aparecer).
function animPop(actor, {duration = 320} = {}) {
    if (!animacoesLigadas())
        return;
    actor.set_pivot_point(0.5, 0.5);
    actor.scale_x = actor.scale_y = 0.3;
    actor.opacity = 0;
    actor.ease({scale_x: 1, scale_y: 1, opacity: 255, duration, mode: Clutter.AnimationMode.EASE_OUT_BACK});
}

// Roda `go` quando o ator já está na tela (antes disso o GNOME reclama de transição).
function quandoMapeado(actor, go) {
    if (actor.mapped) {
        go();
        return;
    }
    const id = actor.connect('notify::mapped', () => {
        if (actor.mapped) {
            actor.disconnect(id);
            go();
        }
    });
}

// Pulsa sem parar (opacidade entre `de` e `ate`, e sobe `subir` px), com `atraso` só na primeira vez: é o "respirar"
// das pontinhas e do traço azul. Para sozinho quando o ator some.
function pulsar(actor, {de = 0.35, ate = 1, duration = 650, atraso = 0, subir = 0} = {}) {
    let morto = false;
    actor.connect('destroy', () => (morto = true));
    const alto = Math.round(255 * ate);
    const baixo = Math.round(255 * de);
    const ciclo = sobe => {
        if (morto)
            return;
        actor.ease({opacity: sobe ? alto : baixo, translation_y: sobe ? -subir : 0, duration,
            mode: Clutter.AnimationMode.EASE_IN_OUT_SINE, onComplete: () => ciclo(!sobe)});
    };
    quandoMapeado(actor, () => {
        if (atraso <= 0) {
            ciclo(true);
            return;
        }
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, atraso, () => {
            ciclo(true);
            return GLib.SOURCE_REMOVE;
        });
    });
}

// Três pontinhas respirando em sequência: "a IA está pensando".
function makeDots() {
    const box = new St.BoxLayout({style: 'spacing: 4px;', y_align: Clutter.ActorAlign.CENTER});
    [0, 1, 2].forEach(i => {
        const d = new St.Widget({style: `background-color: ${C.accent}; border-radius: 3px; width: 6px; height: 6px;`,
            opacity: 90, y_align: Clutter.ActorAlign.CENTER});
        box.add_child(d);
        if (animacoesLigadas())
            pulsar(d, {de: 0.3, ate: 1, duration: 520, atraso: i * 170, subir: 3});
        else
            d.opacity = 255;
    });
    return box;
}

// O ícone e o nome de cada ferramenta que a IA usa, no jeito que a pessoa fala (scripts/test-passos.mjs testa o trecho).
// @passos:begin
const PASSO_ARQUIVOS_MAX = 6;
const PASSO_MINI_MAX_L = 560;
const PASSO_MINI_MAX_A = 340;
const PASSO_ICONE_TIPO = {
    comando: 'terminal', executar_comando: 'terminal', arquivo: 'file-text', busca: 'search', web: 'globe',
    mcp: 'sparkles', agente: 'wand-sparkles', janelas: 'app-window', aviso: 'triangle-alert', info: 'info',
    ferramenta: 'sparkles', imagem: 'image', espera: 'clock',
};
const PASSO_FERRAMENTA = {
    info_sistema: ['monitor', 'Lendo o sistema'], processos: ['monitor', 'Vendo os processos'],
    pesquisar_web: ['globe', 'Pesquisando na web'], noticias: ['globe', 'Buscando notícias'],
    cotacao: ['calculator', 'Consultando a cotação'], abrir_pagina: ['globe', 'Lendo uma página'],
    data_hora: ['clock', 'Vendo data e hora'], buscar_arquivos: ['search', 'Procurando arquivos'],
    area_de_transferencia: ['clipboard-list', 'Lendo a área de transferência'],
    apps_mais_usados: ['app-window', 'Vendo os apps mais usados'], git: ['github', 'Consultando o Git'],
    espaco_em_disco: ['folder', 'Medindo o espaço em disco'], calcular: ['calculator', 'Calculando'],
    converter: ['calculator', 'Convertendo'], arquivos_recentes: ['file-text', 'Vendo arquivos recentes'],
    ler_arquivo: ['file-text', 'Lendo um arquivo'], clima: ['sun', 'Consultando o clima'],
    janelas: ['app-window', 'Mexendo nas janelas'], controles: ['sliders-horizontal', 'Ajustando controles'],
    historico_copiados: ['clipboard-list', 'Olhando o que você copiou'],
    escrever_no_campo: ['text-cursor-input', 'Escrevendo no campo'], print_da_tela: ['camera', 'Tirando print da tela'],
    notas: ['pencil', 'Mexendo nas notas'], tarefas: ['list', 'Mexendo nas tarefas'],
    abrir_projeto: ['folder', 'Abrindo o projeto'], modo_de_energia: ['sliders-horizontal', 'Ajustando a energia'],
    diagnosticar: ['monitor', 'Diagnosticando'], abrir: ['link', 'Abrindo'],
    perguntar_usuario: ['circle-help', 'Perguntando a você'], lembrete: ['alarm-clock', 'Criando lembrete'],
    lembretes: ['alarm-clock', 'Vendo lembretes'], criar_snippet: ['pencil', 'Criando snippet'],
    converter_arquivos: ['file-text', 'Convertendo arquivos'], organizar_arquivos: ['folder', 'Organizando arquivos'],
    tarefa_longa: ['terminal', 'Rodando uma tarefa longa'], encerrar_programa: ['power', 'Encerrando um programa'],
};

// Ícone + título + detalhe de um passo. Ferramentas do Clippit viram frases ("Medindo o espaço em disco");
// as outras ficam com o nome que o programa deu.
function passoAmigavel(p) {
    const tipo = String(p.ferramenta ?? '');
    const ferr = tipo === 'mcp' ? PASSO_FERRAMENTA[String(p.detalhe ?? '').trim()] : null;
    if (ferr)
        return {icone: ferr[0], titulo: ferr[1], detalhe: ''};
    return {icone: PASSO_ICONE_TIPO[tipo] ?? 'sparkles', titulo: p.titulo ?? '', detalhe: p.detalhe || p.resumo || ''};
}

// "3,2 s" / "1 min 05 s": o tempo de um passo ou da resposta inteira.
function tempoLegivel(seg) {
    const s = Math.max(0, seg);
    if (s < 60)
        return `${(Math.round(s * 10) / 10).toFixed(1).replace('.', ',')} s`;
    return `${Math.floor(s / 60)} min ${String(Math.floor(s % 60)).padStart(2, '0')} s`;
}

// Os arquivos que um passo gerou ou mexeu: miniatura para imagem, atalho para o resto. quickshell/lib/arquivos.js
// espelha estes helpers (mantenha igual; scripts/test-arquivos.mjs compara os dois).
function arquivosValidos(passo) {
    const lista = passo?.arquivos;
    if (!Array.isArray(lista))
        return [];
    const vistos = new Set();
    const saida = [];
    for (const a of lista) {
        if (saida.length >= PASSO_ARQUIVOS_MAX)
            break;
        const caminho = typeof a?.caminho === 'string' ? a.caminho.trim() : '';
        if (!caminho.startsWith('/') || vistos.has(caminho))
            continue;
        vistos.add(caminho);
        saida.push({
            caminho,
            nome: (typeof a.nome === 'string' && a.nome.trim()) || caminho.slice(caminho.lastIndexOf('/') + 1),
            tipo: a.tipo === 'imagem' ? 'imagem' : 'arquivo',
            acao: typeof a.acao === 'string' ? a.acao : '',
        });
    }
    return saida;
}

function imagensDaResposta(msg) {
    const passos = Array.isArray(msg?.steps) ? msg.steps : [];
    const vistos = new Set();
    return passos.flatMap(p => arquivosValidos(p))
        .filter(a => a.tipo === 'imagem' && !vistos.has(a.caminho) && vistos.add(a.caminho));
}

function rotuloDoArquivo(arquivo) {
    return arquivo.acao ? `${arquivo.nome} · ${arquivo.acao}` : arquivo.nome;
}

// A caixa da miniatura enquanto o tamanho real não é conhecido.
function miniaturaProvisoria() {
    return {largura: PASSO_MINI_MAX_L, altura: Math.round(PASSO_MINI_MAX_L * 9 / 16)};
}

// Cabe no teto sem esticar: nunca passa do tamanho natural da imagem.
function tamanhoMiniatura(largura, altura) {
    largura = Number(largura);
    altura = Number(altura);
    if (!(largura > 0 && altura > 0))
        return miniaturaProvisoria();
    const escala = Math.min(1, PASSO_MINI_MAX_L / largura, PASSO_MINI_MAX_A / altura);
    return {largura: Math.max(1, Math.round(largura * escala)), altura: Math.max(1, Math.round(altura * escala))};
}

// file:// com cada trecho codificado (espaço, #, ?, %, aspas, parênteses): vale dentro de url("...") do CSS do St.
function urlDoArquivo(caminho) {
    const trechos = String(caminho).split('/').filter(t => t.length);
    return `file:///${trechos.map(t => encodeURIComponent(t)
        .replace(/[!'()*]/g, c => `%${c.charCodeAt(0).toString(16).toUpperCase()}`)).join('/')}`;
}
// @passos:end

function runProcess(argv, input = null, timeoutS = 120) {
    return new Promise((resolve, reject) => {
        let proc;
        try {
            proc = Gio.Subprocess.new(argv,
                (input !== null ? Gio.SubprocessFlags.STDIN_PIPE : Gio.SubprocessFlags.NONE) |
                Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE);
        } catch (e) {
            reject(e);
            return;
        }
        const timeoutId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, timeoutS, () => {
            proc.force_exit();
            return GLib.SOURCE_REMOVE;
        });
        proc.communicate_utf8_async(input, null, (p, res) => {
            GLib.source_remove(timeoutId);
            try {
                const [, stdout, stderr] = p.communicate_utf8_finish(res);
                if (!p.get_successful())
                    throw new Error((stderr ?? '').trim().slice(0, 200) || 'falhou');
                resolve(stdout ?? '');
            } catch (e) {
                reject(e);
            }
        });
    });
}

// @documentos:begin
function semanticaBuscarHistorico(q) {
    return runProcess([CORRECTOR_CMD, '--semantica-historico'],
        JSON.stringify({q: String(q ?? ''), limite: 20}), 90)
        .then(t => {
            const r = JSON.parse(t);
            return {
                pronto: Boolean(r.pronto),
                motivo: r.motivo ?? null,
                ids: (r.itens ?? []).map(i => i.id),
                indexados: r.indexados ?? 0,
                total: r.total ?? 0,
                indexando: Boolean(r.indexando),
            };
        });
}

function docsAtivo() {
    const v = (confValue('docs_ativo', 'false') ?? '').toLowerCase();
    return ['true', '1', 'sim', 'ligado', 'on', 'yes'].includes(v);
}

function _docsIconeArquivo(caminho) {
    const nome = (caminho ?? '').split('/').pop() ?? '';
    const ext = nome.includes('.') ? nome.split('.').pop().toLowerCase() : '';
    const porExt = {md: 'file-text', txt: 'file-text', docx: 'file-text', pdf: 'file', py: 'terminal', json: 'braces'};
    return porExt[ext] ?? 'file';
}
// @documentos:end

// "clippit-correct: [IA] a chave foi recusada…" → "a chave foi recusada…": o motivo que a IA (nuvem ou modelo
// local) deu para não atender, ou '' se o erro foi outro.
function iaReason(e) {
    return /\[IA\]\s*([\s\S]+)$/.exec(e?.message ?? '')?.[1].trim() ?? '';
}

// Quem atende cada tarefa de IA, com o nome que a pessoa lê ("Codex · gpt-6-luna · esforço Baixo"), em vez de
// um "IA local" fixo. Quem sabe é o `clippit-correct --ia-rotulos` (ele conhece os provedores): roda na primeira
// vez e de novo só quando o corretor.conf muda; `aoChegar` redesenha a tela quando a resposta vem.
// Devolve o rótulo da tarefa ({curto, completo, local, ferramentas, apresentacao...}) ou null enquanto não chegou.
// @ia-rotulo:begin (o scripts/test-ia-rotulo.mjs testa este trecho)
const _iaRotulos = {stamp: undefined, valores: null, carregando: false};

function iaRotulo(tarefa, aoChegar = null) {
    confValue('', null); // só renova o carimbo do corretor.conf (_confCache.stamp)
    if (_iaRotulos.stamp !== _confCache.stamp && !_iaRotulos.carregando) {
        _iaRotulos.stamp = _confCache.stamp;
        _iaRotulos.carregando = true;
        runProcess([CORRECTOR_CMD, '--ia-rotulos'], null, 15)
            .then(texto => {
                _iaRotulos.valores = JSON.parse(texto);
            })
            .catch(e => console.log(`${TAG} rótulos da IA: ${e.message}`))
            .finally(() => {
                _iaRotulos.carregando = false;
                aoChegar?.();
            });
    }
    return _iaRotulos.valores?.[tarefa] ?? null;
}

// Quanto do limite de cada assinatura já foi usado ("limite 5 h: 42% · semana: 31%"). Quem sabe é o
// `clippit-correct --ia-uso` (lê o que ficou guardado ou pergunta ao programa): roda na primeira vez e de novo a
// cada 5 minutos. Se falhar, só tenta outra vez depois desse prazo (nunca em laço, a cada redesenho).
const _iaUso = {valores: null, quando: 0, carregando: false, aoChegar: null};
const IA_USO_VALIDADE_MS = 5 * 60 * 1000;

function iaUso(provedorId, aoChegar = null) {
    if (!provedorId)
        return '';
    if (aoChegar)
        _iaUso.aoChegar = aoChegar; // vale o último pedido de redesenho: o painel que está aberto agora
    if (!_iaUso.carregando && (_iaUso.quando === 0 || Date.now() - _iaUso.quando > IA_USO_VALIDADE_MS)) {
        _iaUso.carregando = true;
        runProcess([CORRECTOR_CMD, '--ia-uso'], null, 20)
            .then(texto => {
                _iaUso.valores = JSON.parse(texto);
            })
            .catch(e => console.log(`${TAG} uso da IA: ${e.message}`))
            .finally(() => {
                _iaUso.quando = Date.now();
                _iaUso.carregando = false;
                _iaUso.aoChegar?.();
            });
    }
    return _iaUso.valores?.[provedorId]?.texto ?? '';
}

// As janelas de limite de uma assinatura, para as barrinhas do rodapé: [{nome: '5h', usado_pct: 42, reinicia_em}].
// Vazio enquanto não chegou (ou se o programa não informa). Só quem usa a assinatura de verdade tem barrinhas.
function iaUsoBarras(tarefa, aoChegar = null) {
    const r = _iaRotulos.valores?.[tarefa];
    if (!r || r.local || r.reserva_local || r.modo === 'terminal' || !r.provedor_id)
        return [];
    iaUso(r.provedor_id, aoChegar);
    const agora = Date.now() / 1000;
    return (_iaUso.valores?.[r.provedor_id]?.limites ?? []).filter(l => l.reinicia_em == null || l.reinicia_em >= agora);
}

// "4h 40m", "1d 21h", "35m": quanto falta para a janela reiniciar (o texto curto ao lado da barrinha).
function iaTempoCurto(reiniciaEm, agora = Date.now() / 1000) {
    if (reiniciaEm == null)
        return '';
    const falta = Math.round(reiniciaEm - agora);
    if (falta <= 0)
        return '';
    const d = Math.floor(falta / 86400);
    const h = Math.floor((falta % 86400) / 3600);
    const m = Math.floor((falta % 3600) / 60);
    if (d > 0)
        return `${d}d ${h}h`;
    if (h > 0)
        return `${h}h ${m}m`;
    return `${Math.max(m, 1)}m`;
}

// O que o rodapé de uma tarefa de IA diz: quem responde de verdade e, nas assinaturas, o limite usado.
// `nome` é onde a pessoa está ("Corretor"); sem o rótulo ainda, só o nome.
function iaRodapeTarefa(tarefa, nome, aoChegar = null) {
    iaRotulo(tarefa, aoChegar);
    const r = _iaRotulos.valores?.[tarefa];
    if (!r)
        return nome;
    const quem = r.usa || r.completo || r.curto;
    const usaAssinatura = !r.local && !r.reserva_local;
    if (usaAssinatura)
        iaUso(r.provedor_id, aoChegar); // o limite aparece em barrinhas (iaUsoBarras), não no texto
    return [nome, quem].filter(Boolean).join(' · ');
}

function iaRotuloRodape(tarefa, aoChegar = null) {
    iaRotulo(tarefa, aoChegar);
    const r = _iaRotulos.valores?.[tarefa];
    if (!r)
        return null;
    if (r.modo === 'terminal') {
        const nome = (typeof r.provedor === 'string' && r.provedor) ? r.provedor
            : (String(r.curto || '').split(' · ')[0] || 'IA');
        return `${nome} · modo terminal`;
    }
    const quem = r.usa || r.completo || r.curto || null;
    if (!quem)
        return null;
    if (!r.local && !r.reserva_local)
        iaUso(r.provedor_id, aoChegar);
    return quem;
}
// @ia-rotulo:end

// Cartão de aprovação do chat com agente: normaliza o pedido do servidor, monta o JSON do --perguntar
// e os rótulos depois da decisão (compartilhado com quickshell/lib/aprovacao.js, testado em Node).
// @aprovacao:begin (o scripts/test-aprovacao.mjs testa este trecho)
const CHAT_PERGUNTAR_TIMEOUT = 480;
const CHAT_APPROVE_GUARD_MS = 600;
const CHAT_APROVACAO_CANCEL_TIMEOUT = 5;

function parseAprovar(raw) {
    if (raw == null || typeof raw !== 'object')
        return null;
    const id = typeof raw.id === 'string' ? raw.id.trim() : '';
    const titulo = typeof raw.titulo === 'string' ? raw.titulo : '';
    const detalhe = typeof raw.detalhe === 'string' ? raw.detalhe : '';
    const tipo = typeof raw.tipo === 'string' ? raw.tipo : 'permissao';
    let opcoes = Array.isArray(raw.opcoes)
        ? raw.opcoes.map(o => (o && typeof o === 'object'
            ? {id: typeof o.id === 'string' ? o.id : '', rotulo: typeof o.rotulo === 'string' ? o.rotulo : ''}
            : null)).filter(o => o && o.id)
        : [];
    if (!opcoes.length)
        opcoes = [{id: 'negar', rotulo: 'Negar'}];
    if (!id && !titulo && !detalhe)
        return null;
    return {id: id || 'sem-id', tipo, titulo: titulo || 'Permissão necessária', detalhe, opcoes};
}

function bodyPerguntar({pergunta, historico, confirmado = null, anexos = [], aprovacao = null, conversa = null}) {
    const body = {pergunta, historico, confirmado, anexos, aprovacao};
    if (conversa)
        body.conversa = conversa;
    return body;
}

function bodyAprovacaoCancelar(id) {
    return bodyPerguntar({pergunta: '', historico: [], aprovacao: {id, decisao: 'cancelar'}});
}

function approveEnterAllowed(nowMs, answeredAt, guardMs = CHAT_APPROVE_GUARD_MS) {
    if (answeredAt == null || !Number.isFinite(answeredAt))
        return false;
    return nowMs - answeredAt >= guardMs;
}

function approveOpcaoNegar(m) {
    return (m?.approve?.opcoes ?? []).find(o => o?.id === 'negar') ?? null;
}

function approveStateLabel(state) {
    if (state === 'permitir')
        return 'Permitido.';
    if (state === 'sessao')
        return 'Permitido nesta conversa.';
    if (state === 'negar')
        return 'Negado.';
    if (state === 'cancelado')
        return 'Cancelado.';
    if (state === 'no')
        return 'Não respondido.';
    return '';
}

function approveOffersButtons(m) {
    return !!(m?.approve && !m.approveState);
}

function convMsgAprovacao(m) {
    if (!m || typeof m !== 'object')
        return m;
    const approve = m.approve ? parseAprovar(m.approve) ?? m.approve : undefined;
    let approveState = m.approveState;
    if (approve && approveState == null)
        approveState = 'no';
    return {...m, approve, approveState};
}

function saveFieldsAprovacao(m) {
    return {
        approve: m.approve ?? undefined,
        approveState: m.approveState ?? (m.approve ? 'no' : undefined),
    };
}
// @aprovacao:end

// Aprendizado: roda em segundo plano e nunca atrapalha se falhar.
function learn(args, input = null) {
    runProcess([CORRECTOR_CMD, ...args], input, 20).catch(e =>
        console.log(`${TAG} aprendizado falhou: ${e.message}`));
}

function loadContexts() {
    const out = [];
    const dir = Gio.File.new_for_path(CONTEXT_DIR);
    try {
        const en = dir.enumerate_children('standard::name', Gio.FileQueryInfoFlags.NONE, null);
        let info;
        while ((info = en.next_file(null))) {
            const name = info.get_name();
            if (!name.endsWith('.md'))
                continue;
            const file = GLib.build_filenamev([CONTEXT_DIR, name]);
            const [, bytes] = GLib.file_get_contents(file);
            let text = new TextDecoder().decode(bytes);
            let apps = [];
            const first = text.split('\n')[0];
            if (/^apps\s*:/i.test(first)) {
                apps = first.replace(/^apps\s*:/i, '').split(',').map(a => a.trim().toLowerCase()).filter(Boolean);
                text = text.split('\n').slice(1).join('\n');
            }
            const raw = text.replace(/^\n+/, '');
            // Linhas de modelo ainda não preenchidas não vão para a IA.
            text = text.split('\n')
                .filter(l => !/^\s*-\s*[^:]+:\s*$/.test(l) && !/^Preencha abaixo/i.test(l))
                .join('\n').trim();
            out.push({name: name.replace(/\.md$/, ''), apps, text, raw, file});
        }
    } catch (e) {
        console.log(`${TAG} sem pasta de contextos: ${e.message}`);
    }
    out.sort((a, b) => a.name.localeCompare(b.name));
    out.push({name: 'Sem contexto', apps: [], text: ''});
    return out;
}

class Assistente {
    constructor(corretor) {
        this._c = corretor;
        this._grabs = new Map();
        this._ctxByApp = new Map();
    }

    enable() {
        // Alt+K (assistente) e Ctrl+Shift+E (modo jogo: tira o modelo da placa de vídeo).
        bindShortcuts(this, [['assistente', () => (this._panel ? this._regenerate(0.8) : this._safeOpen())],
            ['modo_jogo', () => this._toggleGameMode()]]);
        // Autoteste (só para depurar): monta o painel uma vez ao carregar.
        const probe = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest']);
        if (GLib.file_test(probe, GLib.FileTest.EXISTS)) {
            const shotDir = new TextDecoder().decode(GLib.file_get_contents(probe)[1]).trim();
            GLib.unlink(probe);
            try {
                this._win = global.display.focus_window;
                this._app = 'selftest';
                this._contexts = loadContexts();
                this._ctxIndex = this._pickContext();
                this._history = [];
                this._buildPanel();
                this._setStatus('teste', true);
                this._reply = 'teste';
                this._options = ['curta', 'teste', 'completa'];
                this._modelOptions = [...this._options];
                this._sel = 1;
                this._conversation = '[Você]\noi';
                this._showReply();
                console.log(`${TAG} autoteste do painel: ok`);
            } catch (e) {
                console.log(`${TAG} autoteste do painel falhou: ${e.message}\n${e.stack}`);
            }
            if (shotDir) {
                GLib.timeout_add(GLib.PRIORITY_DEFAULT, 800, () => {
                    shootActor(this._panel, `${shotDir}/assistente.png`).then(() => this._close(false));
                    return GLib.SOURCE_REMOVE;
                });
            } else {
                this._close(false);
            }
        }
    }

    disable() {
        this._close(false);
        unbindShortcuts(this);
        for (const accel of [...this._grabs.keys()])
            this._setKey(accel, false);
        if (this._accelId) {
            global.display.disconnect(this._accelId);
            this._accelId = 0;
        }
    }

    _setKey(accel, want, fn, id = null, quiet = false) {
        return setGrab(this, '_grabs', accel, want, fn, id, '', quiet);
    }

    // ---- Abrir: print → OCR → resposta ----------------------------------

    async _toggleGameMode() {
        if (this._gameBusy)
            return;
        this._gameBusy = true;
        try {
            const out = JSON.parse(await runProcess([CORRECTOR_CMD, '--modo-jogo'], null, 30));
            const gb = (out.liberado_mb / 1024).toLocaleString('pt-BR', {maximumFractionDigits: 1});
            if (out.modo_jogo) {
                Main.notify('Clippit — modo jogo ligado',
                    `${out.liberado_mb > 100 ? `${gb} GB liberados na placa de vídeo. ` : 'A placa de vídeo está livre. '}` +
                    `O corretor continua funcionando no processador. ${keyLabel('modo_jogo', '+')} para voltar ao normal.`);
            } else {
                Main.notify('Clippit — modo jogo desligado',
                    'O modelo volta a usar a placa de vídeo na próxima correção, se ela estiver livre.');
            }
            console.log(`${TAG} modo jogo ${out.modo_jogo ? 'ligado' : 'desligado'} (${out.liberado_mb} MiB liberados)`);
        } catch (e) {
            Main.notify('Clippit', `Não consegui trocar o modo jogo: ${e.message}`);
        } finally {
            this._gameBusy = false;
        }
    }

    async _safeOpen() {
        if (!aiOn('assistente')) {
            aiOffNotice('O assistente de resposta');
            return;
        }
        try {
            await this.open();
        } catch (e) {
            console.log(`${TAG} assistente falhou ao abrir: ${e.message}\n${e.stack}`);
            this._close(false);
        }
    }

    async open() {
        const win = global.display.focus_window;
        if (!win)
            return;
        this._close(false);
        this._win = win;
        this._app = (win.get_wm_class() ?? '').toLowerCase();
        const [draft] = Main.inputMethod.currentFocus ? Main.inputMethod.getSurroundingText() : [''];
        this._draft = (draft ?? '').trim();
        this._history = [];
        this._conversation = '';
        this._contexts = loadContexts();
        this._ctxIndex = this._pickContext();
        this._rect = Main.inputMethod._cursorRect ?? null;
        const gen = this._gen = (this._gen ?? 0) + 1;

        this._c._dismissPanel?.();
        this._buildPanel();
        this._setStatus('Lendo a conversa…', true);

        const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor']);
        GLib.mkdir_with_parents(dir, 0o700);
        const path = GLib.build_filenamev([dir, `tela-${Date.now()}.png`]);
        try {
            await this._shoot(path);
            this._conversation = await runProcess([CORRECTOR_CMD, '--ocr', path], null, 60);
        } catch (e) {
            console.log(`${TAG} não consegui ler a tela: ${e.message}`);
            if (gen === this._gen)
                this._setStatus('Não consegui ler a tela desta janela.', false);
            return;
        } finally {
            // O print fica só enquanto o painel está aberto (o modelo olha a
            // imagem a cada resposta) e é apagado ao fechar.
            this._shot = path;
        }
        if (gen !== this._gen)
            return;
        console.log(`${TAG} assistente: leu ${this._conversation.length} chars app=${this._app}`);
        if (!this._conversation.trim()) {
            this._setStatus('Não achei texto nesta janela.', false);
            return;
        }
        await this._generate(0.4);
    }

    // Lê só a parte da tela que importa: da coluna do campo de texto para a
    // direita e do topo da janela até logo abaixo do campo. Em páginas cheias
    // (sistemas, e-mail, tarefas) isso tira menus e formulários do caminho.
    _pickArea() {
        const f = this._win.get_frame_rect();
        const r = this._rect;
        const full = {x: f.x, y: f.y, width: f.width, height: f.height, where: 'a janela inteira'};
        if (!r || (r.x === 0 && r.y === 0) || r.x < f.x || r.x > f.x + f.width || r.y < f.y || r.y > f.y + f.height)
            return full;
        let x = f.x;
        let where = 'a janela até o campo de texto';
        if (r.x - f.x > 0.2 * f.width) {
            x = Math.max(f.x, Math.round(r.x - 80));
            where = 'a coluna do campo de texto (o que está acima dele)';
        }
        const bottom = Math.min(f.y + f.height, Math.round(r.y + r.height + 30));
        const area = {x, y: f.y, width: f.x + f.width - x, height: bottom - f.y, where};
        return area.height < 150 || area.width < 200 ? full : area;
    }

    _shoot(path) {
        this._area = this._pickArea();
        const a = this._area;
        return new Promise((resolve, reject) => {
            const shooter = new Shell.Screenshot();
            const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
            shooter.screenshot_area(a.x, a.y, a.width, a.height, stream, (o, res) => {
                try {
                    o.screenshot_area_finish(res);
                    stream.close(null);
                    resolve();
                } catch (e) {
                    reject(e);
                }
            });
        });
    }

    _pickContext() {
        const remembered = this._ctxByApp.get(this._app);
        if (remembered !== undefined) {
            const i = this._contexts.findIndex(c => c.name === remembered);
            if (i >= 0)
                return i;
        }
        const i = this._contexts.findIndex(c => c.apps.some(a => this._app.includes(a)));
        if (i >= 0)
            return i;
        // Nenhum contexto é deste app: "Geral" (ou "Sem contexto"), nunca o 1º da lista.
        const geral = this._contexts.findIndex(c => c.name.toLowerCase() === 'geral');
        return geral >= 0 ? geral : this._contexts.length - 1;
    }

    async _generate(temperature) {
        const gen = this._gen;
        this._setStatus(this._history.length ? 'Ajustando…' : 'Escrevendo a resposta…', true);
        const ctx = this._contexts[this._ctxIndex];
        const payload = JSON.stringify({
            conversation: this._conversation,
            draft: this._draft,
            context: ctx?.text ?? '',
            context_name: ctx?.name ?? '',
            image: this._shot ?? '',
            history: this._history,
            temperature,
            variants: this._history.length ? 0 : 3, // ajustes refazem só a escolhida
        });
        try {
            const raw = (await runProcess([CORRECTOR_CMD, '--assist'], payload, 150)).trim();
            if (gen !== this._gen || !this._panel)
                return;
            let options = [raw];
            if (raw.startsWith('{')) {
                try {
                    options = JSON.parse(raw).opcoes.filter(Boolean);
                } catch (_e) {}
            }
            this._options = options;
            this._modelOptions = [...options]; // o que a IA sugeriu, antes de você editar
            // Com três, começa na do meio (a normal); com uma, nela.
            this._sel = options.length >= 3 ? 1 : 0;
            this._reply = options[this._sel];
            this._modelReply = this._reply;
            this._showReply();
        } catch (e) {
            console.log(`${TAG} assistente falhou: ${e.message}`);
            if (gen === this._gen)
                this._setStatus(iaReason(e) || `O modelo não respondeu. Tente de novo (${keyLabel('assistente', '+')}).`, false);
        }
    }

    _regenerate(temperature) {
        if (!this._conversation || this._busy)
            return;
        this._generate(temperature);
    }

    // ---- Painel -----------------------------------------------------------

    _buildPanel() {
        const panel = compat.box({vertical: true, reactive: true, style: STYLE.panel});
        addGlass(panel);
        panel.set_width(ASSIST_WIDTH);

        const header = new St.BoxLayout({style: STYLE.header});
        header.add_child(new St.Label({text: 'Resposta sugerida', style: ASTYLE.title, y_align: Clutter.ActorAlign.CENTER}));
        this._ctxBtn = textButton('', ASTYLE.ctxBtn, ASTYLE.ctxBtnHover, () => this._toggleCtxList());
        this._ctxBtn.y_align = Clutter.ActorAlign.CENTER;
        header.add_child(this._ctxBtn);
        this._updateCtxLabel();
        header.add_child(new St.Widget({x_expand: true}));
        header.add_child(iconButton('folder-open-symbolic', STYLE.close, STYLE.closeHover, () => this._openContextDir()));
        header.add_child(iconButton('window-close-symbolic', STYLE.close, STYLE.closeHover, () => this._close()));
        panel.add_child(header);

        // Lista para escolher o contexto (abre no botão azul).
        this._ctxList = compat.box({vertical: true, style: ASTYLE.ctxList, visible: false});
        panel.add_child(this._ctxList);

        const body = compat.box({vertical: true, style: ASTYLE.body});
        const statusRow = new St.BoxLayout({style: 'spacing: 8px;'});
        this._ring = makeRing(14);
        statusRow.add_child(this._ring.actor);
        this._status = new St.Label({style: ASTYLE.status, y_align: Clutter.ActorAlign.CENTER});
        statusRow.add_child(this._status);
        this._statusRow = statusRow;
        body.add_child(statusRow);

        // As opções de resposta (curta, normal, completa). Cada uma é editável:
        // clique no texto para escolher e mudar o que quiser.
        this._optBox = compat.box({vertical: true, style: 'spacing: 6px;', visible: false});
        body.add_child(this._optBox);

        this._editHint = new St.Label({text: 'Escolha com 1, 2 ou 3. Clique no texto para editar; Esc sai da edição.', style: ASTYLE.ask, visible: false});
        body.add_child(this._editHint);

        this._askLabel = new St.Label({style: ASTYLE.ask, visible: false});
        body.add_child(this._askLabel);
        panel.add_child(body);
        this._body = body;

        const actions = new St.BoxLayout({style: ASTYLE.actions});
        this._insertBtn = textButton('Inserir', STYLE.fixAll, STYLE.fixAllHover, () => this._insert());
        actions.add_child(this._insertBtn);
        actions.add_child(textButton('Outra', ASTYLE.btn, ASTYLE.btnHover, () => this._regenerate(0.8)));
        actions.add_child(textButton('Copiar', ASTYLE.btn, ASTYLE.btnHover, () => this._copy()));
        this._actions = actions;
        panel.add_child(actions);

        // "De onde veio": o que foi lido da tela, quem falou e qual contexto.
        const srcWrap = compat.box({vertical: true, style: ASTYLE.srcWrap});
        this._srcToggle = textButton('▸  De onde veio esta resposta', ASTYLE.srcToggle, ASTYLE.srcToggleHover,
            () => this._toggleSources());
        this._srcToggle.x_align = Clutter.ActorAlign.START;
        srcWrap.add_child(this._srcToggle);
        this._srcBox = compat.box({vertical: true, style: ASTYLE.srcBox, visible: false});
        this._srcSummary = new St.Label({style: ASTYLE.srcSummary});
        this._srcSummary.clutter_text.line_wrap = true;
        this._srcSummary.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        this._srcBox.add_child(this._srcSummary);
        this._srcText = new St.Label({style: ASTYLE.srcText});
        this._srcText.clutter_text.line_wrap = true;
        this._srcText.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        const srcScroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER, vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: false, style: 'max-height: 220px;',
        });
        // A rolagem do GNOME só aceita uma caixa dentro, não um texto direto.
        const srcInner = compat.box({vertical: true});
        srcInner.add_child(this._srcText);
        if (srcScroll.set_child)
            srcScroll.set_child(srcInner);
        else
            srcScroll.add_actor(srcInner);
        this._srcBox.add_child(srcScroll);
        srcWrap.add_child(this._srcBox);
        panel.add_child(srcWrap);

        const wrap = new St.BoxLayout({style: ASTYLE.entryWrap});
        this._entry = new St.Entry({
            style: ASTYLE.entry, x_expand: true, can_focus: true,
            hint_text: 'Ajuste ("mais curta"), regra ("regra: …") ou anotação sobre a pessoa ("nota: …")',
        });
        this._entry.clutter_text.connect('activate', () => this._sendAsk());
        this._entry.clutter_text.connect('key-press-event', (_a, ev) => {
            if (ev.get_key_symbol() === Clutter.KEY_Escape) {
                this._close();
                return Clutter.EVENT_STOP;
            }
            // Alt+F de novo: solta o teclado e volta para o campo do app.
            if (keyIs(ev, 'ajuste')) {
                this._releaseKeyboard();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });
        // Para digitar no campo o painel precisa do teclado; só pega ao clicar nele.
        this._entry.connect('button-press-event', () => {
            this._takeKeyboard();
            return Clutter.EVENT_PROPAGATE;
        });
        wrap.add_child(this._entry);
        panel.add_child(wrap);
        this._entryWrap = wrap;

        // Rodapé padrão (o mesmo do lançador).
        const foot = makeFooter();
        const footActions = [{label: 'Inserir', key: '↵'}, {label: 'Ajustar', key: keyLabel('ajuste')},
            {label: 'Outra', key: keyLabel('assistente')}, {label: 'Fechar', key: 'Esc'}];
        // "Assistente · Codex · gpt-6-luna · esforço Baixo · limite em barrinhas": o rodapé diz quem responde.
        const refazerRodape = () => {
            try {
                if (this._footer === footer)
                    foot.set(iaRodapeTarefa('assistente', 'Assistente', refazerRodape), 'starred-symbolic', footActions,
                        iaUsoBarras('assistente', refazerRodape));
            } catch (_e) {} // o painel já foi fechado
        };
        const footer = foot.actor;
        this._footer = footer;
        refazerRodape();
        panel.add_child(footer);

        // Editor de contexto (fica escondido até "ver/editar" ou "novo").
        this._editor = compat.box({vertical: true, style: ASTYLE.edBox, visible: false});
        panel.add_child(this._editor);

        this._panel = panel;
        Main.layoutManager.addTopChrome(panel);
        this._setKey('Escape', true, () => this._close());
        this._ajusteKey = keyOf('ajuste');
        if (this._ajusteKey !== 'desligado')
            this._setKey(this._ajusteKey, true, () => this._toggleKeyboard());
        this._position();
    }

    _position() {
        if (!this._panel)
            return;
        const frame = this._win?.get_frame_rect();
        const r = this._rect && !(this._rect.x === 0 && this._rect.y === 0)
            ? this._rect
            : frame ? {x: frame.x + frame.width / 2 - ASSIST_WIDTH / 2, y: frame.y + frame.height - 80, width: 0, height: 0}
                : {x: 100, y: 100, width: 0, height: 0};
        const monitor = Main.layoutManager.monitors.find(m =>
            r.x >= m.x && r.x < m.x + m.width && r.y >= m.y && r.y < m.y + m.height) ?? Main.layoutManager.primaryMonitor;
        const [, h] = this._panel.get_preferred_height(ASSIST_WIDTH);
        const x = Math.min(Math.max(r.x - 20, monitor.x + 12), monitor.x + monitor.width - ASSIST_WIDTH - 12);
        let y = r.y - h - 12;
        if (y < monitor.y + 12)
            y = Math.min(r.y + r.height + 12, monitor.y + monitor.height - h - 12);
        this._panel.set_position(Math.round(x), Math.round(y));
    }

    // Enter insere a resposta enquanto o painel está aberto com uma resposta
    // pronta (e você não está digitando um ajuste). Fora disso, Enter é do app.
    _syncEnter() {
        const want = Boolean(this._panel && this._reply && !this._busy && !this._grab);
        this._setKey('Return', want, () => this._insert());
        this._setKey('KP_Enter', want, () => this._insert());
        // 1, 2, 3 escolhem a opção (só com mais de uma e fora da edição).
        const many = want && (this._options?.length ?? 0) > 1;
        for (let i = 0; i < 3; i++)
            this._setKey(String(i + 1), many && i < this._options.length, () => this._select(i));
    }

    _select(i) {
        if (!this._options?.[i])
            return;
        this._sel = i;
        this._reply = this._options[i];
        this._modelReply = this._modelOptions?.[i] ?? this._reply;
        this._paintOptions();
    }

    _paintOptions() {
        (this._optRows ?? []).forEach((row, i) => {
            row.style = i === this._sel ? ASTYLE.optOn : ASTYLE.opt;
        });
    }

    _renderOptions() {
        this._optBox.destroy_all_children();
        this._optRows = [];
        const names = this._options.length >= 3 ? ['Curta', 'Normal', 'Completa'] : [];
        this._options.forEach((text, i) => {
            const row = new St.BoxLayout({style: ASTYLE.opt, reactive: true});
            const chipBox = compat.box({vertical: true, style: 'spacing: 2px; padding-top: 2px;'});
            if (this._options.length > 1)
                chipBox.add_child(new St.Label({text: String(i + 1), style: STYLE.key, x_align: Clutter.ActorAlign.CENTER}));
            if (names[i])
                chipBox.add_child(new St.Label({text: names[i], style: ASTYLE.optName}));
            row.add_child(chipBox);
            const entry = new St.Entry({style: ASTYLE.optText, text, can_focus: true, x_expand: true});
            const ct = entry.clutter_text;
            ct.single_line_mode = false;
            ct.activatable = false;
            ct.line_wrap = true;
            ct.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
            ct.connect('text-changed', () => {
                this._options[i] = entry.text;
                if (i === this._sel)
                    this._reply = entry.text;
            });
            ct.connect('key-press-event', (_a, ev) => {
                if (ev.get_key_symbol() === Clutter.KEY_Escape) {
                    this._releaseKeyboard();
                    return Clutter.EVENT_STOP;
                }
                return Clutter.EVENT_PROPAGATE;
            });
            entry.connect('button-press-event', () => {
                this._select(i);
                this._takeKeyboard(entry);
                return Clutter.EVENT_PROPAGATE;
            });
            row.connect('button-press-event', () => {
                this._select(i);
                return Clutter.EVENT_PROPAGATE;
            });
            row.add_child(entry);
            this._optBox.add_child(row);
            this._optRows.push(row);
        });
        this._paintOptions();
    }

    _setStatus(text, busy) {
        if (!this._panel)
            return;
        this._busy = busy;
        this._status.text = text;
        this._statusRow.show();
        this._optBox.visible = Boolean(this._reply);
        this._optBox.opacity = busy ? 110 : 255;
        this._actions.opacity = busy ? 120 : 255;
        this._ring.actor.visible = busy;
        if (busy)
            this._ring.start();
        else
            this._ring.stop();
        this._position();
        this._syncEnter();
    }

    _showReply() {
        this._busy = false;
        this._ring.stop();
        this._statusRow.hide();
        this._renderOptions();
        this._optBox.opacity = 255;
        this._optBox.show();
        this._editHint.show();
        this._updateSources();
        this._actions.opacity = 255;
        const last = this._history.at(-1);
        const note = this._ruleNote ?? (last?.ask ? `Ajuste pedido: ${last.ask}` : '');
        this._ruleNote = null;
        this._askLabel.visible = Boolean(note);
        this._askLabel.text = note;
        this._position();
        this._syncEnter();
    }

    _mainPerson() {
        const tags = [...(this._conversation ?? '').matchAll(/^\[([^\]\n]{1,40})\]$/gm)]
            .map(m => m[1]).filter(t => t !== 'Você' && t !== 'Outro');
        return tags.at(-1) ?? '';
    }

    // O que já foi anotado sobre a pessoa (aprendizado/pessoas.json).
    _personNote() {
        const who = this._mainPerson();
        if (!who)
            return null;
        try {
            const file = GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'aprendizado', 'pessoas.json']);
            const data = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(file)[1]));
            const notes = data[who.toLowerCase()]?.notas ?? [];
            return notes.length
                ? `Sobre ${who}: ${notes.slice(-3).join('; ')}${notes.length > 3 ? ` (+${notes.length - 3})` : ''}.`
                : `Sobre ${who}: nada anotado ainda (escreva "nota: …" no campo de ajuste).`;
        } catch (_e) {
            return `Sobre ${who}: nada anotado ainda (escreva "nota: …" no campo de ajuste).`;
        }
    }

    // A IA também olhou a imagem? (só com a NVIDIA livre e o arquivo de visão.)
    _visionNote() {
        try {
            const ready = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-correct', 'ready']);
            const txt = new TextDecoder().decode(GLib.file_get_contents(ready)[1]);
            return txt.includes('visão')
                ? 'Imagem: a IA também olhou o print, além do texto lido.'
                : 'Imagem: a IA só recebeu o texto lido (a visão roda só na placa de vídeo livre).';
        } catch (_e) {
            return null;
        }
    }

    _toggleSources() {
        const show = !this._srcBox.visible;
        this._srcBox.visible = show;
        this._srcToggle.label = `${show ? '▾' : '▸'}  De onde veio esta resposta`;
        this._updateSources();
        this._position();
    }

    _updateSources() {
        if (!this._srcSummary)
            return;
        const conv = this._conversation ?? '';
        const tags = [...conv.matchAll(/^\[([^\]\n]{1,40})\]$/gm)].map(m => m[1]);
        const people = [...new Set(tags)].map(t => (t === 'Você' ? 'você' : t === 'Outro' ? 'outra pessoa' : t));
        const ctx = this._contexts?.[this._ctxIndex];
        const lines = [
            `Tela: ${this._win?.get_title() ?? this._app} — li ${this._area?.where ?? 'a janela'}.`,
            this._visionNote(),
            this._personNote(),
            tags.length
                ? `Conversa: ${tags.length} ${tags.length === 1 ? 'bloco' : 'blocos'} de mensagens, de ${people.join(', ')}.`
                : 'Conversa: não reconheci quem falou o quê; a IA recebeu o texto da tela como está.',
            `Contexto: ${ctx && ctx.text ? `"${ctx.name}" (${ctx.text.split('\n').length} linhas de instruções)` : 'nenhum'}.`,
            this._draft ? `Seu rascunho no campo: "${this._draft.slice(0, 80)}${this._draft.length > 80 ? '…' : ''}"` : null,
            'Abaixo, o texto exatamente como a IA recebeu (lido da tela por OCR):',
        ].filter(Boolean);
        this._srcSummary.text = lines.join('\n');
        this._srcText.text = conv.trim() || '(nada)';
    }

    _updateCtxLabel() {
        const ctx = this._contexts?.[this._ctxIndex];
        this._ctxBtn.label = `${ctx?.name ?? 'Sem contexto'} ▾`;
    }

    _toggleCtxList() {
        if (this._ctxList.visible) {
            this._ctxList.hide();
            this._position();
            return;
        }
        this._ctxList.destroy_all_children();
        this._contexts.forEach((ctx, i) => {
            const on = i === this._ctxIndex;
            const row = new St.BoxLayout({reactive: true, track_hover: true, style: on ? ASTYLE.ctxRowOn : ASTYLE.ctxRow});
            row.connect('notify::hover', () => {
                row.style = on ? ASTYLE.ctxRowOn : row.hover ? ASTYLE.ctxRowHover : ASTYLE.ctxRow;
            });
            row.connect('button-release-event', () => {
                this._chooseContext(i);
                return Clutter.EVENT_STOP;
            });
            const texts = compat.box({vertical: true, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            texts.add_child(new St.Label({text: `${on ? '✓ ' : ''}${ctx.name}`, style: on ? ASTYLE.ctxNameOn : ASTYLE.ctxName}));
            const sub = ctx.file
                ? (ctx.apps.length ? `Escolhido sozinho em: ${ctx.apps.join(', ')}` : 'Escolha manual')
                : 'Responde sem instruções extras';
            texts.add_child(new St.Label({text: sub, style: ASTYLE.ctxApps}));
            row.add_child(texts);
            if (ctx.file) {
                const edit = iconButton('document-edit-symbolic', STYLE.iconBtn, STYLE.closeHover, () => this._openEditor(ctx));
                row.add_child(edit);
            }
            this._ctxList.add_child(row);
        });
        const foot = new St.BoxLayout({style: ASTYLE.ctxFoot});
        foot.add_child(textButton('+ Novo contexto', ASTYLE.btn, ASTYLE.btnHover, () => this._openEditor(null)));
        foot.add_child(new St.Widget({x_expand: true}));
        foot.add_child(textButton('Abrir pasta', ASTYLE.btn, ASTYLE.btnHover, () => this._openContextDir()));
        this._ctxList.add_child(foot);
        this._ctxList.show();
        this._position();
    }

    // ---- Editor de contexto (ver, editar, criar) -----------------------------

    _openEditor(ctx) {
        this._ctxList.hide();
        for (const a of [this._body, this._actions, this._entryWrap, this._footer])
            a.hide();
        const ed = this._editor;
        ed.destroy_all_children();
        this._editing = ctx;

        ed.add_child(new St.Label({text: ctx ? 'NOME DO CONTEXTO' : 'NOME DO NOVO CONTEXTO', style: ASTYLE.edLabel}));
        this._edName = new St.Entry({style: ASTYLE.entry, text: ctx?.name ?? '', hint_text: 'Ex.: Trovana – atendimento', can_focus: true});
        ed.add_child(this._edName);

        ed.add_child(new St.Label({text: 'ESCOLHER SOZINHO NESTES APPS (opcional)', style: ASTYLE.edLabel}));
        this._edApps = new St.Entry({style: ASTYLE.entry, text: ctx?.apps.join(', ') ?? '', hint_text: 'whatsapp, instagram, slack', can_focus: true});
        ed.add_child(this._edApps);

        ed.add_child(new St.Label({text: 'INSTRUÇÕES, INFORMAÇÕES E REGRAS', style: ASTYLE.edLabel}));
        this._edText = new St.Entry({
            style: ASTYLE.edArea, can_focus: true,
            text: ctx?.raw ?? '',
            hint_text: 'Quem você é, o tom, e os fatos que a IA pode usar (frete, prazos, preços)…',
        });
        const ct = this._edText.clutter_text;
        ct.single_line_mode = false;
        ct.activatable = false;
        ct.line_wrap = true;
        ct.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        ed.add_child(this._edText);

        ed.add_child(new St.Label({text: 'Enter quebra linha. Uma regra por linha começando com "- " funciona bem.', style: ASTYLE.edHint}));

        const row = new St.BoxLayout({style: 'spacing: 6px; padding: 8px 0 14px 0;'});
        row.add_child(textButton('Salvar', STYLE.fixAll, STYLE.fixAllHover, () => this._saveEditor()));
        row.add_child(textButton('Voltar', ASTYLE.btn, ASTYLE.btnHover, () => this._closeEditor()));
        ed.add_child(row);

        for (const entry of [this._edName, this._edApps, this._edText]) {
            entry.clutter_text.connect('key-press-event', (_a, ev) => {
                if (ev.get_key_symbol() === Clutter.KEY_Escape) {
                    this._closeEditor();
                    return Clutter.EVENT_STOP;
                }
                return Clutter.EVENT_PROPAGATE;
            });
            entry.connect('button-press-event', () => {
                this._takeKeyboard(entry);
                return Clutter.EVENT_PROPAGATE;
            });
        }
        ed.show();
        this._position();
        this._takeKeyboard(ctx ? this._edText : this._edName);
    }

    _closeEditor() {
        this._editor.hide();
        this._editor.destroy_all_children();
        this._editing = undefined;
        this._releaseKeyboard();
        for (const a of [this._body, this._actions, this._entryWrap, this._footer])
            a.show();
        this._position();
    }

    _saveEditor() {
        const name = this._edName.text.trim().replace(/[\/\\:*?"<>|]/g, '-');
        if (!name) {
            this._edName.hint_text = 'Dê um nome ao contexto';
            return;
        }
        const apps = this._edApps.text.split(',').map(a => a.trim().toLowerCase()).filter(Boolean);
        const body = this._edText.text.replace(/\s+$/, '');
        GLib.mkdir_with_parents(CONTEXT_DIR, 0o700);
        const path = GLib.build_filenamev([CONTEXT_DIR, `${name}.md`]);
        GLib.file_set_contents(path, `${apps.length ? `apps: ${apps.join(', ')}\n` : ''}${body}\n`);
        // Renomeou: apaga o arquivo antigo.
        const old = this._editing;
        if (old?.file && old.file !== path) {
            try {
                Gio.File.new_for_path(old.file).delete(null);
            } catch (_e) {}
        }
        console.log(`${TAG} assistente: contexto ${old ? 'editado' : 'criado'}: ${name}`);
        this._contexts = loadContexts();
        const i = Math.max(0, this._contexts.findIndex(c => c.name === name));
        this._closeEditor();
        this._ruleNote = `Contexto "${name}" salvo.`;
        this._ctxIndex = -1; // força refazer a resposta com o contexto salvo
        this._chooseContext(i);
    }

    _chooseContext(i) {
        this._ctxList.hide();
        const changed = i !== this._ctxIndex;
        this._ctxIndex = i;
        this._ctxByApp.set(this._app, this._contexts[i].name);
        this._updateCtxLabel();
        if (changed && this._conversation) {
            this._history = [];
            this._generate(0.4);
        } else {
            this._position();
        }
    }

    _openContextDir() {
        GLib.mkdir_with_parents(CONTEXT_DIR, 0o700);
        try {
            const ctx = global.create_app_launch_context(global.get_current_time(), -1);
            Gio.AppInfo.launch_default_for_uri(Gio.File.new_for_path(CONTEXT_DIR).get_uri(), ctx);
        } catch (e) {
            console.log(`${TAG} não consegui abrir a pasta de contextos: ${e.message}`);
            Main.notify('Clippit', `Pasta dos contextos: ${CONTEXT_DIR}`);
        }
        this._close(false);
    }

    // "regra: nunca prometer prazo" no campo de ajuste → vai para o contexto atual.
    _saveRule(rule) {
        let ctx = this._contexts[this._ctxIndex];
        const name = !ctx || ctx.name === 'Sem contexto' ? 'Geral' : ctx.name;
        const path = GLib.build_filenamev([CONTEXT_DIR, `${name}.md`]);
        GLib.mkdir_with_parents(CONTEXT_DIR, 0o700);
        let text = '';
        try {
            text = new TextDecoder().decode(GLib.file_get_contents(path)[1]);
        } catch (_e) {}
        if (!/^Regras:\s*$/m.test(text))
            text = `${text.replace(/\s*$/, '')}\n\nRegras:\n`;
        text = `${text.replace(/\s*$/, '')}\n- ${rule}\n`;
        GLib.file_set_contents(path, text);
        this._contexts = loadContexts();
        this._ctxIndex = Math.max(0, this._contexts.findIndex(c => c.name === name));
        this._ctxByApp.set(this._app, name);
        this._updateCtxLabel();
        console.log(`${TAG} assistente: regra salva no contexto ${name}`);
        return name;
    }

    _toggleKeyboard() {
        if (this._editing !== undefined)
            return; // no editor o teclado fica no painel
        if (this._grab)
            this._releaseKeyboard();
        else
            this._takeKeyboard();
    }

    _takeKeyboard(target = this._entry) {
        if (this._grab) {
            target.grab_key_focus();
            return;
        }
        this._grab = Main.pushModal(this._panel, {actionMode: Shell.ActionMode.POPUP});
        this._syncEnter(); // digitando, Enter é do campo
        target.grab_key_focus();
        // Com o teclado preso no painel, clicar fora dele fecha.
        this._outsideId = global.stage.connect('captured-event', (_s, ev) => {
            if (ev.type() !== Clutter.EventType.BUTTON_PRESS)
                return Clutter.EVENT_PROPAGATE;
            const [x, y] = ev.get_coords();
            const [px, py] = this._panel.get_transformed_position();
            const [pw, ph] = this._panel.get_transformed_size();
            if (x < px || x > px + pw || y < py || y > py + ph) {
                this._close();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });
    }

    _releaseKeyboard() {
        if (this._outsideId) {
            global.stage.disconnect(this._outsideId);
            this._outsideId = 0;
        }
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
            this._syncEnter(); // Enter volta a ser "inserir"
        }
    }

    _sendAsk() {
        const ask = this._entry.text.trim();
        if (!ask) {
            this._insert(); // Enter com o campo de ajuste vazio = inserir
            return;
        }
        if (this._busy)
            return;
        // "nota: é cliente desde 2023" / "sobre Marina: usa tamanho 16" → memória da pessoa.
        const note = ask.match(/^(?:nota|anota(?:r)?)\s*[:\-–]\s*(.+)$/i);
        const about = ask.match(/^sobre\s+(.+?)\s*[:\-–]\s*(.+)$/i);
        if (note || about) {
            this._entry.text = '';
            const who = about ? about[1].trim() : this._mainPerson();
            if (!who) {
                this._ruleNote = 'Não sei com quem é a conversa. Use "sobre Nome: …".';
            } else {
                learn(['--learn-note'], JSON.stringify({
                    conversation: this._conversation, name: who, note: (about ? about[2] : note[1]).trim(),
                }));
                this._ruleNote = `Anotado sobre ${who}: ${(about ? about[2] : note[1]).trim()}`;
            }
            if (this._options?.length)
                this._showReply();
            return;
        }
        const rule = ask.match(/^(?:salv[ae]r?\s+(?:isso\s+)?como\s+)?regras?\s*[:\-–]\s*(.+)$/i);
        this._entry.text = '';
        if (rule) {
            const name = this._saveRule(rule[1].trim());
            this._history = [];
            this._ruleNote = `Regra salva em "${name}": ${rule[1].trim()}`;
            if (this._conversation)
                this._generate(0.4);
            return;
        }
        if (!this._reply)
            return;
        this._history.push({reply: this._reply, ask});
        this._generate(0.4);
    }

    // Guarda o que você mandou de fato, para as próximas respostas saírem do seu jeito.
    _remember(text) {
        learn(['--learn'], JSON.stringify({
            conversation: this._conversation,
            suggested: this._modelReply ?? '',
            reply: text,
            app: this._app,
            context_name: this._contexts?.[this._ctxIndex]?.name ?? '',
        }));
    }

    _copy() {
        if (!this._reply)
            return;
        this._remember(this._reply);
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, this._reply);
        this._close();
        Main.notify('Clippit', 'Resposta copiada. Cole com Ctrl+V.');
    }

    async _insert() {
        const text = this._reply;
        if (!text || this._busy)
            return;
        const win = this._win;
        this._remember(text);
        this._close();
        // Devolve o foco para a janela da conversa e espera o campo voltar.
        if (win && global.display.focus_window !== win)
            win.activate(global.get_current_time());
        const im = Main.inputMethod;
        for (let i = 0; i < 30 && !im.currentFocus; i++)
            await sleep(50);
        if (!im.currentFocus) {
            St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
            Main.notify('Clippit', 'Não achei o campo de texto. A resposta foi copiada: cole com Ctrl+V.');
            return;
        }
        const [current] = im.getSurroundingText();
        if (!(current ?? '').trim() && !text.includes('\n'))
            im.commit(text);
        else
            await this._c._pasteAll(text); // substitui o rascunho, mantém as quebras de linha
        console.log(`${TAG} assistente: resposta inserida app=${this._app} chars=${[...text].length}`);
    }

    _close(restoreBadge = true) {
        const hadPanel = Boolean(this._panel);
        if (this._shot) {
            try {
                Gio.File.new_for_path(this._shot).delete(null); // o print não fica guardado
            } catch (_e) {}
            this._shot = null;
        }
        this._gen = (this._gen ?? 0) + 1;
        this._releaseKeyboard();
        this._setKey('Escape', false);
        if (this._ajusteKey)
            this._setKey(this._ajusteKey, false);
        this._setKey('Return', false);
        this._setKey('KP_Enter', false);
        for (const d of ['1', '2', '3'])
            this._setKey(d, false);
        if (this._panel) {
            Main.layoutManager.removeChrome(this._panel);
            this._panel.destroy();
            this._panel = null;
        }
        this._reply = null;
        this._busy = false;
        if (hadPanel && restoreBadge)
            this._restoreCorrector();
    }

    // Ao fechar, o campo volta a ter foco: avisa o corretor para o selo voltar
    // sem precisar sair e entrar no campo.
    async _restoreCorrector() {
        const im = Main.inputMethod;
        for (let i = 0; i < 30 && !im.currentFocus; i++)
            await sleep(50);
        await sleep(150);
        if (im.currentFocus && this._c?._im)
            this._c._onSurroundingChanged();
    }
}

// ---- Lançador (Alt+Espaço) -------------------------------------------------
// Uma barra de busca no meio da tela, no estilo do Raycast: abre apps, troca de
// janela, faz contas e conversões, busca no histórico do Clippit e em
// arquivos, roda comandos do sistema, pesquisa na web e pergunta à IA local.

const BUSCA_CMD = (() => {
    const env = GLib.getenv('CLIPPIT_BUSCA');
    if (env && GLib.file_test(env, GLib.FileTest.IS_EXECUTABLE))
        return env;
    return clippitTool('clippit-busca');
})();
const LAUNCH_WIDTH = 760;
const LAUNCH_HEIGHT = 470;
const LAUNCH_ROWS = 40;
// Pausa na digitação antes das buscas de fora do Shell (arquivos, histórico, navegador) e antes da varredura por nome
// em todas as pastas (a mais lenta; só quando a pessoa parou de verdade).
const BUSCA_PAUSA_MS = 110;
const BUSCA_PROFUNDA_MS = 450;
// Mesmo tamanho em todas as telas (início, histórico e IA): a janela não pula.
const VIEW_SIZE = {root: [1040, 640], historico: [1040, 640], fila: [1040, 640], ia: [1040, 640]};
const KEEP_TEXT_SECONDS = 300; // fechou sem querer? reabrindo em até 5 min, o texto volta
const USAGE_FILE = GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'lancador.json']);
const QUICKLINKS_FILE = GLib.build_filenamev([GLib.get_home_dir(), '.config', 'clippit', 'atalhos-web.json']);

// Visual no estilo do Raycast: sem caixas com borda; busca grande no topo,
// lista limpa, prévia ao lado (histórico) e barra de ações embaixo.
const LSTYLE = {
    panel: UI.panel,
    header: UI.header,
    entry: `${TX.input} background-color: transparent; border: none; padding: 2px 0; caret-color: ${C.accent};
        selected-color: #ffffff; selection-background-color: rgba(76,157,255,0.45);`,
    entryHint: `color: ${T.text3};`,
    back: UI.iconBtn,
    backHover: UI.iconBtnHover,
    mode: TX.tiny,
    sep: UI.sep,
    vsep: UI.vsep,
    list: `padding: 2px 8px 6px 8px; spacing: 1px;`,
    section: `${TX.label} padding: 10px 10px 5px 10px;`,
    row: UI.row,
    rowOn: UI.rowOn,
    title: TX.body,
    kind: TX.tiny,
    swatch: `border-radius: ${T.r1}; width: 18px; height: 18px; border: 1px solid rgba(255,255,255,0.15);`,
    // Prévia do histórico
    detail: `padding: 14px ${T.pad}px; spacing: 14px;`,
    preview: TX.body,
    infoTitle: TX.label,
    infoRow: `padding: 6px 0; spacing: 8px; border-top: 1px solid ${T.line};`,
    infoKey: TX.small,
    infoVal: `${TX.small} color: ${T.text};`,
    // Chat da IA
    chat: `padding: 6px ${T.pad}px 18px ${T.pad}px; spacing: 14px;`,
    bubble: `${TX.body} background-color: ${T.accentSoft}; border-radius: ${T.r4}; padding: 8px 12px;`,
    aiBlock: `spacing: 8px;`,
    aiText: TX.body,
    steps: `spacing: 4px;`,
    step: `${UI.row} min-height: 0; padding: 6px 10px; spacing: 10px; background-color: ${T.surface};`,
    stepTitle: TX.smallStrong,
    stepDetail: TX.small,
    stepTime: TX.tiny,
    passoArquivos: `padding: 2px 10px 6px 40px; spacing: 6px;`,
    passoThumb: `padding: 0; border-radius: ${T.r3}; border: 1px solid ${T.line}; background-color: ${T.surface};`,
    passoThumbHover: `padding: 0; border-radius: ${T.r3}; border: 1px solid ${C.accent}; background-color: ${T.hover};`,
    passoArqChip: `padding: 4px 10px; spacing: 6px; border-radius: ${T.r2}; background-color: ${T.surface}; border: 1px solid ${T.line};`,
    passoArqChipHover: `padding: 4px 10px; spacing: 6px; border-radius: ${T.r2}; background-color: ${T.hover}; border: 1px solid ${C.accent};`,
    passoArqChipOff: `padding: 4px 10px; spacing: 6px; border-radius: ${T.r2}; background-color: transparent; border: 1px solid ${T.line};`,
    passoArqNome: TX.small,
    passoArqNomeOff: `${TX.small} color: ${T.text3};`,
    thinking: `${TX.small} font-style: italic;`,
    // Saída de comando
    outBox: UI.code,
    outCmd: `${TX.mono} color: ${C.accent};`,
    outText: TX.mono,
    outCode: TX.tiny,
    confirmRow: `spacing: 8px; padding-top: 2px;`,
    runBtn: UI.btnPrimary,
    runBtnHover: UI.btnPrimaryHover,
    cancelBtn: UI.btn,
    cancelBtnHover: UI.btnHover,
    // Perguntas com opções
    choiceBox: `spacing: 4px; padding-top: 2px;`,
    choice: `${UI.card} spacing: 10px;`,
    choiceOn: `${UI.cardOn} spacing: 10px;`,
    choiceKey: `${UI.key} color: ${C.accent}; background-color: ${T.accentSoft}; min-width: 10px;`,
    choiceText: TX.body,
    // Linha de correção / ditado e lista do @
    fixRow: `spacing: 10px; padding: 0 ${T.pad}px 10px ${T.pad}px;`,
    fixText: TX.small,
    mention: `padding: 0 8px 8px 8px; spacing: 1px;`,
    // Painel ao lado (Alt+C): mesmo vidro, mesmos textos
    side: UI.panel,
    sideHead: UI.header,
    sideTitle: TX.bodyStrong,
    sideList: `padding: 2px 8px 6px 8px; spacing: 1px;`,
    sideFoot: `${TX.small} padding: 10px ${T.pad}px 12px ${T.pad}px;`,
    sideText: TX.body,
    sideSub: TX.small,
    sideThumb: `border-radius: ${T.r2};`,
    // Seletor de emoji (grade)
    emojiBar: `padding: 0 ${T.pad}px 10px ${T.pad}px; spacing: 6px;`,
    chip: `${TX.small} color: ${T.text2}; background-color: ${T.surface}; border-radius: ${T.r2}; padding: 4px 10px;`,
    chipOn: `${TX.small} color: ${C.accent}; background-color: ${T.accentSoft}; border-radius: ${T.r2}; padding: 4px 10px; font-weight: 600;`,
    emojiGrid: `padding: 0 ${T.pad}px 14px ${T.pad}px; spacing: 8px;`,
    emojiSection: `${TX.label} padding: 6px 0 0 2px;`,
    emojiRow: `spacing: 8px;`,
    tile: `border-radius: ${T.r3}; background-color: ${T.surface}; border: 2px solid transparent;`,
    tileOn: `border-radius: ${T.r3}; background-color: ${T.hover}; border: 2px solid rgba(255,255,255,0.75);`,
    tileGlyph: `font-size: 24pt;`,
    // Rodapé
    footer: UI.footer,
    footApp: TX.small,
    footAction: TX.smallStrong,
    footKey: UI.key,
    footDim: TX.small,
    empty: TX.small,
};

const KIND = {
    'Apps': 'Aplicativo', 'Mais usados': 'Aplicativo', 'Janelas abertas': 'Janela', 'Comandos': 'Comando',
    'Calculadora': 'Calculadora', 'Web': 'Web', 'Arquivos': 'Arquivo', 'Histórico do Clippit': 'Histórico',
    'Atalhos': 'Atalho', 'Sugestões': 'Comando', 'Navegador': 'Navegador', 'Ferramentas dev': 'Ferramenta',
};
const HEX_COLOR = /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i;

// @devtools:begin (scripts/test-devtools.mjs)
const DEVTOOLS_MAX_BYTES = 1024 * 1024;

function devtoolsLimitInput(text) {
    const s = String(text ?? '');
    const bytes = new TextEncoder().encode(s).length;
    if (bytes > DEVTOOLS_MAX_BYTES)
        return {ok: false, erro: `Texto grande demais (${bytes} bytes; limite ${DEVTOOLS_MAX_BYTES}).`};
    return {ok: true, text: s};
}

function devtoolsB64UrlPad(part) {
    let p = String(part ?? '').replace(/-/g, '+').replace(/_/g, '/');
    const pad = p.length % 4;
    if (pad)
        p += '='.repeat(4 - pad);
    return p;
}

function devtoolsJsonFormat(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    try {
        return {ok: true, resultado: JSON.stringify(JSON.parse(lim.text), null, 2)};
    } catch (_e) {
        return {ok: false, erro: 'JSON inválido: não consegui interpretar o texto.'};
    }
}

function devtoolsJsonMinify(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    try {
        return {ok: true, resultado: JSON.stringify(JSON.parse(lim.text))};
    } catch (_e) {
        return {ok: false, erro: 'JSON inválido: não consegui interpretar o texto.'};
    }
}

// Base64 feito à mão: o Shell 46 (GJS 1.80) não tem `btoa` nem `atob`, e a ferramenta falhava sem aviso.
const DEVTOOLS_B64_ALFABETO = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const DEVTOOLS_B64_INDICE = (() => {
    const t = new Uint8Array(128);
    for (let i = 0; i < DEVTOOLS_B64_ALFABETO.length; i++)
        t[DEVTOOLS_B64_ALFABETO.charCodeAt(i)] = i;
    return t;
})();

function devtoolsBytesParaBase64(bytes) {
    const partes = [];
    for (let i = 0; i < bytes.length; i += 3) {
        const b0 = bytes[i];
        const tem1 = i + 1 < bytes.length;
        const tem2 = i + 2 < bytes.length;
        const b1 = tem1 ? bytes[i + 1] : 0;
        const b2 = tem2 ? bytes[i + 2] : 0;
        partes.push(
            DEVTOOLS_B64_ALFABETO[b0 >> 2],
            DEVTOOLS_B64_ALFABETO[((b0 & 3) << 4) | (b1 >> 4)],
            tem1 ? DEVTOOLS_B64_ALFABETO[((b1 & 15) << 2) | (b2 >> 6)] : '=',
            tem2 ? DEVTOOLS_B64_ALFABETO[b2 & 63] : '=');
    }
    return partes.join('');
}

// Mesmas regras do `atob` (forgiving-base64): espaços são ignorados, o preenchimento `=` é opcional
// e sobrar 1 caractere ou ter caractere fora do alfabeto é erro. Devolve null quando é inválido.
function devtoolsBase64ParaBytes(texto) {
    let s = String(texto ?? '').replace(/[\t\n\f\r ]+/g, '');
    if (s.length % 4 === 0)
        s = s.replace(/={1,2}$/, '');
    if (s.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(s))
        return null;
    const out = new Uint8Array(Math.floor(s.length * 3 / 4));
    let acc = 0;
    let bits = 0;
    let n = 0;
    for (let i = 0; i < s.length; i++) {
        acc = (acc << 6) | DEVTOOLS_B64_INDICE[s.charCodeAt(i)];
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out[n++] = (acc >> bits) & 0xff;
            acc &= (1 << bits) - 1;
        }
    }
    return out;
}

function devtoolsBase64Encode(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    try {
        return {ok: true, resultado: devtoolsBytesParaBase64(new TextEncoder().encode(lim.text))};
    } catch (_e) {
        return {ok: false, erro: 'Não consegui codificar em Base64.'};
    }
}

function devtoolsBase64Decode(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const bytes = devtoolsBase64ParaBytes(lim.text);
    if (!bytes)
        return {ok: false, erro: 'Base64 inválido.'};
    try {
        return {ok: true, resultado: new TextDecoder().decode(bytes)};
    } catch (_e) {
        return {ok: false, erro: 'Base64 inválido.'};
    }
}

function devtoolsUrlEncode(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    try {
        return {ok: true, resultado: encodeURIComponent(lim.text)};
    } catch (_e) {
        return {ok: false, erro: 'Não consegui codificar como URL.'};
    }
}

function devtoolsUrlDecode(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    try {
        return {ok: true, resultado: decodeURIComponent(lim.text.replace(/\+/g, ' '))};
    } catch (_e) {
        return {ok: false, erro: 'URL codificada inválida.'};
    }
}

function devtoolsParseTimestamp(ts) {
    const raw = String(ts ?? '').trim();
    if (!/^-?\d+$/.test(raw))
        return null;
    const n = Number(raw);
    if (!Number.isFinite(n))
        return null;
    const ms = Math.abs(n) < 1e12 ? n * 1000 : n;
    return new Date(ms);
}

function devtoolsTimestampToDate(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const d = devtoolsParseTimestamp(lim.text.trim());
    if (!d || Number.isNaN(d.getTime()))
        return {ok: false, erro: 'Timestamp inválido (use segundos ou milissegundos).'};
    const utc = d.toISOString();
    const local = d.toLocaleString();
    return {ok: true, resultado: `UTC: ${utc}\nLocal: ${local}`};
}

function devtoolsDateToTimestamp(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const d = new Date(lim.text.trim());
    if (Number.isNaN(d.getTime()))
        return {ok: false, erro: 'Data inválida (ex.: 2024-03-20 14:30 ou ISO 8601).'};
    const ms = d.getTime();
    const sec = Math.floor(ms / 1000);
    return {ok: true, resultado: `Milissegundos: ${ms}\nSegundos: ${sec}`};
}

function devtoolsCase(text, mode) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const s = lim.text;
    if (mode === 'maiusculas')
        return {ok: true, resultado: s.toLocaleUpperCase('pt-BR')};
    if (mode === 'minusculas')
        return {ok: true, resultado: s.toLocaleLowerCase('pt-BR')};
    if (mode === 'camel') {
        const parts = s.replace(/[^A-Za-z0-9]+/g, ' ').trim().split(/\s+/).filter(Boolean);
        if (!parts.length)
            return {ok: false, erro: 'Nada para converter.'};
        const out = parts.map((w, i) => {
            const low = w.toLowerCase();
            return i === 0 ? low : low[0].toUpperCase() + low.slice(1);
        }).join('');
        return {ok: true, resultado: out};
    }
    if (mode === 'snake') {
        const out = s.trim().replace(/([a-z])([A-Z])/g, '$1_$2')
            .replace(/[^A-Za-z0-9]+/g, '_').replace(/_+/g, '_').replace(/^_|_$/g, '').toLowerCase();
        return out ? {ok: true, resultado: out} : {ok: false, erro: 'Nada para converter.'};
    }
    if (mode === 'kebab') {
        const out = s.trim().replace(/([a-z])([A-Z])/g, '$1-$2')
            .replace(/[^A-Za-z0-9]+/g, '-').replace(/-+/g, '-').replace(/^-|-$/g, '').toLowerCase();
        return out ? {ok: true, resultado: out} : {ok: false, erro: 'Nada para converter.'};
    }
    return {ok: false, erro: 'Modo desconhecido.'};
}

function devtoolsJwtDecode(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const parts = lim.text.trim().split('.');
    if (parts.length < 2)
        return {ok: false, erro: 'JWT malformado: esperava cabeçalho.carga…'};
    try {
        const dec = p => {
            const bytes = devtoolsBase64ParaBytes(devtoolsB64UrlPad(p));
            if (!bytes)
                throw new Error('base64 inválido');
            // UTF-8 de verdade: `atob` devolvia só Latin-1 e estragava os acentos da carga.
            return JSON.parse(new TextDecoder().decode(bytes));
        };
        const head = dec(parts[0]);
        const body = dec(parts[1]);
        return {ok: true, resultado: `${JSON.stringify(head, null, 2)}\n---\n${JSON.stringify(body, null, 2)}\n\n(Só leitura local; assinatura não verificada.)`};
    } catch (_e) {
        return {ok: false, erro: 'JWT malformado: cabeçalho ou carga não são JSON Base64 válidos.'};
    }
}

function devtoolsContar(text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const s = lim.text;
    const linhas = s.length ? s.split(/\n/).length : 0;
    const palavras = (s.trim().match(/\S+/g) ?? []).length;
    const chars = [...s].length;
    return {ok: true, resultado: `Caracteres: ${chars}\nPalavras: ${palavras}\nLinhas: ${linhas}`};
}

function devtoolsRotuloAvisoJwt() {
    return 'Só mostra cabeçalho e corpo; não valida assinatura.';
}

const DEVTOOLS_PUROS = {
    json_format: devtoolsJsonFormat,
    json_minify: devtoolsJsonMinify,
    b64_enc: devtoolsBase64Encode,
    b64_dec: devtoolsBase64Decode,
    url_enc: devtoolsUrlEncode,
    url_dec: devtoolsUrlDecode,
    ts_data: devtoolsTimestampToDate,
    data_ts: devtoolsDateToTimestamp,
    maiusculas: t => devtoolsCase(t, 'maiusculas'),
    minusculas: t => devtoolsCase(t, 'minusculas'),
    camel: t => devtoolsCase(t, 'camel'),
    snake: t => devtoolsCase(t, 'snake'),
    kebab: t => devtoolsCase(t, 'kebab'),
    jwt: devtoolsJwtDecode,
    contar: devtoolsContar,
};
// @devtools:end

function devtoolsOn() {
    return confOn('devtools', true);
}

function devtoolsDigestHex(algo, text) {
    const lim = devtoolsLimitInput(text);
    if (!lim.ok)
        return lim;
    const map = {md5: GLib.ChecksumType.MD5, sha1: GLib.ChecksumType.SHA1, sha256: GLib.ChecksumType.SHA256};
    const tipo = map[String(algo ?? '').toLowerCase()];
    if (tipo === undefined)
        return {ok: false, erro: 'Algoritmo inválido (use sha256, sha1 ou md5).'};
    try {
        const cs = new GLib.Checksum(tipo);
        cs.update(lim.text);
        return {ok: true, resultado: cs.get_string()};
    } catch (_e) {
        return {ok: false, erro: 'Não consegui calcular o hash.'};
    }
}

function devtoolsExecutar(id, texto) {
    if (id === 'uuid') // do gerador do sistema (/dev/urandom), não de Math.random
        return {ok: true, resultado: GLib.uuid_string_random()};
    if (id === 'sha256')
        return devtoolsDigestHex('sha256', texto);
    if (id === 'sha1')
        return devtoolsDigestHex('sha1', texto);
    if (id === 'md5')
        return devtoolsDigestHex('md5', texto);
    const fn = DEVTOOLS_PUROS[id];
    return fn ? fn(texto) : {ok: false, erro: 'Ferramenta desconhecida.'};
}

const DEVTOOLS_ITENS = [
    {id: 'json_format', title: 'JSON: formatar', words: ['json', 'formatar'], icon: 'braces'},
    {id: 'json_minify', title: 'JSON: minificar', words: ['json', 'minificar'], icon: 'braces'},
    {id: 'b64_enc', title: 'Base64: codificar', words: ['base64', 'encode'], icon: 'binary'},
    {id: 'b64_dec', title: 'Base64: decodificar', words: ['base64', 'decode'], icon: 'binary'},
    {id: 'url_enc', title: 'URL: codificar', words: ['url', 'encode'], icon: 'link'},
    {id: 'url_dec', title: 'URL: decodificar', words: ['url', 'decode'], icon: 'link'},
    {id: 'sha256', title: 'Hash SHA-256', words: ['hash', 'sha256'], icon: 'fingerprint'},
    {id: 'sha1', title: 'Hash SHA-1', words: ['hash', 'sha1'], icon: 'fingerprint'},
    {id: 'md5', title: 'Hash MD5', words: ['hash', 'md5'], icon: 'fingerprint'},
    {id: 'uuid', title: 'Gerar UUID v4', words: ['uuid', 'guid'], icon: 'hash'},
    {id: 'ts_data', title: 'Timestamp para data', words: ['timestamp', 'data'], icon: 'calendar'},
    {id: 'data_ts', title: 'Data para timestamp', words: ['data', 'timestamp'], icon: 'calendar'},
    {id: 'maiusculas', title: 'MAIÚSCULAS', words: ['maiuscula'], icon: 'case-upper'},
    {id: 'minusculas', title: 'minúsculas', words: ['minuscula'], icon: 'case-lower'},
    {id: 'camel', title: 'camelCase', words: ['camel'], icon: 'case-sensitive'},
    {id: 'snake', title: 'snake_case', words: ['snake'], icon: 'case-sensitive'},
    {id: 'kebab', title: 'kebab-case', words: ['kebab'], icon: 'case-sensitive'},
    {id: 'jwt', title: 'JWT: decodificar (só leitura)', words: ['jwt', 'token'], icon: 'shield-alert'},
    {id: 'contar', title: 'Contar caracteres, palavras e linhas', words: ['contar', 'palavras'], icon: 'list-ordered'},
];

function navegadorBuscaOn() {
    return confOn('navegador_busca', false);
}

// @navegador:begin (scripts/test-navegador.mjs)
const _NAVEGADOR_PARAMS = /^(token|access_token|api_key|apikey|password|passwd|code|key|secret|session|auth|credential)$/i;

// O Shell 46 (GJS 1.80) não tem `URL` nem `URLSearchParams`: com eles o filtro recusava toda página, então
// a URL é lida à mão. Quando a forma da URL foge do comum, a resposta é "não".
function navegadorUrlPermitida(url) {
    const u = String(url ?? '').trim();
    if (!u)
        return false;
    // Espaço, caractere de controle e barra invertida: cada programa lê a URL de um jeito.
    if (/[\s\u0000-\u001f\u007f\\]/.test(u))
        return false;
    // Só páginas da web: favoritos podem ser bookmarklets (javascript:), arquivos locais, chrome://, data:…
    const m = /^https?:\/\/([^/?#]*)([^?#]*)(?:\?([^#]*))?(?:#(.*))?$/i.exec(u);
    if (!m)
        return false;
    const [, autoridade, , consulta = '', fragmento = ''] = m;
    // Usuário e senha na URL (https://usuario:senha@host/): qualquer `@` antes do caminho já recusa.
    if (!autoridade || autoridade.includes('@'))
        return false;
    const h = /^(\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9._~-]+)(?::(\d*))?$/.exec(autoridade);
    if (!h || (h[2] && Number(h[2]) > 65535))
        return false;
    try {
        if (/(?:^|&)(access_token|token|api_key)=/i.test(decodeURIComponent(fragmento)))
            return false;
    } catch (_e) {
        return false;
    }
    for (const par of consulta.split('&')) {
        let nome = par.split('=')[0].replace(/\+/g, ' ');
        try {
            nome = decodeURIComponent(nome);
        } catch (_e) {
            // sequência % inválida: o nome fica como veio e não combina com nenhuma chave
        }
        if (_NAVEGADOR_PARAMS.test(nome.trim()))
            return false;
    }
    return true;
}
// @navegador:end

// @historico-rico:begin (scripts/test-historico-rico.mjs)
const HIST_RE_COR = /^(#[0-9a-f]{3,8}|rgb\(|rgba\(|hsl\(|hsla\()/i;

function histParseHex(hex) {
    let h = String(hex ?? '').replace(/^#/, '').toLowerCase();
    if (h.length === 3)
        h = h.split('').map(c => c + c).join('');
    if (h.length === 8)
        h = h.slice(0, 6);
    if (h.length !== 6 || !/^[0-9a-f]+$/.test(h))
        return null;
    return {r: parseInt(h.slice(0, 2), 16), g: parseInt(h.slice(2, 4), 16), b: parseInt(h.slice(4, 6), 16)};
}

function histCorParaHex(cor) {
    const c = String(cor ?? '').trim();
    if (HEX_COLOR.test(c))
        return c.length === 4 ? `#${c[1]}${c[1]}${c[2]}${c[2]}${c[3]}${c[3]}`.toLowerCase() : c.toLowerCase();
    const rgb = c.match(/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i);
    if (rgb) {
        const p = n => Math.min(255, Math.max(0, parseInt(n, 10))).toString(16).padStart(2, '0');
        return `#${p(rgb[1])}${p(rgb[2])}${p(rgb[3])}`;
    }
    return c.startsWith('#') ? c : null;
}

function histCorParaRgb(cor) {
    const hex = histCorParaHex(cor);
    if (hex)
        return histParseHex(hex);
    const m = String(cor ?? '').match(/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i);
    return m ? {r: +m[1], g: +m[2], b: +m[3]} : null;
}

function histCorParaHsl(cor) {
    const rgb = histCorParaRgb(cor);
    if (!rgb)
        return null;
    const r = rgb.r / 255, g = rgb.g / 255, b = rgb.b / 255;
    const max = Math.max(r, g, b), min = Math.min(r, g, b);
    const l = (max + min) / 2;
    let h = 0, s = 0;
    if (max !== min) {
        const d = max - min;
        s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
        switch (max) {
        case r: h = (g - b) / d + (g < b ? 6 : 0); break;
        case g: h = (b - r) / d + 2; break;
        default: h = (r - g) / d + 4;
        }
        h /= 6;
    }
    return {h: Math.round(h * 360), s: Math.round(s * 100), l: Math.round(l * 100)};
}

function histDominioUrl(texto) {
    const t = String(texto ?? '').trim();
    const m = t.match(/^https?:\/\/([^/?#]+)/i) || t.match(/^www\.([^/?#\s]+)/i);
    return m ? (m[1] || '').toLowerCase() : '';
}

function histResumoArquivos(lista) {
    if (!lista?.length)
        return '';
    if (lista.length === 1) {
        const p = lista[0];
        const nome = p.split('/').pop() || p;
        const pasta = p.includes('/') ? p.slice(0, p.lastIndexOf('/')).split('/').pop() : '';
        return pasta ? `${nome} · ${pasta}` : nome;
    }
    return `${lista.length} arquivos`;
}

const HIST_ICONE_FORMATO = {
    texto: 'type', url: 'link', email: 'type', cor: 'map-pin', arquivos: 'folder',
    caminho: 'file', codigo: 'terminal', json: 'braces', imagem: 'image',
};

function histIconePara(h) {
    if (h?.fixado)
        return ['pin', 'acc'];
    const fmt = h?.formato || (h?.tipo === 'image' ? 'imagem' : 'texto');
    return [HIST_ICONE_FORMATO[fmt] || 'type', 'g'];
}

function histFormatoDe(h) {
    if (h?.formato)
        return h.formato;
    if (h?.tipo === 'image')
        return 'imagem';
    const t = String(h?.texto ?? '').trim();
    if (/^https?:\/\//i.test(t) || /^www\./i.test(t))
        return 'url';
    if (HEX_COLOR.test(t))
        return 'cor';
    return 'texto';
}

function histTituloLinha(h) {
    const fmt = histFormatoDe(h);
    const text = String(h?.texto ?? '').replace(/\s+/g, ' ').trim();
    switch (fmt) {
    case 'url': return histDominioUrl(text) || text.slice(0, 80);
    case 'email': return text;
    case 'cor': return histCorParaHex(h?.cor || text) || text;
    case 'arquivos': return (histResumoArquivos(h?.arquivos).split(' · ')[0]) || text;
    case 'caminho': return text.split('/').pop() || text;
    case 'codigo': return (text.split('\n')[0] || '').slice(0, 70);
    case 'json': {
        try {
            const j = JSON.parse(h?.texto ?? '');
            if (Array.isArray(j))
                return `[${j.length} itens]`;
            const keys = Object.keys(j);
            return keys.length ? keys.slice(0, 3).join(', ') : '{}';
        } catch (_e) {
            return text.slice(0, 70);
        }
    }
    case 'imagem': return h?.ocr ? `Imagem · ${String(h.ocr).replace(/\s+/g, ' ').slice(0, 50)}` : 'Imagem';
    default:
        if (h?.tipo === 'image')
            return h?.ocr ? `Imagem · ${String(h.ocr).replace(/\s+/g, ' ').slice(0, 50)}` : 'Imagem';
        return text.slice(0, 90) || '(vazio)';
    }
}

function histSubtituloLinha(h) {
    const orig = h?.origem;
    const partes = [];
    if (orig?.app)
        partes.push(orig.app);
    if (orig?.titulo)
        partes.push(String(orig.titulo).slice(0, 40));
    if (partes.length)
        return partes.join(' · ');
    const fmt = histFormatoDe(h);
    const nomes = {texto: 'Texto', url: 'Link', email: 'E-mail', cor: 'Cor', arquivos: 'Arquivos',
        caminho: 'Caminho', codigo: 'Código', json: 'JSON', imagem: 'Imagem'};
    return nomes[fmt] || fmt;
}

function histChips(h) {
    const chips = [];
    if (h?.tem_html)
        chips.push('HTML');
    const fmt = histFormatoDe(h);
    if (fmt !== 'texto' && fmt !== 'imagem')
        chips.push({arquivos: 'Arquivos', codigo: 'Código', json: 'JSON'}[fmt] || fmt.toUpperCase());
    else if (fmt === 'imagem')
        chips.push('Imagem');
    return chips;
}

function histJsonPreview(texto, max = 800) {
    try {
        return JSON.stringify(JSON.parse(texto ?? ''), null, 2).slice(0, max);
    } catch (_e) {
        return String(texto ?? '').slice(0, max);
    }
}

const FILA_MAX = 50;

function filaEmpurrar(fila, item, max = FILA_MAX) {
    const out = [...(fila || []), item];
    while (out.length > max)
        out.shift();
    return out;
}

function filaRemover(fila, idx) {
    const out = [...(fila || [])];
    if (idx >= 0 && idx < out.length)
        out.splice(idx, 1);
    return out;
}

function filaMover(fila, idx, delta) {
    const out = [...(fila || [])];
    const j = idx + delta;
    if (idx < 0 || idx >= out.length || j < 0 || j >= out.length)
        return out;
    [out[idx], out[j]] = [out[j], out[idx]];
    return out;
}

function filaRotulo(item) {
    return histTituloLinha(item);
}

const FILA_COLETA_MAX = 20000;

function comMarcaPropriaAntes(marcar, acao) {
    marcar();
    return acao();
}

async function comMarcaPropriaAntesAsync(marcar, acao) {
    marcar();
    return await acao();
}

function filaColetaDoTexto(fila, texto, ultimoTexto, maxLen = FILA_COLETA_MAX) {
    const t = String(texto ?? '').slice(0, maxLen);
    if (!t || t === ultimoTexto)
        return {fila, ultimo: ultimoTexto};
    const item = {id: null, tipo: 'text', texto: t, formato: 'texto', coletado: true};
    return {fila: filaEmpurrar(fila, item), ultimo: t};
}

function filaItemEhTexto(item) {
    if (!item)
        return false;
    if (item.tipo === 'image' || histFormatoDe(item) === 'imagem')
        return false;
    return Boolean(item.coletado || item.id != null || item.texto || item.ocr);
}

async function filaTextoCompleto(item, buscarPorId) {
    if (item?.coletado || item?.id == null)
        return String(item?.texto ?? '').trim();
    const t = await buscarPorId(item.id);
    return (t || String(item?.texto ?? '')).trim();
}

async function filaJuntarTextos(itens, buscarPorId) {
    const partes = [];
    let pulados = 0;
    for (const h of itens ?? []) {
        if (!filaItemEhTexto(h)) {
            pulados++;
            continue;
        }
        const t = await filaTextoCompleto(h, buscarPorId);
        if (t)
            partes.push(t);
    }
    return {texto: partes.join('\n'), pulados};
}
// @historico-rico:end

// ---- Coleções do histórico: chips em linhas -------------------------------

// Espaço entre dois chips (na horizontal e na vertical) e recuo da barra nas laterais do lançador.
const COLECOES_FOLGA = 6;
const COLECOES_RECUO = 10;

// @colecoes-linhas:begin (scripts/test-colecoes-linhas.mjs)
// Reparte os chips das coleções em linhas. `larguras` traz a largura natural de cada chip, `disponivel` a largura de uma
// linha e `folga` o espaço entre dois chips. Um chip só desce para a linha de baixo quando não cabe mais na de cima
// (rolar de lado escondia os últimos); o chip mais largo que a linha fica sozinho em uma. Devolve, para cada linha,
// os índices dos chips dela, na ordem original.
function colecoesEmLinhas(larguras, disponivel, folga) {
    const linhas = [];
    let usado = 0;
    larguras.forEach((largura, i) => {
        if (linhas.length && usado + folga + largura <= disponivel) {
            linhas[linhas.length - 1].push(i);
            usado += folga + largura;
        } else {
            linhas.push([i]);
            usado = largura;
        }
    });
    return linhas;
}
// @colecoes-linhas:end

// ---- Busca aproximada ----------------------------------------------------

const fold = s => (s ?? '').normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();

function editDistance(a, b) {
    const d = Array.from({length: a.length + 1}, (_, i) => [i, ...new Array(b.length).fill(0)]);
    for (let j = 1; j <= b.length; j++)
        d[0][j] = j;
    for (let i = 1; i <= a.length; i++) {
        for (let j = 1; j <= b.length; j++) {
            d[i][j] = Math.min(d[i - 1][j] + 1, d[i][j - 1] + 1, d[i - 1][j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
            if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1])
                d[i][j] = Math.min(d[i][j], d[i - 2][j - 2] + 1);
        }
    }
    return d[a.length][b.length];
}

// 0 = não combina. Começo do nome > começo de palavra > contém > letras em
// ordem ("gch" → Google Chrome) > um erro de digitação ("crom" → chrome).
function matchScore(query, text) {
    const q = fold(query).trim();
    const t = fold(text);
    if (!q || !t)
        return 0;
    if (t.startsWith(q))
        return 100 - Math.min(20, t.length - q.length);
    const words = t.split(/[\s\-_./()]+/);
    if (words.some(w => w.startsWith(q)))
        return 80;
    if (t.includes(q))
        return 60;
    const initials = words.map(w => w[0] ?? '').join('');
    if (q.length >= 2 && initials.startsWith(q))
        return 70;
    if (q.length >= 4 && words.some(w => editDistance(q, w.slice(0, q.length + 1)) <= 1))
        return 45; // um erro de digitação ("crom" → chrome)
    let i = 0;
    for (const ch of t) {
        if (ch === q[i])
            i++;
        if (i === q.length)
            return 30; // só letras em ordem: fraco, entra só se não houver nada melhor
    }
    return 0;
}

// ---- Busca do lançador: índice de tudo o que dá para abrir -----------------------------------------------------------
//
// Cada coisa que o lançador abre (app, painel de Configurações do GNOME, ação de um app) vira uma "entrada" com os
// textos já sem acento e em minúsculas, cada um com um peso. Digitar só compara a consulta com esses textos: nada de
// reler o .desktop, tirar acento ou montar tabela de edição a cada tecla. As equivalências português ↔ inglês
// ("arquivos" abre o Files, "files" abre o Arquivos) e as categorias do .desktop entram quando a entrada é montada, não
// quando se busca. Este trecho não depende do GNOME: o scripts/test-busca.mjs roda ele no Node.
// @busca:begin (scripts/test-busca.mjs)
const BUSCA_MINIMO = 40;
const BUSCA_PALAVRAS = /[\s\-_./()[\]:,;|+&]+/;

const buscaNorm = s => String(s ?? '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/\s+/g, ' ').trim();
// Só as palavras, separadas por um espaço: "Wi-Fi (Ethernet)" → "wi fi ethernet".
const buscaPalavras = s => buscaNorm(s).split(BUSCA_PALAVRAS).filter(Boolean).join(' ');

// Ligações que não ajudam a achar nada ("editor DE texto"): saem da consulta quando sobra outra palavra.
const BUSCA_LIGACOES = new Set(['de', 'do', 'da', 'dos', 'das', 'o', 'a', 'os', 'as', 'e', 'em', 'no', 'na', 'nos', 'nas',
    'para', 'pra', 'com', 'the', 'of', 'to', 'an', 'and', 'in', 'for']);
// Palavras de pedido ("abrir chrome", "configurações do wifi"): contam se casarem, mas não derrubam o resultado se não
// casarem. Sozinhas, valem como qualquer outra palavra.
const BUSCA_MOLES = new Set(['abrir', 'abre', 'open', 'iniciar', 'executar', 'launch', 'configuracoes', 'configuracao',
    'config', 'ajustes', 'settings', 'preferencias', 'opcoes', 'painel']);

// ---- Equivalências ----------------------------------------------------------------------------------------------------
// Para o app que tiver um dos GATILHOS no nome, no nome original, no nome genérico, no executável ou no id ("#nautilus"
// casa o id org.gnome.Nautilus), as palavras de TAMBÉM (e os próprios gatilhos) passam a achar o app. Escreva em português
// natural: acento e maiúscula não importam. Para outra língua ou outro app, é só acrescentar uma linha.
const BUSCA_GRUPOS = [
    // Programas do dia a dia (a maioria já é coberta pelas categorias abaixo; aqui entra o que elas não dizem)
    [['weather', 'meteorologia', '#weather'], ['clima', 'tempo', 'previsão do tempo', 'previsão', 'temperatura', 'forecast']],
    [['camera', 'câmera', '#snapshot', 'cheese'], ['webcam', 'foto', 'selfie', 'fotografar']],
    [['image viewer', 'visualizador de imagens', '#eog', '#loupe'], ['imagens', 'fotos', 'photos', 'pictures', 'figuras', 'png', 'jpg', 'jpeg']],
    [['videos', 'vídeos', '#totem', 'movie player'], ['filmes', 'movies', 'assistir', 'mp4', 'player de vídeo']],
    [['rhythmbox', '#rhythmbox3'], ['música', 'music', 'player de música', 'mp3', 'playlist']],
    [['sound recorder', 'gravador de som', '#soundrecorder'], ['gravador', 'gravar áudio', 'microfone', 'voz', 'recorder']],
    [['characters', 'caracteres', '#characters'], ['emoji', 'símbolos', 'símbolo', 'acentos', 'unicode']],
    [['document viewer', 'visualizador de documentos', '#evince', '#papers'], ['pdf', 'documentos', 'leitor de pdf', 'epub', 'ler pdf']],
    [['document scanner', 'digitalizador de documentos', '#simple-scan'], ['scanner', 'digitalizar', 'escanear', 'escâner']],
    [['clocks', 'relógios', '#clocks'], ['alarme', 'alarm', 'cronômetro', 'stopwatch', 'temporizador', 'timer', 'hora mundial']],
    [['fonts', 'fontes', '#font-viewer'], ['tipografia', 'typography', 'letras']],
    [['help', 'ajuda', '#yelp'], ['manual', 'suporte', 'documentação', 'tutorial']],
    [['tour', '#tour'], ['tutorial', 'dicas', 'tips', 'boas-vindas', 'welcome']],
    [['logs', 'registros', '#logs'], ['journal', 'journalctl', 'diagnóstico', 'erros']],
    [['passwords and keys', 'senhas e chaves', '#seahorse.application'], ['senhas', 'passwords', 'chaves', 'keys', 'gpg', 'ssh', 'credenciais']],
    [['obsidian', '#obsidian'], ['notas', 'anotações', 'markdown', 'vault', 'notes']],
    // Sistema
    [['system monitor', 'monitor do sistema', '#systemmonitor', 'task manager'],
        ['gerenciador de tarefas', 'task manager', 'processos', 'processes', 'cpu', 'memória', 'ram', 'desempenho', 'performance', 'htop']],
    [['disks', 'discos', '#diskutility'], ['partições', 'partitions', 'hd', 'ssd', 'pendrive', 'formatar', 'unidades', 'drives']],
    [['disk usage analyzer', 'analisador de uso de disco', 'analisador de uso de discos', '#baobab'],
        ['espaço em disco', 'uso do disco', 'armazenamento', 'storage', 'limpar disco', 'o que ocupa espaço']],
    [['#software'], ['loja', 'store', 'loja de aplicativos', 'app store', 'instalar programas', 'instalar', 'baixar apps']],
    [['software updater', 'atualizador de programas', '#update-manager'], ['atualizar', 'atualizações', 'updates', 'upgrade']],
    [['software and updates', 'software e atualizações', 'programas e atualizações', '#software-properties-gtk'],
        ['repositórios', 'ppa', 'drivers', 'fontes de software']],
    [['startup applications', 'aplicativos de inicialização', 'programas ao iniciar', '#gnome-session-properties'],
        ['inicialização', 'autostart', 'iniciar com o sistema', 'login', 'boot']],
    [['language support', 'suporte a idiomas', '#gnome-language-selector'], ['idioma', 'idiomas', 'language', 'linguagem', 'teclado', 'input method', 'locale']],
    [['firewall configuration', 'configuração do firewall', '#gufw'], ['firewall', 'segurança', 'portas', 'bloquear conexões']],
    [['nvidia x server settings', 'nvidia-settings'], ['nvidia', 'placa de vídeo', 'gpu', 'driver', 'gráfica']],
    [['parental controls', 'controle parental'], ['crianças', 'filhos', 'restrição', 'família', 'bloquear apps']],
    [['main menu', 'menu principal', '#alacarte'], ['editar menu', 'menus', 'lançadores']],
    [['backups', 'backup', '#dejadup'], ['cópia de segurança', 'restaurar', 'restore', 'deja dup']],
    [['file roller', 'archive manager', '#file-roller'], ['zip', 'rar', 'tar', 'compactar', 'descompactar', 'extrair', '7z', 'gz', 'arquivo compactado']],
    [['usb flasher', 'gravador usb', 'popsicle', 'etcher'], ['iso', 'pendrive', 'boot', 'gravar iso', 'bootável', 'flash']],
    [['gear lever'], ['appimage', 'instalar appimage']],
    // Ferramentas
    [['visual studio code', '#code'], ['vscode', 'vs code', 'code', 'editor de código']],
    [['obs studio'], ['gravar tela', 'screen recorder', 'streaming', 'transmissão', 'live', 'gravação de tela']],
    [['screenshot', 'captura de tela', 'flameshot', 'lightshot', 'shutter', 'ksnip', 'spectacle'],
        ['print', 'printscreen', 'capturar tela', 'screen capture', 'recortar tela', 'tirar print']],
    [['virtualbox', 'virt-manager', 'gnome boxes', 'vmware', 'qemu'], ['máquina virtual', 'virtual machine', 'vm', 'virtualização']],
    [['wine', 'winetricks', 'bottles', 'garrafas', 'protontricks', 'protonplus', 'proton'],
        ['windows', 'exe', 'compatibilidade windows', 'emulador de windows']],
    [['remmina', 'anydesk', 'teamviewer'], ['acesso remoto', 'remoto', 'rdp', 'vnc', 'área de trabalho remota']],
];

// O mesmo para o nome de uma ação de app ("Nova janela anônima"): quem digita "incognito" ou "privada" acha a mesma ação
// em qualquer língua. Fica separado dos de cima para "library" ou "store" não mexerem na busca dos apps.
const BUSCA_GRUPOS_ACOES = [
    [['new private window', 'private window', 'new incognito window', 'incognito window', 'nova janela anônima',
        'nova janela privada', 'nova janela inprivate', 'janela anônima', 'janela privada', 'inprivate'],
        ['incognito', 'anônimo', 'anônima', 'privada', 'privado', 'private', 'navegação privada', 'janela anônima', 'janela privada']],
    [['new window', 'nova janela'], ['nova janela', 'new window', 'abrir janela']],
    [['new empty window', 'nova janela vazia'], ['nova janela', 'new window', 'janela vazia']],
    [['new tab', 'nova aba', 'nova guia'], ['nova aba', 'nova guia', 'new tab', 'aba', 'tab', 'guia']],
    [['new document', 'novo documento'], ['documento', 'word', 'texto', 'novo documento']],
    [['new spreadsheet', 'nova planilha'], ['planilha', 'excel', 'tabela', 'nova planilha']],
    [['new presentation', 'nova apresentação'], ['apresentação', 'slides', 'powerpoint', 'nova apresentação']],
    [['new terminal', 'novo terminal'], ['terminal', 'console', 'novo terminal']],
    [['compose a message', 'compose', 'new message', 'nova mensagem', 'escrever mensagem'], ['email', 'e-mail', 'escrever email', 'novo email', 'enviar email']],
    [['library', 'biblioteca'], ['biblioteca', 'library', 'jogos', 'games']],
    [['store', 'loja'], ['loja', 'store', 'comprar']],
    [['friends', 'amigos'], ['amigos', 'friends', 'contatos']],
    [['settings', 'configurações'], ['ajustes', 'preferências', 'preferences', 'opções']],
];

// Categorias do .desktop (a lista oficial da freedesktop.org) → como as pessoas chamam. Só entram as que dizem algo.
const BUSCA_CATEGORIAS = {
    webbrowser: ['navegador', 'navegador web', 'browser', 'internet', 'web', 'site'],
    network: ['rede', 'internet'],
    email: ['email', 'e-mail', 'correio'],
    instantmessaging: ['mensagens', 'chat', 'conversa', 'mensageiro'],
    chat: ['mensagens', 'chat', 'conversa', 'bate-papo'],
    videoconference: ['videochamada', 'reunião', 'chamada de vídeo', 'meeting'],
    filetransfer: ['transferência', 'download', 'baixar'],
    p2p: ['torrent', 'download'],
    remoteaccess: ['acesso remoto', 'remoto', 'rdp', 'vnc'],
    filemanager: ['arquivos', 'gerenciador de arquivos', 'explorador', 'explorador de arquivos', 'explorer', 'pastas', 'file manager', 'files', 'folders'],
    terminalemulator: ['terminal', 'console', 'shell', 'linha de comando', 'prompt', 'command line'],
    texteditor: ['editor de texto', 'text editor', 'bloco de notas', 'notepad', 'editor'],
    ide: ['ide', 'editor de código', 'code editor', 'programação', 'código'],
    development: ['programação', 'desenvolvimento', 'dev', 'código'],
    debugger: ['depurador', 'debug'],
    database: ['banco de dados', 'sql', 'database', 'dados'],
    revisioncontrol: ['git', 'controle de versão'],
    game: ['jogo', 'jogos', 'game', 'games'],
    emulator: ['emulador'],
    roleplaying: ['rpg'],
    simulation: ['simulador', 'simulação'],
    strategygame: ['estratégia'],
    logicgame: ['quebra-cabeça', 'puzzle'],
    audio: ['áudio', 'som', 'música', 'music'],
    music: ['música', 'music'],
    player: ['player', 'tocar', 'reprodutor'],
    video: ['vídeo', 'filmes'],
    audiovideo: ['multimídia', 'áudio e vídeo'],
    recorder: ['gravador', 'gravar'],
    mixer: ['mixer', 'volume'],
    graphics: ['imagem', 'gráficos', 'desenho', 'arte'],
    photography: ['fotografia', 'fotos'],
    viewer: ['visualizador', 'ver'],
    '2dgraphics': ['desenho', 'imagem'],
    '3dgraphics': ['3d', 'modelagem'],
    rastergraphics: ['imagem', 'pixel'],
    vectorgraphics: ['vetor', 'desenho vetorial'],
    scanning: ['scanner', 'digitalizar'],
    ocr: ['ocr', 'reconhecer texto'],
    office: ['escritório', 'office'],
    wordprocessor: ['documento', 'word', 'processador de texto', 'texto'],
    spreadsheet: ['planilha', 'excel', 'tabela'],
    presentation: ['apresentação', 'slides', 'powerpoint'],
    calendar: ['calendário', 'agenda'],
    contactmanagement: ['contatos', 'agenda'],
    projectmanagement: ['projetos', 'gestão'],
    finance: ['finanças', 'dinheiro'],
    chart: ['gráficos', 'diagrama'],
    flowchart: ['fluxograma', 'diagrama'],
    system: ['sistema'],
    settings: ['configurações', 'ajustes', 'preferências'],
    hardwaresettings: ['hardware', 'dispositivos'],
    desktopsettings: ['área de trabalho', 'aparência'],
    packagemanager: ['pacotes', 'instalar', 'atualizar'],
    monitor: ['monitor', 'desempenho'],
    security: ['segurança'],
    filesystem: ['sistema de arquivos', 'disco'],
    accessibility: ['acessibilidade'],
    printing: ['impressora', 'imprimir'],
    archiving: ['compactar', 'zip', 'arquivo compactado'],
    compression: ['compactar', 'zip'],
    calculator: ['calculadora', 'calc', 'contas'],
    clock: ['relógio', 'alarme', 'timer'],
    education: ['educação', 'estudo'],
    science: ['ciência'],
    math: ['matemática'],
    astronomy: ['astronomia'],
    maps: ['mapas', 'navegação', 'gps'],
    languages: ['idiomas', 'tradução'],
    virtualization: ['máquina virtual', 'vm'],
};

// As categorias que dizem o que o app É (navegador, terminal, jogo...) valem quase como um nome genérico; as largas
// (rede, desenvolvimento, áudio, escritório...) só ajudam a achar quando nada mais casa.
const BUSCA_CATEGORIAS_FORTES = new Set(['webbrowser', 'email', 'instantmessaging', 'chat', 'videoconference', 'remoteaccess',
    'filemanager', 'terminalemulator', 'texteditor', 'ide', 'database', 'game', 'emulator', 'scanning', 'ocr', 'wordprocessor',
    'spreadsheet', 'presentation', 'calendar', 'calculator', 'clock', 'compression', 'virtualization', 'p2p']);

// Painéis de Configurações do GNOME (o que vem depois de "gnome-control-center" no Exec) → como as pessoas chamam.
const BUSCA_PAINEIS = {
    wifi: ['wifi', 'wi-fi', 'wireless', 'internet', 'rede sem fio', 'conexão', 'hotspot', 'roteador', 'redes'],
    bluetooth: ['bluetooth', 'fones', 'fone de ouvido', 'headset', 'pareamento', 'parear', 'sem fio'],
    network: ['rede', 'network', 'ethernet', 'cabo de rede', 'vpn', 'proxy', 'ip', 'dns', 'internet', 'conexão', 'lan'],
    sound: ['som', 'áudio', 'sound', 'volume', 'microfone', 'alto-falante', 'caixas de som', 'fone', 'saída de áudio', 'entrada de áudio', 'speaker'],
    display: ['tela', 'telas', 'monitor', 'monitores', 'display', 'displays', 'resolução', 'brilho', 'escala', 'taxa de atualização',
        'segundo monitor', 'tela dupla', 'orientação', 'luz noturna', 'night light', 'projetor'],
    power: ['energia', 'power', 'bateria', 'battery', 'suspensão', 'suspender', 'economia de energia', 'desligar tela', 'perfil de energia'],
    keyboard: ['teclado', 'keyboard', 'atalhos', 'atalhos de teclado', 'shortcuts', 'layout', 'idioma do teclado', 'abnt'],
    mouse: ['mouse', 'touchpad', 'ponteiro', 'cursor', 'rolagem', 'velocidade do mouse', 'toque'],
    printers: ['impressoras', 'impressora', 'printers', 'printer', 'imprimir', 'cups'],
    datetime: ['data e hora', 'data', 'hora', 'fuso horário', 'timezone', 'relógio', 'horário'],
    region: ['região', 'idioma', 'language', 'formatos', 'formato de data', 'moeda', 'locale', 'idioma do sistema'],
    about: ['sobre', 'about', 'versão', 'informações do sistema', 'sistema operacional', 'hardware', 'nome do computador', 'hostname', 'memória', 'processador'],
    users: ['usuários', 'users', 'contas', 'conta de usuário', 'senha', 'login', 'login automático'],
    privacy: ['privacidade', 'privacy', 'segurança', 'localização', 'bloqueio de tela', 'histórico', 'lixeira', 'permissões'],
    notifications: ['notificações', 'notifications', 'avisos', 'não perturbe', 'alertas', 'banners'],
    'online-accounts': ['contas online', 'online accounts', 'google', 'nextcloud', 'microsoft', 'contas', 'email', 'calendário'],
    background: ['aparência', 'appearance', 'fundo de tela', 'papel de parede', 'wallpaper', 'tema', 'tema escuro', 'modo escuro', 'dark mode', 'cor de destaque', 'estilo'],
    applications: ['aplicativos', 'apps', 'applications', 'aplicativos padrão', 'padrão', 'default apps', 'permissões de apps'],
    multitasking: ['multitarefa', 'multitasking', 'cantos ativos', 'hot corner', 'áreas de trabalho', 'workspaces', 'janelas'],
    search: ['pesquisa', 'search', 'busca', 'tracker', 'indexação', 'localsearch', 'pastas de busca'],
    sharing: ['compartilhamento', 'sharing', 'compartilhar', 'tela remota', 'remote desktop', 'ssh', 'nome do dispositivo'],
    'universal-access': ['acessibilidade', 'accessibility', 'leitor de tela', 'lupa', 'zoom', 'texto grande', 'contraste', 'teclado na tela'],
    color: ['cor', 'color', 'perfil de cor', 'calibração', 'icc'],
    wacom: ['wacom', 'mesa digitalizadora', 'caneta', 'tablet gráfico'],
    wwan: ['rede móvel', 'celular', 'dados móveis', '4g', '5g', 'modem', 'chip'],
    system: ['sistema', 'system'],
};
// "gnome-control-center system datetime" e "gnome-control-center datetime" são o mesmo painel.
const buscaPainelDe = comando => {
    const args = String(comando ?? '').trim().split(/\s+/).slice(1).filter(a => !a.startsWith('-') && !a.startsWith('%'));
    const completo = args.join(' ').toLowerCase();
    if (!completo)
        return '';
    return completo in BUSCA_PAINEIS ? completo : (args.at(-1) ?? '').toLowerCase();
};

// ---- Textos de uma entrada --------------------------------------------------------------------------------------------
// Um campo é um texto já pronto para comparar: t (inteiro), c (sem hífen, ponto e sublinhado: "wi-fi" → "wifi"), f (as
// palavras separadas por espaço: "wi fi", para comparar com a frase digitada), w (as palavras) e o peso.
// "proprio" é o que fala da própria coisa (o nome da ação), em oposição ao do app dono dela; "nome" marca os nomes de
// verdade, os únicos em que iniciais e erro de digitação valem.
function buscaCampo(texto, peso, proprio = true, nome = false) {
    const t = buscaNorm(texto);
    if (!t)
        return null;
    const w = t.split(BUSCA_PALAVRAS).filter(Boolean);
    if (!w.length)
        return null;
    return {t, c: t.replace(/[-_.]/g, ''), f: w.join(' '), w, p: peso, proprio, nome};
}

const buscaPrepararGrupos = grupos => grupos.map(([gatilhos, tambem]) => ({
    gatilhos: gatilhos.map(g => g.startsWith('#') ? g : buscaPalavras(g)),
    palavras: [...gatilhos.filter(g => !g.startsWith('#')), ...tambem],
}));
const BUSCA_GRUPOS_N = buscaPrepararGrupos(BUSCA_GRUPOS);
const BUSCA_GRUPOS_ACOES_N = buscaPrepararGrupos(BUSCA_GRUPOS_ACOES);

// Palavras que o dicionário acrescenta para quem tem esses textos (e esse id) no nome.
function buscaEquivalentes(textos, id, grupos = BUSCA_GRUPOS_N) {
    const alvo = ` ${textos.map(buscaPalavras).filter(Boolean).join(' | ')} `;
    const idCompleto = buscaNorm(String(id ?? '').replace(/\.desktop$/i, ''));
    const saida = [];
    for (const g of grupos) {
        const bate = g.gatilhos.some(gt => gt.startsWith('#')
            ? idCompleto === gt.slice(1) || idCompleto.endsWith(`.${gt.slice(1)}`)
            : alvo.includes(` ${gt} `));
        if (bate)
            saida.push(...g.palavras);
    }
    return saida;
}

// Uma entrada do índice. `d`: {tipo: 'app' | 'config' | 'acao', id, nome, nomeOriginal, generico, genericoOriginal,
// palavras, descricao, descricaoOriginal, categorias ("Network;WebBrowser;"), executavel, comando, painel, pai: {nome,
// nomeOriginal}}.
function buscaEntrada(d) {
    const campos = [];
    const vistos = new Map();
    // O mesmo texto vindo de dois lugares (a palavra-chave "zip" e o "zip" do dicionário) fica uma vez só, com o maior peso.
    const add = (texto, peso, proprio = true, nome = false) => {
        const c = buscaCampo(texto, peso, proprio, nome);
        if (!c)
            return;
        const antes = vistos.get(c.t);
        if (antes) {
            antes.p = Math.max(antes.p, c.p);
            antes.proprio ||= c.proprio;
            antes.nome ||= c.nome;
            return;
        }
        vistos.set(c.t, c);
        campos.push(c);
    };
    const exe = String(d.executavel ?? '').trim().split(/\s+/)[0].split('/').pop();
    const idCurto = String(d.id ?? '').replace(/\.desktop$/i, '').split('.').pop() || String(d.id ?? '');

    if (d.tipo === 'acao') {
        add(d.nome, 1, true, true);
        for (const e of buscaEquivalentes([d.nome], '', BUSCA_GRUPOS_ACOES_N)) // "janela anônima" também é "incognito"
            add(e, 0.85);
        add(d.pai?.nome, 0.6, false, true);
        add(d.pai?.nomeOriginal, 0.55, false, true);
        return {tipo: 'acao', id: d.id ?? '', acao: d.acao ?? '', nome: String(d.nome ?? ''), campos, exigeProprio: true};
    }

    add(d.nome, 1, true, true);
    add(d.nomeOriginal, 0.95, true, true);
    // O nome genérico ("Navegador web") diz o que o app é: quem digita "navegador" quer os navegadores, não o
    // "Ícone do navegador".
    add(d.generico, 0.9);
    add(d.genericoOriginal, 0.85);
    for (const k of d.palavras ?? [])
        add(k, 0.65);
    if (d.tipo === 'config') {
        for (const e of BUSCA_PAINEIS[d.painel] ?? [])
            add(e, 0.85);
    } else {
        add(exe, 0.6);
        add(idCurto, 0.55);
        // Outros nomes do mesmo app, vindos do dicionário (curado, então vale quase como um nome genérico)
        for (const e of buscaEquivalentes([d.nome, d.nomeOriginal, d.generico, d.genericoOriginal, exe], d.id))
            add(e, 0.85);
        for (const cat of String(d.categorias ?? '').split(';')) {
            const chave = cat.trim().toLowerCase();
            for (const e of BUSCA_CATEGORIAS[chave] ?? [])
                add(e, BUSCA_CATEGORIAS_FORTES.has(chave) ? 0.85 : 0.55);
        }
    }
    add(d.descricao, 0.5);
    add(d.descricaoOriginal, 0.45);
    return {tipo: d.tipo === 'config' ? 'config' : 'app', id: d.id ?? '', painel: d.painel ?? '', campos, exigeProprio: false};
}

// ---- Comparar ---------------------------------------------------------------------------------------------------------
// Distância de edição (com troca de letras vizinhas), que desiste assim que passa de `max`.
function buscaDistancia(a, b, max) {
    const n = a.length;
    const m = b.length;
    if (Math.abs(n - m) > max)
        return max + 1;
    let anterior2 = null;
    let anterior = Array.from({length: m + 1}, (_, j) => j);
    for (let i = 1; i <= n; i++) {
        const atual = [i];
        let minimo = i;
        for (let j = 1; j <= m; j++) {
            let v = Math.min(anterior[j] + 1, atual[j - 1] + 1, anterior[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
            if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1])
                v = Math.min(v, anterior2[j - 2] + 1);
            atual.push(v);
            if (v < minimo)
                minimo = v;
        }
        if (minimo > max)
            return max + 1;
        anterior2 = anterior;
        anterior = atual;
    }
    return anterior[m];
}

// Um erro de digitação no começo de uma palavra ("crom" → chrome).
const buscaPerto = (q, palavra) => buscaDistancia(q, palavra.slice(0, q.length + 1), 1) <= 1;

// Iniciais: cada letra da consulta é o começo de uma palavra, uma depois da outra, e a última pode ser um pedaço maior
// ("gch" → Google Chrome, "vsc" → Visual Studio Code). Só se pula uma palavra de ligação ("Banco de Dados" → "bd") e
// ligação nunca é inicial. É isso que separa iniciais de coincidência: "code" não acha "Controle de volume" e "gi" não
// acha "Gravar um arquivo de imagem".
function buscaEncadeado(q, palavras, qi = 0, wi = 0, comeco = true) {
    for (let w = wi; w < palavras.length; w++) {
        const p = palavras[w];
        const ligacao = BUSCA_LIGACOES.has(p);
        if (!ligacao && p[0] === q[qi] && (p.startsWith(q.slice(qi)) || buscaEncadeado(q, palavras, qi + 1, w + 1, false)))
            return true;
        if (!comeco && !ligacao)
            return false; // sem palavra de ligação, a próxima inicial tem de ser a da palavra seguinte
    }
    return false;
}

// De 0 a 100: o quanto o termo `q` (já normalizado) combina com um campo. Começo do texto > começo de palavra > iniciais
// > aparece no meio > um erro de digitação. Termo de uma letra só vale como começo (senão toda letra aparece em tudo).
// Iniciais e erro de digitação só valem para nomes: em palavra-chave e descrição trariam só ruído.
function buscaNivel(q, c, frase = false) {
    const t = frase ? c.f : c.t;
    const nome = c.nome;
    if (t === q || c.c === q)
        return 100;
    if (t.startsWith(q))
        return 100 - Math.min(20, t.length - q.length);
    if (c.c.startsWith(q))
        return 100 - Math.min(20, c.c.length - q.length);
    // Começo de uma palavra do meio ou do fim: quanto mais para o fim, menos diz sobre o que a coisa é.
    for (let i = 1; i < c.w.length; i++) {
        if (c.w[i].startsWith(q))
            return 80 - Math.min(10, 3 * (i - 1));
    }
    if (q.length < 2)
        return 0;
    if (nome && buscaEncadeado(q, c.w))
        return 70;
    if (t.includes(q) || c.c.includes(q))
        return 60;
    if (nome && !frase && q.length >= 4 && c.w.some(w => buscaPerto(q, w)))
        return 45;
    return 0;
}

// A consulta em termos: sem acento, sem as ligações ("de", "para") e com as palavras de pedido ("abrir") marcadas como
// moles. Dentro de um termo, "-", "_" e "." somem: "wi-fi" e "wifi" são a mesma coisa.
function buscaTermos(consulta) {
    const todos = buscaNorm(consulta).split(' ')
        .map(t => t.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}+#]+$/gu, '').replace(/[-_.]/g, ''))
        .filter(Boolean);
    const uteis = todos.filter(t => !BUSCA_LIGACOES.has(t));
    const termos = (uteis.length ? uteis : todos).slice(0, 8);
    const moles = termos.map(t => BUSCA_MOLES.has(t));
    // `frase`: o que foi digitado, com as ligações ("editor de texto" casa inteiro com o nome "Editor de Texto").
    return {termos, moles: moles.every(Boolean) ? moles.map(() => false) : moles, frase: todos.slice(0, 8).join(' ')};
}

// A pontuação de uma entrada para a consulta (0 = não combina). Uma palavra: o melhor campo. Várias: cada uma precisa
// casar com algum campo (podem ser campos diferentes, em qualquer ordem) e vale a média; a frase inteira também conta.
// As entradas que dependem de um dono (ações de um app) só aparecem se a consulta casar com algo delas mesmas.
function buscaPontuar(entrada, consulta) {
    const {termos, moles, frase: digitado} = consulta;
    if (!termos.length)
        return 0;
    const campos = entrada.campos;
    const melhor = (q, soProprios) => {
        let s = 0;
        let proprio = false;
        for (const c of campos) {
            if (soProprios && !c.proprio)
                continue;
            const v = buscaNivel(q, c) * c.p;
            if (v > s)
                s = v;
            if (v >= BUSCA_MINIMO && c.proprio)
                proprio = true;
        }
        return {s, proprio};
    };
    if (termos.length === 1)
        return melhor(termos[0], entrada.exigeProprio).s;
    let frase = 0;
    const util = termos.join(' ');
    for (const c of campos) {
        if (entrada.exigeProprio && !c.proprio)
            continue;
        const v = Math.max(buscaNivel(util, c, true), digitado === util ? 0 : buscaNivel(digitado, c, true)) * c.p;
        if (v > frase)
            frase = v;
    }
    let soma = 0;
    let contados = 0;
    let proprio = false;
    for (let i = 0; i < termos.length; i++) {
        const r = melhor(termos[i], false);
        if (r.s < BUSCA_MINIMO) {
            if (moles[i])
                continue; // "abrir", "configurações": não precisam casar
            soma = 0;
            contados = 0;
            break;
        }
        soma += r.s;
        contados++;
        proprio ||= r.proprio;
    }
    const porTermos = contados && (!entrada.exigeProprio || proprio) ? soma / contados : 0;
    return Math.max(frase, porTermos);
}

// Para arquivos e pastas (o helper scripts/clippit_ia/arquivos_busca.py traz os nomes): de 0 a 100 o quanto o nome
// combina com o que está digitado agora; 0 = alguma palavra não aparece. É o que tira da lista o que o helper achou para
// um texto antigo. `consulta` é o texto digitado, em qualquer forma: aqui ele é normalizado.
function buscaNotaDeNome(consulta, nome) {
    const ts = buscaNorm(consulta).match(/[\p{L}\p{N}_.+#-]+/gu)?.slice(0, 6) ?? [];
    if (!ts.length)
        return 0;
    const n = buscaNorm(nome);
    const q = ts.join(' ');
    if (n === q)
        return 100;
    if (n.startsWith(q))
        return 90;
    if (!ts.every(t => n.includes(t)))
        return 0;
    const palavras = n.split(BUSCA_PALAVRAS).filter(Boolean);
    return ts.every(t => palavras.some(p => p.startsWith(t))) ? 80 : 60;
}

// As entradas que combinam com o que foi digitado, da melhor para a pior.
function buscaConsultar(entradas, texto, minimo = BUSCA_MINIMO) {
    const consulta = buscaTermos(texto);
    if (!consulta.termos.length)
        return [];
    const saida = [];
    for (const entrada of entradas) {
        const score = buscaPontuar(entrada, consulta);
        if (score >= minimo)
            saida.push({entrada, score});
    }
    return saida.sort((a, b) => b.score - a.score);
}
// @busca:end

// ---- Calculadora e conversões ------------------------------------------------

const UNITS = {
    // comprimento (metros)
    mm: ['comprimento', 0.001], cm: ['comprimento', 0.01], m: ['comprimento', 1], km: ['comprimento', 1000],
    pol: ['comprimento', 0.0254], in: ['comprimento', 0.0254], polegada: ['comprimento', 0.0254], polegadas: ['comprimento', 0.0254],
    ft: ['comprimento', 0.3048], pe: ['comprimento', 0.3048], pes: ['comprimento', 0.3048],
    yd: ['comprimento', 0.9144], mi: ['comprimento', 1609.344], milha: ['comprimento', 1609.344], milhas: ['comprimento', 1609.344],
    metro: ['comprimento', 1], metros: ['comprimento', 1], quilometro: ['comprimento', 1000], quilometros: ['comprimento', 1000],
    // massa (gramas)
    mg: ['massa', 0.001], g: ['massa', 1], kg: ['massa', 1000], t: ['massa', 1e6], ton: ['massa', 1e6],
    lb: ['massa', 453.59237], lbs: ['massa', 453.59237], libra: ['massa', 453.59237], libras: ['massa', 453.59237],
    oz: ['massa', 28.349523], grama: ['massa', 1], gramas: ['massa', 1], quilo: ['massa', 1000], quilos: ['massa', 1000],
    // tempo (segundos)
    ms: ['tempo', 0.001], s: ['tempo', 1], seg: ['tempo', 1], segundo: ['tempo', 1], segundos: ['tempo', 1],
    min: ['tempo', 60], minuto: ['tempo', 60], minutos: ['tempo', 60], h: ['tempo', 3600], hora: ['tempo', 3600],
    horas: ['tempo', 3600], dia: ['tempo', 86400], dias: ['tempo', 86400], semana: ['tempo', 604800], semanas: ['tempo', 604800],
    // dados (bytes)
    b: ['dados', 1], kb: ['dados', 1024], mb: ['dados', 1024 ** 2], gb: ['dados', 1024 ** 3], tb: ['dados', 1024 ** 4],
    // volume (litros)
    ml: ['volume', 0.001], l: ['volume', 1], litro: ['volume', 1], litros: ['volume', 1],
    // velocidade (m/s)
    'km/h': ['velocidade', 1 / 3.6], kmh: ['velocidade', 1 / 3.6], 'm/s': ['velocidade', 1], mph: ['velocidade', 0.44704],
    // temperatura (tratada à parte)
    c: ['temperatura', 0], '°c': ['temperatura', 0], celsius: ['temperatura', 0],
    f: ['temperatura', 0], '°f': ['temperatura', 0], fahrenheit: ['temperatura', 0],
    k: ['temperatura', 0], kelvin: ['temperatura', 0],
};

function toCelsius(v, u) {
    u = u.replace('°', '');
    return u.startsWith('f') ? (v - 32) * 5 / 9 : u.startsWith('k') ? v - 273.15 : v;
}

function fromCelsius(v, u) {
    u = u.replace('°', '');
    return u.startsWith('f') ? v * 9 / 5 + 32 : u.startsWith('k') ? v + 273.15 : v;
}

const parseNum = s => Number(String(s).replace(/\./g, (m, i, all) => (all.includes(',') ? '' : m)).replace(',', '.'));

function formatNum(n) {
    if (!Number.isFinite(n))
        return null;
    const r = Math.abs(n) >= 1e15 || (Math.abs(n) < 1e-6 && n !== 0) ? n.toExponential(6) : Number(n.toPrecision(12));
    return typeof r === 'string' ? r.replace('.', ',') : r.toLocaleString('pt-BR', {maximumFractionDigits: 6});
}

function convert(query) {
    // "2h30 em minutos"
    let m = fold(query).match(/^(\d+)\s*h\s*(\d+)\s*(?:min)?\s+(?:em|para|in|to)\s+([a-z°/]+)$/);
    if (m) {
        const secs = Number(m[1]) * 3600 + Number(m[2]) * 60;
        const to = UNITS[m[3]];
        if (to?.[0] === 'tempo')
            return {value: secs / to[1], unit: m[3]};
    }
    m = fold(query).replace(/\s+/g, ' ').match(/^(-?[\d.,]+)\s*([a-z°/]+)\s+(?:em|para|in|to)\s+([a-z°/]+)$/);
    if (!m)
        return null;
    const [, num, from, to] = m;
    const a = UNITS[from], b = UNITS[to];
    if (!a || !b || a[0] !== b[0])
        return null;
    const v = parseNum(num);
    if (a[0] === 'temperatura')
        return {value: fromCelsius(toCelsius(v, from), to), unit: to.replace('°', '').toUpperCase()};
    return {value: v * a[1] / b[1], unit: to};
}

// Avaliador de contas (sem eval): + - * / ^ %, parênteses, "15% de 340".
function calculate(query) {
    let s = fold(query).trim();
    if (!/\d/.test(s) || !/[-+*/x×÷^%()]|de |of /.test(s))
        return null;
    let m = s.match(/^([\d.,]+)\s*%\s*(?:de|of)\s*([\d.,]+)$/);
    if (m)
        return parseNum(m[1]) / 100 * parseNum(m[2]);
    // Número brasileiro: "1.234,5" → 1234.5 (com vírgula, o ponto é de milhar).
    if (s.includes(','))
        s = s.replace(/(\d)\.(?=\d{3}\b)/g, '$1').replace(/,/g, '.');
    s = s.replace(/×|x/g, '*').replace(/÷/g, '/').replace(/\s+/g, '');
    if (!/^[\d.+\-*/^%()]+$/.test(s))
        return null;
    let i = 0;
    const peek = () => s[i];
    const num = () => {
        const st = i;
        while (i < s.length && /[\d.]/.test(s[i]))
            i++;
        if (st === i)
            throw new Error('número');
        return Number(s.slice(st, i));
    };
    const factor = () => {
        if (peek() === '-') {
            i++;
            return -factor();
        }
        if (peek() === '+') {
            i++;
            return factor();
        }
        let v;
        if (peek() === '(') {
            i++;
            v = expr();
            if (s[i++] !== ')')
                throw new Error('parêntese');
        } else {
            v = num();
        }
        if (peek() === '%') {
            i++;
            v /= 100;
        }
        if (peek() === '^') {
            i++;
            v **= factor();
        }
        return v;
    };
    const term = () => {
        let v = factor();
        while (peek() === '*' || peek() === '/') {
            const op = s[i++];
            v = op === '*' ? v * factor() : v / factor();
        }
        return v;
    };
    // "340 + 15%" soma 15% de 340 (como nas calculadoras).
    const expr = () => {
        let v = term();
        while (peek() === '+' || peek() === '-') {
            const op = s[i++];
            const st = i;
            let w = term();
            if (s[i - 1] === '%' && /^[\d.]+%$/.test(s.slice(st, i)))
                w = v * w;
            v = op === '+' ? v + w : v - w;
        }
        return v;
    };
    try {
        const v = expr();
        return i === s.length && Number.isFinite(v) ? v : null;
    } catch (_e) {
        return null;
    }
}

// Markdown simples da IA → marcação do GNOME (negrito, código).
function mdToMarkup(md) {
    let out = esc(md);
    out = out.replace(/```[a-z]*\n([\s\S]*?)```/g, (_m, code) => `<tt>${code.replace(/\n$/, '')}</tt>`);
    out = out.replace(/`([^`\n]+)`/g, '<tt>$1</tt>');
    out = out.replace(/\*\*([^*\n]+)\*\*/g, '<b>$1</b>');
    out = out.replace(/^#{1,4}\s*(.+)$/gm, '<b>$1</b>');
    return out;
}

const WEB = [
    {key: 'g', name: 'Google', url: 'https://www.google.com/search?q={q}', icon: 'web-browser-symbolic'},
    {key: 'yt', name: 'YouTube', url: 'https://www.youtube.com/results?search_query={q}', icon: 'video-x-generic-symbolic'},
    {key: 'gh', name: 'GitHub', url: 'https://github.com/search?q={q}', icon: 'system-software-install-symbolic'},
    {key: 'w', name: 'Wikipédia', url: 'https://pt.wikipedia.org/w/index.php?search={q}', icon: 'accessories-dictionary-symbolic'},
    {key: 'm', name: 'Google Maps', url: 'https://www.google.com/maps/search/{q}', icon: 'mark-location-symbolic'},
    {key: 'tr', name: 'Google Tradutor', url: 'https://translate.google.com/?sl=auto&tl=pt&text={q}', icon: 'preferences-desktop-locale-symbolic'},
];

// ---- Ícones (Lucide, ISC) ----------------------------------------------------
// SVGs já coloridos em icons/ (gerados por scripts/gerar-icones.py). O core.js
// roda de uma cópia em /run, então o caminho é o da extensão instalada.
const ICON_DIR = GLib.build_filenamev([GLib.get_user_data_dir(), 'gnome-shell', 'extensions', 'clippit-corretor@clippit', 'icons']);

const _lucideCache = new Map();
function lucide(name, color = 'g') {
    const chave = `${name}-${color}`;
    if (_lucideCache.has(chave))
        return _lucideCache.get(chave);
    const path = GLib.build_filenamev([ICON_DIR, `${chave}.svg`]);
    let icone = GLib.file_test(path, GLib.FileTest.EXISTS) ? new Gio.FileIcon({file: Gio.File.new_for_path(path)}) : null;
    if (!icone && color === 'acc') {
        // Poucos ícones têm a versão azul pronta: os outros ganham a cor de destaque no lugar do cinza.
        try {
            const [ok, bytes] = GLib.file_get_contents(GLib.build_filenamev([ICON_DIR, `${name}-g.svg`]));
            if (ok) {
                const svg = new TextDecoder().decode(bytes).replace(/#a1a1aa/gi, C.accent);
                icone = new Gio.BytesIcon({bytes: GLib.Bytes.new(new TextEncoder().encode(svg))});
            }
        } catch (_e) {
            icone = null;
        }
    }
    _lucideCache.set(chave, icone);
    return icone;
}

// Ícone do tema (nome antigo) → [ícone Lucide, cor do quadradinho].
const ICON_MAP = {
    'edit-paste-symbolic': ['clipboard-list', '#f97316'], 'starred-symbolic': ['sparkles', '#3b82f6'],
    'input-gaming-symbolic': ['gamepad-2', '#22c55e'], 'preferences-system-symbolic': ['settings', '#6b7280'],
    'org.gnome.Settings-symbolic': ['sliders-horizontal', '#6b7280'], 'system-lock-screen-symbolic': ['lock', '#64748b'],
    'weather-clear-night-symbolic': ['moon', '#4f46e5'], 'system-reboot-symbolic': ['rotate-cw', '#f59e0b'],
    'system-shutdown-symbolic': ['power', '#ef4444'], 'system-log-out-symbolic': ['log-out', '#ef4444'],
    'user-trash-full-symbolic': ['trash-2', '#ef4444'], 'tools-check-spelling-symbolic': ['spell-check', '#14b8a6'],
    'user-available-symbolic': ['messages-square', '#3b82f6'], 'insert-text-symbolic': ['text-cursor-input', '#06b6d4'],
    'face-smile-symbolic': ['smile', '#eab308'], 'edit-select-all-symbolic': ['wand-sparkles', '#0ea5e9'],
    'network-wireless-symbolic': ['wifi', '#3b82f6'], 'bluetooth-active-symbolic': ['bluetooth', '#2563eb'],
    'notifications-disabled-symbolic': ['bell-off', '#ef4444'], 'audio-volume-muted-symbolic': ['volume-x', '#64748b'],
    'audio-volume-high-symbolic': ['volume-2', '#10b981'], 'audio-volume-low-symbolic': ['volume-1', '#10b981'],
    'display-brightness-symbolic': ['sun', '#f59e0b'], 'alarm-symbolic': ['alarm-clock', '#f97316'],
    'view-dual-symbolic': ['panel-left', '#0ea5e9'], 'window-maximize-symbolic': ['maximize-2', '#0ea5e9'],
    'window-restore-symbolic': ['minimize-2', '#0ea5e9'], 'focus-windows-symbolic': ['square-dashed', '#0ea5e9'],
    'video-display-symbolic': ['monitor', '#0ea5e9'], 'view-fullscreen-symbolic': ['fullscreen', '#0ea5e9'],
    'window-minimize-symbolic': ['arrow-down-to-line', '#0ea5e9'], 'window-close-symbolic': ['square-x', '#ef4444'],
    'web-browser-symbolic': ['globe', '#3b82f6'], 'video-x-generic-symbolic': ['youtube', '#ef4444'],
    'system-software-install-symbolic': ['github', '#374151'], 'accessories-dictionary-symbolic': ['book-open', '#6b7280'],
    'mark-location-symbolic': ['map-pin', '#22c55e'], 'preferences-desktop-locale-symbolic': ['languages', '#0ea5e9'],
    'accessories-calculator-symbolic': ['calculator', '#f59e0b'], 'document-edit-symbolic': ['pencil', '#6b7280'],
    'list-add-symbolic': ['plus', '#22c55e'], 'text-x-generic-symbolic': ['file-text', '#6b7280'],
    'view-pin-symbolic': ['pin', '#3b82f6'], 'edit-clear-symbolic': ['eraser', '#6b7280'],
    'format-text-bold-symbolic': ['case-upper', '#6b7280'], 'format-text-plaintext-symbolic': ['case-lower', '#6b7280'],
    'format-justify-fill-symbolic': ['wrap-text', '#6b7280'], 'format-justify-left-symbolic': ['wrap-text', '#6b7280'],
    'text-x-script-symbolic': ['braces', '#6b7280'], 'view-list-bullet-symbolic': ['list', '#0ea5e9'],
    'help-about-symbolic': ['circle-help', '#0ea5e9'], 'mail-reply-sender-symbolic': ['reply', '#0ea5e9'],
    'image-x-generic-symbolic': ['image', '#6b7280'], 'application-x-executable-symbolic': ['app-window', '#6b7280'],
    'system-run-symbolic': ['terminal', '#6b7280'], 'edit-find-symbolic': ['search', '#6b7280'],
    'camera-photo-symbolic': ['camera', '#6b7280'],
};
// Alguns itens pedem um ícone próprio (o nome do tema se repete).
const ICON_BY_ID = {
    'ctl:dark': ['sun-moon', '#4f46e5'], 'win:right': ['panel-right', '#0ea5e9'], 'calc': ['calculator', '#f59e0b'],
    'cmd:clippit': ['settings', '#6b7280'], 'timer': ['alarm-clock', '#f97316'],
};

// Ícone de vidro (padrão): fundo translúcido, borda fina e o desenho em branco
// suave. A cor do mapa fica só como referência; o visual é o mesmo em tudo.
function iconTile(name, _color, size = 24) {
    const tile = new St.Bin({
        style: `width: ${size}px; height: ${size}px; border-radius: ${size > 30 ? T.r3 : T.r2};
            background-color: rgba(255,255,255,0.07); border: 1px solid rgba(255,255,255,0.10);`,
        y_align: Clutter.ActorAlign.CENTER,
    });
    const gicon = lucide(name, 'w');
    if (gicon)
        tile.set_child(new St.Icon({gicon, icon_size: Math.round(size * 0.58), opacity: 215,
            x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER}));
    return tile;
}

// ---- Caixa rolável que não espreme o conteúdo --------------------------------
// A rolagem do GNOME 46 usa a altura MÍNIMA do conteúdo; textos que quebram
// linha têm mínima menor que a real, e os blocos ficavam espremidos. Esta caixa
// responde a altura real nos dois casos, calculada na hora (nunca um número
// fixo: fixar altura mínima nos filhos derrubou o GNOME em 26/11, porque o
// aviso "natural < minimum" do ClutterBoxLayout aborta a sessão).
// O nome do tipo muda a cada carga porque o core.js é recarregado sem reiniciar.
const FullHeightBox = GObject.registerClass({GTypeName: `ClippitFullHeightBox${Date.now()}`},
    class FullHeightBox extends St.BoxLayout {
        _init(params = {}) {
            super._init(compat.boxProps(params));
        }
        vfunc_get_preferred_height(forWidth) {
            const [, nat] = super.vfunc_get_preferred_height(forWidth);
            return [nat, nat];
        }
    });

// ---- Rolagem suave ----------------------------------------------------------
// A roda do mouse anda aos saltos; aqui cada passo desliza (touchpad continua
// como já era, porque já é contínuo).
function smoothStep(adj, dy, holder) {
    if (!adj)
        return;
    const max = Math.max(adj.lower, adj.upper - adj.page_size);
    const step = Math.max(56, Math.min(160, adj.page_size * 0.2));
    const from = holder._smoothTarget ?? adj.value;
    const target = Math.max(adj.lower, Math.min(max, from + dy * step));
    holder._smoothTarget = target;
    adj.remove_transition?.('value');
    adj.ease(target, {
        duration: 180, mode: Clutter.AnimationMode.EASE_OUT_CUBIC,
        onStopped: () => {
            holder._smoothTarget = null;
        },
    });
}

function smoothScroll(view, getAdj) {
    view.connect('scroll-event', (_a, ev) => {
        const dir = ev.get_scroll_direction();
        let dy = dir === Clutter.ScrollDirection.DOWN ? 1 : dir === Clutter.ScrollDirection.UP ? -1 : 0;
        if (dir === Clutter.ScrollDirection.SMOOTH) {
            if (ev.get_scroll_source?.() === Clutter.ScrollSource.FINGER)
                return Clutter.EVENT_PROPAGATE; // touchpad: já é suave
            dy = ev.get_scroll_delta()[1];
            if (!dy)
                return Clutter.EVENT_PROPAGATE;
        }
        if (!dy)
            return Clutter.EVENT_PROPAGATE;
        smoothStep(getAdj(), dy, view);
        return Clutter.EVENT_STOP;
    });
}

// ---- Snippets: textos prontos chamados por ;gatilho -----------------------
const SNIPPETS_FILE = GLib.build_filenamev([GLib.get_user_config_dir(), 'clippit', 'snippets.json']);
let _snipCache = {stamp: null, items: []};

function loadSnippets() {
    try {
        const info = Gio.File.new_for_path(SNIPPETS_FILE).query_info('time::modified', Gio.FileQueryInfoFlags.NONE, null);
        const stamp = info.get_attribute_uint64('time::modified');
        if (stamp !== _snipCache.stamp) {
            const items = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(SNIPPETS_FILE)[1]));
            _snipCache = {stamp, items: Array.isArray(items) ? items.filter(x => x.gatilho && x.texto) : []};
        }
    } catch (_e) {
        _snipCache = {stamp: null, items: []};
    }
    return _snipCache.items;
}

function saveSnippets(items) {
    GLib.mkdir_with_parents(GLib.path_get_dirname(SNIPPETS_FILE), 0o700);
    GLib.file_set_contents(SNIPPETS_FILE, JSON.stringify(items, null, 2));
}

function clipboardText(type = St.ClipboardType.CLIPBOARD) {
    return new Promise(resolve => St.Clipboard.get_default().get_text(type, (_c, t) => resolve(t ?? '')));
}

// {data} {hora} {area} (o que está copiado)
async function expandSnippet(text) {
    const now = GLib.DateTime.new_now_local();
    let out = text.replaceAll('{data}', now.format('%d/%m/%Y')).replaceAll('{hora}', now.format('%H:%M'));
    if (out.includes('{area}'))
        out = out.replaceAll('{area}', await clipboardText());
    return out;
}

// Marca a próxima troca de dono do clipboard como colagem do próprio Clippit (contrato C1): o
// daemon não grava de novo o que o Clippit acabou de colar. Vale para UMA troca só (a primeira em até
// 1,5 s): uma cópia de verdade do usuário logo depois não é marcada. Só as colagens (`pasteViaClipboard`,
// `_pasteAll`) marcam: copiar uma resposta, um emoji ou um resultado de conta continua indo para o histórico.
let _copiaPropriaAte = 0;
let _copiaSegredoAte = 0;
let _ultimoSegredoClipboard = null;
let _limparSegredoId = 0;

function marcarCopiaPropria() {
    _copiaPropriaAte = Date.now() + 1500;
}
function marcarCopiaSegredo() {
    _copiaPropriaAte = Date.now() + 1500;
    _copiaSegredoAte = Date.now() + 1500;
}

function consumirMarcasCopia(agora = Date.now()) {
    const proprio = agora < _copiaPropriaAte;
    const segredo = agora < _copiaSegredoAte;
    _copiaPropriaAte = 0;
    _copiaSegredoAte = 0;
    return {proprio, segredo};
}

function agendarLimparSegredoClipboard(texto, prazoS = null) {
    const prazo = prazoS ?? Number(confValue('cofre_limpar_copia_s', 30));
    if (!prazo || prazo <= 0 || !texto)
        return;
    if (_limparSegredoId) {
        GLib.source_remove(_limparSegredoId);
        _limparSegredoId = 0;
    }
    _ultimoSegredoClipboard = texto;
    _limparSegredoId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, prazo, () => {
        _limparSegredoId = 0;
        St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_c, atual) => {
            if (cofreDeveLimparClipboard(atual, _ultimoSegredoClipboard, prazo)) {
                marcarCopiaPropria();
                St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, '');
            }
            _ultimoSegredoClipboard = null;
        });
        return GLib.SOURCE_REMOVE;
    });
}

function copiaEhPropria(agora = Date.now()) {
    const propria = agora < _copiaPropriaAte;
    _copiaPropriaAte = 0;
    return propria;
}

// Fila de colagem (só na memória; não vai para o disco).
const FilaColagem = {items: [], coleta: false, _ultimoTexto: ''};

function filaAlternarModo() {
    FilaColagem.coleta = !FilaColagem.coleta;
    Main.notify('Clippit', FilaColagem.coleta ? 'Modo coleta ligado — cada cópia entra na fila'
        : 'Modo coleta desligado');
}

async function filaColarProximo(lancador) {
    const h = FilaColagem.items[0];
    if (!h) {
        Main.notify('Clippit', 'Fila vazia');
        return;
    }
    try {
        if (h.coletado || h.id == null)
            await pasteViaClipboard(h.texto);
        else {
            marcarCopiaPropria();
            await runProcess([BUSCA_CMD, 'copiar', String(h.id)], null, 5);
        }
    } catch (e) {
        Main.notify('Clippit', `Não consegui copiar: ${e.message}`);
        return;
    }
    if (lancador?._panel) {
        lancador._consumed = true;
        lancador._close();
    }
    const win = lancador?._prevWin ?? global.display.focus_window;
    if (win && global.display.focus_window !== win)
        win.activate(global.get_current_time());
    if (!h.coletado && h.id != null) {
        await sleep(250);
        _vkb ??= Clutter.get_default_backend().get_default_seat().create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const key = (kv, down) => _vkb.notify_keyval(GLib.get_monotonic_time(), kv,
            down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
        key(Clutter.KEY_Control_L, true);
        key(Clutter.KEY_v, true);
        key(Clutter.KEY_v, false);
        key(Clutter.KEY_Control_L, false);
    }
    FilaColagem.items = filaRemover(FilaColagem.items, 0);
    const n = FilaColagem.items.length;
    Main.notify('Clippit', n ? `Colado. Faltam ${n} na fila` : 'Colado. Fila vazia');
    if (lancador?._panel && lancador._view === 'fila')
        lancador._refresh();
}

// Cola um texto onde está o cursor, como Ctrl+V (e devolve o que estava copiado).
let _vkb = null;
async function pasteViaClipboard(text, restore = true, opts = null) {
    const segredo = !!opts?.segredo;
    const marcar = () => (segredo ? marcarCopiaSegredo() : marcarCopiaPropria());
    const old = restore ? await clipboardText() : null;
    marcar();
    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
    await sleep(60);
    _vkb ??= Clutter.get_default_backend().get_default_seat().create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const key = (kv, down) => _vkb.notify_keyval(GLib.get_monotonic_time(), kv,
        down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
    key(Clutter.KEY_Control_L, true);
    key(Clutter.KEY_v, true);
    key(Clutter.KEY_v, false);
    key(Clutter.KEY_Control_L, false);
    if (old != null && restore) {
        await sleep(900);
        marcar();
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, old);
    }
}

// @ditado:begin (scripts/test-ditado.mjs)
const DITADO_MAX_S = 90;

function ditadoDirAnexos() {
    return GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'anexos']);
}

function ditadoCaminhoNovo() {
    const dir = ditadoDirAnexos();
    GLib.mkdir_with_parents(dir, 0o700);
    return GLib.build_filenamev([dir, `voz-${Date.now()}.wav`]);
}

function ditadoProtegerArquivo(caminho) {
    try {
        Gio.File.new_for_path(caminho).set_attribute_uint32('unix::mode', 0o600,
            Gio.FileQueryInfoFlags.NONE, null);
    } catch (_e) {}
}

// Para o pw-record sem deixar o ditado preso: SIGINT fecha o arquivo direito e, se o gravador não sair em
// `esperaMs`, é encerrado à força (e a espera depois disso também tem prazo).
async function ditadoPararGravador(proc, esperaMs = 3000) {
    try {
        proc.send_signal(2);
        const saiu = await Promise.race([
            new Promise(r => proc.wait_async(null, () => r(true))),
            sleep(esperaMs).then(() => false),
        ]);
        if (!saiu) {
            console.log(`${TAG} ditado: o gravador não obedeceu ao SIGINT; encerrado à força`);
            proc.force_exit();
            await Promise.race([
                new Promise(r => proc.wait_async(null, () => r())),
                sleep(Math.min(esperaMs, 1000)),
            ]);
        }
    } catch (_e) {}
}

function ditadoAtivoGlobal() {
    return confOn('ditado_global', false);
}

function ditadoModoResolvido(forcarIa) {
    if (forcarIa)
        return 'ia';
    const m = String(confValue('ditado_modo', 'texto')).trim().toLowerCase();
    return m === 'ia' ? 'ia' : 'texto';
}

function ditadoLimparAtivo() {
    return confOn('ditado_limpar', false);
}

function ditadoEspacoAntes(texto, pos) {
    return pos > 0 && !/\s$/.test(texto.slice(0, pos)) ? ' ' : '';
}

function ditadoRotuloAtalho(id) {
    const accel = keyOf(id);
    return accel === 'desligado' ? '—' : keyLabel(id, '+');
}
// @ditado:end

// Ditado global (atalho de sistema): grava, transcreve e cola ou manda para o chat.
class DitadoGlobal {
    constructor(corretor, lancador) {
        this._c = corretor;
        this._l = lancador;
        this._grabs = new Map();
        this._rec = null;
        this._busy = false;
        this._desligado = false;
        this._watchIds = [];
    }

    enable() {
        const cur = {}, warned = {};
        const atalhos = () => {
            const list = [['ditado_global', false]];
            if (ditadoAtivoGlobal() && keyOf('ditar_ia') !== 'desligado')
                list.push(['ditar_ia', true]);
            return list;
        };
        const apply = () => {
            if (!this._c._im)
                return GLib.SOURCE_REMOVE;
            if (!ditadoAtivoGlobal() && this._rec)
                void this._cancelar(true);
            for (const [id, forcaIa] of atalhos()) {
                const want = ditadoAtivoGlobal() ? keyOf(id) : 'desligado';
                if (cur[id] === want)
                    continue;
                if (cur[id] && cur[id] !== 'desligado')
                    this._setKey(cur[id], false, undefined, id);
                const fn = () => this._onAtalho(forcaIa ? 'ia' : undefined, id);
                if (want !== 'desligado' && !this._setKey(want, true, fn, id, warned[id] === want)) {
                    warned[id] = want;
                    cur[id] = undefined;
                    continue;
                }
                cur[id] = want;
            }
            for (const id of Object.keys(cur)) {
                if (atalhos().some(([a]) => a === id))
                    continue;
                if (cur[id] && cur[id] !== 'desligado')
                    this._setKey(cur[id], false, undefined, id);
                delete cur[id];
            }
            return GLib.SOURCE_CONTINUE;
        };
        apply();
        this._watchIds.push(GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 2, apply));
    }

    disable() {
        this._desligado = true; // quem ainda estiver esperando (gravador, transcrição) para por aqui
        for (const id of this._watchIds)
            GLib.source_remove(id);
        this._watchIds = [];
        void this._cancelar(true);
        for (const accel of [...this._grabs.keys()])
            this._setKey(accel, false);
        if (this._accelId) {
            global.display.disconnect(this._accelId);
            this._accelId = 0;
        }
    }

    _setKey(accel, want, fn, id = null, quiet = false) {
        return setGrab(this, '_grabs', accel, want, fn, id, 'ditado: ', quiet);
    }

    _grabEsc(want) {
        this._setKey('Escape', want, () => this._cancelar(false), 'ditado-esc');
    }

    async _onAtalho(forcaModo, atalhoId = 'ditado_global') {
        if (this._busy)
            return;
        if (this._rec)
            return this._parar(true, forcaModo);
        return this._iniciar(atalhoId);
    }

    async _iniciar(atalhoId) {
        if (this._rec)
            return;
        const path = ditadoCaminhoNovo();
        let proc;
        try {
            proc = Gio.Subprocess.new(['pw-record', '--rate', '16000', '--channels', '1', '--format', 's16', path],
                Gio.SubprocessFlags.STDERR_SILENCE);
        } catch (e) {
            Main.notify('Clippit', `Ditado: não consegui usar o microfone (${e.message}).`);
            return;
        }
        ditadoProtegerArquivo(path);
        const rec = this._rec = {proc, path, t0: GLib.get_monotonic_time(), atalhoId};
        Indicador?.definir?.('ditando', true);
        this._grabEsc(true);
        Main.notify('Clippit',
            `Ouvindo… fale e aperte ${ditadoRotuloAtalho(atalhoId)} para terminar ou Esc para cancelar.`);
        rec.tick = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
            if (this._rec !== rec)
                return GLib.SOURCE_REMOVE;
            const secs = Math.floor((GLib.get_monotonic_time() - rec.t0) / 1e6);
            if (secs >= DITADO_MAX_S) {
                this._parar(true);
                return GLib.SOURCE_REMOVE;
            }
            return GLib.SOURCE_CONTINUE;
        });
    }

    async _cancelar(silencioso) {
        await this._parar(false, undefined, silencioso);
    }

    async _parar(transcrever, forcaModo, silencioso = false) {
        const rec = this._rec;
        if (!rec)
            return;
        this._rec = null;
        Indicador?.definir?.('ditando', false);
        this._grabEsc(false);
        if (rec.tick)
            GLib.source_remove(rec.tick);
        await ditadoPararGravador(rec.proc);
        ditadoProtegerArquivo(rec.path);
        if (!transcrever || this._desligado) {
            GLib.unlink(rec.path);
            console.log(`${TAG} ditado: cancelado`);
            if (!silencioso && !this._desligado)
                Main.notify('Clippit', 'Ditado cancelado.');
            return;
        }
        if (this._busy) {
            GLib.unlink(rec.path);
            return;
        }
        this._busy = true;
        if (!silencioso)
            Main.notify('Clippit', 'Transcrevendo…');
        let text;
        try {
            text = (await runProcess([CORRECTOR_CMD, '--transcrever', rec.path], null, 180)).trim();
        } catch (e) {
            Main.notify('Clippit', `Ditado: ${e.message.replace(/^.*?:\s*/, '')}`);
            return;
        } finally {
            GLib.unlink(rec.path);
            this._busy = false;
        }
        if (this._desligado)
            return;
        if (!text) {
            Main.notify('Clippit', `Não entendi nada. Tente de novo (${ditadoRotuloAtalho(rec.atalhoId)}).`);
            return;
        }
        if (ditadoLimparAtivo()) {
            try {
                const limpo = (await runProcess([CORRECTOR_CMD, '--limpar-ditado'], text, 35)).trim();
                if (limpo)
                    text = limpo;
            } catch (_e) {}
            if (this._desligado)
                return;
        }
        const modo = ditadoModoResolvido(forcaModo === 'ia');
        if (modo === 'ia') {
            if (!aiOn('chat')) {
                aiOffNotice('O chat com a IA');
                return;
            }
            // Com o chat já aberto, toggleView fecharia o lançador: só abre quando preciso.
            if (!(this._l._panel && this._l._grab && this._l._view === 'ia'))
                this._l.toggleView('ia');
            await sleep(300);
            if (this._desligado || !this._l._panel) {
                if (!this._desligado)
                    Main.notify('Clippit', 'Não consegui abrir o chat da IA.');
                return;
            }
            console.log(`${TAG} ditado: enviado para a IA (${text.length} caracteres)`);
            await this._l._send(text);
            return;
        }
        try {
            await pasteViaClipboard(text);
            console.log(`${TAG} ditado: texto colado (${text.length} caracteres)`);
            if (!silencioso)
                Main.notify('Clippit', 'Texto ditado colado.');
        } catch (e) {
            Main.notify('Clippit', `Não consegui colar: ${e.message}`);
        }
    }
}

// ---- Transformações de texto (área de transferência e Alt+A) ----------------
const TEXT_TRANSFORMS = [
    {id: 'maiusculas', title: 'MAIÚSCULAS', icon: 'format-text-bold-symbolic', fn: t => t.toLocaleUpperCase('pt-BR')},
    {id: 'minusculas', title: 'minúsculas', icon: 'format-text-plaintext-symbolic', fn: t => t.toLocaleLowerCase('pt-BR')},
    {id: 'titulo', title: 'Iniciais Maiúsculas', icon: 'format-text-plaintext-symbolic',
        fn: t => t.toLocaleLowerCase('pt-BR').replace(/(^|[\s(\["'])(\p{L})/gu, (_m, a, b) => a + b.toLocaleUpperCase('pt-BR'))},
    {id: 'linha', title: 'Uma linha só (sem quebras)', icon: 'format-justify-fill-symbolic', fn: t => t.replace(/\s+/g, ' ').trim()},
    {id: 'limpar', title: 'Sem espaços sobrando', icon: 'edit-clear-symbolic',
        fn: t => t.split('\n').map(l => l.replace(/[ \t]+/g, ' ').trim()).join('\n').replace(/\n{3,}/g, '\n\n').trim()},
    {id: 'json', title: 'Formatar JSON', icon: 'text-x-script-symbolic', fn: t => JSON.stringify(JSON.parse(t), null, 2)},
    {id: 'links', title: 'Extrair links', icon: 'web-browser-symbolic',
        fn: t => [...new Set(t.match(/https?:\/\/[^\s<>"')\]]+/g) ?? [])].join('\n') || (() => {
            throw new Error('nenhum link');
        })()},
    {id: 'numeros', title: 'Só os números', icon: 'accessories-calculator-symbolic',
        fn: t => t.replace(/\D+/g, '') || (() => {
            throw new Error('nenhum número');
        })()},
    {id: 'corrigir', title: 'Corrigir o texto', icon: 'tools-check-spelling-symbolic', ai: 'corrigir'},
    {id: 'traduzir', title: 'Traduzir (pt ↔ en)', icon: 'preferences-desktop-locale-symbolic', ai: 'traduzir'},
    {id: 'resumir', title: 'Resumir', icon: 'view-list-bullet-symbolic', ai: 'resumir'},
];

async function runTransform(tf, text) {
    if (tf.ai) {
        const out = await runProcess([CORRECTOR_CMD, '--transformar'], JSON.stringify({acao: tf.ai, texto: text}), 240);
        return out.trim();
    }
    return tf.fn(text);
}

const LETTERS = 'ABCDEF';

// Os mais usados ganham no desempate (:coração → ❤️, :ok → 👍).
const POPULAR_EMOJI = ['❤️', '👍', '🔥', '✅', '😂', '🙏', '😊', '🎉', '👀', '💯', '😍', '🤔', '😅', '👏', '🚀', '✨', '😭', '🥲', '😎', '👌', '✔️', '⚠️', '❌', '⭐'];

// Ações do Alt+A sobre o texto selecionado.
const TEXT_ACTIONS = [
    {acao: 'resumir', title: 'Resumir', icon: 'view-list-bullet-symbolic', words: ['resumo', 'summary']},
    {acao: 'traduzir', title: 'Traduzir (pt ↔ en)', icon: 'preferences-desktop-locale-symbolic', words: ['tradução', 'translate', 'ingles']},
    {acao: 'explicar', title: 'Explicar', icon: 'help-about-symbolic', words: ['o que é', 'explain']},
    {acao: 'corrigir', title: 'Corrigir', icon: 'tools-check-spelling-symbolic', words: ['ortografia', 'erros']},
    {acao: 'formal', title: 'Deixar mais formal', icon: 'format-text-bold-symbolic', words: ['profissional']},
    {acao: 'casual', title: 'Deixar mais casual', icon: 'face-smile-symbolic', words: ['informal', 'leve']},
    {acao: 'curto', title: 'Deixar mais curto', icon: 'format-justify-left-symbolic', words: ['resumir', 'enxugar']},
    {acao: 'responder', title: 'Escrever uma resposta', icon: 'mail-reply-sender-symbolic', words: ['responder', 'reply']},
    {acao: 'perguntar', title: 'Perguntar à IA sobre o texto', icon: 'starred-symbolic', words: ['chat', 'ia']},
];

// Um só mouse virtual para a extensão toda. Ao carregar, solta qualquer botão
// que tenha ficado preso (versão antiga repetia só o "apertar").
let _vptr = null;
function virtualPointer() {
    _vptr ??= Clutter.get_default_backend().get_default_seat().create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    return _vptr;
}

// ---- Índice dos apps do lançador ---------------------------------------------------------------------------------------
// Lê do GNOME o que dá para abrir (apps, painéis de Configurações e ações dos apps, como "Nova janela anônima") e monta as
// entradas da busca (buscaEntrada, mais acima). Fica na memória e só é refeito quando o GNOME avisa que a lista de apps
// instalados mudou: digitar nunca relê .desktop.
function buscaDescreverApp(info) {
    // O nome sem tradução (Name, não o localizado) também vale: quem digita "files" acha o "Arquivos".
    const texto = chave => {
        try {
            return info.get_string?.(chave) ?? '';
        } catch (_e) {
            return '';
        }
    };
    const lista = chave => {
        try {
            return info.get_string_list?.(chave) ?? [];
        } catch (_e) {
            return [];
        }
    };
    return {
        id: info.get_id() ?? '',
        nome: info.get_name() ?? '', nomeOriginal: texto('Name'),
        generico: info.get_generic_name?.() ?? '', genericoOriginal: texto('GenericName'),
        palavras: [...(info.get_keywords?.() ?? []), ...lista('Keywords')],
        descricao: info.get_description?.() ?? '', descricaoOriginal: texto('Comment'),
        categorias: info.get_categories?.() ?? '',
        executavel: info.get_executable?.() ?? '', comando: info.get_commandline?.() ?? '',
    };
}

class IndiceDeApps {
    constructor() {
        this._entradas = null;
        this._infos = new Map();
        this._apps = [];
        this._sinal = 0;
        this._ocioso = 0;
    }

    ligar() {
        try {
            this._sinal = Shell.AppSystem.get_default().connect('installed-changed', () => {
                this._entradas = null; // refeito na próxima busca; o aviso costuma vir em rajada
            });
        } catch (e) {
            console.log(`${TAG} índice de apps: sem aviso de instalação (${e.message})`);
        }
        // Monta com o GNOME já calmo, para a primeira abertura do lançador não pagar por isso.
        this._ocioso = GLib.timeout_add_seconds(GLib.PRIORITY_LOW, 4, () => {
            this._ocioso = 0;
            this.entradas();
            return GLib.SOURCE_REMOVE;
        });
    }

    desligar() {
        if (this._sinal) {
            Shell.AppSystem.get_default().disconnect(this._sinal);
            this._sinal = 0;
        }
        if (this._ocioso) {
            GLib.source_remove(this._ocioso);
            this._ocioso = 0;
        }
        this._entradas = null;
        this._infos.clear();
        this._apps = [];
    }

    // Os apps que aparecem no menu de aplicativos (Gio.AppInfo).
    apps() {
        this.entradas();
        return this._apps;
    }

    // O Gio.AppInfo de um id de .desktop (app, painel de Configurações ou dono de uma ação).
    info(id) {
        this.entradas();
        return this._infos.get(id) ?? null;
    }

    entradas() {
        if (this._entradas)
            return this._entradas;
        const entradas = [];
        const infos = new Map();
        const apps = [];
        for (const info of Shell.AppSystem.get_default().get_installed()) {
            try {
                const d = buscaDescreverApp(info);
                if (!d.id)
                    continue;
                if (info.should_show()) {
                    apps.push(info);
                    infos.set(d.id, info);
                    entradas.push(buscaEntrada({tipo: 'app', ...d}));
                    for (const acao of info.list_actions?.() ?? []) {
                        const nome = info.get_action_name(acao) ?? '';
                        if (nome)
                            entradas.push(buscaEntrada({tipo: 'acao', id: d.id, acao, nome, pai: {nome: d.nome, nomeOriginal: d.nomeOriginal}}));
                    }
                } else if (d.categorias.includes('X-GNOME-Settings-Panel')) {
                    // Wi-Fi, Bluetooth, Som…: escondidos do menu, mas é o que "wifi" ou "som" quer abrir.
                    infos.set(d.id, info);
                    entradas.push(buscaEntrada({tipo: 'config', ...d, painel: buscaPainelDe(d.comando)}));
                }
            } catch (e) {
                console.log(`${TAG} índice de apps: ignorei ${info.get_id?.()} (${e.message})`);
            }
        }
        this._entradas = entradas;
        this._infos = infos;
        this._apps = apps;
        return entradas;
    }
}

class Lancador {
    constructor(corretor) {
        this._c = corretor;
        this._grabs = new Map();
        this._indice = new IndiceDeApps();
        this._usage = this._loadUsage();
        // Vale para o lançador inteiro, não para cada abertura: uma ação do cofre ainda em andamento ao fechar e
        // reabrir continua ocupando a trava.
        this._cofreTrava = {ocupado: false};
    }

    enable() {
        // Destrava: se algum botão ficou apertado por um clique repetido antigo.
        // Os mouses virtuais de versões antigas são apagados pela coleta de
        // lixo, e o GNOME solta o que estava apertado neles.
        const vp = virtualPointer();
        for (const b of [1, 2, 3])
            vp.notify_button(GLib.get_monotonic_time(), b, Clutter.ButtonState.RELEASED);
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 200, () => {
            System.gc();
            return GLib.SOURCE_REMOVE;
        });
        this._indice.ligar();
        bindShortcuts(this, [['lancador', () => {
            if (this._panel && !this._grab)
                this._wake(); // estava solto: volta
            else if (this._panel)
                this._close();
            else
                this.open();
        }]]);
        // D-Bus: o atalho do Clippit (clippit-historico) pede para abrir uma tela.
        // A IA (clippit-correct) também usa: listar/mexer em janelas e tirar print.
        const iface = `<node><interface name="com.clippit.Lancador">
            <method name="Abrir"><arg type="s" direction="in" name="tela"/></method>
            <method name="Janelas"><arg type="s" direction="out" name="json"/></method>
            <method name="Janela"><arg type="s" direction="in" name="acao"/><arg type="s" direction="in" name="alvo"/>
                <arg type="s" direction="out" name="json"/></method>
            <method name="Print"><arg type="s" direction="in" name="onde"/><arg type="s" direction="in" name="caminho"/>
                <arg type="s" direction="out" name="resultado"/></method>
            <method name="AreaHash"><arg type="s" direction="out" name="sha256"/></method>
            <method name="Capturar"><arg type="s" direction="in" name="pasta"/><arg type="s" direction="out" name="json"/></method>
        </interface></node>`;
        this._dbus = Gio.DBusExportedObject.wrapJSObject(iface, {
            Abrir: tela => this.toggleView(['historico', 'ia', 'fila'].includes(tela) ? tela : 'root'),
            Janelas: () => JSON.stringify(this._listWindows()),
            Janela: (acao, alvo) => JSON.stringify(this._aiWindowOp(acao, alvo)),
            // Doutor do Clippit: só a impressão digital do que está copiado (nunca o texto),
            // para saber se o histórico está gravando — sem roubar o foco de ninguém.
            AreaHashAsync: (_p, inv) => {
                clipboardText().then(t => inv.return_value(new GLib.Variant('(s)',
                    [t ? GLib.compute_checksum_for_string(GLib.ChecksumType.SHA256, t, -1) : ''])))
                    .catch(() => inv.return_value(new GLib.Variant('(s)', [''])));
            },
            PrintAsync: ([onde, caminho], inv) => {
                this._aiPrint(onde, caminho).then(r => inv.return_value(new GLib.Variant('(s)', [r])))
                    .catch(e => inv.return_value(new GLib.Variant('(s)', [`erro: ${e.message}`])));
            },
            // Captura de tela (clippit-captura): uma foto por monitor para congelar a tela. Falha vira erro de
            // D-Bus de verdade, para o programa tentar o próximo jeito de capturar.
            CapturarAsync: ([pasta], inv) => {
                this._aiCapturar(pasta).then(json => inv.return_value(new GLib.Variant('(s)', [json])))
                    .catch(e => inv.return_dbus_error('org.freedesktop.DBus.Error.Failed', String(e?.message ?? e)));
            },
        });
        try {
            this._dbus.export(Gio.DBus.session, '/com/clippit/Lancador');
            this._nameId = Gio.bus_own_name_on_connection(Gio.DBus.session, 'com.clippit.Lancador',
                Gio.BusNameOwnerFlags.REPLACE | Gio.BusNameOwnerFlags.ALLOW_REPLACEMENT, null, null);
        } catch (e) {
            console.log(`${TAG} lançador: D-Bus indisponível (${e.message})`);
        }
        // Alt+I: abre direto na tela da IA (aperte de novo para fechar).
        bindShortcuts(this, [['ia', () => this.toggleView('ia')], ['emoji', () => this.toggleView('emoji')],
            ['snippets', () => this.toggleSnippets()],
            ['fila_modo', () => filaAlternarModo()],
            ['fila_proximo', () => filaColarProximo(this)],
            ['cofre', () => { if (confOn('cofre', true)) this.toggleView('cofre'); }]]);
        // Foto do lançador (só para conferir o visual): tela inicial e histórico.
        const probe6 = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest-foto']);
        if (GLib.file_test(probe6, GLib.FileTest.EXISTS)) {
            const out = new TextDecoder().decode(GLib.file_get_contents(probe6)[1]).trim();
            GLib.unlink(probe6);
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 600, () => {
                (async () => {
                    this._selfTesting = true;
                    const shot = async name => {
                        await sleep(700);
                        const [x, y] = this._panel.get_transformed_position();
                        const [w, h] = this._panel.get_transformed_size();
                        await new Promise(res => {
                            const stream = Gio.File.new_for_path(`${out}/${name}.png`).replace(null, false, Gio.FileCreateFlags.NONE, null);
                            new Shell.Screenshot().screenshot_area(x, y, w, h, stream, (o, r) => {
                                try {
                                    o.screenshot_area_finish(r);
                                } catch (_e) {}
                                stream.close(null);
                                res();
                            });
                        });
                    };
                    const shotSide = async name => {
                        await sleep(700);
                        const [x, y] = this._panel.get_transformed_position();
                        const [sx] = this._side.get_transformed_position();
                        const [sw] = this._side.get_transformed_size();
                        const [, h] = this._panel.get_transformed_size();
                        await new Promise(res => {
                            const stream = Gio.File.new_for_path(`${out}/${name}.png`).replace(null, false, Gio.FileCreateFlags.NONE, null);
                            new Shell.Screenshot().screenshot_area(x, y, sx + sw - x, h, stream, (o, r) => {
                                try {
                                    o.screenshot_area_finish(r);
                                } catch (_e) {}
                                stream.close(null);
                                res();
                            });
                        });
                    };
                    this.open('root');
                    await shot('inicio');
                    this._entry.text = 'modo';
                    await shot('comandos');
                    this._entry.text = 'zzzxq';
                    await shot('vazio');
                    this._enterView('historico');
                    await this._searchAsync('');
                    this._refresh();
                    await shot('historico');
                    this._chat = [];
                    this._enterView('ia');
                    await shot('ia-vazia');
                    this._chat = [
                        {role: 'user', text: 'o que tá ocupando minha memória?'},
                        {role: 'assistant', text: 'Qual memória?', steps: [], choice: {pergunta: 'Qual memória?',
                            opcoes: ['Memória RAM (programas abertos)', 'Armazenamento (espaço no disco)']}, choiceSel: 1, choiceAnswered: 1},
                        {role: 'user', text: 'Armazenamento (espaço no disco)'},
                        {role: 'assistant', text: 'O disco principal está com **92% de uso** (408 GB de 468 GB).',
                            steps: [{titulo: 'Rodando comando', detalhe: 'df -h', estado: 'feito', segundos: 0.1}],
                            outputs: [{comando: 'df -h /', saida: 'Sist. Arq.  Tam. Usado Disp. Uso%\n/dev/nvme0n1p2  468G  408G  37G  92%', codigo: 0, segundos: 0}]},
                        {role: 'user', text: 'apaga os arquivos temporários'},
                        {role: 'assistant', text: 'Esse comando muda algo no seu computador. Confere e aperte **Rodar**.',
                            steps: [{titulo: 'Rodando comando', detalhe: 'rm -rf ~/.cache/thumbnails', estado: 'espera', segundos: 0}],
                            confirm: 'rm -rf ~/.cache/thumbnails'},
                    ];
                    this._renderChat();
                    await shot('ia-chat');
                    await this._openSide();
                    await shotSide('ia-lado');
                    this._closeSide();
                    this._chat = [];
                    this._selText = 'Bom dia! Podemos remarcar a reunião para amanhã às 10h?';
                    this._selFrom = 'selecionado';
                    this._enterView('texto');
                    await shot('texto');
                    this._convs = null;
                    this._enterView('conversas');
                    await shot('conversas');
                    this._enterView('emoji');
                    await shot('emoji');
                    this._entry.text = 'coração';
                    await shot('emoji-busca');
                    this._consumed = true;
                    this._close();
                    this._selfTesting = false;
                    console.log(`${TAG} fotos prontas`);
                })().catch(e => console.log(`${TAG} fotos: ${e.message}`));
                return GLib.SOURCE_REMOVE;
            });
        }
        // Autoteste da seta de voltar em cada tela.
        const probe5 = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest-telas']);
        if (GLib.file_test(probe5, GLib.FileTest.EXISTS)) {
            GLib.unlink(probe5);
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 600, () => {
                this._selfTesting = true;
                this.open('root');
                const seen = [`root: ${this._back.visible}`];
                for (const v of ['ia', 'historico', 'conversas']) {
                    this._enterView(v);
                    seen.push(`${v}: ${this._back.visible}`);
                }
                this._selText = 'teste';
                this._enterView('texto');
                seen.push(`texto: ${this._back.visible}`);
                this._goBack();
                seen.push(`voltou para: ${this._view} (seta ${this._back.visible})`);
                console.log(`${TAG} telas → ${seen.join(' · ')}`);
                this._consumed = true;
                this._close();
                this._selfTesting = false;
                return GLib.SOURCE_REMOVE;
            });
        }
        // Autoteste de soltar pela rolagem (não clica em nada).
        const probe4 = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest-rolar']);
        if (GLib.file_test(probe4, GLib.FileTest.EXISTS)) {
            GLib.unlink(probe4);
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 600, () => {
                (async () => {
                    const mods = () => global.get_pointer()[2];
                    const BTN = Clutter.ModifierType.BUTTON1_MASK | Clutter.ModifierType.BUTTON2_MASK | Clutter.ModifierType.BUTTON3_MASK;
                    console.log(`${TAG} rolar → botão preso antes: ${(mods() & BTN) !== 0}`);
                    this._selfTesting = true;
                    this.open('root');
                    await sleep(300);
                    const [ox, oy] = global.get_pointer();
                    const mon = this._mon;
                    const vp = virtualPointer();
                    vp.notify_absolute_motion(GLib.get_monotonic_time(), mon.x + 3, mon.y + Math.round(mon.height / 2));
                    await sleep(80);
                    vp.notify_discrete_scroll(GLib.get_monotonic_time(), Clutter.ScrollDirection.DOWN, Clutter.ScrollSource.WHEEL);
                    await sleep(200);
                    console.log(`${TAG} rolar → aberto: ${Boolean(this._panel)}, solto: ${!this._grab}, botão preso depois: ${(mods() & BTN) !== 0}`);
                    vp.notify_absolute_motion(GLib.get_monotonic_time(), ox, oy);
                    this._consumed = true;
                    this._close();
                    this._selfTesting = false;
                })().catch(e => console.log(`${TAG} rolar: falhou ${e.message}`));
                return GLib.SOURCE_REMOVE;
            });
        }
        // Autoteste das novidades (só para depurar).
        const probe2 = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest-novidades']);
        if (GLib.file_test(probe2, GLib.FileTest.EXISTS)) {
            GLib.unlink(probe2);
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 600, () => {
                this._selfTestNew().catch(e => {
                    console.log(`${TAG} novidades: falhou ${e.message}\n${e.stack}`);
                    this._close();
                });
                return GLib.SOURCE_REMOVE;
            });
        }
        // Jogos na NVIDIA: quando aparece atalho de jogo novo (Steam, Lutris…),
        // roda o clippit-jogos-nvidia para ele também pedir a placa dedicada.
        this._watchGames();
        // Alt+A: ações no texto selecionado (resumir, traduzir, corrigir…).
        bindShortcuts(this, [['acoes', () => this.openTextActions()]]);
        // Lembretes e timers marcados pela IA (ou "timer 25" no lançador).
        this._remindId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 15, () => {
            this._checkReminders();
            return GLib.SOURCE_CONTINUE;
        });
        this._checkReminders();
        // Autoteste (só para depurar): abre, testa algumas buscas e fecha.
        const probe = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest-lancador']);
        if (GLib.file_test(probe, GLib.FileTest.EXISTS)) {
            GLib.unlink(probe);
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
                try {
                    this._selfTesting = true;
                    this.open();
                    for (const q of ['chr', 'slak', '15% de 340'])  {
                        this._entry.text = q;
                        console.log(`${TAG} lançador [${q}] → ${this._shown.slice(0, 3).map(i => `${i.section}: ${i.title}`).join(' | ')}`);
                    }
                    this._entry.text = '';
                    console.log(`${TAG} lançador [vazio] → ${this._shown.map(i => `${i.section}: ${i.title}`).join(' | ')}`);
                    this._entry.text = 'hist';
                    console.log(`${TAG} lançador [hist] → ${this._shown.slice(0, 2).map(i => `${i.section}: ${i.title}`).join(' | ')}`);
                    this._enterView('historico');
                    this._searchAsync('').then(() => {
                        this._paint();
                        console.log(`${TAG} lançador [cb] → ${this._shown.length} itens, prévia com ${this._detail.get_n_children()} partes, rodapé "${this._footAction.text}"`);
                        const img = this._shown.findIndex(i => i.data?.tipo === 'image');
                        if (img >= 0) {
                            this._sel = img;
                            this._paint();
                            console.log(`${TAG} lançador [imagem] → prévia com ${this._detail.get_n_children()} partes`);
                        }
                        this._toggleZoom();
                        console.log(`${TAG} lançador [ampliado] → lista visível: ${this._scroll.visible}, janela: ${this._panel.width}x${this._panel.height}`);
                        // Fechar sem querer e reabrir: o texto volta.
                        this._enterView('root');
                        this._entry.text = 'texto que eu estava digitando';
                        this._close();
                        this.open();
                        console.log(`${TAG} lançador [reaberto] → "${this._entry.text}" (tela ${this._view}, ${this._panel.width}x${this._panel.height})`);
                        this._entry.text = '';
                        this._consumed = true;
                        this._enterView('ia');
                        this._chat = [];
                        console.log(`${TAG} lançador [pausa] → corretor de trás pausado: ${Boolean(this._c._suspended)}`);
                        this._entry.text = 'abre o @calc';
                        console.log(`${TAG} lançador [@] → ${this._mention?.items.map(i => i.nome).join(' | ')} · lista: ${this._mentionBox.visible}`);
                        this._mentionPick();
                        console.log(`${TAG} lançador [@ escolhido] → "${this._entry.text}", anexos: ${JSON.stringify(this._attach)}`);
                        this._entry.text = '';
                        this._attach = [];
                        this._openSide().then(() => {
                            const [px] = this._panel.get_position();
                            const [sx] = this._side.get_position();
                            const textIdx = this._sideItems.findIndex(h => h.tipo !== 'image');
                            this._sideMove(textIdx - this._sideSel);
                            return this._sideUse(false).then(() => console.log(`${TAG} lançador [copiados] → ` +
                                `${this._sideRows.length || this._sideItems.length} itens, painel em x=${sx} (lançador x=${px}), ` +
                                `colou ${this._entry.text.length} caracteres, painel fechou: ${!this._side}`));
                        }).then(() => {
                        this._entry.text = 'quais processo estao masi consumindo recusos agora';
                        const checking = this._checkFix(this._entry.text);
                        console.log(`${TAG} lançador [verificando] → anel: ${this._fixRing.actor.visible}, "${this._fixLabel.text}", linha: ${this._fixRow.visible}`);
                        checking.then(() => {
                            console.log(`${TAG} lançador [correção] → "${this._fix?.to}" · visível: ${this._fixRow.visible}`);
                            const applied = this._applyFix();
                            console.log(`${TAG} lançador [aplicou] → ${applied}: "${this._entry.text}"`);
                            this._entry.text = '';
                            return this._send('quanto de memória estou usando?');
                        }).then(() => {
                            const last = this._chat.at(-1);
                            console.log(`${TAG} lançador [ia] → campo: "${this._entry.text}", mensagens: ${this._chat.length}, ` +
                                `blocos na tela: ${this._chatBox.get_n_children()}, passos: ${JSON.stringify((last.steps ?? []).map(p => p.titulo))}, ` +
                                `resposta: ${String(last.text).slice(0, 70)}`);
                            // Comando que muda algo: pede "Rodar"; depois mostra a saída.
                            const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'teste-ia']);
                            return this._send(`crie a pasta ${dir}`).then(() => {
                                const ask = this._chat.at(-1);
                                console.log(`${TAG} lançador [confirmar] → ${ask.confirm} · rodapé "${this._footAction.text}"`);
                                return ask.confirm ? this._confirm(ask, true) : null;
                            }).then(() => GLib.timeout_add(GLib.PRIORITY_DEFAULT, 200, () => {
                                const waitDone = () => this._chat.some(m => m.pending);
                                if (waitDone())
                                    return GLib.SOURCE_CONTINUE;
                                const r = this._chat.at(-1);
                                console.log(`${TAG} lançador [rodou] → saídas: ${JSON.stringify(r.outputs)}, pasta existe: ` +
                                    `${GLib.file_test(dir, GLib.FileTest.IS_DIR)}, resposta: ${String(r.text).slice(0, 60)}`);
                                this._chat = [];
                                this._close();
                                this._selfTesting = false;
                                return GLib.SOURCE_REMOVE;
                            }));
                        });
                        });
                    }).catch(e => {
                        console.log(`${TAG} autoteste do lançador falhou: ${e.message}\n${e.stack}`);
                        this._close();
                    });
                } catch (e) {
                    console.log(`${TAG} autoteste do lançador falhou: ${e.message}\n${e.stack}`);
                    this._close();
                }
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    // Abre o lançador já numa tela; se ela já está aberta, fecha.
    toggleView(view) {
        if (view === 'ia' && !aiOn('chat')) {
            aiOffNotice('O chat com a IA');
            return;
        }
        if (this._panel && !this._grab) {
            // Estava solto: reativa (e troca de tela se for outra).
            this._wake();
            if (view === 'historico' && this._view !== 'historico')
                this._toggleSide();
            else if (view !== this._view && view !== 'root')
                this._enterView(view);
            return;
        }
        // Atalho do Clippit com o lançador aberto (fora do histórico): abre a
        // área de transferência ao lado, para colar algo na conversa.
        if (view === 'historico' && this._panel && this._view !== 'historico') {
            this._toggleSide();
            return;
        }
        if (this._panel && this._view === view) {
            this._close();
            return;
        }
        if (!this._panel)
            this.open(view);
        else if (view !== 'root')
            this._enterView(view);
    }

    // Abre o lançador já na lista de snippets (";"); se ela já está aberta, fecha.
    toggleSnippets() {
        const showing = this._panel && this._view === 'root' && this._entry.text.startsWith(';');
        if (this._panel && !this._grab) {
            this._wake(); // estava solto: volta (sem apagar o que você já digitou)
            if (showing)
                return;
        } else if (showing) {
            this._close();
            return;
        }
        if (!this._panel)
            this.open('root');
        else if (this._view !== 'root')
            this._enterView('root');
        this._entry.text = ';';
        this._entry.clutter_text.set_cursor_position(-1);
    }

    disable() {
        this._close();
        this._indice.desligar();
        this._gamesMon?.cancel();
        this._gamesMon = null;
        if (this._gamesId) {
            GLib.source_remove(this._gamesId);
            this._gamesId = 0;
        }
        if (this._remindId) {
            GLib.source_remove(this._remindId);
            this._remindId = 0;
        }
        try {
            this._dbus?.unexport();
        } catch (_e) {}
        if (this._nameId) {
            Gio.bus_unown_name(this._nameId);
            this._nameId = 0;
        }
        unbindShortcuts(this);
        for (const accel of [...this._grabs.keys()])
            this._setKey(accel, false);
        if (this._accelId) {
            global.display.disconnect(this._accelId);
            this._accelId = 0;
        }
    }

    _setKey(accel, want, fn, id = null, quiet = false) {
        return setGrab(this, '_grabs', accel, want, fn, id, 'lançador: ', quiet);
    }

    // ---- Uso (os mais usados aparecem primeiro) --------------------------

    _loadUsage() {
        try {
            return JSON.parse(new TextDecoder().decode(GLib.file_get_contents(USAGE_FILE)[1]));
        } catch (_e) {
            return {};
        }
    }

    _bump(key) {
        this._usage[key] = (this._usage[key] ?? 0) + 1;
        try {
            GLib.mkdir_with_parents(GLib.path_get_dirname(USAGE_FILE), 0o700);
            GLib.file_set_contents(USAGE_FILE, JSON.stringify(this._usage));
        } catch (_e) {}
    }

    _usageBoost(key) {
        return Math.min(30, (this._usage[key] ?? 0) * 3);
    }

    // ---- Janela ------------------------------------------------------------

    open(view = 'root') {
        if (this._panel)
            return;
        const saved = this._saved;
        this._saved = null;
        const fresh = saved && (GLib.get_monotonic_time() - saved.time) / 1e6 < KEEP_TEXT_SECONDS;
        this._prevWin = global.display.focus_window;
        this._prevApp = this._prevWin ? Shell.WindowTracker.get_default().get_window_app(this._prevWin) : null;
        this._sel = 0;
        this._gen = 0;
        this._view = 'root'; // root | historico | ia
        this._zoom = false;
        this._consumed = false;
        this._wasHistory = undefined;
        this._async = {files: [], history: [], semanticItems: [], navegador: [], profundo: []};
        this._devSrc = '';
        this._devOut = null;
        this._cofreAoFechar?.();
        this._semGen = 0;
        this._semInfo = null;
        this._btState = undefined;
        this._answer = null;
        this._apps = this._indice.apps();

        const panel = compat.box({vertical: true, reactive: true, style: LSTYLE.panel});
        panel.set_size(LAUNCH_WIDTH, LAUNCH_HEIGHT);
        // Vidro: desfoca o que está atrás da janela (o fundo é semitransparente).
        try {
            panel.add_effect(new Shell.BlurEffect({radius: 24, brightness: 0.6, mode: Shell.BlurMode.BACKGROUND}));
        } catch (e) {
            console.log(`${TAG} lançador: sem desfoque (${e.message})`);
        }

        // Busca, sem caixa: o texto grande no topo.
        const header = new St.BoxLayout({style: LSTYLE.header});
        this._back = new St.Button({
            child: new St.Icon({gicon: lucide('chevron-left', 'g'), icon_size: 16,
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER}),
            style: LSTYLE.back, y_align: Clutter.ActorAlign.CENTER, visible: false, can_focus: false,
            reactive: true, track_hover: true,
        });
        this._back.connect('notify::hover', () => (this._back.style = this._back.hover ? LSTYLE.backHover : LSTYLE.back));
        this._back.connect('clicked', () => this._goBack());
        header.add_child(this._back);
        this._entry = new St.Entry({
            style: LSTYLE.entry, can_focus: true, x_expand: true,
            hint_text: 'Buscar apps, comandos e mais…',
        });
        header.add_child(this._entry);
        this._entry.hint_actor?.set_style?.(LSTYLE.entryHint);
        this._modeLabel = new St.Label({style: LSTYLE.mode, y_align: Clutter.ActorAlign.CENTER, visible: false});
        header.add_child(this._modeLabel);
        panel.add_child(header);
        // Correção do que você digitou (na tela da IA): sugestão + Alt+S/Tab.
        this._fixRow = new St.BoxLayout({style: LSTYLE.fixRow, visible: false, reactive: true, track_hover: true});
        this._fixIcon = new St.Icon({icon_name: 'tools-check-spelling-symbolic', icon_size: 14,
            style: `color: ${C.accent};`, y_align: Clutter.ActorAlign.CENTER});
        this._fixRow.add_child(this._fixIcon);
        this._fixRing = makeRing(14);
        this._fixRing.actor.y_align = Clutter.ActorAlign.CENTER;
        this._fixRow.add_child(this._fixRing.actor);
        this._fixLabel = new St.Label({style: LSTYLE.fixText, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
        this._fixLabel.clutter_text.ellipsize = Pango.EllipsizeMode.END;
        this._fixRow.add_child(this._fixLabel);
        this._fixBtn = textButton(`Corrigir  ${keyLabel('aplicar', '+')}`, LSTYLE.runBtn, LSTYLE.runBtnHover, () => this._applyFix());
        this._fixRow.add_child(this._fixBtn);
        panel.add_child(this._fixRow);
        // "@": anexar um app ou arquivo à pergunta (lista sob o campo).
        this._mentionBox = compat.box({vertical: true, style: LSTYLE.mention, visible: false});
        panel.add_child(this._mentionBox);
        // Categorias do seletor de emoji (só aparece nessa tela).
        this._emojiBar = new St.BoxLayout({style: LSTYLE.emojiBar, visible: false});
        panel.add_child(this._emojiBar);
        // Coleções do histórico (chips sob a busca): uma coluna de linhas, ver `_paintColecoes`.
        this._colecoesBar = compat.box({
            vertical: true, visible: false,
            style: `spacing: ${COLECOES_FOLGA}px; padding: 0 ${COLECOES_RECUO}px ${COLECOES_FOLGA}px ${COLECOES_RECUO}px;`,
        });
        panel.add_child(this._colecoesBar);
        this._colecaoSel = 0;
        this._colecaoId = '';

        // Corpo: lista (e, no histórico, a prévia ao lado).
        const body = new St.BoxLayout({x_expand: true, y_expand: true});
        this._scroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER, vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: true, x_expand: true, y_expand: true,
        });
        this._list = compat.box({vertical: true, style: LSTYLE.list});
        smoothScroll(this._scroll, () => this._list?.vadjustment);
        if (this._scroll.set_child)
            this._scroll.set_child(this._list);
        else
            this._scroll.add_actor(this._list);
        body.add_child(this._scroll);
        this._vsep = new St.Widget({style: LSTYLE.vsep, y_expand: true, visible: false});
        body.add_child(this._vsep);
        // Prévia do histórico, com rolagem (texto longo, imagem + informações).
        this._detailScroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER, vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: true, y_expand: true, visible: false,
        });
        this._detail = compat.box({vertical: true, style: LSTYLE.detail});
        smoothScroll(this._detailScroll, () => this._detail?.vadjustment);
        if (this._detailScroll.set_child)
            this._detailScroll.set_child(this._detail);
        else
            this._detailScroll.add_actor(this._detail);
        body.add_child(this._detailScroll);

        // Resposta da IA ocupa o corpo inteiro.
        this._answerScroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER, vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: true, x_expand: true, y_expand: true, visible: false,
        });
        // Conversa com a IA (como um chat): suas perguntas e as respostas.
        // Caixa rolável por fora (_chatScrollBox) e o conteúdo por dentro: a de
        // fora pergunta a altura à de dentro, que responde a altura real.
        this._chatBox = new FullHeightBox(compat.boxProps({vertical: true, style: LSTYLE.chat}));
        this._chatScrollBox = compat.box({vertical: true});
        this._chatScrollBox.add_child(this._chatBox);
        smoothScroll(this._answerScroll, () => this._chatScrollBox?.vadjustment);
        if (this._answerScroll.set_child)
            this._answerScroll.set_child(this._chatScrollBox);
        else
            this._answerScroll.add_actor(this._chatScrollBox);
        body.add_child(this._answerScroll);
        // Chat vazio: fica fora da rolagem para centralizar na altura toda
        // (sem fixar altura nenhuma, que derruba o GNOME).
        this._chatEmpty = new St.Bin({x_expand: true, y_expand: true, visible: false,
            x_align: Clutter.ActorAlign.FILL, y_align: Clutter.ActorAlign.FILL});
        body.add_child(this._chatEmpty);
        // O corpo fica numa caixa de sobreposição: o menu de ações (Ctrl+K) flutua sobre a lista, sem empurrá-la.
        this._bodyHost = new St.Widget({layout_manager: new Clutter.BinLayout(), x_expand: true, y_expand: true});
        this._bodyHost.add_child(body);
        panel.add_child(this._bodyHost);

        // Barra de ações (padrão): onde você está e o que cada tecla faz.
        this._foot = makeFooter();
        this._footAction = {get text() {
            return this._f.primary;
        }, _f: this._foot};
        panel.add_child(this._foot.actor);

        this._panel = panel;
        Main.layoutManager.addTopChrome(panel);
        // No monitor da janela em foco (sem janela: onde está o mouse), não no principal.
        const lm = Main.layoutManager;
        const idx = this._prevWin?.get_monitor() ?? -1;
        this._mon = (idx >= 0 ? lm.monitors[idx] : null) ?? lm.currentMonitor ?? lm.primaryMonitor;
        this._applySize();
        // A janela chega suave: sobe um pouco, cresce de 97% a 100% e aparece (nada disso com "reduzir animações").
        if (animacoesLigadas()) {
            panel.set_pivot_point(0.5, 0.3);
            panel.opacity = 0;
            panel.scale_x = panel.scale_y = 0.97;
            panel.translation_y = 12;
            panel.ease({opacity: 255, scale_x: 1, scale_y: 1, translation_y: 0, duration: 200,
                mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
        }

        this._grab = Main.pushModal(panel, {actionMode: Shell.ActionMode.POPUP});
        this._c.setSuspended?.(true);
        this._entry.grab_key_focus();
        this._entry.clutter_text.connect('text-changed', () => this._onQuery());
        this._entry.clutter_text.connect('key-press-event', (_a, ev) => this._onKey(ev));
        // Enquanto o lançador segura a tela, o GNOME entrega TODOS os cliques à
        // janela dele (não ao palco): é aqui que se vê o clique fora.
        this._onCaptured = ev => {
            const type = ev.type();
            const inside = actor => {
                if (!actor)
                    return false;
                const [x, y] = ev.get_coords();
                const [ax, ay] = actor.get_transformed_position();
                const [aw, ah] = actor.get_transformed_size();
                return x >= ax && x <= ax + aw && y >= ay && y <= ay + ah;
            };
            if (!this._grab) {
                // Solto: o resto da tela funciona normal. Clicar no lançador
                // (ou no painel ao lado) volta a ativá-lo.
                if (type === Clutter.EventType.BUTTON_PRESS && (inside(panel) || inside(this._side))) {
                    this._wake();
                    if (inside(this._side) && this._sideEvent(ev))
                        return Clutter.EVENT_STOP;
                }
                return Clutter.EVENT_PROPAGATE;
            }
            if (this._side && this._sideEvent(ev))
                return Clutter.EVENT_STOP;
            if (type === Clutter.EventType.SCROLL && !inside(panel) && !inside(this._side)) {
                this._release(0); // rolar fora: solta (a próxima rolagem já vai para a janela)
                return Clutter.EVENT_STOP;
            }
            if (type !== Clutter.EventType.BUTTON_PRESS)
                return Clutter.EVENT_PROPAGATE;
            if (!inside(panel) && !inside(this._side)) {
                // Clique fora: solta o lançador (fica na tela) e o clique vai
                // para onde você clicou (aba, janela, botão).
                this._release(ev.get_button());
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        };
        panel.connect('captured-event', (_a, ev) => this._onCaptured(ev));
        if (fresh) {
            // Volta como estava: mesma tela, mesmo texto, cursor no fim.
            if (saved.view !== 'root')
                this._enterView(saved.view);
            this._entry.text = saved.text;
            this._entry.clutter_text.set_cursor_position(-1);
            this._entry.clutter_text.set_selection(-1, -1);
        } else {
            this._refresh();
        }
        if (view !== 'root' && this._view !== view)
            this._enterView(view);
    }

    // Solta o teclado e o mouse sem fechar: o lançador fica na tela, meio
    // transparente, e o clique que soltou é repetido onde você clicou.
    _release(button = 0) {
        if (!this._grab)
            return;
        Main.popModal(this._grab);
        this._grab = null;
        if (this._panel)
            this._panel.opacity = 200;
        if (this._side)
            this._side.opacity = 200;
        this._c.setSuspended?.(false); // o corretor volta para o app
        if (button) {
            // Repete o clique INTEIRO (aperta e solta) no mesmo dispositivo:
            // só apertar deixava o botão preso e travava a tela toda.
            GLib.idle_add(GLib.PRIORITY_HIGH_IDLE, () => {
                const vp = virtualPointer();
                vp.notify_button(GLib.get_monotonic_time(), button, Clutter.ButtonState.PRESSED);
                vp.notify_button(GLib.get_monotonic_time() + 1, button, Clutter.ButtonState.RELEASED);
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    // Volta a ativar o lançador solto (clique nele, ou o atalho de novo).
    _wake() {
        if (!this._panel || this._grab)
            return;
        this._prevWin = global.display.focus_window ?? this._prevWin; // a janela de trás pode ter mudado
        this._grab = Main.pushModal(this._panel, {actionMode: Shell.ActionMode.POPUP});
        this._panel.opacity = 255;
        if (this._side)
            this._side.opacity = 255;
        this._c.setSuspended?.(true);
        this._entry.grab_key_focus();
    }

    _applySize() {
        if (!this._panel)
            return;
        const viewKey = this._isHistory() ? 'historico' : this._isFila() ? 'fila' : this._view;
        const [w, h] = VIEW_SIZE[viewKey] ?? VIEW_SIZE.root;
        const mon = this._mon ?? Main.layoutManager.primaryMonitor;
        const W = Math.min(w, mon.width - 40), H = Math.min(h, mon.height - 60);
        this._panel.set_size(W, H);
        // Textos que quebram linha dentro da rolagem precisam saber a largura.
        this._chatBox?.set_width(W - 2);
        this._panel.set_position(Math.round(mon.x + (mon.width - W) / 2), Math.round(mon.y + (mon.height - H) * 0.38));
        this._W = W;
        this._placeSide();
    }

    // Telas internas (como no Raycast): histórico e IA têm a sua própria busca.
    _isHistory(q = this._entry?.text?.trim() ?? '') {
        return this._view === 'historico' || /^cb(\s|$)/i.test(q);
    }

    _isFila(q = this._entry?.text?.trim() ?? '') {
        return this._view === 'fila' || /^fila(\s|$)/i.test(q);
    }

    // Seta de voltar (e Backspace no campo vazio): um passo para trás.
    _goBack() {
        if (this._view === 'devtools' && this._devOut) {
            this._devOut = null;
            this._render();
        } else if (this._view === 'devtools') {
            this._enterView('root');
        } else if (this._view === 'texto' && this._tx) {
            this._tx = null; // resultado → lista de ações
            this._render();
        } else if (this._cbTx) {
            this._cbTx = null; // transformações → histórico
            this._refresh();
        } else {
            this._enterView('root');
        }
        this._entry.grab_key_focus();
    }

    _enterView(view) {
        // Saindo do cofre: senha, segredo e a máscara do campo não passam para outra tela.
        if (this._view === 'cofre' && view !== 'cofre')
            this._cofreAoFechar?.();
        this._view = view;
        if (this._back)
            this._back.visible = view !== 'root';
        if (this._emojiBar)
            this._emojiBar.visible = view === 'emoji';
        if (view === 'emoji')
            this._emojiSel = 0;
        this._zoom = false;
        this._answer = null;
        this._applySize();
        this._entry.hint_text = {
            root: 'Buscar apps, comandos e mais…',
            historico: 'Filtrar o que você copiou…',
            fila: 'Procurar na fila de colagem…',
            ia: `Pergunte algo… (@ anexa app, arquivo ou print · ${keyLabel('ditado', '+')} fala)`,
            conversas: 'Procurar nas conversas…',
            atividade: 'Filtrar o que a IA fez…',
            texto: 'O que fazer com o texto? Escolha abaixo ou escreva…',
            emoji: 'Buscar emoji e símbolos…',
            docs: 'Pergunte aos seus documentos…',
            devtools: 'Filtrar ferramentas (JSON, Base64, hash…)…',
            cofre: 'Filtrar por rótulo…',
        }[view];
        if (view === 'devtools') {
            this._devOut = null;
            if (!this._devSrc?.trim())
                this._carregarDevFonte();
        }
        if (view === 'historico') {
            this._colecoesCache = null;
            this._loadColecoes();
        }
        this._colecoesBar.visible = view === 'historico';
        this._sel = 0;
        if (view === 'docs') {
            this._docsResposta = '';
            this._docsFontes = [];
            this._docsBusy = false;
            this._docsMeta = null;
            this._docsIndexPedido = false;
            this._docsSt = null;
            this._sel = 0;
            this._refreshDocsStatus();
        }
        if (view === 'historico') {
            this._colecaoSel = 0;
            this._colecaoId = '';
            this._paintColecoes(); // "Todas" já aparece; as outras entram quando o clippit-busca responder
        }
        if (view === 'atividade') {
            this._atividade = null;
            this._loadAtividade();
        }
        if (view === 'cofre') {
            this._cofreEstado = null;
            this._cofreItens = [];
            this._cofreCandidatos = null;
            this._cofreModo = null;
            this._cofreErro = '';
            this._cofreTmp = {};
            this._cofreMoverPendente = null;
            this._cofreMoverRef = null;
            this._cofreAlvo = null;
            this._cofreEsconderRevelacao();
            this._loadCofre(true);
        }
        if (this._entry.text)
            this._entry.text = ''; // dispara a busca de novo
        else
            this._onQuery();
    }

    async _loadColecoes() {
        if (this._colecoesCache)
            return;
        try {
            this._colecoesCache = JSON.parse(await runProcess([BUSCA_CMD, 'colecoes'], null, 5));
        } catch (_e) {
            this._colecoesCache = [];
        }
        // O lançador pode ter fechado enquanto o processo rodava: os widgets já foram destruídos.
        if (!this._panel || !this._colecoesBar)
            return;
        this._paintColecoes();
    }

    // Desenha os chips das coleções em linhas: o que não cabe na largura do lançador desce para a linha de baixo, então
    // todos ficam à vista sem barra de rolagem (antes a barra rolava de lado e o último chip ficava cortado na borda).
    _paintColecoes() {
        const barra = this._colecoesBar;
        barra?.destroy_all_children();
        if (!barra)
            return;
        const todos = [{id: '', nome: 'Todas', icone: 'list', contagem: null}, ...(this._colecoesCache ?? [])];
        const chips = todos.map((c, i) => this._chipColecao(c, i));
        // O tamanho de um chip só existe depois que ele está na tela: entram na barra, são medidos e passam para as
        // linhas. Tudo acontece antes do próximo quadro, então nada pisca.
        chips.forEach(chip => barra.add_child(chip));
        const larguras = chips.map(chip => chip.get_preferred_width(-1)[1]);
        const disponivel = (this._W ?? LAUNCH_WIDTH) - 2 - 2 * COLECOES_RECUO; // 2 = a borda do lançador
        for (const indices of colecoesEmLinhas(larguras, disponivel, COLECOES_FOLGA)) {
            const linha = new St.BoxLayout({style: `spacing: ${COLECOES_FOLGA}px;`});
            barra.add_child(linha);
            for (const i of indices) {
                barra.remove_child(chips[i]);
                linha.add_child(chips[i]);
            }
        }
    }

    _chipColecao(c, i) {
        const on = i === this._colecaoSel;
        const btn = new St.Button({
            style: `${TX.tiny} padding: 4px 10px; border-radius: 6px;`
                + `background-color: ${on ? 'rgba(76,157,255,0.2)' : 'rgba(255,255,255,0.06)'}; color: ${on ? C.accent : T.text2};`,
            reactive: true, can_focus: false, track_hover: true,
        });
        const row = new St.BoxLayout({style: 'spacing: 4px;'});
        row.add_child(new St.Icon({gicon: lucide(c.icone || 'list', on ? 'acc' : 'g'), icon_size: 12,
            y_align: Clutter.ActorAlign.CENTER}));
        let label = c.nome;
        if (c.contagem != null)
            label += ` (${c.contagem})`;
        // Sem reticências: o chip mantém o tamanho do texto; o que não cabe na linha vai para a de baixo.
        const lbl = new St.Label({text: label, y_align: Clutter.ActorAlign.CENTER});
        lbl.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        row.add_child(lbl);
        btn.set_child(row);
        btn.connect('clicked', () => {
            this._colecaoSel = i;
            this._colecaoId = c.id;
            this._paintColecoes();
            this._searchAsync(this._entry.text.trim());
        });
        return btn;
    }

    _moverColecao(d) {
        const n = 1 + (this._colecoesCache?.length ?? 0);
        if (n <= 1)
            return;
        this._colecaoSel = Math.max(0, Math.min(n - 1, this._colecaoSel + d));
        const todos = [{id: ''}, ...(this._colecoesCache ?? [])];
        this._colecaoId = todos[this._colecaoSel]?.id ?? '';
        this._paintColecoes();
        this._searchAsync(this._entry.text.trim());
    }

    async _selfTestNew() {
        const log = (k, v) => console.log(`${TAG} novidades [${k}] → ${v}`);
        this._selfTesting = true;
        this.open('ia');
        // 0. clique fora solta (sem fechar); atalho/clique reativa
        this._release(0);
        log('solto', `aberto: ${Boolean(this._panel)}, segura teclado: ${Boolean(this._grab)}, corretor do app ligado: ${!this._c._suspended}, opacidade: ${this._panel.opacity}`);
        this._wake();
        log('reativado', `segura teclado: ${Boolean(this._grab)}, corretor pausado: ${Boolean(this._c._suspended)}, opacidade: ${this._panel.opacity}`);
        this._chat = [];
        this._chatId = null;
        // 1. resposta ao vivo
        let maxLive = 0;
        const watch = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 300, () => {
            maxLive = Math.max(maxLive, this._liveShown?.length ?? 0);
            return GLib.SOURCE_CONTINUE;
        });
        await this._send('explique em duas frases o que é um buraco negro');
        GLib.source_remove(watch);
        log('ao vivo', `texto parcial visto na tela: ${maxLive} letras; final: ${this._chat.at(-1).text.length} letras`);
        // dúvida com opções
        this._chat = [];
        await this._send('o que tá ocupando tanto minha memória?');
        const ask = this._pendingChoice();
        log('dúvida', ask ? `"${ask.text}" · opções na tela: ${ask._rows?.length} (${ask.choice.opcoes.join(' | ')})` : `não perguntou: ${this._chat.at(-1).text.slice(0, 80)}`);
        if (ask) {
            this._moveChoice(ask, 1);
            const p = this._answerChoice(ask, ask.choiceSel);
            await sleep(300);
            while (this._chat.some(m => m.pending))
                await sleep(300);
            const r = this._chat.at(-1);
            log('escolheu B', `"${this._chat.at(-2).text}" → passos: ${JSON.stringify((r.steps ?? []).map(x => x.detalhe || x.titulo))} · ${r.text.slice(0, 90)}`);
        }
        // 8. conversa salva
        this._convs = null;
        log('conversas', `salvas: ${this._loadConvs().length}; última: "${this._convItems('')[0].title}"`);
        // 3. @print
        this._entry.text = '@pri';
        log('@print', `opções: ${this._mention?.items.map(i => i.nome).join(' | ')}`);
        await this._attachPrint(this._mention);
        const att = this._attach?.[0];
        log('@print anexado', `"${this._entry.text}" · ${att?.tipo} · arquivo existe: ${GLib.file_test(att?.caminho ?? '', GLib.FileTest.EXISTS)}`);
        this._entry.text = '';
        this._attach = [];
        // 2. Alt+A (texto selecionado)
        this._selText = 'Bom dia! Podemos remarcar a reunião para amanhã às 10h?';
        this._selFrom = 'selecionado';
        this._enterView('texto');
        log('alt+a', this._shown.map(i => i.title).join(' | '));
        await this._runTx('traduzir', 'Traduzir');
        log('alt+a traduzir', `"${this._tx.text}" · rodapé "${this._footAction.text}"`);
        this._tx = null;
        // 4. snippets
        const before = loadSnippets();
        saveSnippets([...before, {gatilho: ';testeclippit', nome: 'teste', texto: 'Hoje é {data}'}]);
        this._enterView('root');
        this._entry.text = ';testecl';
        log('snippets', `${this._shown.map(i => i.title).join(' | ')} · expandido: "${await expandSnippet('Hoje é {data}')}"`);
        saveSnippets(before);
        // 5–6. controles e janelas (só lista, sem executar)
        this._entry.text = 'modo escuro';
        log('controles', this._shown.slice(0, 2).map(i => `${i.title} (${i.subtitle})`).join(' | '));
        this._entry.text = 'volume 40';
        log('volume', this._shown[0]?.title);
        this._entry.text = 'metade esquerda';
        log('janelas', `${this._shown[0]?.title} · ${this._shown[0]?.subtitle}`);
        this._entry.text = 'timer 25 chá';
        log('timer', `${this._shown[0]?.title} · ${this._shown[0]?.subtitle}`);
        // 7. emoji
        this._entry.text = ':coração';
        log('emoji', this._shown.slice(0, 4).map(i => `${i.emoji} ${i.title}`).join(' | '));
        // 12–13. histórico: transformar e fixar
        this._enterView('historico');
        await this._searchAsync('');
        const h = this._async.history.find(x => x.tipo !== 'image' && x.texto);
        this._cbTx = h;
        this._refresh();
        log('transformar', `${this._shown.length} opções: ${this._shown.slice(0, 4).map(i => i.title).join(' | ')} · MAIÚSCULAS: "${TEXT_TRANSFORMS[0].fn(h.texto).slice(0, 30)}"`);
        this._cbTx = null;
        await this._togglePin(h);
        const pinned = this._async.history.find(x => x.fixado);
        log('fixar', `fixado no topo: ${this._async.history[0]?.fixado === true} (${pinned?.texto?.slice(0, 30)})`);
        if (pinned)
            await this._togglePin(pinned);
        log('desafixar', `fixados agora: ${this._async.history.filter(x => x.fixado).length}`);
        // painel ao lado com transformações
        this._enterView('ia');
        await this._openSide();
        this._sideTx = this._sideItems.find(x => x.tipo !== 'image');
        this._paintSide();
        log('alt+c transformar', `${this._sideRows.length} opções · rodapé "${this._sideFoot.text}"`);
        this._closeSide();
        // 11. ditado (sem whisper instalado: deve avisar)
        await this._toggleDictation();
        await sleep(1500);
        await this._stopDictation(true);
        log('ditado', `"${this._fixLabel.text}"`);
        this._chat = [];
        this._chatId = null;
        this._consumed = true;
        this._close();
        this._selfTesting = false;
    }

    // ---- Ditado (Alt+V) ------------------------------------------------------

    async _toggleDictation() {
        if (this._rec) {
            await this._stopDictation(true);
            return;
        }
        const path = ditadoCaminhoNovo();
        let proc;
        try {
            proc = Gio.Subprocess.new(['pw-record', '--rate', '16000', '--channels', '1', '--format', 's16', path],
                Gio.SubprocessFlags.STDERR_SILENCE);
        } catch (e) {
            this._setFixState('error', `Não consegui usar o microfone: ${e.message}`);
            return;
        }
        ditadoProtegerArquivo(path);
        const rec = this._rec = {proc, path, t0: GLib.get_monotonic_time()};
        Indicador?.definir?.('ditando', true);
        this._setFixState('rec', `Ouvindo… fale e aperte ${keyLabel('ditado', '+')} para terminar`);
        rec.tick = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
            if (this._rec !== rec)
                return GLib.SOURCE_REMOVE;
            const secs = Math.floor((GLib.get_monotonic_time() - rec.t0) / 1e6);
            if (this._fixLabel)
                this._fixLabel.text = `Ouvindo… ${secs} s · ${keyLabel('ditado', '+')} para terminar`;
            if (secs >= DITADO_MAX_S) { // limite de segurança
                this._stopDictation(true);
                return GLib.SOURCE_REMOVE;
            }
            return GLib.SOURCE_CONTINUE;
        });
    }

    async _stopDictation(transcribe) {
        const rec = this._rec;
        if (!rec)
            return;
        this._rec = null;
        Indicador?.definir?.('ditando', false);
        if (rec.tick)
            GLib.source_remove(rec.tick);
        await ditadoPararGravador(rec.proc);
        ditadoProtegerArquivo(rec.path);
        if (!transcribe || !this._panel) {
            GLib.unlink(rec.path);
            return;
        }
        this._setFixState('checking', 'Transcrevendo…');
        let text;
        try {
            text = (await runProcess([CORRECTOR_CMD, '--transcrever', rec.path], null, 180)).trim();
        } catch (e) {
            if (this._panel)
                this._setFixState('error', `Ditado: ${e.message.replace(/^.*?:\s*/, '')}`);
            GLib.unlink(rec.path);
            return;
        } finally {
            GLib.unlink(rec.path);
        }
        if (!this._panel)
            return;
        if (ditadoLimparAtivo() && text) {
            try {
                const limpo = (await runProcess([CORRECTOR_CMD, '--limpar-ditado'], text, 35)).trim();
                if (limpo)
                    text = limpo;
            } catch (_e) {}
            if (!this._panel)
                return;
        }
        try {
            if (text) {
                const ct = this._entry.clutter_text;
                const cur = this._entry.text;
                const pos = ct.get_cursor_position() < 0 ? cur.length : ct.get_cursor_position();
                const piece = ditadoEspacoAntes(cur, pos) + text;
                ct.insert_text(piece, pos);
                this._setFixState(null);
            } else {
                this._setFixState('error', `Não entendi nada. Tente de novo (${keyLabel('ditado', '+')}).`);
            }
        } catch (e) {
            if (this._panel)
                this._setFixState('error', `Ditado: ${e.message.replace(/^.*?:\s*/, '')}`);
        }
    }

    // ---- Transformar e fixar o que foi copiado ----------------------------

    _cbTxItems(q) {
        const h = this._cbTx;
        const text = h.tipo === 'image' ? (h.ocr || '').trim() : h.texto ?? '';
        const items = TEXT_TRANSFORMS
            .map(tf => ({tf, s: q ? matchScore(q, tf.title) : 100}))
            .filter(x => x.s >= 40)
            .map(({tf, s}) => ({
                id: `cbtx:${tf.id}`, data: h, icon: tf.icon, score: s, title: tf.title,
                subtitle: tf.ai ? this._iaNome('acoes') ?? 'IA' : '', hint: 'Colar', keepOpen: true,
                run: () => this._applyCbTransform(tf, text),
                alt: () => this._applyCbTransform(tf, text, true),
            }));
        items.push({
            id: 'cbtx:pin', data: h, icon: 'view-pin-symbolic', score: 0,
            title: h.fixado ? 'Desafixar do topo' : 'Fixar no topo (não some com o tempo)', subtitle: keyLabel('fixar', '+'),
            hint: 'Aplicar', keepOpen: true, run: () => this._togglePin(h),
        });
        return items;
    }

    async _applyCbTransform(tf, text, copyOnly = false) {
        if (!text) {
            Main.notify('Clippit', 'Esse item não tem texto para transformar.');
            return;
        }
        this._cbTx = null;
        if (tf.ai) {
            // Corrigir/traduzir/resumir: mostra o resultado antes de colar.
            this._selText = text;
            this._selFrom = 'copiado';
            this._enterView('texto');
            this._runTx(tf.ai, tf.title);
            return;
        }
        let out;
        try {
            out = tf.fn(text);
        } catch (e) {
            Main.notify('Clippit', `Não deu para ${tf.title.toLowerCase()}: ${e.message}`);
            this._refresh();
            return;
        }
        if (copyOnly) {
            marcarCopiaPropria();
            St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, out);
            this._consumed = true;
            this._close();
            Main.notify('Clippit', 'Copiado.');
        } else {
            this._pasteText(out);
        }
    }

    async _togglePin(h) {
        try {
            await runProcess([BUSCA_CMD, h.fixado ? 'desafixar' : 'fixar', String(h.id)], null, 5);
        } catch (e) {
            Main.notify('Clippit', `Não consegui fixar: ${e.message}`);
            return;
        }
        this._cbTx = null;
        if (this._side) {
            this._closeSide();
            this._openSide();
        }
        if (this._panel && this._isHistory()) {
            const q = this._entry.text.trim();
            try {
                const hq = this._view === 'historico' ? q : q.replace(/^cb\s*/i, '');
                this._async.history = JSON.parse(await runProcess(this._argsHistorico(hq), null, 5));
            } catch (_e) {}
            this._refresh();
        }
    }

    // ---- Colar no app de trás ----------------------------------------------

    async _pasteText(text) {
        this._consumed = true;
        if (this._panel)
            this._close();
        const win = this._prevWin;
        if (win && global.display.focus_window !== win)
            win.activate(global.get_current_time());
        await sleep(250);
        await pasteViaClipboard(text, false);
    }

    // ---- Alt+A: ações no texto selecionado --------------------------------

    async openTextActions(fromLauncher = false) {
        if (!aiOn('acoes')) {
            aiOffNotice('As ações no texto');
            return;
        }
        // O texto selecionado (seleção primária); sem seleção, o que está copiado.
        let text = (await clipboardText(St.ClipboardType.PRIMARY)).trim();
        let from = 'selecionado';
        if (!text || fromLauncher) {
            const copied = (await clipboardText()).trim();
            if (!text || (fromLauncher && copied)) {
                text = copied;
                from = 'copiado';
            }
        }
        if (!text) {
            Main.notify('Clippit', `Selecione (ou copie) um texto e aperte ${keyLabel('acoes', '+')}.`);
            return;
        }
        if (this._panel && !fromLauncher)
            this._close();
        this._selText = text;
        this._selFrom = from;
        this._tx = null;
        if (!this._panel)
            this.open('texto');
        else
            this._enterView('texto');
    }

    // Comandos de IA somem do lançador quando a função está desligada.
    _aiFilter(items) {
        const need = {'cmd:ia': 'chat', 'cmd:conversas': 'chat', 'cmd:acoes': 'acoes', 'cmd:atividade': 'chat'};
        return items.filter(it => {
            if (it.id === 'cmd:cofre' && !confOn('cofre', true))
                return false;
            if (it.id === 'cmd:devtools' && !devtoolsOn())
                return false;
            return !need[it.id] || aiOn(need[it.id]);
        });
    }

    async _carregarDevFonte() {
        const gen = ++this._gen;
        let texto = (await clipboardText()).trim();
        if (!texto) {
            try {
                const out = await runProcess([BUSCA_CMD, 'historico', '', '--limite', '1'], null, 4);
                const lista = JSON.parse(out);
                texto = String(lista[0]?.texto ?? '').trim();
            } catch (_e) {}
        }
        if (gen !== this._gen || !this._panel)
            return;
        this._devSrc = texto;
        if (this._view === 'devtools')
            this._refresh();
    }

    _devtoolsItems(q) {
        if (this._devOut)
            return [];
        const preview = (this._devSrc ?? '').replace(/\s+/g, ' ').slice(0, 80);
        const section = preview
            ? `Entrada: “${preview}${(this._devSrc?.length ?? 0) > 80 ? '…' : ''}”`
            : 'Sem texto — cole ou copie algo antes';
        return DEVTOOLS_ITENS
            .map((a, i) => ({a, s: q ? Math.max(matchScore(q, a.title), ...a.words.map(w => matchScore(q, w) * 0.85)) : 100 - i}))
            .filter(x => x.s >= 35)
            .map(({a, s}) => ({
                id: `dev:${a.id}`, section, icon: 'utilities-terminal-symbolic', score: s, title: a.title,
                subtitle: a.id === 'jwt' ? devtoolsRotuloAvisoJwt() : 'Enter gera o resultado',
                hint: 'Aplicar', keepOpen: true,
                run: () => this._executarDev(a.id, a.title),
            }));
    }

    _executarDev(id, title) {
        const r = id === 'uuid' ? devtoolsExecutar(id, '') : devtoolsExecutar(id, this._devSrc ?? '');
        this._devOut = {title, ...(r.ok ? {text: r.resultado} : {error: r.erro})};
        this._entry.text = '';
        this._renderDev();
    }

    _renderDev() {
        const out = this._devOut;
        if (!out || !this._panel)
            return;
        this._scroll.hide();
        this._detailScroll.hide();
        this._vsep.hide();
        this._answerScroll.show();
        this._chatEmpty.hide();
        this._back.visible = true;
        this._modeLabel.text = 'Ferramentas dev';
        this._chatBox.destroy_all_children();
        const head = new St.Label({text: out.title, style: LSTYLE.stepTitle});
        head.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        this._chatBox.add_child(head);
        const body = new St.Label({style: LSTYLE.aiText});
        body.clutter_text.line_wrap = true;
        body.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        body.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        const shown = out.error ? `Erro: ${out.error}` : out.text ?? '';
        body.clutter_text.set_markup(out.error ? esc(shown) : esc(shown));
        this._chatBox.add_child(body);
        this._setFooter('Ferramentas dev', 'tools-symbolic',
            [{label: 'Copiar', key: '↵'}, {label: 'Colar', key: keyLabel('copiar')}, {label: 'Voltar', key: '⌫'}]);
    }

    _textActionItems(q) {
        if (!this._selText)
            return [{id: 'tx-vazio', title: `Selecione um texto em qualquer app e aperte ${keyLabel('acoes', '+')}`, subtitle: '',
                icon: 'edit-select-all-symbolic', score: 0, keepOpen: true, run: () => {}}];
        const preview = this._selText.replace(/\s+/g, ' ').slice(0, 70);
        const section = `Texto ${this._selFrom}: “${preview}${this._selText.length > 70 ? '…' : ''}”`;
        const items = TEXT_ACTIONS
            .map(a => ({a, s: q ? Math.max(matchScore(q, a.title), ...a.words.map(w => matchScore(q, w) * 0.8)) : 100}))
            .filter(x => x.s >= 40)
            .map(({a, s}) => ({
                id: `tx:${a.acao}`, section, icon: a.icon, score: s, title: a.title, subtitle: '', hint: 'Fazer',
                keepOpen: true, run: () => this._runTx(a.acao, a.title),
            }));
        if (q)
            items.unshift({
                id: 'tx:livre', section, icon: 'document-edit-symbolic', score: 1000, title: `Fazer: ${q}`,
                subtitle: 'Pedido livre sobre o texto', hint: 'Fazer', keepOpen: true,
                run: () => this._runTx('', q, q),
            });
        return items;
    }

    async _runTx(acao, title, instrucao = '') {
        if (acao === 'perguntar') {
            // Vai para o chat com o texto anexado.
            const text = this._selText;
            this._enterView('ia');
            this._attachToken(null, {tipo: 'texto', nome: 'seleção', texto: text});
            return;
        }
        const tx = this._tx = {title, pending: true, text: '', live: ''};
        this._entry.text = '';
        this._render();
        const statusFile = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-correct', 'agente-status']);
        try {
            GLib.file_set_contents(statusFile, '');
        } catch (_e) {}
        const pollId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 200, () => {
            if (this._tx !== tx || !tx.pending)
                return GLib.SOURCE_REMOVE;
            try {
                const st = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(statusFile)[1]).trim() || '{}');
                if ((st.texto ?? '') !== tx.live && this._txLabel) {
                    tx.live = st.texto ?? '';
                    this._txLabel.clutter_text.set_markup(mdToMarkup(tx.live));
                }
            } catch (_e) {}
            return GLib.SOURCE_CONTINUE;
        });
        try {
            const out = await runProcess([CORRECTOR_CMD, '--transformar'],
                JSON.stringify({acao, texto: this._selText, instrucao}), 240);
            tx.text = out.trim();
        } catch (e) {
            tx.error = iaReason(e) || e.message;
        } finally {
            tx.pending = false;
            GLib.source_remove(pollId);
        }
        if (this._panel && this._tx === tx)
            this._render();
    }

    _renderTx() {
        const tx = this._tx;
        this._scroll.hide();
        this._detailScroll.hide();
        this._vsep.hide();
        this._answerScroll.show();
        this._chatEmpty.hide();
        this._back.visible = true;
        this._modeLabel.text = 'Texto selecionado';
        this._chatBox.destroy_all_children();
        this._stepsBox = null;
        this._liveText = null;
        const head = new St.BoxLayout({style: 'spacing: 8px;'});
        if (tx.pending) {
            const ring = makeRing(14);
            ring.start();
            ring.actor.y_align = Clutter.ActorAlign.CENTER;
            head.add_child(ring.actor);
        }
        head.add_child(new St.Label({text: tx.pending ? `${tx.title}…` : tx.title, style: LSTYLE.stepTitle,
            y_align: Clutter.ActorAlign.CENTER}));
        this._chatBox.add_child(head);
        this._txLabel = new St.Label({style: LSTYLE.aiText});
        this._txLabel.clutter_text.line_wrap = true;
        this._txLabel.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        const shown = tx.error ? `Não consegui: ${tx.error}` : tx.pending ? tx.live : tx.text;
        if (shown)
            this._txLabel.clutter_text.set_markup(tx.error ? esc(shown) : mdToMarkup(shown));
        this._chatBox.add_child(this._txLabel);
        this._setFooter('Texto selecionado', 'edit-select-all-symbolic', tx.pending ? [{label: 'Escrevendo…'}]
            : [{label: 'Colar no lugar', key: '↵'}, {label: 'Copiar', key: keyLabel('copiar')}, {label: 'Voltar', key: '⌫'}]);
    }

    // ---- Snippets (;gatilho) ------------------------------------------------

    _snippetItems(q) {
        const items = [];
        const make = q.match(/^;([^\s=]+)\s*=\s*([\s\S]+)$/);
        if (make) {
            const gat = `;${make[1]}`;
            items.push({
                id: 'snip:novo', section: 'Snippets', icon: 'list-add-symbolic', score: 1000,
                title: `Criar snippet ${gat}`, subtitle: make[2].slice(0, 80), hint: 'Criar', keepOpen: true,
                run: () => {
                    const list = loadSnippets().filter(x => x.gatilho !== gat);
                    list.push({gatilho: gat, nome: make[1], texto: make[2].replaceAll('\\n', '\n')});
                    saveSnippets(list);
                    Main.notify('Clippit', `Snippet ${gat} criado. Digite ${gat} e espaço em qualquer campo.`);
                    this._entry.text = ';';
                },
            });
            return items;
        }
        const term = q.slice(1);
        for (const sn of loadSnippets()) {
            const sc = term ? Math.max(matchScore(term, sn.gatilho.slice(1)), matchScore(term, sn.nome ?? '') * 0.9,
                matchScore(term, sn.texto) * 0.5) : 100;
            if (sc < 40)
                continue;
            items.push({
                id: `snip:${sn.gatilho}`, section: 'Snippets', icon: 'insert-text-symbolic', score: sc,
                title: `${sn.gatilho}  ${sn.nome ?? ''}`, subtitle: sn.texto.replace(/\s+/g, ' ').slice(0, 90), hint: 'Colar',
                run: async () => this._pasteText(await expandSnippet(sn.texto)),
                alt: async () => {
                    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, await expandSnippet(sn.texto));
                    Main.notify('Clippit', 'Snippet copiado.');
                },
            });
        }
        items.sort((a, b) => b.score - a.score);
        items.push({
            id: 'snip:editar', section: 'Snippets', icon: 'document-edit-symbolic', score: 0,
            title: 'Editar snippets', subtitle: 'Abre o arquivo · ou digite ;gatilho = texto', hint: 'Abrir',
            run: () => {
                if (!GLib.file_test(SNIPPETS_FILE, GLib.FileTest.EXISTS))
                    saveSnippets([{gatilho: ';data', nome: 'Data de hoje', texto: '{data}'},
                        {gatilho: ';obg', nome: 'Agradecimento', texto: 'Muito obrigado! Qualquer coisa, estou à disposição.'}]);
                Gio.AppInfo.launch_default_for_uri(`file://${SNIPPETS_FILE}`, global.create_app_launch_context(0, -1));
            },
        });
        return items;
    }

    // ---- Seletor de emoji em grade (":" ou "Emoji e símbolos") ----------------

    _emojiData() {
        if (this._emoji2)
            return this._emoji2;
        const cache = GLib.build_filenamev([GLib.get_user_cache_dir(), 'clippit', 'emoji-v2.json']);
        try {
            const list = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(cache)[1]));
            this._emoji2 = list.map(x => ({e: x.e, desc: x.d, cat: x.c, words: x.w, all: fold(x.w.join(' | '))}));
        } catch (_e) {
            if (!this._emojiLoading) {
                this._emojiLoading = true;
                runProcess([BUSCA_CMD, 'emoji'], null, 30).then(() => {
                    this._emojiLoading = false;
                    this._render();
                }).catch(e => console.log(`${TAG} emoji: ${e.message}`));
            }
            return null;
        }
        return this._emoji2;
    }

    _emojiPrefsFile() {
        return GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'emoji.json']);
    }

    _emojiPrefs() {
        if (!this._ePrefs) {
            try {
                this._ePrefs = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(this._emojiPrefsFile())[1]));
            } catch (_e) {
                this._ePrefs = {fixados: ['❤️', '👋', '👍', '🚀', '🎉', '🙏'], recentes: []};
            }
        }
        return this._ePrefs;
    }

    _saveEmojiPrefs() {
        try {
            GLib.file_set_contents(this._emojiPrefsFile(), JSON.stringify(this._ePrefs));
        } catch (_e) {}
    }

    // Seções da grade: [{title, items}] conforme busca e categoria.
    _emojiSections(q) {
        const data = this._emojiData();
        if (!data)
            return null;
        const byE = new Map(data.map(x => [x.e, x]));
        const prefs = this._emojiPrefs();
        const term = fold(q.trim());
        if (term) {
            const first = term.split(/\s+/)[0];
            const found = data.filter(x => x.all.includes(first))
                .map(x => ({x, s: Math.max(...x.words.map(w => matchScore(q.trim(), w))) + matchScore(q.trim(), x.desc) * 0.3 -
                    x.desc.length * 0.1 + (POPULAR_EMOJI.includes(x.e) ? 15 : 0)}))
                .filter(y => y.s >= 45).sort((a, b) => b.s - a.s).slice(0, 96).map(y => y.x);
            return [{title: found.length ? 'Resultados' : 'Nenhum emoji com esse nome', items: found}];
        }
        const pick = list => list.map(e => byE.get(e) ?? {e, desc: e, words: []}).filter(Boolean);
        const sections = [];
        const cat = this._emojiCat ?? 'Sorrisos e emoções';
        if (cat === 'Fixados' || !this._emojiCat) {
            sections.push({title: 'Fixados', items: pick(prefs.fixados)});
            if (prefs.recentes.length)
                sections.push({title: 'Recentes', items: pick(prefs.recentes.slice(0, 16))});
        }
        if (cat !== 'Fixados')
            sections.push({title: cat, items: data.filter(x => x.cat === cat)});
        return sections;
    }

    _emojiCats() {
        return ['Fixados', 'Sorrisos e emoções', 'Pessoas', 'Animais e natureza', 'Comida e bebida', 'Viagens e lugares',
            'Atividades', 'Objetos', 'Símbolos', 'Bandeiras'];
    }

    _paintEmojiBar() {
        const bar = this._emojiBar;
        bar.destroy_all_children();
        const cur = this._emojiCat ?? 'Sorrisos e emoções';
        const searching = Boolean(this._entry.text.trim());
        for (const c of this._emojiCats()) {
            const on = !searching && c === cur;
            const b = new St.Button({label: c, style: on ? LSTYLE.chipOn : LSTYLE.chip, can_focus: false, reactive: true});
            b.connect('clicked', () => {
                this._emojiCat = c;
                this._emojiSel = 0;
                this._entry.text = '';
                this._render();
            });
            bar.add_child(b);
        }
    }

    _renderEmoji() {
        this._scroll.hide();
        this._detailScroll.hide();
        this._vsep.hide();
        this._answerScroll.show();
        this._chatEmpty.hide();
        this._emojiBar.show();
        this._paintEmojiBar();
        const box = this._chatBox;
        box.destroy_all_children();
        this._stepsBox = null;
        this._liveText = null;
        const gadj = this._chatScrollBox?.vadjustment;
        gadj?.remove_transition?.('value');
        if (gadj)
            gadj.value = 0; // a grade sempre começa no topo
        const sections = this._emojiSections(this._entry.text);
        if (!sections) {
            box.add_child(new St.Label({text: 'Carregando os emoji…', style: `${TX.small} padding: 12px 0;`}));
            return;
        }
        // Colunas pela largura da janela; quadradinhos ocupam a linha toda.
        const avail = (this._W ?? LAUNCH_WIDTH) - 2 - 2 * T.pad;
        const gap = 8;
        const cols = Math.max(6, Math.floor((avail + gap) / (72 + gap)));
        const size = Math.floor((avail - gap * (cols - 1)) / cols);
        this._emojiFlat = [];
        this._emojiRows = [];
        const grid = compat.box({vertical: true, style: `spacing: 8px;`});
        for (const sec of sections) {
            grid.add_child(new St.Label({text: sec.title, style: LSTYLE.emojiSection}));
            for (let i = 0; i < sec.items.length; i += cols) {
                const row = new St.BoxLayout({style: LSTYLE.emojiRow});
                const rowIdx = [];
                for (const x of sec.items.slice(i, i + cols)) {
                    const idx = this._emojiFlat.length;
                    const tile = new St.Button({style: LSTYLE.tile, reactive: true, can_focus: false, track_hover: true,
                        width: size, height: Math.min(size, 76)});
                    tile.set_child(new St.Label({text: x.e, style: LSTYLE.tileGlyph,
                        x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER}));
                    tile.connect('notify::hover', () => tile.hover && this._emojiSelect(idx, false));
                    tile.connect('clicked', () => {
                        this._emojiSelect(idx, false);
                        this._emojiUse(false);
                    });
                    row.add_child(tile);
                    this._emojiFlat.push({x, tile, row: this._emojiRows.length, col: rowIdx.length});
                    rowIdx.push(idx);
                }
                this._emojiRows.push(rowIdx);
                grid.add_child(row);
            }
        }
        box.add_child(grid);
        this._emojiSel = Math.min(this._emojiSel ?? 0, Math.max(0, this._emojiFlat.length - 1));
        this._emojiSelect(this._emojiSel, true);
    }

    _emojiSelect(i, scroll) {
        const flat = this._emojiFlat ?? [];
        if (!flat.length) {
            this._setFooter('Emoji', 'face-smile-symbolic', []);
            return;
        }
        flat[this._emojiSel]?.tile.set_style(LSTYLE.tile);
        this._emojiSel = Math.max(0, Math.min(flat.length - 1, i));
        const cur = flat[this._emojiSel];
        cur.tile.set_style(LSTYLE.tileOn);
        const pinned = this._emojiPrefs().fixados.includes(cur.x.e);
        this._setFooter(`${cur.x.e}  ${cur.x.desc}`, 'face-smile-symbolic', [{label: 'Colar', key: '↵'},
            {label: 'Copiar', key: keyLabel('copiar')}, {label: pinned ? 'Desafixar' : 'Fixar', key: keyLabel('fixar')},
            {label: 'Categoria', key: keyLabel('categoria')}]);
        if (scroll) {
            GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
                const adj = this._chatScrollBox?.vadjustment;
                const t = flat[this._emojiSel]?.tile;
                if (adj && t?.get_parent()) {
                    const [, ty] = t.get_transformed_position();
                    const [, by] = this._chatScrollBox.get_transformed_position();
                    const y = ty - by + adj.value;
                    if (y < adj.value + 30)
                        adj.ease(Math.max(0, y - 40), {duration: 140, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
                    else if (y + t.height > adj.value + adj.page_size - 10)
                        adj.ease(y + t.height - adj.page_size + 20, {duration: 140, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
                }
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    _emojiKey(sym, ev) {
        const copy = modIs(ev, 'copiar');
        const shift = (ev.get_state() & Clutter.ModifierType.SHIFT_MASK) !== 0;
        const flat = this._emojiFlat ?? [];
        const cur = flat[this._emojiSel];
        if (cur && keyIs(ev, 'fixar')) {
            const p = this._emojiPrefs();
            p.fixados = p.fixados.includes(cur.x.e) ? p.fixados.filter(e => e !== cur.x.e) : [...p.fixados, cur.x.e];
            this._saveEmojiPrefs();
            this._render();
            return true;
        }
        if (keyIs(ev, 'categoria', true)) {
            // Troca de categoria (com Shift volta).
            const cats = this._emojiCats();
            const i = cats.indexOf(this._emojiCat ?? 'Sorrisos e emoções');
            this._emojiCat = cats[(i + (shift || sym === Clutter.KEY_ISO_Left_Tab ? cats.length - 1 : 1)) % cats.length];
            this._emojiSel = 0;
            this._entry.text = '';
            this._render();
            return true;
        }
        const moveRow = d => {
            if (!cur)
                return;
            const r = Math.max(0, Math.min(this._emojiRows.length - 1, cur.row + d));
            const row = this._emojiRows[r];
            this._emojiSelect(row[Math.min(cur.col, row.length - 1)], true);
        };
        switch (sym) {
        case Clutter.KEY_Left:
            this._emojiSelect(this._emojiSel - 1, true);
            return true;
        case Clutter.KEY_Right:
            this._emojiSelect(this._emojiSel + 1, true);
            return true;
        case Clutter.KEY_Up:
            moveRow(-1);
            return true;
        case Clutter.KEY_Down:
            moveRow(1);
            return true;
        case Clutter.KEY_Return:
        case Clutter.KEY_KP_Enter:
        case Clutter.KEY_ISO_Enter:
            this._emojiUse(copy);
            return true;
        }
        return false;
    }

    _emojiUse(copyOnly) {
        const cur = this._emojiFlat?.[this._emojiSel];
        if (!cur)
            return;
        const p = this._emojiPrefs();
        p.recentes = [cur.x.e, ...p.recentes.filter(e => e !== cur.x.e)].slice(0, 24);
        this._saveEmojiPrefs();
        if (copyOnly) {
            St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, cur.x.e);
            this._consumed = true;
            this._close();
            Main.notify('Clippit', `${cur.x.e} copiado.`);
        } else {
            this._pasteText(cur.x.e);
        }
    }

    // ---- Emoji (:nome) ------------------------------------------------------

    _emojiItems(q) {
        if (!this._emoji) {
            // Lista gerada pelo clippit-busca (IBus, nomes em português) e guardada em cache.
            const cache = GLib.build_filenamev([GLib.get_user_cache_dir(), 'clippit', 'emoji.json']);
            try {
                const list = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(cache)[1]));
                this._emoji = list.map(x => ({e: x.e, desc: x.d, words: x.w, all: fold(x.w.join(' | '))}));
            } catch (_e) {
                if (!this._emojiLoading) {
                    this._emojiLoading = true;
                    runProcess([BUSCA_CMD, 'emoji'], null, 30).then(() => {
                        this._emojiLoading = false;
                        this._refresh();
                    }).catch(e => console.log(`${TAG} emoji: ${e.message}`));
                }
                return [{id: 'emoji-carregando', section: 'Emoji', icon: 'face-smile-symbolic', score: 0,
                    title: 'Carregando os emoji…', subtitle: '', keepOpen: true, run: () => {}}];
            }
        }
        const term = q.trim();
        const ft = fold(term);
        const scored = this._emoji
            .filter(x => ft && x.all.includes(ft.split(/\s+/)[0]))
            // Desempate: o nome principal parecido e curto ganha (:coração → ❤️).
            .map(x => ({x, s: Math.max(...x.words.map(w => matchScore(term, w))) + matchScore(term, x.desc) * 0.3 -
                x.desc.length * 0.1 + (POPULAR_EMOJI.includes(x.e) ? 15 : 0)}))
            .filter(y => y.s >= 45)
            .sort((a, b) => b.s - a.s)
            .slice(0, 40);
        if (!scored.length)
            return [{id: 'emoji-vazio', section: 'Emoji', icon: 'face-smile-symbolic', score: 0,
                title: term ? 'Nenhum emoji com esse nome' : 'Digite o nome: :coração, :fogo, :ok', subtitle: '', keepOpen: true,
                run: () => {}}];
        return scored.map(({x, s}) => ({
            id: `emoji:${x.e}`, section: 'Emoji', emoji: x.e, score: s, title: x.desc,
            subtitle: [...new Set(x.words)].slice(1, 5).join(', '), hint: 'Colar',
            run: () => this._pasteText(x.e),
            alt: () => {
                St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, x.e);
                Main.notify('Clippit', `${x.e} copiado.`);
            },
        }));
    }

    // ---- Atalhos com número ------------------------------------------------

    _quickNumberItems(q) {
        const items = [];
        let m = q.match(/^timer\s+(\d+(?:[.,]\d+)?)\s*(min|m|minutos?)?\s*(.*)$/i);
        if (m) {
            const min = parseFloat(m[1].replace(',', '.'));
            const label = m[3]?.trim() || `Timer de ${m[1]} min`;
            items.push({id: 'timer', section: 'Comandos', icon: 'alarm-symbolic', score: 990,
                title: `Timer de ${m[1]} min`, subtitle: m[3]?.trim() || 'Avisa com notificação e som', hint: 'Marcar',
                run: () => {
                    this.addReminder(min, label);
                    Main.notify('Clippit', `Timer de ${m[1]} min marcado.`);
                }});
        }
        m = q.match(/^vol(?:ume)?\s+(\d{1,3})\s*%?$/i);
        if (m) {
            const v = Math.min(150, +m[1]);
            items.push({id: 'volume', section: 'Comandos', icon: 'audio-volume-high-symbolic', score: 990,
                title: `Volume em ${v}%`, subtitle: 'Saída de som padrão', hint: 'Aplicar',
                run: () => Gio.Subprocess.new(['wpctl', 'set-volume', '-l', '1.5', '@DEFAULT_AUDIO_SINK@', `${v}%`], Gio.SubprocessFlags.NONE)});
        }
        m = q.match(/^brilho\s+(\d{1,3})\s*%?$/i);
        if (m) {
            const v = Math.max(1, Math.min(100, +m[1]));
            items.push({id: 'brilho', section: 'Comandos', icon: 'display-brightness-symbolic', score: 990,
                title: `Brilho em ${v}%`, subtitle: 'Tela do notebook', hint: 'Aplicar',
                run: () => this._setBrightness(v)});
        }
        return items;
    }

    // ---- Controles do sistema ---------------------------------------------

    _dbusGet(name, path, iface, prop) {
        try {
            const r = Gio.DBus.session.call_sync(name, path, 'org.freedesktop.DBus.Properties', 'Get',
                new GLib.Variant('(ss)', [iface, prop]), null, Gio.DBusCallFlags.NONE, 500, null);
            return r.deepUnpack()[0].deepUnpack();
        } catch (_e) {
            return null;
        }
    }

    _dbusSet(name, path, iface, prop, variant) {
        Gio.DBus.session.call(name, path, 'org.freedesktop.DBus.Properties', 'Set',
            new GLib.Variant('(ssv)', [iface, prop, variant]), null, Gio.DBusCallFlags.NONE, 2000, null, null);
    }

    _setBrightness(v) {
        this._dbusSet('org.gnome.SettingsDaemon.Power', '/org/gnome/SettingsDaemon/Power',
            'org.gnome.SettingsDaemon.Power.Screen', 'Brightness', new GLib.Variant('i', v));
    }

    _controlCommands() {
        const iface = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        const notif = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
        const dark = iface.get_string('color-scheme') === 'prefer-dark';
        const dnd = !notif.get_boolean('show-banners');
        // Lido uma vez por abertura (a busca roda a cada letra).
        if (this._btState === undefined)
            this._btState = this._dbusGet('org.gnome.SettingsDaemon.Rfkill', '/org/gnome/SettingsDaemon/Rfkill',
                'org.gnome.SettingsDaemon.Rfkill', 'BluetoothAirplaneMode');
        const btOff = this._btState;
        const sh = cmd => () => Gio.Subprocess.new(['sh', '-c', cmd], Gio.SubprocessFlags.NONE);
        const step = (method) => () => Gio.DBus.session.call('org.gnome.SettingsDaemon.Power', '/org/gnome/SettingsDaemon/Power',
            'org.gnome.SettingsDaemon.Power.Screen', method, null, null, Gio.DBusCallFlags.NONE, 2000, null, null);
        return [
            {id: 'ctl:wifi', key: 'ctl:wifi', icon: 'network-wireless-symbolic', title: 'Wi-Fi (liga/desliga)', subtitle: 'Sistema',
                words: ['wifi', 'wi-fi', 'internet', 'rede sem fio'], hint: 'Alternar',
                run: sh('if [ "$(nmcli radio wifi)" = enabled ]; then nmcli radio wifi off; else nmcli radio wifi on; fi')},
            {id: 'ctl:bt', key: 'ctl:bt', icon: 'bluetooth-active-symbolic',
                title: btOff === null ? 'Bluetooth (liga/desliga)' : btOff ? 'Ligar Bluetooth' : 'Desligar Bluetooth',
                subtitle: btOff === null ? 'Sistema' : btOff ? 'Está desligado' : 'Está ligado', words: ['bluetooth', 'bt', 'fone'],
                hint: 'Alternar', run: () => this._dbusSet('org.gnome.SettingsDaemon.Rfkill', '/org/gnome/SettingsDaemon/Rfkill',
                    'org.gnome.SettingsDaemon.Rfkill', 'BluetoothAirplaneMode', new GLib.Variant('b', !btOff))},
            {id: 'ctl:dark', key: 'ctl:dark', icon: 'weather-clear-night-symbolic', title: dark ? 'Usar tema claro' : 'Usar modo escuro',
                subtitle: dark ? 'Modo escuro está ligado' : 'Modo escuro está desligado', words: ['modo escuro', 'tema', 'dark', 'claro'],
                hint: 'Alternar', run: () => iface.set_string('color-scheme', dark ? 'default' : 'prefer-dark')},
            {id: 'ctl:dnd', key: 'ctl:dnd', icon: 'notifications-disabled-symbolic', title: dnd ? 'Desligar o Não perturbe' : 'Ligar o Não perturbe',
                subtitle: dnd ? 'Notificações escondidas' : 'Notificações aparecendo', words: ['nao perturbe', 'notificacoes', 'silencio', 'foco'],
                hint: 'Alternar', run: () => notif.set_boolean('show-banners', dnd)},
            {id: 'ctl:mute', key: 'ctl:mute', icon: 'audio-volume-muted-symbolic', title: 'Som mudo (liga/desliga)', subtitle: 'Saída de som',
                words: ['mudo', 'mute', 'silenciar', 'som'], hint: 'Alternar', run: sh('wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle')},
            {id: 'ctl:volup', key: 'ctl:volup', icon: 'audio-volume-high-symbolic', title: 'Aumentar o volume', subtitle: '+10% · ou "volume 50"',
                words: ['volume', 'mais alto', 'aumentar som'], hint: 'Aplicar', run: sh('wpctl set-volume -l 1.5 @DEFAULT_AUDIO_SINK@ 10%+')},
            {id: 'ctl:voldown', key: 'ctl:voldown', icon: 'audio-volume-low-symbolic', title: 'Diminuir o volume', subtitle: '−10%',
                words: ['volume', 'mais baixo', 'abaixar som'], hint: 'Aplicar', run: sh('wpctl set-volume @DEFAULT_AUDIO_SINK@ 10%-')},
            {id: 'ctl:brup', key: 'ctl:brup', icon: 'display-brightness-symbolic', title: 'Aumentar o brilho', subtitle: 'ou "brilho 70"',
                words: ['brilho', 'tela mais clara'], hint: 'Aplicar', run: step('StepUp')},
            {id: 'ctl:brdown', key: 'ctl:brdown', icon: 'display-brightness-symbolic', title: 'Diminuir o brilho', subtitle: 'Tela',
                words: ['brilho', 'tela mais escura'], hint: 'Aplicar', run: step('StepDown')},
        ];
    }

    // ---- Janelas (a que estava em foco antes do lançador) -----------------

    _windowCommands() {
        const w = this._prevWin;
        if (!w)
            return [];
        const name = w.get_title() ?? 'janela';
        const mk = (op, title, icon, words) => ({
            id: `win:${op}`, key: `win:${op}`, icon, title, subtitle: name, words: ['janela', 'window', ...words],
            hint: 'Aplicar', run: () => this._winOp(w, op),
        });
        return [
            mk('left', 'Janela na metade esquerda', 'view-dual-symbolic', ['esquerda', 'left', 'lado']),
            mk('right', 'Janela na metade direita', 'view-dual-symbolic', ['direita', 'right', 'lado']),
            mk('max', 'Maximizar janela', 'window-maximize-symbolic', ['maximizar', 'tela toda']),
            mk('restore', 'Restaurar tamanho da janela', 'window-restore-symbolic', ['restaurar', 'desmaximizar']),
            mk('center', 'Centralizar janela', 'focus-windows-symbolic', ['centralizar', 'meio']),
            mk('monitor', 'Mandar janela para o outro monitor', 'video-display-symbolic', ['monitor', 'tela', 'outra tela']),
            mk('full', 'Tela cheia (liga/desliga)', 'view-fullscreen-symbolic', ['tela cheia', 'fullscreen']),
            mk('min', 'Minimizar janela', 'window-minimize-symbolic', ['minimizar', 'esconder']),
            mk('close', 'Fechar janela', 'window-close-symbolic', ['fechar', 'close']),
        ];
    }

    // ---- Janelas e print para a IA (via D-Bus) -----------------------------

    _normalWindows() {
        return global.display.list_all_windows().filter(w => w.get_window_type() === Meta.WindowType.NORMAL &&
            !w.is_skip_taskbar());
    }

    _listWindows() {
        const tracker = Shell.WindowTracker.get_default();
        return this._normalWindows().map(w => ({
            id: String(w.get_id()), titulo: w.get_title() ?? '', app: tracker.get_window_app(w)?.get_name() ?? '',
            area: (w.get_workspace()?.index() ?? 0) + 1, monitor: w.get_monitor() + 1,
            atual: w === this._prevWin, maximizada: compat.estaMaximizada(w), minimizada: w.minimized, pid: w.get_pid(),
        }));
    }

    // alvo: "atual" (a janela de trás do lançador), um id, ou parte do nome do app/título.
    _findWindows(alvo) {
        const a = (alvo ?? '').trim().toLowerCase();
        const all = this._normalWindows();
        if (!a || ['atual', 'ativa', 'essa', 'esta', 'foco'].includes(a))
            return this._prevWin ? [this._prevWin] : [];
        const byId = all.filter(w => String(w.get_id()) === a);
        if (byId.length)
            return byId;
        // Nome do app primeiro (exato, começo, pedaço); o título só se nenhum app bater.
        const tracker = Shell.WindowTracker.get_default();
        const app = w => (tracker.get_window_app(w)?.get_name() ?? '').toLowerCase();
        for (const test of [n => n === a, n => n.startsWith(a), n => n.includes(a)]) {
            const hit = all.filter(w => test(app(w)));
            if (hit.length)
                return hit;
        }
        return all.filter(w => (w.get_title() ?? '').toLowerCase().includes(a));
    }

    _aiWindowOp(acao, alvo) {
        const ops = {focar: 'focus', fechar: 'close', maximizar: 'max', restaurar: 'restore', minimizar: 'min',
            esquerda: 'left', direita: 'right', centralizar: 'center', outro_monitor: 'monitor', tela_cheia: 'full'};
        const area = /^area_(\d+)$/.exec(acao ?? '');
        if (!ops[acao] && !area)
            return {erro: `ação desconhecida: ${acao}`};
        const wins = this._findWindows(alvo);
        if (!wins.length)
            return {erro: `nenhuma janela encontrada para "${alvo}"`};
        const tracker = Shell.WindowTracker.get_default();
        const names = wins.map(w => `${tracker.get_window_app(w)?.get_name() ?? ''} — ${w.get_title() ?? ''}`);
        if (acao === 'focar') {
            // Só marca: quem dá o foco é o _runActions, depois que o lançador sai da frente.
            return {ok: true, focar: String(wins[0].get_id()), janelas: names.slice(0, 1)};
        }
        for (const w of wins) {
            if (area) {
                const n = Math.max(1, parseInt(area[1]));
                const wsm = global.workspace_manager;
                while (wsm.get_n_workspaces() < n)
                    wsm.append_new_workspace(false, global.get_current_time());
                w.change_workspace_by_index(n - 1, false);
            } else {
                this._winOp(w, ops[acao]);
            }
        }
        return {ok: true, janelas: names};
    }

    async _aiPrint(onde, caminho) {
        const win = this._prevWin;
        const r = onde === 'janela' && win && !win.minimized ? win.get_frame_rect()
            : global.display.get_monitor_geometry(win?.get_monitor() ?? global.display.get_primary_monitor());
        // O lançador some da foto: fica transparente só durante o print.
        const hide = [this._panel, this._side].filter(Boolean);
        hide.forEach(a => (a.opacity = 0));
        try {
            await sleep(180);
            await new Promise((res, rej) => {
                const stream = Gio.File.new_for_path(caminho).replace(null, false, Gio.FileCreateFlags.NONE, null);
                new Shell.Screenshot().screenshot_area(r.x, r.y, r.width, r.height, stream, (o, res2) => {
                    try {
                        o.screenshot_area_finish(res2);
                        stream.close(null);
                        res();
                    } catch (e) {
                        stream.close(null);
                        rej(e);
                    }
                });
            });
        } finally {
            hide.forEach(a => (a.opacity = 255));
        }
        const tracker = Shell.WindowTracker.get_default();
        return onde === 'janela' && win ? `${tracker.get_window_app(win)?.get_name() ?? ''} — ${win.get_title() ?? ''}` : 'tela';
    }

    // Uma foto por monitor, para o clippit-captura congelar a tela. Cada PNG vai para `pasta` (que o programa
    // criou, 0700, dentro do runtime do usuário) e o resultado é o manifesto em JSON (ver capturaManifesto).
    // Se o Alt+P já fotografou (ver Captura._abrir), entrega essas fotos: a tela como estava no instante da tecla,
    // com o lançador ou o histórico do Clippit abertos, se estavam. Senão fotografa agora. Nada some da foto: ela
    // mostra o que a pessoa vê.
    async _aiCapturar(pasta) {
        if (!capturaPastaValida(pasta, GLib.get_user_runtime_dir())
            || !GLib.file_test(pasta, GLib.FileTest.IS_DIR) || GLib.file_test(pasta, GLib.FileTest.IS_SYMLINK))
            throw new Error('pasta de trabalho inválida');
        const captura = this._c?._captura;
        captura?._marca('o programa pediu a foto');
        const json = await (captura?.fotos ? captura.fotos.entregar(pasta) : capturaFotografarAgora(pasta));
        captura?._marca('fotos gravadas e entregues ao programa');
        return json;
    }

    _winOp(w, op) {
        const t = global.get_current_time();
        const wa = w.get_work_area_current_monitor();
        const unmax = () => {
            if (compat.estaMaximizada(w))
                compat.desmaximizar(w);
        };
        switch (op) {
        case 'left':
        case 'right': {
            unmax();
            const half = Math.floor(wa.width / 2);
            w.move_resize_frame(true, op === 'left' ? wa.x : wa.x + half, wa.y, half, wa.height);
            break;
        }
        case 'max':
            compat.maximizar(w);
            break;
        case 'restore':
            unmax();
            break;
        case 'center': {
            unmax();
            const r = w.get_frame_rect();
            w.move_frame(true, wa.x + Math.round((wa.width - r.width) / 2), wa.y + Math.round((wa.height - r.height) / 2));
            break;
        }
        case 'monitor': {
            const n = global.display.get_n_monitors();
            if (n > 1)
                w.move_to_monitor((w.get_monitor() + 1) % n);
            break;
        }
        case 'full':
            if (w.is_fullscreen())
                w.unmake_fullscreen();
            else
                w.make_fullscreen();
            break;
        case 'min':
            w.minimize();
            return;
        case 'close':
            w.delete(t);
            return;
        }
        w.activate(t);
    }

    // ---- Jogos sempre na placa dedicada ------------------------------------

    _watchGames() {
        const cmd = clippitTool('clippit-jogos-nvidia');
        if (!GLib.file_test(cmd, GLib.FileTest.IS_EXECUTABLE))
            return;
        const run = () => runProcess([cmd], null, 60)
            .then(out => {
                if (out.startsWith('Na NVIDIA agora'))
                    console.log(`${TAG} ${out.trim()}`);
            })
            .catch(e => console.log(`${TAG} jogos na NVIDIA: ${e.message}`));
        run();
        try {
            const dir = Gio.File.new_for_path(GLib.build_filenamev([GLib.get_user_data_dir(), 'applications']));
            this._gamesMon = dir.monitor_directory(Gio.FileMonitorFlags.NONE, null);
            this._gamesMon.connect('changed', (_m, file) => {
                if (!file.get_basename()?.endsWith('.desktop'))
                    return;
                // Espera a Steam terminar de escrever (e junta vários de uma vez).
                if (this._gamesId)
                    GLib.source_remove(this._gamesId);
                this._gamesId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 5, () => {
                    this._gamesId = 0;
                    run();
                    return GLib.SOURCE_REMOVE;
                });
            });
        } catch (e) {
            console.log(`${TAG} jogos na NVIDIA: sem monitorar a pasta (${e.message})`);
        }
    }

    // ---- Lembretes e timers -------------------------------------------------

    _remindFile() {
        return GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'lembretes.json']);
    }

    _readReminders() {
        try {
            return JSON.parse(new TextDecoder().decode(GLib.file_get_contents(this._remindFile())[1]));
        } catch (_e) {
            return [];
        }
    }

    _writeReminders(items) {
        try {
            GLib.mkdir_with_parents(GLib.path_get_dirname(this._remindFile()), 0o700);
            GLib.file_set_contents(this._remindFile(), JSON.stringify(items));
        } catch (e) {
            console.log(`${TAG} lembretes: ${e.message}`);
        }
    }

    addReminder(minutes, texto) {
        const items = this._readReminders().filter(x => !x.feito);
        items.push({id: Date.now(), quando: Date.now() / 1000 + minutes * 60, texto, timer: true});
        this._writeReminders(items);
    }

    _checkReminders() {
        const items = this._readReminders();
        const now = Date.now() / 1000;
        const due = items.filter(x => !x.feito && x.quando <= now);
        if (!due.length)
            return;
        for (const x of due) {
            x.feito = true;
            this._alarm(x.timer ? 'Timer acabou' : 'Lembrete', x.texto);
        }
        // Guarda só o que ainda vai tocar (e o que tocou há menos de 1 dia).
        this._writeReminders(items.filter(x => !x.feito || now - x.quando < 86400));
    }

    // Notificação que fica até você fechar, com som.
    _alarm(title, body) {
        try {
            const source = new MessageTray.Source({title: 'Clippit', iconName: 'alarm-symbolic'});
            Main.messageTray.add(source);
            const n = new MessageTray.Notification({source, title, body, urgency: MessageTray.Urgency.CRITICAL});
            source.addNotification(n);
        } catch (e) {
            console.log(`${TAG} lembrete (notificação simples): ${e.message}`);
            Main.notify(title, body);
        }
        try {
            global.display.get_sound_player().play_from_theme('alarm-clock-elapsed', title, null);
        } catch (_e) {}
    }

    // ---- Conversas salvas (Ctrl+H) -----------------------------------------

    _convDir() {
        return GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'conversas']);
    }

    _agentesSessoesPath() {
        return GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'agentes', 'sessoes.json']);
    }

    _lerSessoesAgente() {
        try {
            const path = this._agentesSessoesPath();
            if (!GLib.file_test(path, GLib.FileTest.EXISTS))
                return [];
            const [, raw] = GLib.file_get_contents(path);
            const doc = JSON.parse(new TextDecoder().decode(raw));
            return Array.isArray(doc?.sessoes) ? doc.sessoes : [];
        } catch (_e) {
            return [];
        }
    }

    _removerSessaoAgente(conversaId) {
        try {
            const path = this._agentesSessoesPath();
            if (!GLib.file_test(path, GLib.FileTest.EXISTS))
                return;
            const [, raw] = GLib.file_get_contents(path);
            const doc = JSON.parse(new TextDecoder().decode(raw));
            const lista = Array.isArray(doc?.sessoes) ? doc.sessoes : [];
            const nova = lista.filter(s => String(s?.conversa) !== String(conversaId));
            if (nova.length === lista.length)
                return;
            doc.sessoes = nova;
            GLib.mkdir_with_parents(GLib.path_get_dirname(path), 0o700);
            const tmp = `${path}.tmp-${Date.now()}`;
            GLib.file_set_contents(tmp, JSON.stringify(doc));
            try {
                Gio.File.new_for_path(tmp).set_attribute_uint32('unix::mode', 0o600,
                    Gio.FileQueryInfoFlags.NONE, null);
            } catch (_e) {}
            GLib.rename(tmp, path);
        } catch (e) {
            console.log(`${TAG} agentes/sessoes remover: ${e.message}`);
        }
    }

    // Diagnóstico que o doutor do Clippit deixou para você ver (e rodar a
    // correção proposta com o Rodar de sempre).
    _doctorInbox() {
        const path = GLib.build_filenamev([GLib.get_user_data_dir(), 'clippit', 'doutor', 'sugestao.json']);
        if (!GLib.file_test(path, GLib.FileTest.EXISTS) || this._chat.some(m => m.pending))
            return;
        try {
            const sg = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(path)[1]));
            GLib.unlink(path);
            this._chat.push({role: 'user', text: 'Diagnóstico do Clippit'});
            // answeredAt: a trava do Enter no cartão "Rodar" conta a partir daqui (sem ele o Enter nunca confirmaria).
            this._chat.push({role: 'assistant', text: sg.texto ?? 'Achei um problema.', confirm: sg.comando || null,
                steps: [], sources: [], answeredAt: Date.now()});
            this._saveChat();
        } catch (e) {
            console.log(`${TAG} doutor: sugestão ilegível (${e.message})`);
            try {
                GLib.unlink(path);
            } catch (_e) {}
        }
    }

    _saveChat(chat = this._chat, conversaId = this._chatId) {
        if (this._selfTesting)
            return; // autoteste não vai para o seu histórico
        const msgs = (chat ?? []).filter(m => !m.pending && (m.text || m.role === 'user'));
        if (!msgs.some(m => m.role === 'user'))
            return;
        const id = conversaId ?? String(Date.now());
        const data = {
            id, titulo: msgs.find(m => m.role === 'user').text.slice(0, 90), atualizado: Date.now(),
            mensagens: msgs.map(m => ({role: m.role, text: m.text, steps: m.steps, sources: m.sources,
                outputs: m.outputs, attachments: m.attachments, confirm: m.confirm, choice: m.choice,
                choiceAnswered: m.choice ? (m.choiceAnswered ?? 'texto') : undefined, confirmState: m.confirmState ?? (m.confirm ? 'no' : undefined),
                ...saveFieldsAprovacao(m)})),
        };
        try {
            GLib.mkdir_with_parents(this._convDir(), 0o700);
            GLib.file_set_contents(GLib.build_filenamev([this._convDir(), `${id}.json`]), JSON.stringify(data));
        } catch (e) {
            console.log(`${TAG} lançador: não salvei a conversa (${e.message})`);
        }
    }

    _loadConvs() {
        const out = [];
        try {
            const dir = Gio.File.new_for_path(this._convDir());
            const en = dir.enumerate_children('standard::name', Gio.FileQueryInfoFlags.NONE, null);
            let info;
            while ((info = en.next_file(null))) {
                if (!info.get_name().endsWith('.json'))
                    continue;
                try {
                    const [, raw] = GLib.file_get_contents(GLib.build_filenamev([this._convDir(), info.get_name()]));
                    out.push(JSON.parse(new TextDecoder().decode(raw)));
                } catch (_e) {}
            }
        } catch (_e) {}
        return out.sort((a, b) => b.atualizado - a.atualizado);
    }

    _convItems(q) {
        this._convs ??= this._loadConvs();
        const sessoes = Object.fromEntries(this._lerSessoesAgente().map(s => [String(s.conversa), s]));
        const when = t => {
            const min = Math.round((Date.now() - t) / 60000);
            if (min < 60)
                return `há ${Math.max(1, min)} min`;
            if (min < 1440)
                return `há ${Math.round(min / 60)} h`;
            return GLib.DateTime.new_from_unix_local(Math.floor(t / 1000)).format('%d/%m %H:%M');
        };
        const items = this._convs
            .map(c => ({c, s: q ? Math.max(matchScore(q, c.titulo), ...c.mensagens.map(m => matchScore(q, m.text ?? '') * 0.8)) : 1}))
            .filter(x => x.s > 0)
            .map(({c}) => {
                const st = sessoes[String(c.id)];
                const extra = st ? ` · ${rotuloEstadoSessaoAgente(st.estado)} (${st.agente})` : '';
                return {
                    id: `conv:${c.id}`, section: 'Conversas', icon: 'user-available-symbolic', score: c.atualizado,
                    title: c.titulo, subtitle: `${when(c.atualizado)} · ${(n => `${n} ${n === 1 ? 'pergunta' : 'perguntas'}`)(c.mensagens.filter(m => m.role === 'user').length)}${extra}`,
                    hint: 'Abrir', keepOpen: true, data: {conv: c},
                    run: () => {
                        this._chat = c.mensagens.map(m => convMsgAprovacao({...m}));
                        this._chatId = c.id;
                        this._chatTime = GLib.get_monotonic_time();
                        this._enterView('ia');
                    },
                };
            });
        if (!items.length)
            items.push({id: 'conv-vazio', title: q ? 'Nenhuma conversa com esse texto' : 'Nenhuma conversa salva ainda',
                subtitle: '', icon: 'user-available-symbolic', score: 0, run: () => {}, keepOpen: true});
        return items;
    }

    _deleteConv(it) {
        const c = it?.data?.conv;
        if (!c)
            return;
        try {
            Gio.File.new_for_path(GLib.build_filenamev([this._convDir(), `${c.id}.json`])).delete(null);
        } catch (_e) {}
        this._removerSessaoAgente(c.id);
        this._convs = this._convs.filter(x => x.id !== c.id);
        if (this._chatId === c.id) {
            this._chat = [];
            this._chatId = null;
        }
        this._refresh();
    }

    async _loadAtividade() {
        if (this._atividade)
            return;
        try {
            this._atividade = JSON.parse(await runProcess([BUSCA_CMD, 'atividade', '--limite', '80'], null, 8));
        } catch (_e) {
            this._atividade = [];
        }
        if (!this._panel)
            return;
        this._refresh();
    }

    _atividadeItems(q) {
        const lista = (this._atividade ?? []).filter(e => !q
            || fold(String(e.resumo ?? '')).includes(fold(q))
            || fold(String(e.acao ?? '')).includes(fold(q))
            || fold(String(e.alvo ?? '')).includes(fold(q)));
        const items = lista.map((e, i) => {
            const pode = atividadePodeDesfazer(e);
            const st = atividadeEstadoLabel(e);
            return {
                id: `ativ:${e.id}`,
                section: 'O que a IA fez',
                icon: atividadeIcone(e.acao),
                score: 900 - i,
                title: e.resumo || e.acao || 'Ação',
                subtitle: `${formatAtividadeQuando(e.ts_ms)} · ${st}${e.alvo ? ` · ${e.alvo}` : ''}`,
                hint: pode ? 'Desfazer' : st,
                data: {ent: e, confirm: false},
                keepOpen: true,
                run: () => this._pedirDesfazer(e),
            };
        });
        if (!this._atividade)
            this._loadAtividade();
        if (!items.length)
            items.push({id: 'ativ-vazio', title: this._atividade ? 'Nada registrado ainda' : 'Carregando…',
                subtitle: 'As ações da IA que mexem no computador aparecem aqui',
                icon: 'view-list-symbolic', score: 0, keepOpen: true, run: () => {}});
        items.push({id: 'ativ-limpar', section: 'Registro', icon: 'trash-2',
            title: 'Limpar registro', subtitle: 'Apaga todo o histórico de atividade',
            score: -10, hint: 'Limpar', keepOpen: true,
            data: {confirm: false},
            run: () => this._pedirLimparAtividade()});
        return items;
    }

    // Apagar o registro não tem volta: o primeiro Enter só pede confirmação, como em "Desfazer".
    _pedirLimparAtividade() {
        const it = this._shown?.find(x => x.id === 'ativ-limpar');
        if (!it)
            return;
        if (!it.data?.confirm) {
            it.data = {...(it.data ?? {}), confirm: true};
            it.title = 'Apagar todo o registro? Enter confirma';
            it.hint = 'Confirmar';
            this._render();
            return;
        }
        this._limparAtividade();
    }

    _pedirDesfazer(ent) {
        if (!atividadePodeDesfazer(ent))
            return;
        const it = this._shown?.find(x => x.id === `ativ:${ent.id}`);
        if (!it)
            return;
        if (!it.data?.confirm) {
            it.data.confirm = true;
            it.title = `Desfazer: ${ent.resumo}? Enter confirma`;
            it.hint = 'Confirmar';
            this._render();
            return;
        }
        this._desfazerAtividade(ent);
    }

    async _desfazerAtividade(ent) {
        try {
            const out = JSON.parse(await runProcess([BUSCA_CMD, 'desfazer', String(ent.id)], null, 30));
            if (!this._panel)
                return;
            Main.notify('Clippit', out.mensagem || (out.ok ? 'Desfeito.' : 'Não deu para desfazer.'));
        } catch (e) {
            if (this._panel)
                Main.notify('Clippit', `Não consegui desfazer: ${e.message}`);
        }
        this._atividade = null;
        await this._loadAtividade();
    }

    async _limparAtividade() {
        let ok = false;
        try {
            ok = JSON.parse(await runProcess([BUSCA_CMD, 'limpar-atividade'], null, 15))?.ok === true;
        } catch (_e) {}
        if (!this._panel)
            return;
        if (!ok) {
            Main.notify('Clippit', 'Não consegui limpar o registro de atividade.');
            this._refresh();
            return;
        }
        this._atividade = [];
        this._refresh();
        Main.notify('Clippit', 'Registro de atividade limpo.');
    }


    _cofreAtivo() {
        return confOn('cofre', true);
    }

    _cofreEsconderRevelacao() {
        this._cofreRevelText = '';
        this._cofreRevelando = null;
        if (this._cofreRevelarId) {
            GLib.source_remove(this._cofreRevelarId);
            this._cofreRevelarId = 0;
        }
    }

    _cofreResetSenhaCampo() {
        if (!this._panel || !this._entry)
            return;
        this._entry.clutter_text.password_char = 0;
        this._entry.text = '';
    }

    _cofrePrepSenhaCampo() {
        if (!this._panel || !this._entry)
            return;
        this._entry.clutter_text.password_char = 0x2022;
        this._entry.text = '';
    }

    _cofreAplicarEntradaModo() {
        if (!this._entry)
            return;
        const m = this._cofreModo;
        if (cofreModoSenha(m))
            this._cofrePrepSenhaCampo();
        else
            this._cofreResetSenhaCampo();
        const hints = {
            criar1: 'Nova senha do cofre…', criar2: 'Repita a senha…', desbloquear: 'Senha do cofre…',
            'novo-texto': 'Texto secreto…', 'novo-rotulo': 'Rótulo do segredo…', renomear: 'Novo rótulo…',
            'mover-rotulo': 'Rótulo no cofre…', 'exportar-path': 'Caminho do arquivo .cofre…',
            'importar-path': 'Caminho do arquivo .cofre…', 'exportar-senha': 'Senha do arquivo exportado…',
            'importar-senha': 'Senha do arquivo importado…', trocar1: 'Senha atual…', trocar2: 'Nova senha…',
            trocar3: 'Repita a nova senha…', lista: 'Filtrar por rótulo…',
        };
        this._entry.hint_text = hints[m] ?? 'Filtrar por rótulo…';
    }

    _cofreMostrarErro(e) {
        const msg = e?.message ?? String(e);
        const cod = e?.codigo ?? '';
        this._cofreErro = msg;
        if (cod === 'rate_limited')
            Main.notify('Clippit', msg);
        this._refresh();
    }

    async _cofreAtualizarEstado() {
        if (!this._cofreAtivo())
            return {existe: false, destravado: false};
        return await cofreCli(['estado'], null, 8);
    }

    async _loadCofre(force = false) {
        if (this._cofreEstado && !force && !this._cofreModo)
            return;
        const gen = this._gen;
        this._cofreErro = '';
        let est;
        try {
            est = await this._cofreAtualizarEstado();
        } catch (e) {
            if (!this._panel || gen !== this._gen)
                return;
            this._cofreErro = e.message ?? 'Falha ao ler o cofre.';
            est = null;
        }
        if (!this._panel || this._view !== 'cofre' || gen !== this._gen)
            return;
        this._cofreEstado = est;
        const fase = cofreFaseDoEstado(est ?? {existe: false});
        const m = this._cofreModo;
        const emFluxo = m && (m === 'candidatos' || cofreModoSenha(m) || cofreModoTextoClaro(m) || cofreModoConfirmacao(m));
        if ((!m || (force && !emFluxo)))
            this._cofreModo = fase === 'sem' ? 'intro' : fase === 'travado' ? 'desbloquear' : 'lista';
        this._cofreAplicarEntradaModo();
        if (fase === 'aberto' && this._cofreModo === 'lista') {
            try {
                this._cofreItens = await cofreCli(['listar'], null, 8);
            } catch (e) {
                if (!this._panel || gen !== this._gen)
                    return;
                this._cofreItens = [];
                this._cofreErro = e.message ?? 'Falha ao listar.';
            }
        } else if (fase !== 'aberto')
            this._cofreItens = [];
        if (!this._panel || this._view !== 'cofre' || gen !== this._gen)
            return;
        this._refresh();
    }

    async _loadCofreCandidatos() {
        const gen = this._gen;
        let lista;
        let erro = null;
        try {
            lista = await cofreCli(['candidatos'], null, 8);
        } catch (e) {
            lista = [];
            erro = e.message ?? '';
        }
        // Se o lançador foi fechado (ou reaberto) enquanto a lista vinha, a resposta é de uma tela que já não existe.
        if (!this._panel || gen !== this._gen || this._view !== 'cofre')
            return;
        this._cofreCandidatos = lista;
        if (erro !== null)
            this._cofreErro = erro;
        this._refresh();
    }

    _cofreExtrasLista() {
        return [
            {id: 'cofre-novo', section: 'Cofre', icon: 'plus', score: -3, title: 'Guardar texto novo',
                subtitle: 'Dois passos: texto mascarado e rótulo', keepOpen: true, run: () => this._cofreIrModo('novo-texto')},
            {id: 'cofre-candidatos', section: 'Cofre', icon: 'list', score: -4, title: 'Mover do histórico',
                subtitle: 'Candidatos com prévia mascarada', keepOpen: true, run: () => void this._cofreAbrirCandidatos()},
            {id: 'cofre-trocar', section: 'Cofre', icon: 'key', score: -6, title: 'Trocar senha do cofre', keepOpen: true,
                run: () => this._cofreIrModo('trocar1')},
            {id: 'cofre-export', section: 'Cofre', icon: 'download', score: -7, title: 'Exportar cofre', keepOpen: true,
                run: () => this._cofreIniciarExportar()},
            {id: 'cofre-import', section: 'Cofre', icon: 'upload', score: -8, title: 'Importar cofre', keepOpen: true,
                run: () => this._cofreIrModo('importar-path')},
            {id: 'cofre-travar', section: 'Cofre', icon: 'lock', score: -10, title: 'Travar agora', keepOpen: true,
                run: () => void this._cofreTravar()},
        ];
    }

    _cofreItems(q) {
        const est = this._cofreEstado;
        if (!est && !this._cofreErro)
            return [{id: 'cofre-carreg', title: 'Carregando…', icon: 'key', score: 0, keepOpen: true, run: () => {}}];
        const fase = cofreFaseDoEstado(est ?? {existe: false});
        if (this._cofreModo === 'candidatos') {
            const lista = (this._cofreCandidatos ?? []).map((c, i) => ({
                id: `cand:${c.ref}`, section: 'Do histórico', icon: 'history', score: 700 - i,
                title: c.previa || c.ref, subtitle: `${c.motivo ?? ''} · ${c.caracteres ?? 0} caracteres`,
                data: {candidato: c}, keepOpen: true,
                run: () => this._cofrePrepararMover(c),
            }));
            if (!lista.length)
                lista.push({id: 'cand-vazio', title: 'Nenhum candidato', subtitle: '', icon: 'history', score: 0, keepOpen: true, run: () => {}});
            lista.push({id: 'cand-voltar', title: 'Voltar', icon: 'arrow-left', score: -1, keepOpen: true,
                run: () => { this._cofreModo = 'lista'; this._cofreAplicarEntradaModo(); this._refresh(); }});
            return lista;
        }
        if (this._cofreErro && this._cofreModo === 'intro')
            return [{id: 'cofre-erro', title: this._cofreErro, icon: 'alert-circle', score: 900, keepOpen: true, run: () => {}}];
        if (this._cofreModo === 'intro' || fase === 'sem') {
            return [
                {id: 'cofre-info', section: 'Cofre', icon: 'shield', score: 900,
                    title: 'Cofre de segredos',
                    subtitle: 'Textos cifrados no disco. Não protege com o cofre aberto.',
                    keepOpen: true, run: () => {}},
                {id: 'cofre-criar', section: 'Cofre', icon: 'plus', score: 800, title: 'Criar cofre', hint: 'Começar',
                    subtitle: 'Senha ≥ 8 caracteres', keepOpen: true, run: () => this._cofreIrModo('criar1')},
            ];
        }
        if (this._cofreModo === 'criar1' || this._cofreModo === 'criar2' || cofreModoSenha(this._cofreModo)
            || cofreModoTextoClaro(this._cofreModo) || cofreModoConfirmacao(this._cofreModo)) {
            const titulos = {
                criar1: 'Digite a senha', criar2: 'Repita a senha', desbloquear: 'Senha do cofre',
                'novo-texto': 'Texto secreto', 'novo-rotulo': 'Rótulo', renomear: 'Renomear item',
                'mover-rotulo': 'Rótulo no cofre', 'mover-confirm': 'Confirma mover? Apaga do histórico.',
                'apagar-confirm': 'Confirma apagar o item?', 'exportar-path': 'Caminho do export',
                'exportar-senha': 'Senha do arquivo', 'importar-path': 'Arquivo para importar',
                'importar-senha': 'Senha do arquivo', trocar1: 'Senha atual', trocar2: 'Nova senha', trocar3: 'Repita a nova senha',
            };
            const sub = this._cofreErro || 'Enter confirma · Esc cancela';
            return [{id: 'cofre-passo', title: titulos[this._cofreModo] ?? 'Cofre', subtitle: sub,
                icon: 'key', score: 0, keepOpen: true, run: () => this._cofreConfirmarEntrada()}];
        }
        if (fase === 'travado' || this._cofreModo === 'desbloquear') {
            return [{id: 'cofre-senha', title: 'Senha do cofre', subtitle: this._cofreErro || 'Enter destrava',
                icon: 'lock', score: 0, keepOpen: true, run: () => this._cofreConfirmarEntrada()}];
        }
        const filtrados = cofreFiltrarItens(this._cofreItens, q);
        const items = filtrados.map((it, i) => ({
            id: `cofre:${it.id}`, section: 'Cofre', icon: 'key', score: 800 - i,
            title: it.rotulo || '(sem rótulo)',
            subtitle: `${cofreRotuloOrigem(it.origem)} · ${cofreFormatarQuando(it.criado_ms)} · ${it.caracteres} caracteres`,
            hint: 'Colar', data: {cofre: it}, keepOpen: true,
            run: () => void this._cofreUsarItem(it.id, true),
        }));
        if (!items.length)
            items.push({id: 'cofre-vazio', title: 'Nenhum segredo ainda', subtitle: 'Guarde um texto novo',
                icon: 'key', score: 0, keepOpen: true, run: () => {}});
        if (this._cofreErro)
            items.unshift({id: 'cofre-erro', title: this._cofreErro, subtitle: '', icon: 'alert-circle', score: 999, keepOpen: true, run: () => {}});
        return [...items, ...this._cofreExtrasLista()];
    }

    _cofreIrModo(modo) {
        this._cofreModo = modo;
        this._cofreErro = '';
        const manterTmp = modo.startsWith('trocar') || modo === 'criar2'
            || ['novo-rotulo', 'exportar-senha', 'importar-senha', 'mover-rotulo'].includes(modo);
        if (!manterTmp)
            this._cofreTmp = {};
        this._cofreAplicarEntradaModo();
        if (modo === 'novo-rotulo')
            this._entry.text = cofreRotuloPadraoManual();
        if (modo === 'mover-rotulo')
            this._entry.text = cofreRotuloPadraoHistorico();
        if (modo === 'exportar-path')
            this._entry.text = cofreSugerirExportPath();
        this._refresh();
    }

    _cofreIniciarExportar() {
        this._cofreIrModo('exportar-path');
    }

    async _cofreAbrirCandidatos() {
        this._cofreModo = 'candidatos';
        await this._loadCofreCandidatos();
    }

    _cofrePrepararMover(c) {
        this._cofreMoverRef = c.ref;
        this._cofreTmp = {candidato: c};
        this._cofreIrModo('mover-rotulo');
    }

    _cofreCancelarModo() {
        if (this._cofreModo === 'mover-confirm' || this._cofreModo === 'apagar-confirm') {
            this._cofreModo = 'lista';
            this._refresh();
            return true;
        }
        if (this._cofreModo === 'candidatos') {
            this._cofreModo = 'lista';
            this._cofreAplicarEntradaModo();
            this._refresh();
            return true;
        }
        if (this._cofreModo !== 'lista' && this._cofreModo !== 'intro' && this._cofreModo !== 'desbloquear') {
            const voltar = ['novo-rotulo', 'exportar-senha', 'importar-senha', 'mover-rotulo'];
            if (voltar.includes(this._cofreModo)) {
                const prev = { 'novo-rotulo': 'novo-texto', 'exportar-senha': 'exportar-path', 'importar-senha': 'importar-path',
                    'mover-rotulo': 'candidatos'}[this._cofreModo];
                this._cofreModo = prev ?? 'lista';
            } else
                this._cofreModo = cofreFaseDoEstado(this._cofreEstado ?? {}) === 'sem' ? 'intro' : 'lista';
            this._cofreErro = '';
            this._cofreAplicarEntradaModo();
            this._refresh();
            return true;
        }
        return false;
    }

    async _cofreContinuarPendentes() {
        if (!this._cofreMoverPendente)
            return;
        const p = this._cofreMoverPendente;
        this._cofreMoverPendente = null;
        this._cofreMoverRef = p.ref;
        this._cofreTmp = {rotulo: p.rotulo ?? cofreRotuloPadraoHistorico()};
        this._cofreModo = 'mover-confirm';
        if (this._panel)
            this._refresh();
    }

    _cofreConfirmarEntrada() {
        return cofreExclusivo(this._cofreTrava, () => this._cofreConfirmarEntradaAgora());
    }

    async _cofreConfirmarEntradaAgora() {
        if (!this._panel)
            return;
        const texto = this._entry?.text ?? '';
        const m = this._cofreModo;
        try {
            if (m === 'criar1') {
                const v = cofreValidarCriacao(texto, texto);
                if (!v.ok && v.codigo === 'weak_passphrase') {
                    this._cofreErro = v.mensagem;
                    this._entry.text = '';
                    this._refresh();
                    return;
                }
                this._cofreTmp = {s1: texto};
                this._cofreIrModo('criar2');
                return;
            }
            if (m === 'criar2') {
                const v = cofreValidarCriacao(this._cofreTmp?.s1 ?? '', texto);
                if (!v.ok) {
                    this._cofreErro = v.mensagem;
                    this._cofreIrModo('criar1');
                    return;
                }
                await cofreCli(['criar'], texto, 45);
                this._cofreTmp = {};
                if (!this._panel)
                    return;
                this._cofreEstado = null;
                this._cofreModo = null;
                await this._loadCofre(true);
                Main.notify('Clippit', 'Cofre criado.');
                return;
            }
            if (m === 'desbloquear') {
                await cofreCli(['destravar'], texto, 45);
                if (!this._panel)
                    return;
                this._cofreEstado = null;
                this._cofreModo = 'lista';
                this._cofreErro = '';
                await this._loadCofre(true);
                await this._cofreContinuarPendentes();
                return;
            }
            if (m === 'novo-texto') {
                if (!texto.trim()) {
                    this._cofreErro = 'Digite o texto a guardar.';
                    this._refresh();
                    return;
                }
                this._cofreTmp = {texto};
                this._cofreIrModo('novo-rotulo');
                return;
            }
            if (m === 'novo-rotulo') {
                const segredo = this._cofreTmp?.texto ?? '';
                const rotulo = texto.trim() || cofreRotuloPadraoManual();
                await cofreCli(['adicionar', '--rotulo', rotulo, '--origem', 'manual'], segredo, 15);
                if (!this._panel)
                    return;
                this._cofreModo = 'lista';
                this._cofreTmp = {};
                this._cofreEstado = null;
                await this._loadCofre(true);
                Main.notify('Clippit', 'Guardado no cofre.');
                return;
            }
            if (m === 'renomear') {
                await cofreCli(['renomear', this._cofreAlvo, texto.trim() || 'Sem rótulo'], null, 8);
                this._cofreModo = 'lista';
                this._cofreEstado = null;
                await this._loadCofre(true);
                return;
            }
            if (m === 'trocar1') {
                this._cofreTmp = {atual: texto};
                this._cofreIrModo('trocar2');
                return;
            }
            if (m === 'trocar2') {
                if (texto.length < COFRE_SENHA_MIN) {
                    this._cofreErro = `A senha precisa ter pelo menos ${COFRE_SENHA_MIN} caracteres.`;
                    this._refresh();
                    return;
                }
                this._cofreTmp.nova = texto;
                this._cofreIrModo('trocar3');
                return;
            }
            if (m === 'trocar3') {
                if (texto !== this._cofreTmp.nova) {
                    this._cofreErro = 'As senhas não coincidem.';
                    this._cofreIrModo('trocar2');
                    return;
                }
                const stdin = `${this._cofreTmp.atual}\n${texto}`;
                await cofreCli(['trocar-senha'], stdin, 45);
                this._cofreTmp = {};
                this._cofreModo = 'lista';
                Main.notify('Clippit', 'Senha do cofre alterada.');
                return;
            }
            if (m === 'exportar-path') {
                this._cofreTmp = {path: texto.trim()};
                this._cofreIrModo('exportar-senha');
                return;
            }
            if (m === 'exportar-senha') {
                await cofreCli(['exportar', this._cofreTmp.path], texto, 20);
                this._cofreModo = 'lista';
                Main.notify('Clippit', 'Cofre exportado.');
                return;
            }
            if (m === 'importar-path') {
                this._cofreTmp = {path: texto.trim()};
                this._cofreIrModo('importar-senha');
                return;
            }
            if (m === 'importar-senha') {
                const r = await cofreCli(['importar', this._cofreTmp.path], texto, 20);
                this._cofreModo = 'lista';
                this._cofreEstado = null;
                await this._loadCofre(true);
                Main.notify('Clippit', `${r.adicionados ?? 0} adicionados, ${r.ignorados ?? 0} ignorados.`);
                return;
            }
            if (m === 'mover-rotulo') {
                this._cofreTmp.rotulo = texto.trim() || cofreRotuloPadraoHistorico();
                this._cofreModo = 'mover-confirm';
                this._refresh();
                return;
            }
            if (m === 'mover-confirm') {
                await this._cofreExecutarMover(this._cofreMoverRef, this._cofreTmp?.rotulo, true);
                return;
            }
            if (m === 'apagar-confirm') {
                await cofreCli(['remover', this._cofreAlvo], null, 8);
                this._cofreModo = 'lista';
                this._cofreEstado = null;
                await this._loadCofre(true);
                Main.notify('Clippit', 'Item apagado do cofre.');
            }
        } catch (e) {
            if (!this._panel)
                return;
            if (e.codigo === 'wrong_passphrase' || e.codigo === 'rate_limited') {
                this._entry.text = '';
                if (m === 'trocar3') {
                    // A senha atual estava errada: recomeça por ela, sem reaproveitar o que foi digitado.
                    this._cofreTmp = {};
                    this._cofreIrModo('trocar1');
                }
                this._cofreMostrarErro(e);
                return;
            }
            if (e.codigo === 'source_not_removed') {
                Main.notify('Clippit', `${e.message}${e.cofreId ? ` (item ${e.cofreId})` : ''}`);
                return;
            }
            this._cofreMostrarErro(e);
        }
    }

    async _cofreExecutarMover(ref, rotulo, confirmado) {
        if (!confirmado) {
            this._cofreMoverRef = ref;
            this._cofreTmp = {rotulo};
            this._cofreModo = 'mover-confirm';
            this._refresh();
            return;
        }
        try {
            const args = ['mover', ref, '--rotulo', rotulo ?? cofreRotuloPadraoHistorico()];
            await cofreCli(args, null, 20);
            this._cofreModo = 'lista';
            this._cofreMoverRef = null;
            this._cofreEstado = null;
            await this._loadCofre(true);
            Main.notify('Clippit', 'Movido para o cofre (apagado do histórico).');
        } catch (e) {
            if (e.codigo === 'source_not_removed') {
                Main.notify('Clippit', e.message ?? 'Guardei no cofre, mas não consegui apagar do histórico.');
                this._cofreEstado = null;
                await this._loadCofre(true);
                return;
            }
            this._cofreMostrarErro(e);
        }
    }

    async _cofreTravar() {
        try {
            await cofreCli(['travar'], null, 4);
        } catch (e) {
            // Não finge que travou: o daemon pode continuar com o cofre aberto, e a tela mostra o que ele disser.
            Main.notify('Clippit', `Não consegui travar o cofre: ${cofreMensagemErro(e)}`);
        }
        if (!this._panel)
            return;
        this._cofreEsconderRevelacao();
        this._cofreEstado = null;
        // Sem modo fixo: `_loadCofre` escolhe pelo estado de verdade (travado pede a senha; aberto segue na lista).
        this._cofreModo = null;
        await this._loadCofre(true);
    }

    async _cofreUsarItem(id, colar) {
        try {
            const item = await cofreCli(['obter', id], null, 8);
            if (!this._panel)
                return;
            const texto = String(item.texto ?? '');
            if (colar) {
                this._consumed = true;
                this._close();
                const win = this._prevWin ?? global.display.focus_window;
                if (win)
                    win.activate(global.get_current_time());
                await sleep(80);
                await pasteViaClipboard(texto, true, {segredo: true});
                agendarLimparSegredoClipboard(texto);
            } else {
                marcarCopiaSegredo();
                St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, texto);
                agendarLimparSegredoClipboard(texto);
                Main.notify('Clippit', 'Copiado (segredo — não vai para o histórico).');
            }
        } catch (e) {
            Main.notify('Clippit', `Cofre: ${e.message ?? e}`);
        }
    }

    async _cofreCopiarSelecionado(colar) {
        const it = this._shown?.[this._sel];
        const id = it?.data?.cofre?.id;
        if (!id)
            return;
        await this._cofreUsarItem(id, colar);
    }

    async _cofreRevelarSelecionado() {
        const it = this._shown?.[this._sel];
        const id = it?.data?.cofre?.id;
        if (!id)
            return;
        try {
            const item = await cofreCli(['obter', id], null, 8);
            if (!this._panel)
                return;
            this._cofreEsconderRevelacao();
            this._cofreRevelando = id;
            this._cofreRevelText = String(item.texto ?? '');
            this._cofreRevelarId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 10, () => {
                this._cofreRevelarId = 0;
                if (this._panel && this._view === 'cofre') {
                    this._cofreEsconderRevelacao();
                    this._refresh();
                }
                return GLib.SOURCE_REMOVE;
            });
            this._refresh();
        } catch (e) {
            Main.notify('Clippit', e.message ?? 'Falha ao revelar.');
        }
    }

    _cofrePaintDetail() {
        if (this._view !== 'cofre' || !this._detailScroll)
            return;
        this._detail?.destroy_all_children();
        if (!this._cofreRevelText) {
            this._detailScroll.hide();
            this._vsep?.hide();
            return;
        }
        this._detailScroll.show();
        this._vsep?.show();
        const lbl = new St.Label({
            text: this._cofreRevelText,
            style: `${TX.mono} color: ${T.text}; padding: 8px;`,
        });
        lbl.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        lbl.clutter_text.line_wrap = true;
        this._detail?.add_child(lbl);
    }

    _acoesDoCofre(it) {
        const c = it?.data?.cofre;
        if (!c)
            return [];
        return [
            {id: 'colar', label: 'Colar', key: '↵', run: () => void this._cofreUsarItem(c.id, true)},
            {id: 'copiar', label: 'Copiar', key: keyLabel('copiar'), run: () => void this._cofreUsarItem(c.id, false)},
            {id: 'revelar', label: 'Revelar', key: keyLabel('ampliar'), run: () => void this._cofreRevelarSelecionado()},
            {id: 'renomear', label: 'Renomear', key: '', run: () => { this._cofreAlvo = c.id; this._cofreIrModo('renomear'); }},
            {id: 'apagar', label: 'Apagar', key: keyLabel('apagar'), run: () => {
                this._cofreAlvo = c.id; this._cofreModo = 'apagar-confirm'; this._refresh();
            }},
        ];
    }

    async _moverParaCofre(h) {
        if (!this._cofreAtivo() || !h?.texto || h.tipo === 'image') {
            Main.notify('Clippit', 'Só dá para mover texto para o cofre.');
            return;
        }
        let est = this._cofreEstado;
        if (!est)
            try { est = await this._cofreAtualizarEstado(); } catch (_e) { est = null; }
        const ref = cofreRefHistorico(h);
        if (!est?.destravado) {
            this._cofreMoverPendente = {ref, rotulo: cofreRotuloPadraoHistorico(), confirmar: false};
            if (!this._panel)
                this.open('cofre');
            else
                this._enterView('cofre');
            this._cofreModo = 'desbloquear';
            this._cofreAplicarEntradaModo();
            this._refresh();
            return;
        }
        this._fecharPainelAcoes?.();
        this._cofreMoverRef = ref;
        this._cofreTmp = {rotulo: cofreRotuloPadraoHistorico()};
        this._cofreModo = 'mover-confirm';
        if (this._view !== 'cofre')
            this._enterView('cofre');
        else
            this._refresh();
    }

    _cofreAoFechar() {
        this._cofreEsconderRevelacao();
        this._cofreSenhaTmp = '';
        this._cofreTmp = {};
        this._cofreMoverPendente = null;
        this._cofreMoverRef = null;
        this._cofreAlvo = null;
        this._cofreResetSenhaCampo();
    }


    // ---- @: anexar app ou arquivo à pergunta -------------------------------

    _updateMention() {
        if (this._view !== 'ia' || !this._entry) {
            this._hideMention();
            return;
        }
        const text = this._entry.text;
        let pos = this._entry.clutter_text.get_cursor_position();
        if (pos < 0)
            pos = text.length;
        const m = text.slice(0, pos).match(/(^|\s)@([^\s@]*)$/);
        if (!m) {
            this._hideMention();
            return;
        }
        const q = m[2];
        const start = pos - q.length - 1;
        const gen = this._mentionGen = (this._mentionGen ?? 0) + 1;
        const apps = q
            ? buscaConsultar(this._indice.entradas(), q).filter(r => r.entrada.tipo === 'app').slice(0, 5)
                .map(r => this._indice.info(r.entrada.id)).filter(Boolean)
            : this._apps.map(a => ({a, n: this._usage[`app:${a.get_id()}`] ?? 0})).sort((x, y) => y.n - x.n)
                .slice(0, 5).map(x => x.a);
        const items = apps.map(a => ({tipo: 'app', nome: a.get_name(), id: a.get_id(), gicon: a.get_icon(), sub: 'App'}));
        // @print: captura a janela de trás e anexa como imagem.
        if (!q || ['print', 'tela', 'captura', 'screenshot', 'imagem'].some(w => w.startsWith(fold(q))))
            items.unshift({tipo: 'print', nome: 'print', gicon: lucide('camera', 'g'),
                sub: 'Captura a janela de trás e a IA olha a imagem'});
        this._mention = {start, end: pos, q, items, sel: 0};
        this._paintMention();
        if (q.length >= 2) {
            runProcess([BUSCA_CMD, 'arquivos', q], null, 6).then(out => {
                if (gen !== this._mentionGen || !this._mention)
                    return;
                for (const f of JSON.parse(out).slice(0, 5)) {
                    this._mention.items.push({
                        tipo: 'arquivo', nome: f.nome, uri: f.uri, caminho: decodeURIComponent(f.uri.replace(/^file:\/\//, '')),
                        gicon: Gio.content_type_get_icon(Gio.content_type_guess(f.nome, null)[0]), sub: f.pasta,
                    });
                }
                this._paintMention();
            }).catch(() => {});
        }
    }

    _paintMention() {
        const box = this._mentionBox;
        box.destroy_all_children();
        const mt = this._mention;
        if (!mt || !mt.items.length) {
            box.visible = Boolean(mt) && mt.q.length >= 2;
            if (box.visible)
                box.add_child(new St.Label({text: 'Procurando apps e arquivos…', style: LSTYLE.sideSub}));
            return;
        }
        mt.items.forEach((it, i) => {
            const row = new St.BoxLayout({style: i === mt.sel ? LSTYLE.rowOn : LSTYLE.row, reactive: true});
            row.add_child(new St.Icon({gicon: it.gicon ?? null, icon_name: 'text-x-generic-symbolic', icon_size: 20,
                y_align: Clutter.ActorAlign.CENTER}));
            row.add_child(new St.Label({text: it.nome, style: LSTYLE.sideText, y_align: Clutter.ActorAlign.CENTER}));
            const sub = new St.Label({text: it.sub ?? '', style: LSTYLE.sideSub, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            sub.clutter_text.ellipsize = Pango.EllipsizeMode.END;
            row.add_child(sub);
            row.connect('button-press-event', () => {
                mt.sel = i;
                this._mentionPick();
                return Clutter.EVENT_STOP;
            });
            box.add_child(row);
        });
        box.show();
    }

    _mentionMove(d) {
        const mt = this._mention;
        if (!mt?.items.length)
            return;
        mt.sel = Math.max(0, Math.min(mt.items.length - 1, mt.sel + d));
        this._paintMention();
    }

    // Troca "@texto" por "@Nome " e guarda o anexo para a pergunta.
    _mentionPick() {
        const mt = this._mention;
        const it = mt?.items[mt.sel];
        if (!it)
            return;
        if (it.tipo === 'print') {
            this._attachPrint(mt);
            return;
        }
        const text = this._entry.text;
        const before = `${text.slice(0, mt.start)}@${it.nome} `;
        this._attach = [...(this._attach ?? []).filter(a => a.nome !== it.nome), {
            tipo: it.tipo, nome: it.nome, id: it.id, caminho: it.caminho, uri: it.uri,
        }];
        this._hideMention();
        this._entry.text = before + text.slice(mt.end).replace(/^\s+/, '');
        this._entry.clutter_text.set_cursor_position(before.length);
        this._hideMention();
    }

    _attachToken(mt, att) {
        const text = this._entry.text;
        const before = `${text.slice(0, mt ? mt.start : text.length)}${mt || !text || /\s$/.test(text) ? '' : ' '}@${att.nome} `;
        this._attach = [...(this._attach ?? []).filter(a => a.nome !== att.nome), att];
        this._hideMention();
        this._entry.text = before + (mt ? text.slice(mt.end).replace(/^\s+/, '') : '');
        this._entry.clutter_text.set_cursor_position(before.length);
        this._hideMention();
    }

    _nextName(base) {
        const used = new Set((this._attach ?? []).map(a => a.nome));
        let n = 1;
        while (used.has(n === 1 ? base : `${base}${n}`))
            n++;
        return n === 1 ? base : `${base}${n}`;
    }

    // Esconde o lançador por um instante, fotografa a janela de trás e anexa.
    async _attachPrint(mt) {
        const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'anexos']);
        GLib.mkdir_with_parents(dir, 0o700);
        const path = GLib.build_filenamev([dir, `print-${Date.now()}.png`]);
        const win = this._prevWin;
        const mon = this._mon ?? Main.layoutManager.primaryMonitor;
        const r = win && !win.minimized ? win.get_frame_rect() : {x: mon.x, y: mon.y, width: mon.width, height: mon.height};
        const hidden = [this._panel, this._side].filter(Boolean);
        hidden.forEach(a => (a.opacity = 0));
        await sleep(180);
        try {
            await new Promise((resolve, reject) => {
                const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
                new Shell.Screenshot().screenshot_area(r.x, r.y, r.width, r.height, stream, (o, res) => {
                    try {
                        o.screenshot_area_finish(res);
                        stream.close(null);
                        resolve();
                    } catch (e) {
                        reject(e);
                    }
                });
            });
        } catch (e) {
            console.log(`${TAG} lançador: print falhou (${e.message})`);
        } finally {
            hidden.forEach(a => (a.opacity = 255));
        }
        if (!this._panel || !GLib.file_test(path, GLib.FileTest.EXISTS))
            return;
        this._attachToken(mt, {tipo: 'imagem', nome: this._nextName('print'), caminho: path});
    }

    _hideMention() {
        this._mention = null;
        this._mentionGen = (this._mentionGen ?? 0) + 1;
        if (this._mentionBox) {
            this._mentionBox.destroy_all_children();
            this._mentionBox.hide();
        }
    }

    // ---- Área de transferência ao lado (Alt+C) ------------------------------

    _toggleSide() {
        // O atalho pode chegar duas vezes (tecla + D-Bus do Clippit).
        const now = GLib.get_monotonic_time();
        if (now - (this._sideToggled ?? 0) < 400000)
            return;
        this._sideToggled = now;
        if (this._side)
            this._closeSide();
        else
            this._openSide();
    }

    _closeSide() {
        this._sideTx = null;
        if (!this._side)
            return;
        Main.layoutManager.removeChrome(this._side);
        this._side.destroy();
        this._side = null;
        this._sideRows = [];
    }

    _placeSide() {
        if (!this._side || !this._panel)
            return;
        const mon = this._mon ?? Main.layoutManager.primaryMonitor;
        const [px, py] = this._panel.get_position();
        const [W, H] = this._panel.get_size();
        const sw = 360;
        let x = px + W + 12; // à direita; sem espaço, à esquerda
        if (x + sw > mon.x + mon.width - 8)
            x = px - 12 - sw;
        if (x < mon.x + 8)
            x = mon.x + mon.width - sw - 8; // tela estreita: por cima, no canto
        this._side.set_size(sw, H);
        this._side.set_position(Math.round(x), Math.round(py));
    }

    async _openSide() {
        if (!this._panel || this._side)
            return;
        const side = compat.box({vertical: true, reactive: true, style: LSTYLE.side});
        try {
            side.add_effect(new Shell.BlurEffect({radius: 24, brightness: 0.6, mode: Shell.BlurMode.BACKGROUND}));
        } catch (_e) {}
        const head = new St.BoxLayout({style: LSTYLE.sideHead});
        head.add_child(new St.Icon({icon_name: 'edit-paste-symbolic', icon_size: 14, style: `color: ${C.accent};`,
            y_align: Clutter.ActorAlign.CENTER}));
        head.add_child(new St.Label({text: 'Área de transferência', style: LSTYLE.sideTitle, x_expand: true,
            y_align: Clutter.ActorAlign.CENTER}));
        head.add_child(keycap(keyLabel('lado')));
        side.add_child(head);
        this._sideScroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER, vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: true, x_expand: true, y_expand: true,
        });
        this._sideList = compat.box({vertical: true, style: LSTYLE.sideList});
        if (this._sideScroll.set_child)
            this._sideScroll.set_child(this._sideList);
        else
            this._sideScroll.add_actor(this._sideList);
        side.add_child(this._sideScroll);
        smoothScroll(this._sideScroll, () => this._sideList?.vadjustment);
        const sf = makeFooter();
        this._sideFootBar = sf;
        // Compatível com quem só troca o texto (avisos como "Copiado ✓").
        this._sideFoot = {set text(t) {
            sf.set(t, 'edit-paste-symbolic', []);
        }, get text() {
            return sf.primary;
        }};
        side.add_child(sf.actor);
        this._side = side;
        // Solto, o painel ao lado recebe o próprio clique: reativa por aqui.
        side.connect('captured-event', (_a, ev) => (this._grab ? Clutter.EVENT_PROPAGATE : this._onCaptured?.(ev) ?? Clutter.EVENT_PROPAGATE));
        this._sideRows = [];
        this._sideSel = 0;
        Main.layoutManager.addTopChrome(side);
        this._placeSide();
        this._sideList.add_child(new St.Label({text: 'Carregando…', style: `${TX.small} padding: 12px 10px;`}));
        let items = [];
        try {
            items = JSON.parse(await runProcess([BUSCA_CMD, 'historico', ''], null, 5));
        } catch (e) {
            console.log(`${TAG} lançador: histórico falhou (${e.message})`);
        }
        if (this._side !== side)
            return;
        this._sideItems = items;
        this._sideSel = 0;
        this._paintSide();
    }

    // Lista do painel ao lado: o que foi copiado ou, com Tab, as transformações.
    _paintSide() {
        const items = this._sideItems ?? [];
        this._sideList.destroy_all_children();
        if (this._sideTx) {
            const h = this._sideTx;
            const head = new St.Label({text: `Transformar: ${(h.tipo === 'image' ? h.ocr : h.texto || '').replace(/\s+/g, ' ').slice(0, 50)}`,
                style: `${LSTYLE.sideSub} padding: 4px 10px 6px 10px;`});
            head.clutter_text.ellipsize = Pango.EllipsizeMode.END;
            this._sideList.add_child(head);
            this._sideRows = TEXT_TRANSFORMS.map((tf, i) => {
                const row = new St.BoxLayout({style: i === this._sideSel ? LSTYLE.rowOn : LSTYLE.row, reactive: true});
                row.add_child(new St.Icon({gicon: lucide((ICON_MAP[tf.icon] ?? ['wand-sparkles'])[0], 'g'), icon_size: 16,
                    y_align: Clutter.ActorAlign.CENTER}));
                row.add_child(new St.Label({text: tf.title, style: LSTYLE.sideText, x_expand: true, y_align: Clutter.ActorAlign.CENTER}));
                if (tf.ai)
                    row.add_child(new St.Label({text: 'IA', style: LSTYLE.sideSub, y_align: Clutter.ActorAlign.CENTER}));
                this._sideList.add_child(row);
                return row;
            });
            this._sideFootBar.set('', 'edit-paste-symbolic', [{label: 'Colar no campo', key: '↵'}, {label: 'Voltar', key: keyLabel('transformar')}]);
            return;
        }
        this._sideFootBar.set('', 'edit-paste-symbolic', [{label: 'Colar', key: '↵'}, {label: 'Transformar', key: keyLabel('transformar')},
            {label: 'Fixar', key: keyLabel('fixar')}]);
        if (!items.length)
            this._sideList.add_child(emptyState('clipboard-list', '#f97316', 'Nada copiado ainda', 'O que você copiar aparece aqui.'));
        this._sideRows = items.map((h, i) => {
            const row = new St.BoxLayout({style: i === this._sideSel ? LSTYLE.rowOn : LSTYLE.row, reactive: true});
            const img = h.tipo === 'image' && h.imagem;
            if (img) {
                row.add_child(new St.Icon({gicon: new Gio.FileIcon({file: Gio.File.new_for_path(h.imagem)}),
                    icon_size: 36, style: LSTYLE.sideThumb, y_align: Clutter.ActorAlign.CENTER}));
            } else {
                row.add_child(new St.Icon({gicon: lucide(h.fixado ? 'pin' : /^https?:\/\//.test(h.texto) ? 'link' : 'type',
                    h.fixado ? 'acc' : 'g'), icon_size: 16, y_align: Clutter.ActorAlign.CENTER}));
            }
            const col = compat.box({vertical: true, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            const ocr = (h.ocr || '').replace(/\s+/g, ' ').trim();
            const text = img ? (ocr || 'Imagem') : (h.texto || '').replace(/\s+/g, ' ').trim();
            const t = new St.Label({text: text.slice(0, 160) || '(vazio)', style: LSTYLE.sideText});
            t.clutter_text.ellipsize = Pango.EllipsizeMode.END;
            col.add_child(t);
            col.add_child(new St.Label({
                text: (h.fixado ? 'Fixado · ' : '') + (img ? (this._view === 'ia' ? 'Imagem · anexa para a IA ver' : ocr ? 'Imagem · cola o texto lido' : 'Imagem · copia a imagem')
                    : /^https?:\/\//.test(h.texto) ? 'Link' : `${(h.texto || '').length} caracteres`),
                style: LSTYLE.sideSub,
            }));
            row.add_child(col);
            this._sideList.add_child(row);
            return row;
        });
    }

    _sideMove(d) {
        const n = this._sideRows?.length ?? 0;
        if (!n)
            return;
        this._sideRows[this._sideSel]?.set_style(LSTYLE.row);
        this._sideSel = Math.max(0, Math.min(n - 1, this._sideSel + d));
        const row = this._sideRows[this._sideSel];
        row.set_style(LSTYLE.rowOn);
        // Mantém a linha escolhida visível.
        const adj = this._sideList.vadjustment;
        const box = row.get_allocation_box();
        if (box.y1 < adj.value)
            adj.value = box.y1;
        else if (box.y2 > adj.value + adj.page_size)
            adj.value = box.y2 - adj.page_size;
    }

    // Enter: cola no campo do lançador (imagem: o texto lido, se houver).
    // Ctrl+Enter (ou imagem sem texto): copia para a área de transferência.
    async _sideUse(copy) {
        const h = this._sideItems?.[this._sideSel];
        if (!h)
            return;
        if (h.tipo === 'image' && h.imagem && this._view === 'ia' && !copy) {
            // Na conversa com a IA, a imagem vai como anexo (ela olha a imagem).
            this._closeSide();
            this._attachToken(null, {tipo: 'imagem', nome: this._nextName('imagem'), caminho: h.imagem});
            this._entry.grab_key_focus();
            return;
        }
        const text = h.tipo === 'image' ? (h.ocr || '').trim() : h.texto;
        if (copy || !text) {
            try {
                marcarCopiaPropria();
                await runProcess([BUSCA_CMD, 'copiar', String(h.id)], null, 5);
                if (this._sideFoot)
                    this._sideFoot.text = h.tipo === 'image' ? 'Imagem copiada ✓' : 'Copiado ✓';
            } catch (e) {
                console.log(`${TAG} lançador: copiar falhou (${e.message})`);
            }
            return;
        }
        const ct = this._entry.clutter_text;
        const pos = ct.get_cursor_position();
        ct.insert_text(text, pos < 0 ? this._entry.text.length : pos);
        this._closeSide();
        this._entry.grab_key_focus();
    }

    async _sideApplyTx(tf) {
        const h = this._sideTx;
        const text = h?.tipo === 'image' ? (h.ocr || '').trim() : h?.texto ?? '';
        if (!tf || !text)
            return;
        this._sideFoot.text = `${tf.title}…`;
        let out;
        try {
            out = await runTransform(tf, text);
        } catch (e) {
            if (this._sideFoot)
                this._sideFoot.text = `Não deu: ${e.message}`;
            return;
        }
        if (!this._panel)
            return;
        const ct = this._entry.clutter_text;
        const pos = ct.get_cursor_position();
        ct.insert_text(out, pos < 0 ? this._entry.text.length : pos);
        this._closeSide();
        this._entry.grab_key_focus();
    }

    // O lançador segura o mouse só na janela principal: cliques e rolagem no
    // painel ao lado são tratados aqui.
    _sideEvent(ev) {
        const type = ev.type();
        if (type !== Clutter.EventType.BUTTON_PRESS && type !== Clutter.EventType.SCROLL)
            return false;
        const [x, y] = ev.get_coords();
        const [sx, sy] = this._side.get_transformed_position();
        const [sw, sh] = this._side.get_transformed_size();
        if (x < sx || x > sx + sw || y < sy || y > sy + sh)
            return false;
        if (type === Clutter.EventType.SCROLL) {
            const adj = this._sideList.vadjustment;
            const dir = ev.get_scroll_direction();
            let dy = dir === Clutter.ScrollDirection.UP ? -1 : dir === Clutter.ScrollDirection.DOWN ? 1 : 0;
            if (dir === Clutter.ScrollDirection.SMOOTH)
                dy = ev.get_scroll_delta()[1];
            if (dy)
                smoothStep(adj, dy, this._sideScroll);
            return true;
        }
        const i = (this._sideRows ?? []).findIndex(r => {
            const [rx, ry] = r.get_transformed_position();
            const [rw, rh] = r.get_transformed_size();
            return x >= rx && x <= rx + rw && y >= ry && y <= ry + rh;
        });
        if (i >= 0) {
            this._sideMove(i - this._sideSel);
            if (this._sideTx)
                this._sideApplyTx(TEXT_TRANSFORMS[this._sideSel]);
            else
                this._sideUse((ev.get_state() & Clutter.ModifierType.CONTROL_MASK) !== 0);
        }
        return true;
    }

    // ---- Corretor no campo do lançador --------------------------------------

    _scheduleFix() {
        if (this._fixId) {
            GLib.source_remove(this._fixId);
            this._fixId = 0;
        }
        const text = this._entry?.text ?? '';
        if (this._fix && this._fix.from !== text) {
            this._fix = null;
            this._fixRow.hide();
        }
        if (this._fixChecking && this._fixChecking !== text)
            this._setFixState(null); // mudou o texto: some o "verificando" antigo
        // Só na conversa com a IA (frases); na busca são termos curtos.
        if (this._view !== 'ia' || text.trim().split(/\s+/).length < 2)
            return;
        this._fixId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 700, () => {
            this._fixId = 0;
            this._checkFix(text);
            return GLib.SOURCE_REMOVE;
        });
    }

    // Estados da linha: 'checking' (anel girando + tempo), 'ok' (sem erros,
    // some sozinho), 'error' ou null (escondida). A sugestão usa _fix.
    _setFixState(state, msg = '') {
        if (!this._fixRow)
            return;
        if (this._fixTickId) {
            GLib.source_remove(this._fixTickId);
            this._fixTickId = 0;
        }
        this._fixChecking = state === 'checking' ? this._entry.text : null;
        const checking = state === 'checking';
        this._fixRing.actor.visible = checking;
        if (checking)
            this._fixRing.start();
        else
            this._fixRing.stop();
        this._fixIcon.visible = !checking;
        this._fixBtn.visible = state === 'fix';
        if (!state) {
            this._fixRow.hide();
            return;
        }
        this._fixIcon.icon_name = state === 'error' ? 'dialog-warning-symbolic'
            : state === 'ok' ? 'object-select-symbolic' : state === 'rec' ? 'audio-input-microphone-symbolic'
                : 'tools-check-spelling-symbolic';
        this._fixIcon.style = `color: ${state === 'error' || state === 'rec' ? C.danger : state === 'ok' ? C.ok : C.accent};`;
        if (state !== 'fix')
            this._fixLabel.text = msg;
        this._fixRow.show();
        if (checking) {
            const t0 = GLib.get_monotonic_time();
            this._fixTickId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 500, () => {
                const secs = Math.floor((GLib.get_monotonic_time() - t0) / 1e6);
                this._fixLabel.text = `Verificando a escrita…${secs >= 1 ? ` ${secs} s` : ''}`;
                return GLib.SOURCE_CONTINUE;
            });
        }
        if (state === 'ok') {
            this._fixTickId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 1500, () => {
                this._fixTickId = 0;
                if (this._fixRow && !this._fix)
                    this._fixRow.hide();
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    async _checkFix(text) {
        if (this._chat?.some(m => m.pending))
            return; // o modelo está ocupado com a pergunta
        this._setFixState('checking', 'Verificando a escrita…');
        let out;
        try {
            out = (await this._c._runCorrector(text)).trim();
        } catch (e) {
            console.log(`${TAG} lançador: corretor falhou (${e.message})`);
            if (this._panel && this._entry.text === text)
                this._setFixState('error', 'Não consegui verificar a escrita agora.');
            return;
        }
        if (!this._panel || this._entry.text !== text)
            return;
        if (!out || out === text.trim()) {
            this._setFixState('ok', 'Sem erros.');
            return;
        }
        this._fix = {from: text, to: out};
        this._setFixState('fix');
        // Palavras trocadas em destaque.
        const before = new Set(text.split(/\s+/));
        this._fixLabel.clutter_text.set_markup(out.split(/(\s+)/).map(w =>
            /\s/.test(w) || before.has(w) ? esc(w) : `<span foreground="${C.text}" underline="single">${esc(w)}</span>`).join(''));
        this._fixRow.show();
    }

    _applyFix() {
        if (!this._fix || this._entry.text !== this._fix.from)
            return false;
        const to = this._fix.to;
        this._fix = null;
        this._setFixState(null);
        this._entry.text = to;
        this._entry.clutter_text.set_cursor_position(-1);
        this._entry.grab_key_focus();
        return true;
    }

    _close() {
        if (this._view === 'ia') {
            const pendingAp = this._pendingApprove();
            if (pendingAp)
                this._cancelApprovalOnServer(pendingAp);
        }
        // No cofre o que se digita (senha, segredo, caminho) nunca é lembrado para quando o lançador reabrir.
        if (this._view === 'cofre') {
            this._saved = null;
        } else if (this._panel && !this._consumed && (this._entry.text || (this._view === 'ia' && this._chat?.length))) {
            this._saved = {time: GLib.get_monotonic_time(), view: this._view, text: this._entry.text};
        } else if (this._consumed) {
            this._saved = null;
        }
        if (this._outsideId) {
            global.stage.disconnect(this._outsideId);
            this._outsideId = 0;
        }
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        if (this._debounceId) {
            GLib.source_remove(this._debounceId);
            this._debounceId = 0;
        }
        if (this._profundoId) {
            GLib.source_remove(this._profundoId);
            this._profundoId = 0;
        }
        if (this._semDebounceId) {
            GLib.source_remove(this._semDebounceId);
            this._semDebounceId = 0;
        }
        this._fecharPainelAcoes();
        if (this._fixId) {
            GLib.source_remove(this._fixId);
            this._fixId = 0;
        }
        if (this._rec)
            this._stopDictation(false);
        if (this._panel) {
            this._setFixState(null);
            this._hideMention();
        }
        this._closeSide();
        if (this._panel) {
            Main.layoutManager.removeChrome(this._panel);
            this._panel.destroy();
            this._panel = null;
            this._c.setSuspended?.(false);
        }
        // Os filhos do painel morreram com ele: quem ainda chamar `_paintColecoes` depois não pode tocar neles.
        this._colecoesBar = null;
        this._fix = null;
        this._devSrc = '';
        this._devOut = null;
        this._cofreAoFechar?.();
        this._gen = (this._gen ?? 0) + 1;
    }

    _onKey(ev) {
        const sym = ev.get_key_symbol();
        if (this._acoesPainel) {
            if (sym === Clutter.KEY_Escape) {
                this._fecharPainelAcoes();
                return Clutter.EVENT_STOP;
            }
            if (sym === Clutter.KEY_Down || sym === Clutter.KEY_Up) {
                const step = sym === Clutter.KEY_Down ? 1 : -1;
                this._acoesSel = Math.max(0, Math.min((this._acoesList?.length ?? 1) - 1, this._acoesSel + step));
                this._pintarPainelAcoes();
                return Clutter.EVENT_STOP;
            }
            if ([Clutter.KEY_Return, Clutter.KEY_KP_Enter, Clutter.KEY_ISO_Enter].includes(sym)) {
                this._executarAcaoMenu(this._acoesSel);
                return Clutter.EVENT_STOP;
            }
        }
        if (keyIs(ev, 'menu_acoes') && (this._isHistory() || this._isFila() || (this._view === 'cofre' && this._cofreModo === 'lista'))
            && !this._cbTx) {
            if (this._acoesPainel)
                this._fecharPainelAcoes();
            else
                this._abrirPainelAcoes();
            return Clutter.EVENT_STOP;
        }
        const copy = modIs(ev, 'copiar');
        // Ditado (fala a pergunta).
        if (keyIs(ev, 'ditado')) {
            if (this._view !== 'ia')
                this._enterView('ia');
            this._toggleDictation();
            return Clutter.EVENT_STOP;
        }
        // Atalho da área de transferência (padrão Alt+C): no histórico fecha; nas outras
        // telas abre/fecha a área de transferência ao lado.
        if (keyIs(ev, 'lado')) {
            if (this._isHistory())
                this._close();
            else
                this._toggleSide();
            return Clutter.EVENT_STOP;
        }
        if (this._mention) {
            const moves = {[Clutter.KEY_Down]: 1, [Clutter.KEY_Up]: -1};
            if (sym in moves) {
                this._mentionMove(moves[sym]);
                return Clutter.EVENT_STOP;
            }
            if ([Clutter.KEY_Return, Clutter.KEY_KP_Enter, Clutter.KEY_Tab].includes(sym) && this._mention.items.length) {
                this._mentionPick();
                return Clutter.EVENT_STOP;
            }
            if (sym === Clutter.KEY_Escape) {
                this._hideMention();
                return Clutter.EVENT_STOP;
            }
        }
        if (this._side) {
            const moves = {[Clutter.KEY_Down]: 1, [Clutter.KEY_Up]: -1, [Clutter.KEY_Page_Down]: 5, [Clutter.KEY_Page_Up]: -5};
            if (sym in moves) {
                this._sideMove(moves[sym]);
                return Clutter.EVENT_STOP;
            }
            if (sym === Clutter.KEY_Return || sym === Clutter.KEY_KP_Enter) {
                if (this._sideTx)
                    this._sideApplyTx(TEXT_TRANSFORMS[this._sideSel]);
                else
                    this._sideUse(copy);
                return Clutter.EVENT_STOP;
            }
            if (keyIs(ev, 'transformar')) {
                const h = this._sideItems?.[this._sideSel];
                this._sideTx = this._sideTx ? null : h ?? null;
                this._sideSel = this._sideTx ? 0 : Math.max(0, this._sideItems.indexOf(h));
                this._paintSide();
                return Clutter.EVENT_STOP;
            }
            if (keyIs(ev, 'fixar') && !this._sideTx) {
                const h = this._sideItems?.[this._sideSel];
                if (h)
                    this._togglePin(h);
                return Clutter.EVENT_STOP;
            }
        }
        if (this._fix && ((keyIs(ev, 'aplicar') || keyIs(ev, 'sugestoes')) ||
            sym === Clutter.KEY_Tab || sym === Clutter.KEY_ISO_Left_Tab) && this._applyFix())
            return Clutter.EVENT_STOP;
        if (this._isHistory() && keyIs(ev, 'transformar')) {
            // Tab: transformar o item (MAIÚSCULAS, JSON, links, traduzir…); Tab de novo volta.
            const h = this._shown?.[this._sel]?.data;
            this._cbTx = this._cbTx ? null : h?.tipo ? h : null;
            this._sel = 0;
            this._refresh();
            return Clutter.EVENT_STOP;
        }
        const back = keyIs(ev, 'voltar') && (!this._entry.text || hasMods('voltar'));
        if (this._isHistory() && this._cbTx && back) {
            this._cbTx = null;
            this._refresh();
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'cofre' && sym === Clutter.KEY_Escape) {
            if (this._cofreCancelarModo())
                return Clutter.EVENT_STOP;
        }
        if (this._view === 'cofre' && keyIs(ev, 'apagar') && this._cofreModo === 'lista') {
            const c = this._shown?.[this._sel]?.data?.cofre;
            if (c) {
                this._cofreAlvo = c.id;
                this._cofreModo = 'apagar-confirm';
                this._refresh();
                return Clutter.EVENT_STOP;
            }
        }
        if (this._view === 'cofre' && keyIs(ev, 'ampliar') && this._cofreModo === 'lista') {
            void this._cofreRevelarSelecionado();
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'cofre' && (sym === Clutter.KEY_Return || sym === Clutter.KEY_KP_Enter)) {
            if (cofreModoSenha(this._cofreModo) || cofreModoTextoClaro(this._cofreModo) || cofreModoConfirmacao(this._cofreModo))
                void this._cofreConfirmarEntrada();
            else if (this._shown?.[this._sel]?.data?.cofre)
                void this._cofreCopiarSelecionado(true);
            else if (this._shown?.[this._sel])
                void this._activate(this._shown[this._sel], false);
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'cofre' && copy) {
            if (this._shown?.[this._sel]?.data?.cofre)
                void this._cofreCopiarSelecionado(false);
            return Clutter.EVENT_STOP;
        }
        if (this._isHistory() && keyIs(ev, 'fixar')) {
            const h = this._cbTx ?? this._shown?.[this._sel]?.data;
            if (h?.tipo)
                this._togglePin(h);
            return Clutter.EVENT_STOP;
        }
        if (this._isHistory() && keyIs(ev, 'apagar')) {
            this._deleteHistory(this._shown?.[this._sel]);
            return Clutter.EVENT_STOP;
        }
        if (this._isHistory() && keyIs(ev, 'ampliar')) {
            this._toggleZoom();
            return Clutter.EVENT_STOP;
        }
        if (this._isHistory() && keyIs(ev, 'colecao_ant')) {
            this._moverColecao(-1);
            return Clutter.EVENT_STOP;
        }
        if (this._isHistory() && keyIs(ev, 'colecao_prox')) {
            this._moverColecao(1);
            return Clutter.EVENT_STOP;
        }
        if (this._isHistory() && !this._cbTx) {
            const h = this._shown?.[this._sel]?.data;
            if (h?.id) {
                if (keyIs(ev, 'colar_texto')) {
                    this._colarHistoricoFormato(h, 'texto', true);
                    return Clutter.EVENT_STOP;
                }
                if (keyIs(ev, 'colar_html') && h.tem_html) {
                    this._colarHistoricoFormato(h, 'html', true);
                    return Clutter.EVENT_STOP;
                }
                if (keyIs(ev, 'cor_hex') && histFormatoDe(h) === 'cor') {
                    this._copiarCor(h, 'hex');
                    return Clutter.EVENT_STOP;
                }
                if (keyIs(ev, 'cor_rgb') && histFormatoDe(h) === 'cor') {
                    this._copiarCor(h, 'rgb');
                    return Clutter.EVENT_STOP;
                }
                if (keyIs(ev, 'cor_hsl') && histFormatoDe(h) === 'cor') {
                    this._copiarCor(h, 'hsl');
                    return Clutter.EVENT_STOP;
                }
                if (keyIs(ev, 'copiar_caminhos') && (histFormatoDe(h) === 'arquivos' || h.arquivos?.length)) {
                    this._copiarCaminhosArquivos(h);
                    return Clutter.EVENT_STOP;
                }
                if (keyIs(ev, 'fila_adicionar')) {
                    this._adicionarFila(h);
                    return Clutter.EVENT_STOP;
                }
            }
        }
        if (this._isFila()) {
            if (keyIs(ev, 'fila_subir') && !this._entry.text.trim()) {
                const idx = this._shown?.[this._sel]?.filaIdx;
                if (idx != null) {
                    FilaColagem.items = filaMover(FilaColagem.items, idx, -1);
                    this._refresh(true);
                }
                return Clutter.EVENT_STOP;
            }
            if (keyIs(ev, 'fila_descer') && !this._entry.text.trim()) {
                const idx = this._shown?.[this._sel]?.filaIdx;
                if (idx != null) {
                    FilaColagem.items = filaMover(FilaColagem.items, idx, 1);
                    this._refresh(true);
                }
                return Clutter.EVENT_STOP;
            }
            if (sym === Clutter.KEY_Delete && !hasMods('apagar')) {
                const idx = this._shown?.[this._sel]?.filaIdx;
                if (idx != null) {
                    FilaColagem.items = filaRemover(FilaColagem.items, idx);
                    this._refresh();
                }
                return Clutter.EVENT_STOP;
            }
            if (keyIs(ev, 'fila_limpar')) {
                FilaColagem.items = [];
                this._refresh();
                Main.notify('Clippit', 'Fila limpa');
                return Clutter.EVENT_STOP;
            }
            if (modIs(ev, 'fila_colar_todos')) {
                this._colarTodosFila();
                return Clutter.EVENT_STOP;
            }
            if (keyIs(ev, 'fila_adicionar')) {
                const h = this._shown?.[this._sel]?.data;
                if (h)
                    this._adicionarFila(h);
                return Clutter.EVENT_STOP;
            }
        }
        if (this._view === 'texto' && this._tx) {
            if ([Clutter.KEY_Return, Clutter.KEY_KP_Enter, Clutter.KEY_ISO_Enter].includes(sym)) {
                if (!this._tx.pending && this._tx.text) {
                    if (copy) {
                        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, this._tx.text);
                        this._consumed = true;
                        this._close();
                        Main.notify('Clippit', 'Copiado.');
                    } else {
                        this._pasteText(this._tx.text);
                    }
                }
                return Clutter.EVENT_STOP;
            }
            if (back) {
                this._tx = null; // volta para a lista de ações
                this._render();
                return Clutter.EVENT_STOP;
            }
        }
        if (back && this._view !== 'root') {
            this._enterView('root');
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'ia' && keyIs(ev, 'conversas')) {
            this._convs = null;
            this._enterView('conversas');
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'conversas' && keyIs(ev, 'apagar')) {
            this._deleteConv(this._shown?.[this._sel]);
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'ia' && keyIs(ev, 'nova_conversa')) {
            this._chat = []; // nova conversa (a anterior fica salva em «conversas»)
            this._chatId = null;
            this._render();
            return Clutter.EVENT_STOP;
        }
        // Shift+Esc para a resposta da IA (o Esc só fecha o lançador e deixa a IA trabalhando em segundo plano).
        if (this._view === 'ia' && keyIs(ev, 'parar') && this._chat?.some(m => m.pending)) {
            this._stopAsk();
            return Clutter.EVENT_STOP;
        }
        if (keyIs(ev, 'fechar')) {
            if (this._view === 'ia') {
                const pendingAp = this._pendingApprove();
                if (pendingAp && approveOpcaoNegar(pendingAp)) {
                    this._approve(pendingAp, 'negar');
                    return Clutter.EVENT_STOP;
                }
            }
            // Esc fecha tudo, de qualquer tela (o texto fica guardado por
            // 5 min). Para voltar ao início: seta ← ou Backspace no campo vazio.
            this._close();
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'emoji' && this._emojiKey(sym, ev))
            return Clutter.EVENT_STOP;
        if (this._view === 'ia' && (sym === Clutter.KEY_Down || sym === Clutter.KEY_Up) && !this._entry.text.trim() &&
            this._pendingChoice()) {
            this._moveChoice(this._pendingChoice(), sym === Clutter.KEY_Down ? 1 : -1);
            return Clutter.EVENT_STOP;
        }
        if (this._view === 'docs' && !this._entry.text.trim()) {
            const nFontes = this._docsFontes?.length ?? 0;
            if (nFontes && (sym === Clutter.KEY_Down || sym === Clutter.KEY_Up)) {
                const step = sym === Clutter.KEY_Down ? 1 : -1;
                this._sel = Math.max(0, Math.min(nFontes - 1, this._sel + step));
                this._renderDocs();
                return Clutter.EVENT_STOP;
            }
        }
        if (sym === Clutter.KEY_Down || sym === Clutter.KEY_Up || sym === Clutter.KEY_Page_Down || sym === Clutter.KEY_Page_Up) {
            const step = sym === Clutter.KEY_Down ? 1 : sym === Clutter.KEY_Up ? -1 : sym === Clutter.KEY_Page_Down ? 5 : -5;
            const n = this._shown?.length ?? 0;
            if (n) {
                // Pula os cabeçalhos de seção; sem item de verdade adiante, fica onde está.
                const dir = step > 0 ? 1 : -1;
                let alvo = Math.max(0, Math.min(n - 1, this._sel + step));
                while (alvo >= 0 && alvo < n && this._shown[alvo]?.sectionHeader)
                    alvo += dir;
                this._sel = alvo >= 0 && alvo < n ? alvo : this._sel;
            }
            this._paint();
            return Clutter.EVENT_STOP;
        }
        if (sym === Clutter.KEY_Return || sym === Clutter.KEY_KP_Enter || sym === Clutter.KEY_ISO_Enter) {
            const selItem = this._shown?.[this._sel];
            if (selItem?.sectionHeader)
                return Clutter.EVENT_STOP;
            if (this._view === 'ia' && !this._entry.text.trim() && this._pendingChoice()) {
                const m = this._pendingChoice();
                this._answerChoice(m, m.choiceSel);
                return Clutter.EVENT_STOP;
            }
            if (this._view === 'docs') {
                const q = this._entry.text.trim();
                if (q) {
                    this._perguntarDocs();
                } else {
                    const desligado = !docsAtivo() || !((this._docsSt?.pastas ?? []).filter(Boolean).length);
                    if (desligado) {
                        try {
                            Gio.Subprocess.new([clippitTool('clippit-dashboard')], Gio.SubprocessFlags.NONE);
                        } catch (e) {
                            console.log(`${TAG} dashboard: ${e.message}`);
                        }
                    } else if (this._docsFontes?.[this._sel]) {
                        const f = this._docsFontes[this._sel];
                        Gio.AppInfo.launch_default_for_uri(Gio.File.new_for_path(f.arquivo).get_uri(),
                            global.create_app_launch_context(0, -1));
                    }
                }
                return Clutter.EVENT_STOP;
            }
            if (this._view === 'ia') {
                // Chat: Enter envia; com o campo vazio, Enter copia a última
                // resposta e Ctrl+Enter abre a fonte dela.
                const q = this._entry.text.trim();
                const last = [...(this._chat ?? [])].reverse().find(m => m.role === 'assistant' && !m.pending);
                if (q) {
                    this._send(q);
                } else if (last?.approve && !last.approveState) {
                    const o0 = last.approve?.opcoes?.[0];
                    if (o0 && approveEnterAllowed(Date.now(), last.answeredAt))
                        this._approve(last, o0.id);
                    return Clutter.EVENT_STOP;
                } else if (last?.confirm && !last.confirmState) {
                    if (approveEnterAllowed(Date.now(), last.answeredAt))
                        this._confirm(last, true);
                    return Clutter.EVENT_STOP;
                } else if (last && copy && last.sources?.length) {
                    Gio.AppInfo.launch_default_for_uri(last.sources[0], global.create_app_launch_context(0, -1));
                    this._close();
                } else if (last && copy && !last.sources?.length && imagensDaResposta(last).length) {
                    this._copiarImagemResposta(last);
                } else if (last?.text) {
                    this._consumed = true;
                    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, last.text);
                    this._close();
                    Main.notify('Clippit', 'Resposta copiada.');
                }
                return Clutter.EVENT_STOP;
            }
            if (this._view === 'devtools' && this._devOut) {
                const txt = this._devOut.error ? '' : (this._devOut.text ?? '');
                if (!txt) {
                    Main.notify('Clippit', this._devOut.error || 'Nada para copiar.');
                    return Clutter.EVENT_STOP;
                }
                if (copy)
                    this._pasteExternal(txt);
                else {
                    marcarCopiaPropria();
                    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, txt);
                    Main.notify('Clippit', 'Resultado copiado.');
                }
                return Clutter.EVENT_STOP;
            }
            const item = this._shown?.[this._sel];
            if (item)
                this._activate(item, copy);
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    }

    _activate(item, alt) {
        if (item.confirm && !item.confirmed) {
            // Ações que não dá para desfazer pedem um segundo Enter.
            item.confirmed = true;
            item.title = item.confirm;
            this._render();
            return;
        }
        if (item.key) {
            this._aprender(item.key);
            this._bump(item.key);
        }
        const fn = alt && item.alt ? item.alt : item.run;
        if (!item.keepOpen) {
            this._consumed = true; // fez o que queria: não guarda o texto
            this._close();
        }
        try {
            fn();
        } catch (e) {
            console.log(`${TAG} lançador: ação falhou: ${e.message}`);
            Main.notify('Clippit', `Não consegui: ${e.message}`);
        }
    }

    // ---- Busca -------------------------------------------------------------

    _onQuery() {
        // ":" na busca inicial abre o seletor de emoji (o resto vira o filtro).
        const raw = this._entry?.text ?? '';
        if (devtoolsOn() && this._view === 'root' && raw.startsWith('>')) {
            const rest = raw.slice(1);
            this._devOut = null;
            this._devSrc = rest;
            this._enterView('devtools');
            if (rest.trim())
                this._entry.text = '';
            else
                this._carregarDevFonte();
            return;
        }
        if (this._view === 'root' && (raw.startsWith(':') || /^emoji\s/i.test(raw))) {
            const rest = raw.startsWith(':') ? raw.slice(1) : raw.replace(/^emoji\s+/i, '');
            this._enterView('emoji');
            this._entry.text = rest;
            this._entry.clutter_text.set_cursor_position(-1);
            return;
        }
        this._updateMention();
        this._scheduleFix();
        this._answer = null;
        this._sel = 0;
        this._emojiSel = 0;
        this._refresh();
        // Cofre: o campo guarda senha, segredo ou caminho. Nada disso vira argumento de busca (de histórico, de
        // arquivos, semântica): argv de subprocesso aparece em /proc e em registros de auditoria.
        if (this._view === 'cofre') {
            if (this._debounceId) {
                GLib.source_remove(this._debounceId);
                this._debounceId = 0;
            }
            if (this._profundoId) {
                GLib.source_remove(this._profundoId);
                this._profundoId = 0;
            }
            if (this._semDebounceId) {
                GLib.source_remove(this._semDebounceId);
                this._semDebounceId = 0;
            }
            return;
        }
        // Buscas de fora (arquivos, histórico) esperam um instante de pausa na digitação: o suficiente para não abrir um
        // processo por tecla, curto o bastante para a lista não parecer travada.
        if (this._debounceId)
            GLib.source_remove(this._debounceId);
        this._debounceId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, BUSCA_PAUSA_MS, () => {
            this._debounceId = 0;
            this._searchAsync(this._entry.text.trim());
            return GLib.SOURCE_REMOVE;
        });
        // A varredura por nome em todas as pastas (a que acha o que nenhum índice conhece) é mais lenta e usa o disco:
        // só começa quando a pessoa parou de verdade, e o que ela achar entra na lista quando chegar.
        if (this._profundoId)
            GLib.source_remove(this._profundoId);
        this._profundoId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, BUSCA_PROFUNDA_MS, () => {
            this._profundoId = 0;
            this._buscarProfundo(this._entry.text.trim());
            return GLib.SOURCE_REMOVE;
        });
        if (this._semDebounceId)
            GLib.source_remove(this._semDebounceId);
        const hqSem = this._view === 'historico' ? raw.trim() : raw.trim().replace(/^cb\s*/i, '');
        if (this._view === 'historico' && hqSem.length >= 3 && !this._colecaoId) {
            this._semDebounceId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 400, () => {
                this._semDebounceId = 0;
                this._buscarSemanticaHistorico(hqSem);
                return GLib.SOURCE_REMOVE;
            });
        } else {
            this._semDebounceId = 0;
            this._async.semanticItems = [];
            this._semInfo = null;
        }
    }

    _argsHistorico(q) {
        const args = [BUSCA_CMD, 'historico', q];
        if (this._colecaoId)
            args.push('--colecao', this._colecaoId);
        return args;
    }

    async _searchAsync(q) {
        if (this._view === 'ia' || this._view === 'emoji' || this._view === 'cofre')
            return;
        const gen = ++this._gen;
        const cbMode = this._isHistory(q);
        const hq = this._view === 'historico' ? q : q.replace(/^cb\s*/i, '');
        const jobs = [];
        if (cbMode || hq.length >= 3)
            jobs.push(runProcess(this._argsHistorico(hq), null, 5).then(o => ['history', JSON.parse(o)]));
        if (!cbMode && this._view === 'root' && q.length >= 3 && !q.startsWith('?'))
            jobs.push(runProcess([BUSCA_CMD, 'arquivos', q, '--pastas'], null, 6).then(o => ['files', JSON.parse(o)]));
        if (!cbMode && this._view === 'root' && navegadorBuscaOn() && q.length >= 2 && !q.startsWith('?'))
            jobs.push(runProcess([BUSCA_CMD, 'navegador', q, '--limite', '12'], null, 4).then(o => ['navegador', JSON.parse(o)]));
        for (const job of jobs) {
            try {
                const [kind, data] = await job;
                if (gen !== this._gen || !this._panel)
                    return;
                this._async[kind] = data;
                this._refresh(true);
            } catch (e) {
                console.log(`${TAG} lançador: busca falhou: ${e.message}`);
            }
        }
    }

    // A busca lenta por nome em todas as pastas (fd). Chega depois das outras e só vale se a pessoa ainda estiver nessa busca.
    async _buscarProfundo(q) {
        if (this._view !== 'root' || q.length < 3 || /^[?;:>]/.test(q) || this._isHistory(q))
            return;
        const gen = this._gen;
        try {
            const dados = JSON.parse(await runProcess([BUSCA_CMD, 'arquivos', q, '--pastas', '--profundo'], null, 6));
            if (gen !== this._gen || !this._panel || !Array.isArray(dados))
                return;
            this._async.profundo = dados;
            this._refresh(true);
        } catch (e) {
            console.log(`${TAG} lançador: busca profunda falhou: ${e.message}`);
        }
    }

    async _buscarSemanticaHistorico(q) {
        const gen = ++this._semGen;
        try {
            const r = await semanticaBuscarHistorico(q);
            if (gen !== this._semGen || !this._panel)
                return;
            this._semInfo = r;
            this._async.semanticItems = [];
            if (r.pronto) {
                const literais = new Set((this._async.history ?? []).map(h => h.id));
                const faltam = (r.ids ?? []).filter(id => !literais.has(id));
                if (faltam.length) {
                    const out = await runProcess([BUSCA_CMD, 'historico', '', '--ids', faltam.join(',')], null, 8);
                    if (gen !== this._semGen || !this._panel)
                        return;
                    this._async.semanticItems = JSON.parse(out);
                }
            }
            this._refresh(true);
        } catch (e) {
            console.log(`${TAG} semântica no histórico: ${e.message}`);
        }
    }

    _refresh(keepSel = false) {
        if (!this._panel)
            return;
        const q = this._entry.text.trim();
        const sel = this._shown?.[this._sel];
        this._shown = this._collect(q);
        if (keepSel && sel) {
            const i = this._shown.findIndex(it => it.id === sel.id);
            this._sel = i >= 0 ? i : 0;
        }
        this._sel = Math.min(this._sel, Math.max(0, this._shown.length - 1));
        // Cabeçalho de seção ("Por significado") não é item: a seleção cai no primeiro item de verdade.
        if (this._shown[this._sel]?.sectionHeader) {
            let i = this._sel;
            while (i < this._shown.length && this._shown[i].sectionHeader)
                i++;
            if (i >= this._shown.length) {
                i = this._sel;
                while (i > 0 && this._shown[i].sectionHeader)
                    i--;
            }
            this._sel = i;
        }
        this._render();
    }

    _collect(q) {
        const items = [];
        const ql = fold(q);

        // Pergunta à IA: tela própria ou "? como faço…"
        if ((this._view === 'ia' || q.startsWith('?')) && !aiOn('chat')) {
            return [{id: 'ia-off', icon: 'starred-symbolic', score: 1000, title: 'A IA está desligada',
                subtitle: 'Configurações do Clippit → Inteligência artificial', keepOpen: true, run: () => {}}];
        }
        if (this._view === 'ia' || q.startsWith('?')) {
            const question = this._view === 'ia' ? q : q.slice(1).trim();
            items.push({
                // O cabeçalho diz quem vai responder (o modelo local ou o da nuvem que você escolheu).
                id: 'ia', section: this._iaNome('chat', 'completo') ?? 'IA', kind: 'IA', icon: 'starred-symbolic', score: 1000,
                title: question ? `Perguntar à IA: ${question}` : 'Pergunte algo à IA',
                subtitle: 'Enter envia · a resposta aparece aqui', hint: 'Perguntar', keepOpen: true,
                run: () => {
                    this._enterView('ia');
                    if (question)
                        this._send(question);
                },
            });
            return items;
        }

        if (this._view === 'conversas')
            return this._convItems(q);
        if (this._view === 'atividade')
            return this._atividadeItems(q);
        if (this._view === 'cofre')
            return this._cofreItems(q);
        if (this._view === 'emoji')
            return []; // a grade se desenha sozinha
        if (this._view === 'texto')
            return this._textActionItems(q);
        if (this._view === 'devtools')
            return this._devtoolsItems(q);
        // ;gatilho → snippets
        if (q.startsWith(';'))
            return this._snippetItems(q);

        // Histórico do Clippit: tela própria (ou "cb texto", atalho escondido)
        if (this._isFila(q)) {
            const filtro = fold(q.replace(/^fila\s*/i, ''));
            const lista = FilaColagem.items.filter(h => !filtro || fold(histTituloLinha(h)).includes(filtro)
                || fold(h?.texto ?? '').includes(filtro) || fold(h?.ocr ?? '').includes(filtro));
            for (let i = 0; i < lista.length; i++) {
                const h = lista[i];
                items.push({
                    id: `fila:${i}`, data: h, filaIdx: i, section: 'Fila de colagem',
                    icon: 'edit-paste-symbolic', score: 500 - i,
                    title: filaRotulo(h), subtitle: histSubtituloLinha(h),
                    hint: 'Colar', keepOpen: true,
                    run: () => this._colarDaFila(i, true),
                    alt: () => this._colarDaFila(i, false),
                });
            }
            if (!items.length)
                items.push({id: 'fila-vazio', title: 'A fila está vazia',
                    subtitle: `${keyLabel('fila_modo', '+')} liga o modo coleta · ${keyLabel('fila_adicionar', '+')} adiciona do histórico`,
                    icon: 'edit-paste-symbolic', score: 0, keepOpen: true, run: () => {}});
            return items;
        }
        if (this._isHistory(q) && this._cbTx)
            return this._cbTxItems(q);
        if (this._isHistory(q)) {
            for (const h of this._async.history ?? [])
                items.push(this._historyItem(h, 500));
            const idsLit = new Set((this._async.history ?? []).map(h => h.id));
            const extras = (this._async.semanticItems ?? []).filter(h => h && !idsLit.has(h.id));
            if (extras.length) {
                items.push({id: 'sem-cab', sectionHeader: 'Por significado'});
                for (const h of extras)
                    items.push(this._historyItem(h, 450));
            }
            if (!items.length)
                items.push({id: 'cb-vazio', title: 'Nada no histórico com esse texto', subtitle: '', icon: 'edit-paste-symbolic', score: 0, run: () => {}});
            return items;
        }

        if (!q) {
            // Sem texto: os apps mais usados e sugestões de comandos.
            const used = this._apps
                .map(a => ({a, n: this._usage[`app:${a.get_id()}`] ?? 0}))
                .filter(x => x.n > 0).sort((x, y) => y.n - x.n).slice(0, 5);
            for (const {a} of used)
                items.push(this._appItem(a, 100, 'Mais usados'));
            // Uso novo no Clippit: completa com os mais usados do próprio GNOME (os mesmos do menu de aplicativos).
            if (used.length < 5) {
                try {
                    const ja = new Set(used.map(x => x.a.get_id()));
                    for (const app of Shell.AppUsage.get_default().get_most_used()) {
                        const info = app.get_app_info?.();
                        if (!info || ja.has(info.get_id()) || !info.should_show())
                            continue;
                        items.push(this._appItem(info, 90 - ja.size, 'Mais usados'));
                        ja.add(info.get_id());
                        if (ja.size >= 5)
                            break;
                    }
                } catch (e) {
                    console.log(`${TAG} lançador: sem os mais usados do GNOME (${e.message})`);
                }
            }
            items.push(...sugestoesDeComandos(this._commands(),
                ['cmd:historico', 'cmd:ia', 'cmd:game', 'cmd:clippit', 'cmd:lock']));
            return items;
        }

        // Atalhos com número: timer 25, volume 40, brilho 70
        for (const it of this._quickNumberItems(q))
            items.push(it);

        // Conta ou conversão
        const conv = convert(q);
        const calc = conv ? null : calculate(q);
        if (conv || calc !== null) {
            const value = conv ? conv.value : calc;
            const shown = `${formatNum(value)}${conv ? ` ${conv.unit}` : ''}`;
            const copy = formatNum(value)?.replace(/\./g, '');
            items.push({
                id: 'calc', section: 'Calculadora', icon: 'accessories-calculator-symbolic', score: 900,
                title: `= ${shown}`, subtitle: `${q} · Enter copia o resultado`, hint: 'Copiar',
                run: () => {
                    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, copy);
                    Main.notify('Clippit', `Copiado: ${copy}`);
                },
            });
        }

        // Pesquisa na web com prefixo: "yt música", "g clima"
        const quick = this._quicklinks();
        const pm = q.match(/^(\S+)\s+(.+)$/);
        const prefixed = pm && quick.find(w => w.key === fold(pm[1]));
        if (prefixed)
            items.push(this._webItem(prefixed, pm[2], 950));

        // Apps, painéis de Configurações (Wi-Fi, Som…) e ações dos apps (Nova janela anônima…)
        items.push(...this._itemsDoIndice(q));

        // Janelas abertas
        const tracker = Shell.WindowTracker.get_default();
        for (const w of global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null)) {
            const app = tracker.get_window_app(w);
            const s = Math.max(matchScore(q, w.get_title() ?? ''), matchScore(q, app?.get_name() ?? '') * 0.9);
            if (s >= 40) {
                items.push({
                    id: `win:${w.get_id()}`, section: 'Janelas abertas', gicon: app?.get_icon(), icon: 'focus-windows-symbolic',
                    score: s + 150, title: w.get_title() ?? app?.get_name() ?? 'Janela', subtitle: app?.get_name() ?? '',
                    hint: 'Ir para', run: () => Main.activateWindow(w),
                });
            }
        }

        // Comandos do sistema
        for (const cmd of this._commands()) {
            const s = Math.max(matchScore(q, cmd.title), ...cmd.words.map(w => matchScore(q, w) * 0.9));
            if (s >= 40)
                items.push({...cmd, section: 'Comandos', score: s + 180 + this._usageBoost(cmd.key)});
        }

        // Histórico (quando combina) e arquivos (chegam um pouco depois)
        for (const h of this._async.history.slice(0, 3))
            items.push(this._historyItem(h, 120));
        for (const [i, nav] of (this._async.navegador ?? []).slice(0, 8).entries()) {
            const titulo = String(nav.titulo ?? 'Página');
            const url = String(nav.url ?? '');
            if (!navegadorUrlPermitida(url))
                continue;
            const fonte = String(nav.fonte ?? '');
            const tipo = nav.tipo === 'historico' ? 'Histórico' : 'Favorito';
            items.push({
                id: `nav:${i}:${url}`, section: 'Navegador', icon: 'web-browser-symbolic', score: 130 - i,
                title: titulo, subtitle: `${fonte} · ${tipo} · ${url.replace(/^https?:\/\//, '').slice(0, 60)}`,
                hint: 'Abrir',
                run: () => {
                    if (url)
                        Gio.AppInfo.launch_default_for_uri(url, global.create_app_launch_context(0, -1));
                },
            });
        }
        items.push(...this._itemsDeArquivos(q));

        // Site digitado direto
        if (/^(https?:\/\/)?[\w-]+(\.[\w-]+)+(\/\S*)?$/.test(q) && !/^\d+([.,]\d+)*$/.test(q)) {
            const url = q.startsWith('http') ? q : `https://${q}`;
            items.push({
                id: 'url', section: 'Web', icon: 'web-browser-symbolic', score: 850, title: `Abrir ${url}`,
                subtitle: 'No navegador padrão', hint: 'Abrir',
                run: () => Gio.AppInfo.launch_default_for_uri(url, global.create_app_launch_context(0, -1)),
            });
        }

        items.sort((x, y) => y.score - x.score);
        // Agrupa por seção, na ordem em que cada seção aparece pela 1ª vez.
        const best = items.slice(0, LAUNCH_ROWS);
        const order = [...new Set(best.map(it => it.section))];
        const top = order.flatMap(sec => best.filter(it => it.section === sec));

        // Sempre por último: pesquisar na web e perguntar à IA.
        if (!prefixed)
            top.push(this._webItem(quick[0], q, 1));
        if (ql.split(/\s+/).length >= 3 || /\?$/.test(q)) {
            top.push({
                id: 'ia-fallback', section: 'Web', icon: 'starred-symbolic', score: 0,
                title: `Perguntar à IA: ${q}`, subtitle: 'Resposta do modelo local, aqui mesmo', hint: 'Perguntar',
                keepOpen: true, run: () => {
                    this._enterView('ia');
                    this._send(q);
                },
            });
        }
        return top;
    }

    _abrirApp(a) {
        const app = Shell.AppSystem.get_default().lookup_app(a.get_id());
        if (app)
            app.activate();
        else
            a.launch([], global.create_app_launch_context(0, -1));
    }

    _appItem(a, score, section) {
        return {
            id: `app:${a.get_id()}`, key: `app:${a.get_id()}`, section, gicon: a.get_icon(), icon: 'application-x-executable-symbolic',
            score, title: a.get_name(), subtitle: a.get_description?.() ?? '', hint: 'Abrir',
            run: () => this._abrirApp(a),
            altHint: 'Nova janela',
            alt: () => Shell.AppSystem.get_default().lookup_app(a.get_id())?.open_new_window(-1),
        };
    }

    // Painel de Configurações do GNOME (Wi-Fi, Som, Teclado…): o .desktop dele é escondido do menu, mas abre direto no painel.
    _configItem(a, e, score) {
        return {
            id: `cfg:${a.get_id()}`, key: `cfg:${e.painel || a.get_id()}`, section: 'Configurações do sistema', gicon: a.get_icon(),
            icon: 'preferences-system-symbolic', score, title: a.get_name(),
            subtitle: a.get_description?.() || 'Configurações do GNOME', hint: 'Abrir',
            run: () => this._abrirApp(a),
        };
    }

    // Ação que o app oferece no menu de contexto do ícone ("Nova janela anônima", "Nova planilha"…).
    _acaoItem(a, e, score) {
        return {
            id: `acao:${e.id}:${e.acao}`, key: `acao:${e.id}:${e.acao}`, section: 'Ações dos apps', gicon: a.get_icon(),
            icon: 'application-x-executable-symbolic', score, title: e.nome, subtitle: a.get_name(), hint: 'Executar',
            run: () => {
                const app = Shell.AppSystem.get_default().lookup_app(e.id);
                if (app)
                    app.launch_action(e.acao, global.get_current_time(), -1);
                else
                    a.launch_action(e.acao, global.create_app_launch_context(0, -1));
            },
        };
    }

    // Tudo do índice que combina com `q`. A nota final soma o quanto combina, o tipo (app > painel > ação) e o que você
    // costuma escolher (no geral e para este mesmo texto); só os melhores de cada tipo viram item da lista.
    _itemsDoIndice(q) {
        const qn = buscaNorm(q);
        const aprendidos = this._aprendidos(qn);
        const candidatos = {app: [], config: [], acao: []};
        for (const {entrada: e, score} of buscaConsultar(this._indice.entradas(), q)) {
            const chave = e.tipo === 'app' ? `app:${e.id}` : e.tipo === 'config' ? `cfg:${e.painel || e.id}` : `acao:${e.id}:${e.acao}`;
            const base = e.tipo === 'app' ? 200 + score : e.tipo === 'config' ? 190 + score * 0.95 : 175 + score * 0.9;
            candidatos[e.tipo].push({e, final: base + this._usageBoost(chave) + (aprendidos?.[chave] ?? 0)});
        }
        const itens = [];
        for (const [tipo, limite] of [['app', 12], ['config', 4], ['acao', 6]]) {
            for (const {e, final} of candidatos[tipo].sort((x, y) => y.final - x.final).slice(0, limite)) {
                const info = this._indice.info(e.id);
                if (!info)
                    continue;
                itens.push(tipo === 'app' ? this._appItem(info, final, 'Apps')
                    : tipo === 'config' ? this._configItem(info, e, final) : this._acaoItem(info, e, final));
            }
        }
        return itens;
    }

    // O que você escolheu quando digitou isto (ou o começo disto): vale mais para o mesmo texto e um pouco menos para um
    // texto mais comprido. Só reordena o que já combina; nunca traz o que não combina.
    _aprendidos(qn) {
        const mapa = this._usage._q;
        if (!mapa || qn.length < 2)
            return null;
        const saida = {};
        for (const [antes, escolhas] of Object.entries(mapa)) {
            if (!qn.startsWith(antes))
                continue;
            for (const [chave, n] of Object.entries(escolhas))
                saida[chave] = Math.max(saida[chave] ?? 0, Math.min(60, 25 + n * 10) - (qn.length - antes.length) * 5);
        }
        return saida;
    }

    _aprender(chave) {
        const qn = buscaNorm(this._entry?.text ?? '');
        if (this._view !== 'root' || qn.length < 2 || qn.length > 40 || !/^(app|cfg|acao|cmd):/.test(chave))
            return;
        const mapa = (this._usage._q ??= {});
        const escolhas = (mapa[qn] ??= {});
        escolhas[chave] = (escolhas[chave] ?? 0) + 1;
        const textos = Object.keys(mapa); // guarda só os 150 mais recentes
        for (const velho of textos.slice(0, Math.max(0, textos.length - 150)))
            delete mapa[velho];
    }

    // Pastas e arquivos que o helper achou pelo nome (rápido: favoritos, recentes, Tracker; devagar: fd em tudo). O que ele
    // achou para um texto antigo some assim que deixa de combinar com o que está digitado agora.
    _itemsDeArquivos(q) {
        const qn = buscaNorm(q);
        const vistos = new Set();
        const pastas = [];
        const arquivos = [];
        for (const f of [...(this._async.files ?? []), ...(this._async.profundo ?? [])]) {
            if (!f?.uri || vistos.has(f.uri))
                continue;
            vistos.add(f.uri);
            const nota = buscaNotaDeNome(qn, f.nome);
            if (!nota)
                continue;
            (f.tipo === 'pasta' ? pastas : arquivos).push({f, nota: nota + (f.recente ? 4 : 0)});
        }
        const abrir = uri => () => Gio.AppInfo.launch_default_for_uri(uri, global.create_app_launch_context(0, -1));
        const itens = [];
        for (const {f, nota} of pastas.slice(0, 4)) {
            itens.push({
                id: `pasta:${f.uri}`, section: 'Pastas', gicon: Gio.content_type_get_icon('inode/directory'),
                score: 110 + nota * 0.5, title: f.nome, subtitle: f.pasta, hint: 'Abrir',
                run: abrir(f.uri), altHint: 'Mostrar na pasta', alt: () => this._showInFolder(f.uri),
            });
        }
        for (const {f, nota} of arquivos.slice(0, 5)) {
            itens.push({
                id: `file:${f.uri}`, section: 'Arquivos', gicon: Gio.content_type_get_icon(Gio.content_type_guess(f.nome, null)[0]),
                score: 100 + nota * 0.5, title: f.nome, subtitle: f.pasta, hint: 'Abrir',
                run: abrir(f.uri), altHint: 'Mostrar na pasta', alt: () => this._showInFolder(f.uri),
            });
        }
        return itens;
    }

    _historyItem(h, score) {
        const [ico] = histIconePara(h);
        return {
            id: `cb:${h.id}`, data: h, section: 'Histórico do Clippit',
            histIcon: ico, score, title: histTituloLinha(h), subtitle: histSubtituloLinha(h),
            hint: 'Colar',
            run: () => this._pasteHistory(h.id, true),
            alt: () => this._pasteHistory(h.id, false),
        };
    }

    _adicionarFila(h) {
        if (!h)
            return;
        FilaColagem.items = filaEmpurrar(FilaColagem.items, h);
        Main.notify('Clippit', `Adicionado à fila (${FilaColagem.items.length})`);
    }

    _filaDefinir(itens) {
        FilaColagem.items = [...(itens ?? [])];
    }

    async _copiarHistoricoId(id, formato) {
        marcarCopiaPropria();
        const args = [BUSCA_CMD, 'copiar', String(id)];
        if (formato)
            args.push('--formato', formato);
        await runProcess(args, null, 5);
    }

    async _colarHistoricoFormato(h, formato, paste) {
        if (!h?.id)
            return;
        try {
            await this._copiarHistoricoId(h.id, formato);
        } catch (e) {
            Main.notify('Clippit', `Não consegui copiar: ${e.message}`);
            return;
        }
        if (!paste) {
            Main.notify('Clippit', 'Copiado.');
            return;
        }
        await this._colarClipboardCopiado();
    }

    async _colarClipboardCopiado() {
        const win = this._prevWin;
        if (this._panel)
            this._close();
        if (win && global.display.focus_window !== win)
            win.activate(global.get_current_time());
        await sleep(250);
        this._vk ??= Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const key = (kv, down) => this._vk.notify_keyval(GLib.get_monotonic_time(), kv,
            down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
        key(Clutter.KEY_Control_L, true);
        key(Clutter.KEY_v, true);
        key(Clutter.KEY_v, false);
        key(Clutter.KEY_Control_L, false);
    }

    _copiarCor(h, modo) {
        const cor = h?.cor || h?.texto || '';
        let texto;
        if (modo === 'hex')
            texto = histCorParaHex(cor) || cor;
        else if (modo === 'rgb') {
            const rgb = histCorParaRgb(cor);
            texto = rgb ? `rgb(${rgb.r}, ${rgb.g}, ${rgb.b})` : cor;
        } else {
            const hsl = histCorParaHsl(cor);
            texto = hsl ? `hsl(${hsl.h}, ${hsl.s}%, ${hsl.l}%)` : cor;
        }
        marcarCopiaPropria();
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, texto);
        Main.notify('Clippit', 'Cor copiada.');
    }

    _copiarCaminhosArquivos(h) {
        const lista = h?.arquivos?.length ? h.arquivos : [h?.texto].filter(Boolean);
        marcarCopiaPropria();
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, lista.join('\n'));
        Main.notify('Clippit', 'Caminhos copiados.');
    }

    async _colarDaFila(idx, paste) {
        const h = FilaColagem.items[idx];
        if (!h)
            return;
        try {
            if (h.coletado || h.id == null) {
                if (!paste) {
                    marcarCopiaPropria();
                    St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, h.texto ?? '');
                } else
                    await pasteViaClipboard(h.texto ?? '');
            } else
                await this._copiarHistoricoId(h.id, null);
        } catch (e) {
            Main.notify('Clippit', `Não consegui copiar: ${e.message}`);
            return;
        }
        FilaColagem.items = filaRemover(FilaColagem.items, idx);
        if (!paste) {
            Main.notify('Clippit', 'Copiado.');
            this._refresh();
            return;
        }
        if (h.id != null && !h.coletado)
            await this._colarClipboardCopiado();
        else if (paste) {
            this._consumed = true;
            this._close();
        }
        this._refresh();
    }

    async _colarTodosFila() {
        if (!FilaColagem.items.length) {
            Main.notify('Clippit', 'Fila vazia');
            return;
        }
        const buscar = async id => {
            try {
                const out = await runProcess([BUSCA_CMD, 'texto', String(id)], null, 5);
                return JSON.parse(out).texto ?? '';
            } catch (_e) {
                return '';
            }
        };
        const {texto, pulados} = await filaJuntarTextos(FilaColagem.items, buscar);
        if (!texto) {
            Main.notify('Clippit', 'Nada para colar (só texto entra em “Colar todos”)');
            return;
        }
        if (pulados)
            Main.notify('Clippit', `${pulados} item(ns) ignorado(s) — não são texto`);
        FilaColagem.items = [];
        await this._pasteText(texto);
        Main.notify('Clippit', 'Fila colada de uma vez');
        this._refresh();
    }

    async _deleteHistory(item) {
        const h = item?.data;
        if (!h)
            return;
        try {
            await runProcess([BUSCA_CMD, 'apagar', String(h.id)], null, 5);
        } catch (e) {
            Main.notify('Clippit', `Não consegui apagar: ${e.message}`);
            return;
        }
        this._async.history = this._async.history.filter(x => x.id !== h.id);
        this._refresh(true);
    }

    _toggleZoom() {
        this._zoom = !this._zoom;
        this._render();
    }

    _webItem(w, q, score) {
        return {
            id: `web:${w.key}`, key: `web:${w.key}`, section: 'Web', icon: w.icon ?? 'web-browser-symbolic', score,
            title: `Pesquisar “${q}” no ${w.name}`, subtitle: `Atalho: ${w.key} + espaço`, hint: 'Pesquisar',
            run: () => Gio.AppInfo.launch_default_for_uri(w.url.replace('{q}', encodeURIComponent(q)),
                global.create_app_launch_context(0, -1)),
        };
    }

    _quicklinks() {
        // Atalhos próprios em ~/.config/clippit/atalhos-web.json:
        // [{"atalho": "jira", "nome": "Jira", "url": "https://…?q={q}"}]
        let own = [];
        try {
            own = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(QUICKLINKS_FILE)[1]))
                .map(x => ({key: fold(x.atalho), name: x.nome, url: x.url, icon: 'web-browser-symbolic'}));
        } catch (_e) {}
        return [...WEB, ...own];
    }

    _commands() {
        const spawn = argv => () => Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE);
        return this._aiFilter([
            {id: 'cmd:historico', key: 'cmd:historico', icon: 'edit-paste-symbolic', title: 'Histórico da área de transferência',
                subtitle: 'Tudo o que você copiou, com prévia', words: ['historico', 'clipboard', 'copiados', 'area de transferencia', 'cb'],
                hint: 'Abrir', keepOpen: true, run: () => this._enterView('historico')},
            {id: 'cmd:fila', key: 'cmd:fila', icon: 'edit-paste-symbolic', title: 'Fila de colagem',
                subtitle: `Juntar cópias e colar em ordem · ${keyLabel('fila_modo', '+')} coleta · ${FilaColagem.items.length} na fila`,
                words: ['fila', 'colagem', 'sequencia', 'fila colagem'],
                hint: 'Abrir', keepOpen: true, run: () => this._enterView('fila')},
            {id: 'cmd:ia', key: 'cmd:ia', icon: 'starred-symbolic', title: 'Perguntar à IA',
                subtitle: `Vê o sistema, pesquisa, cotações, clima · ${keyLabel('ia', '+')}`, words: ['ia', 'ai', 'chat', 'pergunta', 'assistente'],
                hint: 'Abrir', keepOpen: true, run: () => this._enterView('ia')},
            {id: 'cmd:docs', key: 'cmd:docs', icon: 'x-office-document-symbolic', title: 'Perguntar aos documentos',
                subtitle: 'Busca nas pastas em docs_pastas (local, opt-in)', words: ['documentos', 'rag', 'arquivos', 'notas', 'pdf'],
                hint: 'Abrir', keepOpen: true, run: () => this._enterView('docs')},
            {id: 'cmd:conversas', key: 'cmd:conversas', icon: 'user-available-symbolic', title: 'Conversas anteriores com a IA',
                subtitle: `Retomar uma conversa · ${keyLabel('conversas', '+')} na IA`, words: ['conversas', 'historico ia', 'chats'],
                hint: 'Abrir', keepOpen: true, run: () => {
                    this._convs = null;
                    this._enterView('conversas');
                }},
            {id: 'cmd:cofre', key: 'cmd:cofre', icon: 'security-high-symbolic', title: 'Cofre',
                subtitle: 'Segredos cifrados fora do histórico', words: ['cofre', 'senha', 'segredo', 'vault'],
                hint: 'Abrir', keepOpen: true, run: () => this._enterView('cofre')},
            {id: 'cmd:atividade', key: 'cmd:atividade', icon: 'view-list-symbolic', title: 'O que a IA fez',
                subtitle: 'Ações da IA no computador e desfazer o que for seguro', words: ['atividade', 'desfazer', 'registro', 'ia fez'],
                hint: 'Abrir', keepOpen: true, run: () => {
                    this._atividade = null;
                    this._enterView('atividade');
                }},
            ...this._controlCommands(),
            ...this._windowCommands(),
            {id: 'cmd:devtools', key: 'cmd:devtools', icon: 'tools-symbolic', title: 'Ferramentas de desenvolvedor',
                subtitle: 'JSON, Base64, hash, JWT… 100% local', words: ['devtools', 'ferramentas', 'json', 'base64', 'hash'],
                run: () => { this._devSrc = ''; this._enterView('devtools'); }},
            {id: 'cmd:snippets', key: 'cmd:snippets', icon: 'insert-text-symbolic', title: 'Snippets (textos prontos)',
                subtitle: 'Digite ; para ver · ;gatilho = texto cria um', words: ['snippet', 'texto pronto', 'atalho de texto'],
                hint: 'Abrir', keepOpen: true, run: () => {
                    this._entry.text = ';';
                    this._entry.clutter_text.set_cursor_position(-1);
                }},
            {id: 'cmd:emoji', key: 'cmd:emoji', icon: 'face-smile-symbolic', title: 'Emoji e símbolos',
                subtitle: 'Digite : e o nome (ex.: :coração)', words: ['emoji', 'emoticon', 'simbolo'],
                hint: 'Abrir', keepOpen: true, run: () => this._enterView('emoji')},
            {id: 'cmd:acoes', key: 'cmd:acoes', icon: 'edit-select-all-symbolic', title: 'Ações no texto selecionado',
                subtitle: `Resumir, traduzir, corrigir… · ${keyLabel('acoes', '+')}`, words: ['resumir', 'traduzir', 'texto selecionado'],
                hint: 'Abrir', keepOpen: true, run: () => this.openTextActions(true)},
            {id: 'cmd:lock', key: 'cmd:lock', icon: 'system-lock-screen-symbolic', title: 'Bloquear tela', subtitle: 'Sistema',
                words: ['travar', 'lock', 'bloquear'], hint: 'Executar', run: () => Main.screenShield.lock(true)},
            {id: 'cmd:suspend', key: 'cmd:suspend', icon: 'weather-clear-night-symbolic', title: 'Suspender', subtitle: 'Sistema',
                words: ['dormir', 'sleep', 'suspend'], hint: 'Executar', run: spawn(['systemctl', 'suspend'])},
            {id: 'cmd:reboot', key: 'cmd:reboot', icon: 'system-reboot-symbolic', title: 'Reiniciar…', subtitle: 'Pede confirmação',
                words: ['restart', 'reboot', 'reiniciar'], hint: 'Executar', run: spawn(['gnome-session-quit', '--reboot'])},
            {id: 'cmd:poweroff', key: 'cmd:poweroff', icon: 'system-shutdown-symbolic', title: 'Desligar…', subtitle: 'Pede confirmação',
                words: ['shutdown', 'desligar', 'power off'], hint: 'Executar', run: spawn(['gnome-session-quit', '--power-off'])},
            {id: 'cmd:logout', key: 'cmd:logout', icon: 'system-log-out-symbolic', title: 'Sair da sessão…', subtitle: 'Pede confirmação',
                words: ['logout', 'sair', 'encerrar sessão'], hint: 'Executar', run: spawn(['gnome-session-quit', '--logout'])},
            {id: 'cmd:trash', key: 'cmd:trash', icon: 'user-trash-full-symbolic', title: 'Esvaziar lixeira',
                subtitle: 'Apaga de vez os arquivos da lixeira (pede Enter duas vezes)', words: ['lixeira', 'trash', 'limpar lixo'],
                hint: 'Executar', confirm: 'Esvaziar a lixeira? Não dá para desfazer. Enter de novo para confirmar',
                run: () => {
                    Gio.Subprocess.new(['gio', 'trash', '--empty'], Gio.SubprocessFlags.NONE);
                    Main.notify('Clippit', 'Lixeira esvaziada.');
                }},
            {id: 'cmd:game', key: 'cmd:game', icon: 'input-gaming-symbolic', title: 'Modo jogo (liga/desliga)',
                subtitle: `Tira a IA da placa de vídeo · ${keyLabel('modo_jogo', '+')}`, words: ['jogo', 'game', 'liberar placa', 'vram'],
                hint: 'Executar', run: () => this._c._assistente?._toggleGameMode()},
            {id: 'cmd:clippit', key: 'cmd:clippit', icon: 'preferences-system-symbolic', title: 'Configurações do Clippit',
                subtitle: 'Corretor, assistente, aprendizado', words: ['clippit', 'painel', 'dashboard'], hint: 'Abrir',
                run: spawn([clippitTool('clippit-dashboard')])},
            {id: 'cmd:settings', key: 'cmd:settings', icon: 'org.gnome.Settings-symbolic', title: 'Configurações do sistema',
                subtitle: 'GNOME', words: ['settings', 'configurações', 'ajustes'], hint: 'Abrir', run: spawn(['gnome-control-center'])},
            {id: 'cmd:corretor', key: 'cmd:corretor', icon: 'tools-check-spelling-symbolic', title: 'Rodar a prova do corretor',
                subtitle: 'Mede a qualidade (uns 50 s)', words: ['prova', 'teste corretor', 'qualidade'], hint: 'Executar',
                run: async () => {
                    Main.notify('Clippit', 'Rodando a prova do corretor…');
                    const out = await runProcess([CORRECTOR_CMD, '--prova'], null, 600);
                    Main.notify('Clippit — prova do corretor', out.split('\n').slice(1, 3).join(' ').trim());
                }},
        ]);
    }

    // ---- Ações -------------------------------------------------------------

    async _pasteHistory(id, paste, formato = null) {
        try {
            await this._copiarHistoricoId(id, formato);
        } catch (e) {
            Main.notify('Clippit', `Não consegui copiar: ${e.message}`);
            return;
        }
        if (!paste) {
            Main.notify('Clippit', 'Copiado para a área de transferência.');
            return;
        }
        await this._colarClipboardCopiado();
    }

    _showInFolder(uri) {
        Gio.DBus.session.call('org.freedesktop.FileManager1', '/org/freedesktop/FileManager1',
            'org.freedesktop.FileManager1', 'ShowItems', new GLib.Variant('(ass)', [[uri], '']),
            null, Gio.DBusCallFlags.NONE, -1, null, null);
    }

    // ---- Chat com a IA -----------------------------------------------------

    _renderChat() {
        if (!this._panel)
            return;
        this._scroll.hide();
        this._detailScroll.hide();
        this._vsep.hide();
        this._answerScroll.show();
        this._chatEmpty.hide();
        // Conversa nova depois de 30 min sem uso (a antiga fica em Ctrl+H).
        if (this._chatTime && (GLib.get_monotonic_time() - this._chatTime) / 1e6 > 1800 && !this._chat?.some(m => m.pending)) {
            this._chat = [];
            this._chatId = null;
            this._chatTime = 0;
        }
        this._chat ??= [];
        this._doctorInbox();
        const adjB = this._chatScrollBox?.vadjustment;
        this._chatFollow = !adjB || adjB.value + adjB.page_size >= adjB.upper - 60 || this._chat.at(-1)?.pending;
        this._chatBox.destroy_all_children();
        this._stepsBox = null;
        if (!this._chat.length) {
            this._chatEmpty.get_child()?.destroy();
            // O que a tela promete vem do modelo escolhido (um que só conversa não "vê o sistema").
            this._chatEmpty.set_child(emptyState('sparkles', '#3b82f6', 'Pergunte qualquer coisa',
                `${this._iaNome('chat', 'apresentacao') ?? 'Escreva sua pergunta e aperte Enter. Ela lembra da conversa.'}\n` +
                `@ anexa app, arquivo ou print · ${keyLabel('ditado', '+')} para falar`));
            this._answerScroll.hide();
            this._chatEmpty.show();
        }
        for (const m of this._chat) {
            if (m.role === 'user') {
                const bubble = new St.Label({text: m.text, style: LSTYLE.bubble, x_align: Clutter.ActorAlign.END});
                if (m.attachments?.length) {
                    let mk = esc(m.text);
                    for (const a of m.attachments)
                        mk = mk.split(esc(`@${a.nome}`)).join(`<span foreground="${C.accent}" weight="bold">${esc(`@${a.nome}`)}</span>`);
                    bubble.clutter_text.set_markup(mk);
                }
                bubble.clutter_text.line_wrap = true;
                bubble.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
                this._chatBox.add_child(bubble);
                if (m.novo) {
                    m.novo = false;
                    animEntrada(bubble, {dy: 10, duration: 240});
                }
                continue;
            }
            const block = compat.box({vertical: true, style: LSTYLE.aiBlock});
            const steps = compat.box({vertical: true, style: LSTYLE.steps});
            block.add_child(steps);
            if (m.pending) {
                this._stepsBox = steps; // atualizado ao vivo
                this._stepsKey = null;
                const live = m.live ?? {passos: [], pensando: true};
                this._renderSteps({...live, pensando: live.pensando !== false && !live.texto}, m.elapsed ?? 0, false, (m._vistos ??= {}));
                // A resposta aparece enquanto o modelo escreve.
                this._liveText = new St.Label({style: LSTYLE.aiText});
                this._liveText.clutter_text.line_wrap = true;
                this._liveText.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
                this._liveShown = live.texto ?? '';
                if (this._liveShown)
                    this._liveText.clutter_text.set_markup(mdToMarkup(this._liveShown));
                block.add_child(this._liveText);
            } else {
                this._stepsBox = steps;
                this._stepsKey = null;
                this._renderSteps({passos: m.steps ?? [], pensando: false}, 0, true);
                const text = new St.Label({style: LSTYLE.aiText});
                text.clutter_text.line_wrap = true;
                text.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
                const sources = m.sources?.length
                    ? `\n\n<span foreground="${C.muted}" size="small">Fontes</span>\n${m.sources.map(u =>
                        `<span foreground="${C.accent}" size="small">${esc(u)}</span>`).join('\n')}` : '';
                for (const o of m.outputs ?? [])
                    block.add_child(this._outputBox(o));
                text.clutter_text.set_markup(`${mdToMarkup(m.text)}${sources}`);
                block.add_child(text);
                const extras = [];
                if (m.confirm)
                    extras.push(this._confirmBox(m));
                if (m.approve)
                    extras.push(this._approveBox(m));
                if (m.choice)
                    extras.push(this._choiceBox(m));
                extras.forEach((e, k) => {
                    block.add_child(e);
                    if (m.extrasNovos)
                        animEntrada(e, {dy: 12, duration: 300, delay: 120 + k * 80});
                });
                m.extrasNovos = false;
                // "Concluído em 8,2 s · 3 passos": o que aconteceu, em uma linha apagada.
                if (m.duracao >= 2 && !m.stopped) {
                    const n = (m.steps ?? []).filter(p => p.estado !== 'info').length;
                    block.add_child(new St.Label({
                        text: `Concluído em ${tempoLegivel(m.duracao)}${n ? ` · ${n} ${n === 1 ? 'passo' : 'passos'}` : ''}`,
                        style: LSTYLE.stepTime}));
                }
                this._stepsBox = null;
            }
            this._chatBox.add_child(block);
            if (m.novo) {
                m.novo = false;
                animEntrada(block, {dy: 12, duration: 300, delay: 90});
            }
        }
        const busy = this._chat.some(m => m.pending);
        const last = [...this._chat].reverse().find(m => m.role === 'assistant' && !m.pending);
        const askingApprove = approveOffersButtons(last);
        const asking = last?.confirm && !last.confirmState;
        const footApprove = askingApprove && last.approve?.opcoes?.length
            ? (() => {
                const ops = last.approve.opcoes;
                const row = [{label: ops[0].rotulo, key: '↵'}];
                const neg = ops.find(o => o.id === 'negar');
                if (neg && ops.length > 1)
                    row.push({label: neg.rotulo, key: keyLabel('fechar')});
                return row;
            })()
            : null;
        this._setFooter(this._iaRodapeChat() ?? 'IA', 'starred-symbolic', busy ? [{label: 'Parar', key: keyLabel('parar'), run: () => this._stopAsk()}, {label: 'Segundo plano', key: keyLabel('fechar')}]
            : footApprove ? footApprove
                : asking ? [{label: 'Rodar', key: '↵'}, {label: 'Cancelar', key: keyLabel('fechar')}]
                : [{label: 'Enviar', key: '↵'}, last?.sources?.length && {label: 'Abrir fonte', key: keyLabel('copiar')},
                    !last?.sources?.length && imagensDaResposta(last).length && {label: 'Copiar imagem', key: keyLabel('copiar')},
                    {label: 'Nova', key: keyLabel('nova_conversa')}, {label: 'Conversas', key: keyLabel('conversas')},
                    {label: 'Copiados', key: keyLabel('lado')}],
        iaUsoBarras('chat', () => {
            if (this._panel)
                this._render();
        }));
        this._scrollChatToEnd();
    }

    // Saída de um comando que a IA rodou (no fundo, sem terminal).
    _outputBox(o) {
        const box = compat.box({vertical: true, style: LSTYLE.outBox});
        const cmd = new St.Label({text: `$ ${o.comando}`, style: LSTYLE.outCmd});
        cmd.clutter_text.line_wrap = true;
        cmd.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        box.add_child(cmd);
        let lines = (o.saida || '(sem saída)').split('\n');
        if (lines.length > 14)
            lines = [...lines.slice(0, 6), `… ${lines.length - 12} linhas …`, ...lines.slice(-6)];
        const out = new St.Label({text: lines.join('\n'), style: LSTYLE.outText});
        out.clutter_text.line_wrap = true;
        out.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        box.add_child(out);
        box.add_child(new St.Label({
            text: `${o.codigo === 0 ? 'concluído' : `saiu com código ${o.codigo}`} · ${String(o.segundos ?? 0).replace('.', ',')} s`,
            style: `${LSTYLE.outCode} ${o.codigo === 0 ? '' : `color: ${C.danger};`}`,
        }));
        return box;
    }

    // Dúvida da IA: opções A, B, C… (setas + Enter, clique, ou escreva outra coisa).
    _choiceBox(m) {
        const box = compat.box({vertical: true, style: LSTYLE.choiceBox});
        const open = m.choiceAnswered === undefined;
        m._rows = m.choice.opcoes.map((o, i) => {
            const chosen = m.choiceAnswered === i;
            const row = new St.BoxLayout({style: open && i === m.choiceSel ? LSTYLE.choiceOn : LSTYLE.choice,
                reactive: open, track_hover: open, opacity: open || chosen ? 255 : 110});
            row.add_child(new St.Label({text: chosen ? '✓' : LETTERS[i], style: LSTYLE.choiceKey, y_align: Clutter.ActorAlign.CENTER}));
            const t = new St.Label({text: o, style: LSTYLE.choiceText, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            t.clutter_text.line_wrap = true;
            row.add_child(t);
            if (open) {
                row.connect('button-press-event', () => {
                    this._answerChoice(m, i);
                    return Clutter.EVENT_STOP;
                });
                row.connect('notify::hover', () => {
                    if (row.hover && m.choiceSel !== i)
                        this._moveChoice(m, i - m.choiceSel);
                });
            }
            box.add_child(row);
            return row;
        });
        if (open)
            box.add_child(new St.Label({text: '↑↓ escolher · Enter responde · ou escreva outra resposta', style: LSTYLE.outCode}));
        else if (m.choiceAnswered === 'texto')
            box.add_child(new St.Label({text: 'Respondido com outro texto.', style: LSTYLE.outCode}));
        return box;
    }

    _pendingChoice() {
        const last = [...(this._chat ?? [])].reverse().find(x => x.role === 'assistant' && !x.pending);
        return last?.choice && last.choiceAnswered === undefined && last === this._chat.at(-1) ? last : null;
    }

    _moveChoice(m, d) {
        const n = m.choice.opcoes.length;
        m.choiceSel = Math.max(0, Math.min(n - 1, m.choiceSel + d));
        (m._rows ?? []).forEach((r, i) => (r.style = i === m.choiceSel ? LSTYLE.choiceOn : LSTYLE.choice));
    }

    _answerChoice(m, i) {
        if (m.choiceAnswered !== undefined || this._chat.some(x => x.pending))
            return;
        m.choiceAnswered = i;
        this._send(m.choice.opcoes[i], {choiceIndex: i});
    }

    // Comando que muda algo: mostra e espera o "Rodar" (ou Enter).
    _confirmBox(m) {
        const wrap = compat.box({vertical: true, style: 'spacing: 6px;'});
        const box = compat.box({vertical: true, style: LSTYLE.outBox});
        const cmd = new St.Label({text: `$ ${comandoVisivel(m.confirm)}`, style: LSTYLE.outCmd});
        cmd.clutter_text.line_wrap = true;
        cmd.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        box.add_child(cmd);
        wrap.add_child(box);
        if (m.confirmState) {
            wrap.add_child(new St.Label({text: m.confirmState === 'ok' ? 'Autorizado.' : 'Cancelado.', style: LSTYLE.outCode}));
            return wrap;
        }
        const row = new St.BoxLayout({style: LSTYLE.confirmRow});
        row.add_child(textButton('Rodar  ↵', LSTYLE.runBtn, LSTYLE.runBtnHover, () => this._confirm(m, true)));
        row.add_child(textButton('Cancelar', LSTYLE.cancelBtn, LSTYLE.cancelBtnHover, () => this._confirm(m, false)));
        wrap.add_child(row);
        return wrap;
    }

    // Ferramenta/comando do agente: mostra o pedido e espera uma das opções (ou Enter na primeira).
    _approveBox(m) {
        const wrap = compat.box({vertical: true, style: 'spacing: 6px;'});
        const titulo = new St.Label({text: m.approve.titulo, style: `${LSTYLE.choiceText} font-weight: 600;`});
        titulo.clutter_text.line_wrap = true;
        wrap.add_child(titulo);
        const box = compat.box({vertical: true, style: LSTYLE.outBox});
        const det = new St.Label({text: m.approve.detalhe || '', style: LSTYLE.outText});
        det.clutter_text.line_wrap = true;
        det.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        box.add_child(det);
        wrap.add_child(box);
        if (m.approveState) {
            wrap.add_child(new St.Label({text: approveStateLabel(m.approveState), style: LSTYLE.outCode}));
            return wrap;
        }
        const row = new St.BoxLayout({style: LSTYLE.confirmRow});
        for (const [i, o] of (m.approve.opcoes ?? []).entries()) {
            const primary = i === 0;
            const label = primary ? `${o.rotulo}  ↵` : o.rotulo;
            row.add_child(textButton(label,
                primary ? LSTYLE.runBtn : LSTYLE.cancelBtn,
                primary ? LSTYLE.runBtnHover : LSTYLE.cancelBtnHover,
                () => this._approve(m, o.id)));
        }
        wrap.add_child(row);
        return wrap;
    }

    _approve(m, decisao) {
        if (m.approveState || this._chat.some(x => x.pending))
            return;
        m.approveState = decisao;
        this._renderChat();
        const i = this._chat.indexOf(m);
        const asked = this._chat.slice(0, i).reverse().find(x => x.role === 'user');
        this._send(asked?.text ?? '', {aprovacao: {id: m.approve.id, decisao}, upTo: this._chat.indexOf(asked)});
    }

    _confirm(m, run) {
        if (m.confirmState || this._chat.some(x => x.pending))
            return;
        m.confirmState = run ? 'ok' : 'no';
        if (!run) {
            this._renderChat();
            return;
        }
        // Repete a pergunta que pediu o comando, agora com ele autorizado.
        const i = this._chat.indexOf(m);
        const asked = this._chat.slice(0, i).reverse().find(x => x.role === 'user');
        this._send(asked?.text ?? '', {confirmed: m.confirm, upTo: this._chat.indexOf(asked)});
    }

    // Abre o app/site que a IA pediu pelo próprio GNOME (assim a janela nova
    // ganha o foco) e fecha o lançador.
    _runActions(actions) {
        let opened = false;
        for (const a of actions ?? []) {
            try {
                if (a.tipo === 'app') {
                    const app = Shell.AppSystem.get_default().lookup_app(a.id);
                    if (app) {
                        app.activate();
                        opened = true;
                    }
                } else if (a.tipo === 'janela' && a.id) {
                    const w = this._normalWindows().find(x => String(x.get_id()) === a.id);
                    if (w) {
                        this._prevWin = w; // o lançador não devolve o foco para a antiga
                        w.activate(global.get_current_time());
                        opened = true;
                    }
                } else if (a.tipo === 'escrever' && a.texto) {
                    // Fecha o lançador, volta para o campo de trás e cola o texto.
                    this._pasteText(a.texto);
                    opened = true;
                } else if (a.tipo === 'uri' && a.uri) {
                    // No app pedido (ex.: link no Chrome) ou no padrão do sistema.
                    const info = a.app ? Gio.DesktopAppInfo.new(a.app) : null;
                    if (info)
                        info.launch_uris([a.uri], global.create_app_launch_context(0, -1));
                    else
                        Gio.AppInfo.launch_default_for_uri(a.uri, global.create_app_launch_context(0, -1));
                    opened = true;
                }
            } catch (e) {
                console.log(`${TAG} lançador: não abriu ${JSON.stringify(a)}: ${e.message}`);
            }
        }
        return opened;
    }

    _scrollChatToEnd(force = false) {
        // Só acompanha o fim se você já estava lá embaixo (rolando para cima
        // para ler, a tela não é puxada de volta).
        const adj0 = this._chatScrollBox?.vadjustment;
        const atEnd = !adj0 || adj0.value + adj0.page_size >= adj0.upper - 60;
        if (!force && !atEnd && !this._chatFollow)
            return;
        this._chatFollow = false;
        if (this._endIdle)
            return; // já marcado para depois do layout
        this._endIdle = GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, () => {
            this._endIdle = 0;
            if (!this._panel || this._view !== 'ia')
                return GLib.SOURCE_REMOVE; // janela fechada nesse meio-tempo
            // Desce depois do novo tamanho valer (próximo quadro).
            GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
                const adj = this._panel && this._view === 'ia' ? this._chatScrollBox?.vadjustment : null;
                if (adj) {
                    const end = Math.max(adj.lower, adj.upper - adj.page_size);
                    if (Math.abs(end - adj.value) > 400)
                        adj.value = end; // muito longe: vai direto
                    else
                        adj.ease(end, {duration: 160, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
                }
                return GLib.SOURCE_REMOVE;
            });
            return GLib.SOURCE_REMOVE;
        });
    }

    async _send(question, opts = {}) {
        this._chat ??= [];
        if (this._chat.some(m => m.pending))
            return; // uma pergunta por vez
        // Escrever outra coisa no lugar de "Rodar" cancela o comando pendente.
        for (const m of this._chat) {
            if (m.confirm && !m.confirmState && !opts.confirmed)
                m.confirmState = 'no';
            if (m.approve && !m.approveState && !opts.aprovacao)
                m.approveState = 'no';
            if (m.choice && m.choiceAnswered === undefined)
                m.choiceAnswered = opts.choiceIndex ?? 'texto';
        }
        if (this._debounceId) {
            GLib.source_remove(this._debounceId);
            this._debounceId = 0;
        }
        if (this._profundoId) {
            GLib.source_remove(this._profundoId);
            this._profundoId = 0;
        }
        const continua = opts.confirmed != null || opts.aprovacao;
        const upTo = continua ? Math.max(0, opts.upTo ?? 0) : this._chat.length;
        const history = this._chat.slice(0, upTo).filter(m => !m.pending && m.text)
            .map(m => ({role: m.role, content: m.choice
                ? `${m.text}\n${m.choice.opcoes.map((o, i) => `${LETTERS[i]}) ${o}`).join('\n')}` : m.text}));
        // Anexos (@app, @arquivo) que continuam no texto da pergunta.
        const asked = continua ? this._chat[opts.upTo] : null;
        const attachments = continua ? (asked?.attachments ?? [])
            : (this._attach ?? []).filter(a => question.includes(`@${a.nome}`));
        if (!continua) {
            this._attach = [];
            this._chat.push({role: 'user', text: question, attachments, novo: true});
        }
        const reply = {role: 'assistant', pending: true, live: {passos: [], pensando: true}, elapsed: 0, novo: true, _vistos: {}};
        this._chat.push(reply);
        this._chatTime = GLib.get_monotonic_time();
        if (!continua)
            this._entry.text = ''; // a pergunta vai para a conversa
        this._renderChat();

        if (!continua)
            this._chatId ??= String(Date.now());
        const conversaId = String(this._chatId ?? '');
        const chatDoTurno = this._chat;
        const tituloTurno = continua ? (asked?.text ?? question) : question;
        const turno = conversaId ? AgentesFundo.registrarTurno({
            conversaId, titulo: tituloTurno, reply, chat: chatDoTurno, lancador: this,
        }) : null;
        const statusFile = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-correct', 'agente-status']);
        try {
            GLib.file_set_contents(statusFile, '');
        } catch (_e) {}
        const started = GLib.get_monotonic_time();
        let pollAlive = true; // remover uma fonte que já saiu sozinha gera aviso do GLib
        const pollId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 250, () => {
            if (!reply.pending || (turno && turno.geracao.n !== 0)) {
                pollAlive = false;
                return GLib.SOURCE_REMOVE;
            }
            try {
                const raw = new TextDecoder().decode(GLib.file_get_contents(statusFile)[1]).trim();
                if (raw)
                    reply.live = JSON.parse(raw);
            } catch (_e) {}
            reply.elapsed = (GLib.get_monotonic_time() - started) / 1e6;
            if (!this._panel || this._view !== 'ia' || String(this._chatId ?? '') !== conversaId)
                return GLib.SOURCE_CONTINUE;
            if (!this._stepsBox)
                return GLib.SOURCE_CONTINUE;
            try {
                const before = this._stepsBox.get_n_children();
                const live = reply.live ?? {};
                this._renderSteps({...live, pensando: live.pensando !== false && !live.texto}, reply.elapsed, false, reply._vistos);
                let grew = this._stepsBox.get_n_children() !== before;
                if (this._liveText) {
                    // O cursor ▍ no fim do texto pisca enquanto a IA escreve (liga 2 tiques, desliga 2).
                    const cursor = ((this._tiqueLive = (this._tiqueLive ?? 0) + 1) >> 1) % 2 === 0;
                    const textoMudou = (live.texto ?? '') !== this._liveShown;
                    if (textoMudou || (this._liveShown && cursor !== this._cursorLigado)) {
                        this._liveShown = live.texto ?? '';
                        this._cursorLigado = cursor;
                        const ponta = cursor && this._liveShown ? ` <span foreground="${C.accent}">▍</span>` : '';
                        try {
                            this._liveText.clutter_text.set_markup(mdToMarkup(this._liveShown) + ponta);
                        } catch (_e) {
                            this._liveText.text = this._liveShown;
                        }
                        grew = grew || textoMudou;
                    }
                }
                if (grew)
                    this._scrollChatToEnd();
            } catch (_e) {}
            return GLib.SOURCE_CONTINUE;
        });
        try {
            const raw = (await runProcess([CORRECTOR_CMD, '--perguntar'],
                JSON.stringify(bodyPerguntar({pergunta: question, historico: history, confirmado: opts.confirmed ?? null,
                    anexos: attachments, aprovacao: opts.aprovacao ?? null, conversa: conversaId || null})), CHAT_PERGUNTAR_TIMEOUT)).trim();
            if (reply.stopped)
                return; // você apertou Parar: a resposta que chegou depois não vale
            if (opts.aprovacao)
                AgentesFundo.resolverPrecisa(conversaId);
            let data = {resposta: raw, passos: [], fontes: []};
            try {
                data = JSON.parse(raw);
            } catch (_e) {}
            let last = {};
            try {
                last = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(statusFile)[1]).trim() || '{}');
            } catch (_e) {}
            Object.assign(reply, {pending: false, text: data.resposta, steps: last.passos ?? [], sources: data.fontes ?? [],
                outputs: data.saidas ?? [], confirm: data.confirmar ?? null, approve: parseAprovar(data.aprovar),
                choice: data.escolha ?? null, choiceSel: 0, answeredAt: Date.now(),
                duracao: (GLib.get_monotonic_time() - started) / 1e6, extrasNovos: true});
            this._saveChat(chatDoTurno, conversaId);
            const precisa = !!(reply.approve && !reply.approveState);
            const agRotulo = agenteRotuloNotificacao(data);
            AgentesFundo.finalizarTurno(turno, {precisa, agente: agRotulo, erro: false});
            if (String(this._chatId ?? '') === conversaId && this._chat === chatDoTurno)
                this._renderChat();
            if (data.acoes?.length && conversaVisivelNoLancador(this, conversaId) && this._runActions(data.acoes)) {
                // Abriu um app/site: sai da frente para ele ganhar o foco
                // (a conversa continua aqui na próxima vez).
                this._chatTime = GLib.get_monotonic_time();
                if (this._panel)
                    this._close();
                return;
            }
        } catch (e) {
            if (reply.stopped)
                return;
            Object.assign(reply, {pending: false, text: `A IA não respondeu: ${iaReason(e) || e.message}`, steps: []});
            this._saveChat(chatDoTurno, conversaId);
            AgentesFundo.finalizarTurno(turno, {precisa: false, agente: 'Agente', erro: true});
            if (String(this._chatId ?? '') === conversaId && this._chat === chatDoTurno)
                this._renderChat();
        } finally {
            if (pollAlive)
                GLib.source_remove(pollId);
        }
        this._chatTime = GLib.get_monotonic_time();
    }

    // Parar: avisa o servidor (ele para no próximo pedaço: resposta,
    // ferramenta ou comando) e encerra a resposta na tela na hora.
    _stopAsk() {
        const reply = this._chat?.find(m => m.pending);
        if (!reply)
            return;
        try {
            const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-correct']);
            GLib.mkdir_with_parents(dir, 0o700);
            GLib.file_set_contents(GLib.build_filenamev([dir, 'cancelar']), '1');
        } catch (e) {
            console.log(`${TAG} lançador: não consegui pedir para parar: ${e.message}`);
        }
        AgentesFundo.pararTurno(reply);
        const turno = AgentesFundo.turnoPorReply(reply);
        const conversaId = turno?.conversaId ?? String(this._chatId ?? '');
        const chatSalvar = turno?.chat ?? this._chat;
        const done = (reply.live?.passos ?? []).map(p => (p.estado === 'rodando' ? {...p, estado: 'erro', resumo: 'parado'} : p));
        Object.assign(reply, {pending: false, stopped: true, text: reply.live?.texto ? `${reply.live.texto}\n\n*Parado.*` : '*Parado.*',
            steps: done});
        this._saveChat(chatSalvar, conversaId);
        if (String(this._chatId ?? '') === conversaId && this._chat === chatSalvar && this._panel && this._view === 'ia')
            this._renderChat();
    }

    // A frase de espera, que muda com o tempo e com o que já foi feito: parece que está acontecendo mesmo.
    _frasePensando(passos, secs) {
        const base = passos
            ? ['Juntando o que encontrei', 'Montando a resposta', 'Escrevendo a resposta']
            : ['Pensando', 'Analisando o pedido', 'Organizando as ideias', 'Ainda pensando'];
        const frase = base[Math.min(base.length - 1, Math.floor(secs / 6))];
        return secs > 2 ? `${frase} · ${secs} s` : `${frase}…`;
    }

    // Uma linha por ferramenta: ícone do que ela faz, nome em português, o detalhe apagado e, à direita, o círculo
    // girando com o tempo correndo enquanto roda — ou o ✓ (que estoura de leve) e o tempo quando termina.
    // `vistos` lembra o que já entrou na tela: só o que é novo anima.
    _renderSteps(st, elapsed, final = false, vistos = null) {
        const secs = Math.floor(elapsed);
        const steps = st.passos ?? [];
        const thinkText = this._frasePensando(steps.length > 0, secs);
        const agora = GLib.get_monotonic_time();
        const fmtRodando = t0 => tempoLegivel((GLib.get_monotonic_time() - t0) / 1e6);
        // O texto ao vivo e os segundos de quem ainda roda não entram na chave (senão tudo recomeçaria a cada tique).
        const key = JSON.stringify({
            p: steps.map(p => [p.ferramenta, p.titulo, p.detalhe, p.estado, p.resumo, p.estado === 'rodando' ? 0 : p.segundos,
                arquivosValidos(p).map(a => [a.caminho, a.tipo, a.acao])]),
            t: st.pensando,
        }) + (final ? 'f' : '');
        if (key === this._stepsKey) {
            // Só o tempo mudou: troca os textos, sem recriar os círculos girando.
            if (this._thinkLabel && this._thinkLabel.text !== thinkText)
                this._thinkLabel.text = thinkText;
            for (const r of this._runTimes ?? [])
                r.label.text = fmtRodando(r.t0);
            return;
        }
        this._thinkLabel = null;
        this._runTimes = [];
        this._stepsKey = key;
        this._stepsBox.destroy_all_children();
        steps.forEach((p, idx) => {
            const info = passoAmigavel(p);
            const calado = p.estado === 'info';
            const vistoAntes = vistos?.[idx];
            const novo = !final && vistos && !vistoAntes;
            const virouFeito = !final && vistoAntes?.estado === 'rodando' && p.estado !== 'rodando';
            if (vistos && !final)
                vistos[idx] = {estado: p.estado, t0: vistoAntes?.t0 ?? agora};
            const rodando = p.estado === 'rodando';
            const row = new St.BoxLayout({style: calado ? `${LSTYLE.step} background-color: transparent;` : LSTYLE.step});
            // O traço azul que respira só na linha que está trabalhando agora.
            if (rodando) {
                const barra = new St.Widget({style: `background-color: ${C.accent}; border-radius: 2px; width: 3px;`,
                    y_expand: true, y_align: Clutter.ActorAlign.FILL});
                row.add_child(barra);
                if (animacoesLigadas())
                    pulsar(barra, {de: 0.35, ate: 1, duration: 700});
            }
            // O quadradinho com o ícone do tipo de passo.
            const cor = rodando ? 'w' : 'g';
            const gicon = lucide(info.icone, cor) ?? lucide(info.icone, 'g');
            if (gicon) {
                const tile = new St.Bin({style: `border-radius: ${T.r2}; padding: 4px; background-color: ${rodando ? T.accentSoft : T.hover};`,
                    y_align: Clutter.ActorAlign.CENTER, child: new St.Icon({gicon, icon_size: 13})});
                row.add_child(tile);
            }
            const titulo = new St.Label({text: info.titulo, style: calado ? LSTYLE.stepDetail : LSTYLE.stepTitle,
                y_align: Clutter.ActorAlign.CENTER});
            row.add_child(titulo);
            const detail = new St.Label({text: info.detalhe, style: LSTYLE.stepDetail, x_expand: true,
                y_align: Clutter.ActorAlign.CENTER});
            detail.clutter_text.ellipsize = Pango.EllipsizeMode.END;
            row.add_child(detail);
            // Estado à direita.
            if (rodando) {
                const ring = makeRing(13);
                ring.start();
                ring.actor.y_align = Clutter.ActorAlign.CENTER;
                row.add_child(ring.actor);
                const t0 = vistos?.[idx]?.t0 ?? agora;
                const rel = new St.Label({text: fmtRodando(t0), style: LSTYLE.stepTime, y_align: Clutter.ActorAlign.CENTER});
                row.add_child(rel);
                this._runTimes.push({label: rel, t0});
            } else if (!calado) {
                const [n, c] = {erro: ['triangle-alert', 'err'], espera: ['circle-help', 'acc']}[p.estado] ?? ['check', 'ok'];
                const marca = new St.Icon({gicon: lucide(n, c), icon_size: 14, y_align: Clutter.ActorAlign.CENTER});
                row.add_child(marca);
                if (virouFeito)
                    animPop(marca);
                if (p.segundos !== undefined)
                    row.add_child(new St.Label({text: tempoLegivel(p.segundos), style: LSTYLE.stepTime,
                        y_align: Clutter.ActorAlign.CENTER}));
            }
            this._stepsBox.add_child(row);
            if (novo)
                animEntrada(row, {dy: 8, duration: 240});
            const arqBox = this._renderPassoArquivos(p);
            if (arqBox) {
                this._stepsBox.add_child(arqBox);
                if (novo)
                    animEntrada(arqBox, {dy: 6, duration: 220, delay: 40});
            }
        });
        if (!final && st.pensando !== false) {
            const row = new St.BoxLayout({style: 'spacing: 10px; padding: 6px 10px;'});
            row.add_child(makeDots());
            this._thinkLabel = new St.Label({text: thinkText, style: LSTYLE.thinking, y_align: Clutter.ActorAlign.CENTER});
            row.add_child(this._thinkLabel);
            this._stepsBox.add_child(row);
            if (vistos && !vistos.pensando) {
                vistos.pensando = true; // a primeira vez entra suave; depois só troca de lugar
                animEntrada(row, {dy: 6, duration: 220});
            }
        }
        this._stepsBox.visible = this._stepsBox.get_n_children() > 0;
    }

    // Abre no programa padrão (um arquivo ou uma pasta) e fecha o painel.
    _abrirDoPasso(gioFile) {
        try {
            Gio.AppInfo.launch_default_for_uri(gioFile.get_uri(), global.create_app_launch_context(0, -1));
            this._consumed = true;
            this._close();
        } catch (e) {
            Main.notify('Clippit', `Não consegui abrir: ${e.message}`);
        }
    }

    // A imagem que o agente gerou, em miniatura: um clique abre no visualizador.
    _passoMiniatura(arq) {
        const [, largura, altura] = GdkPixbuf.Pixbuf.get_file_info(arq.caminho);
        const dim = tamanhoMiniatura(largura, altura);
        const btn = new St.Button({style: LSTYLE.passoThumb, can_focus: false, reactive: true, track_hover: true,
            x_align: Clutter.ActorAlign.START});
        btn.set_child(new St.Widget({
            style: `background-image: url("${urlDoArquivo(arq.caminho)}"); background-size: contain;
                background-repeat: no-repeat; border-radius: ${T.r3}; width: ${dim.largura}px; height: ${dim.altura}px;`,
        }));
        btn.connect('notify::hover', () => {
            btn.style = btn.hover ? LSTYLE.passoThumbHover : LSTYLE.passoThumb;
        });
        btn.connect('clicked', () => this._abrirDoPasso(Gio.File.new_for_path(arq.caminho)));
        return btn;
    }

    // Qualquer outro arquivo que o agente criou ou editou: um clique abre a PASTA dele, nunca o arquivo (um script ou
    // um .desktop que ele escreveu não pode rodar com um clique). Sem o arquivo no disco o atalho fica apagado.
    _passoArquivoChip(arq, existe) {
        const btn = new St.Button({can_focus: false, reactive: existe, track_hover: existe,
            x_align: Clutter.ActorAlign.START, style: existe ? LSTYLE.passoArqChip : LSTYLE.passoArqChipOff});
        const inner = new St.BoxLayout({style: 'spacing: 6px;'});
        const icone = lucide(arq.tipo === 'imagem' ? 'image' : 'file-text', 'g');
        if (icone)
            inner.add_child(new St.Icon({gicon: icone, icon_size: 14, y_align: Clutter.ActorAlign.CENTER}));
        inner.add_child(new St.Label({
            text: existe ? rotuloDoArquivo(arq) : `${arq.nome} (arquivo não encontrado)`,
            style: existe ? LSTYLE.passoArqNome : LSTYLE.passoArqNomeOff, y_align: Clutter.ActorAlign.CENTER,
        }));
        btn.set_child(inner);
        if (existe) {
            btn.connect('notify::hover', () => {
                btn.style = btn.hover ? LSTYLE.passoArqChipHover : LSTYLE.passoArqChip;
            });
            btn.connect('clicked', () => this._abrirDoPasso(Gio.File.new_for_path(arq.caminho).get_parent()));
        }
        return btn;
    }

    _renderPassoArquivos(p) {
        const arquivos = arquivosValidos(p);
        if (!arquivos.length)
            return null;
        const box = compat.box({vertical: true, style: LSTYLE.passoArquivos, x_expand: true});
        for (const arq of arquivos) {
            const existe = GLib.file_test(arq.caminho, GLib.FileTest.EXISTS);
            box.add_child(arq.tipo === 'imagem' && existe ? this._passoMiniatura(arq) : this._passoArquivoChip(arq, existe));
        }
        return box;
    }

    // Ctrl+Enter numa resposta com imagem (e sem fontes): a imagem vai para a área de transferência, como PNG.
    _copiarImagemResposta(msg) {
        try {
            const caminho = imagensDaResposta(msg)[0].caminho;
            if (!GLib.file_test(caminho, GLib.FileTest.EXISTS))
                throw new Error('arquivo não encontrado');
            const png = caminho.toLowerCase().endsWith('.png')
                ? GLib.file_get_contents(caminho)[1]
                : GdkPixbuf.Pixbuf.new_from_file(caminho).save_to_bufferv('png', [], [])[1];
            St.Clipboard.get_default().set_content(St.ClipboardType.CLIPBOARD, 'image/png', GLib.Bytes.new(png));
            this._consumed = true;
            this._close();
            Main.notify('Clippit', 'Imagem copiada.');
        } catch (e) {
            Main.notify('Clippit', `Não consegui copiar a imagem: ${e.message}`);
        }
    }

    // ---- Desenho -------------------------------------------------------------

    _setFooter(where, icon, actions = [], limites = []) {
        this._foot?.set(where, icon, actions, limites);
    }

    _fecharPainelAcoes() {
        if (!this._acoesPainel)
            return;
        this._acoesPainel.destroy();
        this._acoesPainel = null;
        this._acoesList = null;
        this._acoesRows = null;
    }

    _acoesDoHistorico(h) {
        if (!h?.id && !h?.tipo)
            return [];
        const out = [{id: 'colar', label: 'Colar', key: '↵', run: () => this._pasteHistory(h.id, true)},
            {id: 'copiar', label: 'Copiar', key: keyLabel('copiar'), run: () => this._pasteHistory(h.id, false)},
            {id: 'fixar', label: h.fixado ? 'Desafixar' : 'Fixar', key: keyLabel('fixar'),
                run: () => this._togglePin(h)},
            {id: 'apagar', label: 'Apagar', key: keyLabel('apagar'), run: () => this._deleteHistory(this._shown?.[this._sel])},
            {id: 'ampliar', label: 'Ampliar', key: keyLabel('ampliar'), run: () => this._toggleZoom()},
            {id: 'fila', label: 'Adicionar à fila', key: keyLabel('fila_adicionar', '+'), run: () => this._adicionarFila(h)}];
        if (confOn('cofre', true) && h.tipo !== 'image' && h.texto)
            out.push({id: 'cofre-mover', label: 'Mover para o cofre', key: '',
                run: () => { this._fecharPainelAcoes(); this._moverParaCofre(h); }});
        if (h.tipo !== 'image' && h.texto)
            out.push({id: 'transformar', label: 'Transformar', key: keyLabel('transformar'),
                run: () => { this._cbTx = h; this._sel = 0; this._refresh(); }});
        out.push({id: 'colar_txt', label: 'Colar só texto', key: keyLabel('colar_texto', '+'),
            run: () => this._colarHistoricoFormato(h, 'texto', true)});
        if (h.tem_html)
            out.push({id: 'colar_html', label: 'Colar com formatação', key: keyLabel('colar_html', '+'),
                run: () => this._colarHistoricoFormato(h, 'html', true)});
        if (histFormatoDe(h) === 'cor') {
            out.push({id: 'hex', label: 'Copiar HEX', key: keyLabel('cor_hex', '+'), run: () => this._copiarCor(h, 'hex')});
            out.push({id: 'rgb', label: 'Copiar RGB', key: keyLabel('cor_rgb', '+'), run: () => this._copiarCor(h, 'rgb')});
            out.push({id: 'hsl', label: 'Copiar HSL', key: keyLabel('cor_hsl', '+'), run: () => this._copiarCor(h, 'hsl')});
        }
        if (histFormatoDe(h) === 'arquivos' || h.arquivos?.length)
            out.push({id: 'paths', label: 'Copiar caminhos', key: keyLabel('copiar_caminhos', '+'),
                run: () => this._copiarCaminhosArquivos(h)});
        if (this._colecoes?.length > 1) {
            out.push({id: 'col_ant', label: 'Coleção anterior', key: keyLabel('colecao_ant', '+'), run: () => this._moverColecao(-1)});
            out.push({id: 'col_prox', label: 'Coleção próxima', key: keyLabel('colecao_prox', '+'), run: () => this._moverColecao(1)});
        }
        return out;
    }

    _acoesDaFila(idx, h) {
        if (!h)
            return [];
        return [
            {id: 'colar', label: 'Colar', key: '↵', run: () => this._colarDaFila(idx, true)},
            {id: 'copiar', label: 'Copiar', key: keyLabel('copiar'), run: () => this._colarDaFila(idx, false)},
            {id: 'subir', label: 'Subir', key: keyLabel('fila_subir', '+'), run: () => { FilaColagem.items = filaMover(FilaColagem.items, idx, -1); this._fecharPainelAcoes(); this._refresh(true); }},
            {id: 'descer', label: 'Descer', key: keyLabel('fila_descer', '+'), run: () => { FilaColagem.items = filaMover(FilaColagem.items, idx, 1); this._fecharPainelAcoes(); this._refresh(true); }},
            {id: 'remover', label: 'Remover', key: 'Del', run: () => { FilaColagem.items = filaRemover(FilaColagem.items, idx); this._fecharPainelAcoes(); this._refresh(); }},
            {id: 'limpar', label: 'Limpar a fila', key: keyLabel('fila_limpar', '+'), run: () => { FilaColagem.items = []; this._fecharPainelAcoes(); this._refresh(); Main.notify('Clippit', 'Fila limpa'); }},
            {id: 'todos', label: 'Colar todos', key: keyLabel('fila_colar_todos', '+'), run: () => this._colarTodosFila()},
        ];
    }

    _acoesContextoLista() {
        const it = this._shown?.[this._sel];
        if (this._view === 'cofre' && this._cofreModo === 'lista')
            return this._acoesDoCofre(it);
        if (this._isFila())
            return this._acoesDaFila(it?.filaIdx, it?.data);
        if (this._isHistory() && !this._cbTx)
            return this._acoesDoHistorico(it?.data);
        return [];
    }

    _abrirPainelAcoes() {
        const acoes = this._acoesContextoLista();
        if (!acoes.length)
            return;
        this._fecharPainelAcoes();
        this._acoesList = acoes;
        this._acoesSel = 0;
        // Fundo opaco (o do painel é vidro): o que está atrás não pode aparecer através do menu.
        const pop = compat.box({vertical: true, style: `${FONT} background-color: #25252a; border: 1px solid ${T.glassBorder};
            border-radius: ${T.r3}; padding: 4px; min-width: 240px; box-shadow: 0 8px 24px rgba(0,0,0,0.5);`});
        this._acoesRows = [];
        acoes.forEach((a, i) => {
            const row = new St.BoxLayout({style: UI.row, reactive: true, track_hover: true});
            const lbl = new St.Label({text: a.label, style: TX.small, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
            lbl.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
            row.add_child(lbl);
            if (a.key)
                row.add_child(keycap(a.key));
            row.connect('button-release-event', () => {
                this._executarAcaoMenu(i);
                return Clutter.EVENT_STOP;
            });
            pop.add_child(row);
            this._acoesRows.push(row);
        });
        // Sobre o corpo (canto inferior direito, logo acima da barra de ações), sem mexer no resto do layout.
        this._acoesPainel = compat.box({vertical: true, x_expand: true, y_expand: true,
            x_align: Clutter.ActorAlign.END, y_align: Clutter.ActorAlign.END,
            style: `padding: 0 ${T.pad}px 8px ${T.pad}px;`});
        this._acoesPainel.add_child(pop);
        this._bodyHost.add_child(this._acoesPainel);
        this._pintarPainelAcoes();
    }

    _pintarPainelAcoes() {
        (this._acoesRows ?? []).forEach((row, i) => {
            row.style = i === this._acoesSel ? UI.rowOn : UI.row;
        });
    }

    _executarAcaoMenu(idx) {
        const a = this._acoesList?.[idx];
        if (!a)
            return;
        this._fecharPainelAcoes();
        try {
            a.run();
        } catch (e) {
            console.log(`${TAG} ação: ${e.message}`);
            Main.notify('Clippit', `Não consegui: ${e.message}`);
        }
    }


    // Quem responde a tarefa de IA ("Codex · gpt-6-luna · esforço Baixo"; `tipo`: 'curto' ou 'completo'), ou null
    // enquanto o nome não chegou (a tela se redesenha sozinha quando chega). Nunca um "IA local" chutado.
    _iaNome(tarefa, tipo = 'curto') {
        return iaRotulo(tarefa, () => {
            if (this._panel)
                this._render();
        })?.[tipo] ?? null;
    }

    _iaRodapeChat() {
        return iaRotuloRodape('chat', () => {
            if (this._panel)
                this._render();
        });
    }

    _pendingApprove() {
        const last = [...(this._chat ?? [])].reverse().find(m => m.role === 'assistant' && !m.pending);
        return last && approveOffersButtons(last) ? last : null;
    }

    _cancelApprovalOnServer(m) {
        if (!m?.approve?.id || !approveOffersButtons(m))
            return;
        m.approveState = 'cancelado';
        runProcess([CORRECTOR_CMD, '--perguntar'], JSON.stringify(bodyAprovacaoCancelar(m.approve.id)),
            CHAT_APROVACAO_CANCEL_TIMEOUT).catch(() => {});
        this._saveChat();
    }

    async _refreshDocsStatus() {
        if (!docsAtivo()) {
            this._docsSt = {ativo: false, pastas: [], arquivos: 0, trechos: 0, indexando: false, ultima: null};
            this._renderDocs();
            return;
        }
        try {
            const st = JSON.parse(await runProcess([CORRECTOR_CMD, '--documentos-status'], '{}', 30));
            this._docsSt = st;
            const pastas = (st.pastas ?? []).filter(p => String(p ?? '').trim());
            const nunca = st.ativo !== false && pastas.length && !st.ultima && !st.indexando && !this._docsIndexPedido;
            if (nunca) {
                this._docsIndexPedido = true;
                runProcess([CORRECTOR_CMD, '--documentos-indexar'], '{}', 15).catch(() => {});
            }
        } catch (e) {
            this._docsSt = {erro: e.message, arquivos: 0, trechos: 0, indexando: false};
        }
        if (this._panel && this._view === 'docs')
            this._renderDocs();
    }

    async _perguntarDocs() {
        const q = this._entry?.text?.trim() ?? '';
        if (!q || this._docsBusy)
            return;
        if (!docsAtivo())
            return;
        const pastas = (this._docsSt?.pastas ?? []).filter(p => String(p ?? '').trim());
        if (!pastas.length)
            return;
        this._docsBusy = true;
        this._docsResposta = '';
        this._docsFontes = [];
        this._docsMeta = null;
        this._sel = 0;
        this._renderDocs();
        this._entry.text = '';
        try {
            const out = JSON.parse(await runProcess([CORRECTOR_CMD, '--documentos-perguntar'],
                JSON.stringify({pergunta: q}), 300));
            this._docsResposta = out.resposta ?? 'Sem resposta.';
            this._docsFontes = out.fontes ?? [];
            this._docsMeta = {modelo: out.modelo ?? 'IA local', nuvem: !!out.nuvem};
        } catch (e) {
            this._docsResposta = iaReason(e) || e.message || 'Falha ao perguntar.';
        } finally {
            this._docsBusy = false;
            // Se o lançador fechou durante a pergunta, a resposta fica guardada, mas não há o que desenhar.
            if (this._panel && this._view === 'docs')
                this._renderDocs();
        }
    }

    _renderDocs() {
        this._scroll.hide();
        this._detailScroll.hide();
        this._vsep.hide();
        this._chatEmpty.hide();
        this._answerScroll.show();
        this._back.visible = true;
        this._modeLabel.text = 'Documentos';
        this._chatBox?.destroy_all_children();
        const box = this._chatBox ?? compat.box({vertical: true, style: LSTYLE.chat});
        const ativo = docsAtivo();
        const st = this._docsSt ?? {};
        const pastas = (st.pastas ?? []).filter(p => String(p ?? '').trim());
        const footActs = [];

        if (!ativo) {
            box.add_child(emptyState('file-text', '#6b7280', 'Documentos desligados',
                'Escolha as pastas em Configurações → Inteligência artificial → Documentos e busca. Tudo fica no seu computador.'));
            footActs.push({label: 'Abrir configurações', key: 'Return'});
            footActs.push({label: 'fechar', key: 'Escape'});
            this._foot.set('Documentos', 'file-text', footActs);
            return;
        }
        if (!pastas.length) {
            box.add_child(emptyState('folder', '#6b7280', 'Nenhuma pasta configurada',
                'Escolha as pastas em Configurações → Inteligência artificial → Documentos e busca. Tudo fica no seu computador.'));
            footActs.push({label: 'Abrir configurações', key: 'Return'});
            footActs.push({label: 'fechar', key: 'Escape'});
            this._foot.set('Documentos', 'file-text', footActs);
            return;
        }
        if (st.erro) {
            box.add_child(new St.Label({
                text: `Erro ao ler o índice: ${st.erro}`,
                style: `${TX.small} color: ${T.text2}; padding: 4px 0;`,
            }));
        } else if (st.indexando) {
            const n = st.arquivos ?? 0;
            box.add_child(new St.Label({
                text: `Indexando… ${n} arquivo${n === 1 ? '' : 's'}`,
                style: `${TX.body} color: ${T.text}; padding: 12px 0;`,
            }));
        } else if (!this._docsBusy && !(this._docsResposta ?? '').trim()) {
            box.add_child(new St.Label({
                text: 'Pergunte aos seus documentos no campo acima.',
                style: `${TX.small} color: ${T.text2}; padding: 8px 0 4px;`,
            }));
            const arq = st.arquivos ?? 0;
            const tre = st.trechos ?? 0;
            box.add_child(new St.Label({
                text: `${arq} arquivo${arq === 1 ? '' : 's'} · ${tre} trecho${tre === 1 ? '' : 's'}`,
                style: `${TX.small} color: ${T.text2}; padding: 0 0 8px;`,
            }));
        }

        if (this._docsBusy) {
            box.add_child(new St.Label({
                text: 'Pensando…',
                style: `${TX.body} color: ${T.text}; font-style: italic; padding: 12px 0;`,
            }));
        } else if ((this._docsResposta ?? '').trim()) {
            box.add_child(new St.Label({text: 'Resposta', style: `${TX.label} padding: 4px 0 6px;`}));
            const respWrap = compat.box({vertical: true, style: ASTYLE.reply, x_expand: true});
            const resp = new St.Label({style: `${TX.body} color: ${T.text};`});
            resp.clutter_text.set_line_wrap(true);
            resp.clutter_text.set_text(this._docsResposta ?? '');
            respWrap.add_child(resp);
            box.add_child(respWrap);
            const meta = this._docsMeta;
            if (meta?.modelo) {
                const aviso = meta.nuvem
                    ? `Trechos enviados para ${meta.modelo}`
                    : `Respondido por ${meta.modelo} (no seu computador)`;
                box.add_child(new St.Label({
                    text: aviso,
                    style: `${TX.small} color: ${T.text2}; padding: 6px 0 4px;`,
                }));
            }
            const fontes = this._docsFontes ?? [];
            if (fontes.length)
                box.add_child(new St.Label({text: 'Fontes', style: `${TX.label} padding: 10px 0 6px;`}));
            fontes.forEach((f, i) => {
                const on = i === this._sel;
                const row = compat.box({
                    style: on ? LSTYLE.rowOn : LSTYLE.row,
                    reactive: true,
                    track_hover: true,
                    vertical: true,
                });
                const linha = new St.BoxLayout({style: 'spacing: 8px;'});
                linha.add_child(new St.Icon({
                    gicon: lucide(_docsIconeArquivo(f.arquivo), on ? 'acc' : 'g'),
                    icon_size: 16,
                    y_align: Clutter.ActorAlign.CENTER,
                }));
                const nome = f.arquivo?.split('/').pop() ?? f.arquivo ?? '';
                const pasta = f.arquivo ? GLib.path_get_dirname(f.arquivo) : '';
                const col = compat.box({vertical: true, x_expand: true});
                const tLbl = new St.Label({text: nome, style: on ? `${TX.bodyStrong} color: ${C.accent};` : LSTYLE.title});
                tLbl.clutter_text.ellipsize = Pango.EllipsizeMode.END;
                col.add_child(tLbl);
                if (pasta) {
                    const pLbl = new St.Label({text: pasta, style: `${TX.tiny} color: ${T.text3};`});
                    pLbl.clutter_text.ellipsize = Pango.EllipsizeMode.END;
                    col.add_child(pLbl);
                }
                linha.add_child(col);
                row.add_child(linha);
                const prev = (f.trecho ?? '').replace(/\s+/g, ' ').slice(0, 120);
                if (prev) {
                    const pLbl = new St.Label({
                        text: prev,
                        style: `${TX.small} color: ${T.text2}; padding: 2px 0 4px 24px;`,
                    });
                    pLbl.clutter_text.set_line_wrap(true);
                    pLbl.clutter_text.set_max_length(160);
                    row.add_child(pLbl);
                }
                row.connect('button-release-event', () => {
                    this._sel = i;
                    Gio.AppInfo.launch_default_for_uri(Gio.File.new_for_path(f.arquivo).get_uri(),
                        global.create_app_launch_context(0, -1));
                    return Clutter.EVENT_STOP;
                });
                box.add_child(row);
            });
        }

        footActs.push({label: 'pergunta', key: 'Return'});
        if ((this._docsFontes?.length ?? 0) > 0 && !this._docsBusy)
            footActs.push({label: 'fontes', key: '↑↓'}, {label: 'abre', key: 'Return'});
        footActs.push({label: 'fecha', key: 'Escape'});
        this._foot.set('Documentos', 'file-text', footActs);
    }

    _render() {
        if (!this._panel)
            return;
        if (this._view === 'docs') {
            this._renderDocs();
            return;
        }
        if (this._view === 'ia') {
            this._renderChat();
            return;
        }
        if (this._view === 'texto' && this._tx) {
            this._renderTx();
            return;
        }
        if (this._view === 'emoji') {
            this._renderEmoji();
            return;
        }
        if (this._view === 'devtools' && this._devOut) {
            this._renderDev();
            return;
        }
        this._answerScroll.hide();
        this._chatEmpty.hide();
        this._scroll.show();
        const cbMode = this._isHistory();
        const filaMode = this._isFila();
        // Histórico: duas colunas com prévia, como o Clipboard History do Raycast.
        if (cbMode !== this._wasHistory) {
            this._wasHistory = cbMode;
            this._applySize(); // "cb" digitado também aumenta a janela
        }
        const W = this._W ?? LAUNCH_WIDTH;
        this._detailScroll.visible = cbMode;
        this._vsep.visible = cbMode && !this._zoom;
        // Ampliado: a prévia ocupa a janela toda.
        this._scroll.visible = !(cbMode && this._zoom);
        this._detailScroll.set_width(cbMode && this._zoom ? W : Math.round(W * 0.6));
        this._back.visible = this._view !== 'root' || cbMode || filaMode;
        this._modeLabel.text = cbMode ? 'Histórico' : filaMode ? 'Fila'
            : {ia: 'IA', conversas: 'Conversas', atividade: 'O que a IA fez', cofre: 'Cofre', texto: 'Texto selecionado', devtools: 'Ferramentas dev'}[this._view] ?? '';
        this._modeLabel.visible = cbMode || filaMode || ['ia', 'conversas', 'atividade', 'cofre', 'texto', 'devtools'].includes(this._view);
        this._list.destroy_all_children();
        this._rows = [];
        if (!this._shown.length) {
            this._list.add_child(emptyState('search', '#6b7280', 'Nada encontrado', 'Tente outra palavra.'));
            this._paint();
            return;
        }
        let lastSection = null;
        this._shown.forEach((it, i) => {
            if (it.sectionHeader) {
                this._list.add_child(new St.Label({text: it.sectionHeader, style: LSTYLE.section}));
                return;
            }
            if (it.section && it.section !== lastSection && !cbMode) {
                this._list.add_child(new St.Label({text: it.section, style: LSTYLE.section}));
                lastSection = it.section;
            }
            const row = new St.BoxLayout({style: LSTYLE.row, reactive: true, track_hover: true});
            let icon;
            const hData = it.data;
            const corLinha = hData && histFormatoDe(hData) === 'cor' ? histCorParaHex(hData.cor || hData.texto) : null;
            const color = corLinha || (it.data && HEX_COLOR.test(it.data.texto?.trim() ?? '') ? it.data.texto.trim() : null);
            if (color) {
                icon = new St.Widget({style: `${LSTYLE.swatch} background-color: ${color};`});
            } else if (it.emoji) {
                icon = new St.Label({text: it.emoji, style: 'font-size: 15pt; min-width: 22px;'});
            } else if (it.gicon) {
                icon = new St.Icon({gicon: it.gicon, icon_size: 22});
            } else if ((cbMode || filaMode) && it.data) {
                const h = it.data;
                const app = h.origem?.app_id ? Shell.AppSystem.get_default().lookup_app(h.origem.app_id) : null;
                if (app?.get_icon())
                    icon = new St.Icon({gicon: app.get_icon(), icon_size: 16, y_align: Clutter.ActorAlign.CENTER});
                else {
                    const [n, c] = histIconePara(h);
                    icon = new St.Icon({gicon: lucide(n, c), icon_size: 16});
                }
            } else {
                const [n, c] = ICON_BY_ID[it.id] ?? ICON_MAP[it.icon] ?? ['app-window', '#6b7280'];
                icon = iconTile(n, c);
            }
            icon.y_align = Clutter.ActorAlign.CENTER;
            row.add_child(icon);
            if ((cbMode || filaMode) && it.subtitle) {
                const col = compat.box({vertical: true, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
                const title = new St.Label({text: it.title, style: LSTYLE.title});
                title.clutter_text.ellipsize = Pango.EllipsizeMode.END;
                col.add_child(title);
                const sub = new St.Label({text: it.subtitle, style: LSTYLE.sideSub});
                sub.clutter_text.ellipsize = Pango.EllipsizeMode.END;
                col.add_child(sub);
                row.add_child(col);
            } else {
                // Título e subtítulo na mesma linha, o subtítulo apagado.
                const line = new St.Label({x_expand: true, y_align: Clutter.ActorAlign.CENTER});
                line.clutter_text.ellipsize = Pango.EllipsizeMode.END;
                const sub = !cbMode && it.subtitle ? `   <span foreground="${C.muted}" size="9728">${esc(it.subtitle)}</span>` : '';
                line.clutter_text.set_markup(`<span foreground="${C.text}">${esc(it.title)}</span>${sub}`);
                line.style = LSTYLE.title;
                row.add_child(line);
            }
            if (!cbMode)
                row.add_child(new St.Label({text: it.kind ?? KIND[it.section] ?? '', style: LSTYLE.kind, y_align: Clutter.ActorAlign.CENTER}));
            row.connect('motion-event', () => {
                if (this._sel !== i) {
                    this._sel = i;
                    this._paint(false);
                }
                return Clutter.EVENT_PROPAGATE;
            });
            row.connect('button-release-event', () => {
                this._activate(it, false);
                return Clutter.EVENT_STOP;
            });
            this._list.add_child(row);
            this._rows.push({row, idx: i});
        });
        if (cbMode && this._semInfo?.motivo === 'sem_modelo') {
            const aviso = new St.Label({
                text: 'Busca por significado indisponível: falta o modelo de busca',
                style: `${TX.small} color: ${T.text3}; padding: 10px ${T.pad}px 4px;`,
            });
            aviso.clutter_text.line_wrap = true;
            aviso.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
            this._list.add_child(aviso);
        } else if (cbMode && this._semInfo?.indexando && (this._semInfo.indexados ?? 0) < (this._semInfo.total ?? 0)) {
            const nota = new St.Label({
                text: `Indexando o histórico… ${this._semInfo.indexados}/${this._semInfo.total}`,
                style: `${TX.small} color: ${T.text3}; padding: 10px ${T.pad}px 4px;`,
            });
            this._list.add_child(nota);
        }
        this._paint();
    }

    _paint(scroll = true) {
        (this._rows ?? []).forEach(r => {
            r.row.style = r.idx === this._sel ? LSTYLE.rowOn : LSTYLE.row;
        });
        const it = this._shown?.[this._sel];
        const cbMode = this._isHistory();
        const filaMode = this._isFila();
        const h = it?.data;
        if (cbMode && this._cbTx)
            this._setFooter('Transformar', 'edit-paste-symbolic', [{label: 'Colar', key: '↵'}, {label: 'Copiar', key: keyLabel('copiar')},
                {label: 'Voltar', key: keyLabel('transformar')}]);
        else if (cbMode) {
            const acts = [{label: 'Colar', key: '↵'}, {label: 'Copiar', key: keyLabel('copiar')},
                {label: h?.fixado ? 'Desafixar' : 'Fixar', key: keyLabel('fixar')},
                {label: 'Apagar', key: keyLabel('apagar')}, {label: 'Ações', key: keyLabel('menu_acoes', '+')}];
            this._setFooter('Histórico', 'edit-paste-symbolic', acts);
        } else if (filaMode)
            this._setFooter('Fila', 'edit-paste-symbolic', [{label: 'Colar', key: '↵'}, {label: 'Copiar', key: keyLabel('copiar')},
                {label: 'Remover', key: 'Del'}, {label: 'Colar todos', key: keyLabel('fila_colar_todos', '+')},
                {label: 'Ações', key: keyLabel('menu_acoes', '+')}]);
        else if (this._view === 'conversas')
            this._setFooter('Conversas', 'user-available-symbolic', it ? [{label: 'Abrir', key: '↵'}, {label: 'Apagar', key: keyLabel('apagar')}] : []);
        else if (this._view === 'cofre') {
            const cof = it?.data?.cofre;
            let acts;
            if (cofreModoConfirmacao(this._cofreModo))
                acts = [{label: 'Confirmar', key: '↵'}, {label: 'Cancelar', key: keyLabel('fechar')}];
            else if (cofreModoSenha(this._cofreModo) || cofreModoTextoClaro(this._cofreModo))
                acts = [{label: 'Confirmar', key: '↵'}, {label: 'Cancelar', key: 'Escape'}];
            else if (cof)
                acts = [{label: 'Colar', key: '↵'}, {label: 'Copiar', key: keyLabel('copiar')},
                    {label: 'Revelar', key: keyLabel('ampliar')}, {label: 'Ações', key: keyLabel('menu_acoes', '+')}];
            else
                acts = [{label: 'Abrir', key: '↵'}];
            if (this._cofreModo === 'lista' && !cof)
                acts.push({label: 'Travar', key: keyLabel('fechar', '+')});
            this._setFooter('Cofre', 'security-high-symbolic', acts);
        }
        else if (this._view === 'atividade') {
            const pode = it?.data?.ent && atividadePodeDesfazer(it.data.ent);
            const conf = it?.data?.confirm;
            const acts = pode
                ? conf ? [{label: 'Confirmar desfazer', key: '↵'}, {label: 'Cancelar', key: keyLabel('fechar')}]
                    : [{label: 'Desfazer', key: '↵'}]
                : (it?.id === 'ativ-limpar' ? [{label: 'Limpar', key: '↵'}] : [{label: 'Detalhes', key: '↵'}]);
            acts.push({label: 'Limpar registro', key: keyLabel('apagar', '+')});
            this._setFooter('O que a IA fez', 'view-list-symbolic', acts);
        }
        else if (it)
            this._setFooter(this._view === 'texto' ? 'Texto selecionado' : 'Clippit',
                this._view === 'texto' ? 'edit-select-all-symbolic' : 'edit-find-symbolic',
                [{label: it.hint ?? 'Abrir', key: '↵'}, it.alt && {label: it.altHint ?? 'Ação extra', key: keyLabel('copiar')},
                    this._view === 'texto' && {label: 'Voltar', key: '⌫'}]);
        else
            this._setFooter('Clippit', 'edit-find-symbolic', []);
        if (cbMode)
            this._showDetail(it);
        else if (this._view === 'cofre')
            this._cofrePaintDetail();
        // Mantém a linha escolhida à vista.
        const row = this._rows?.find(r => r.idx === this._sel)?.row;
        if (scroll && row) {
            // A caixa dentro da rolagem é quem tem o ajuste vertical.
            const adj = this._list.vadjustment;
            let box;
            try {
                box = row.get_allocation_box();
            } catch (_e) {
                return; // a lista foi redesenhada e essa linha já não existe
            }
            if (adj && box.y2 > 0) {
                if (box.y1 < adj.value)
                    adj.value = Math.max(0, box.y1 - 8);
                else if (box.y2 > adj.value + adj.page_size)
                    adj.value = box.y2 - adj.page_size + 8;
            }
        }
    }

    // Prévia do item do histórico: cor, imagem ou texto + informações.
    _showDetail(it) {
        this._detail.destroy_all_children();
        const h = it?.data;
        if (!h)
            return;
        const fmt = histFormatoDe(h);
        const text = String(h.texto ?? '').trim();
        const chips = histChips(h);
        if (chips.length) {
            const chipRow = new St.BoxLayout({style: 'spacing: 4px; padding: 0 0 6px 0;'});
            for (const c of chips) {
                chipRow.add_child(new St.Label({text: c, style: `${TX.tiny} color: ${C.accent};`
                    + ` background-color: rgba(76,157,255,0.12); border-radius: 4px; padding: 2px 6px;`}));
            }
            this._detail.add_child(chipRow);
        }
        if (h.origem) {
            const orig = new St.Label({
                text: `${h.origem.app ?? h.origem.wm_class ?? 'App'}${h.origem.titulo ? ` · ${h.origem.titulo.slice(0, 60)}` : ''}`,
                style: `${TX.small} color: ${T.text3}; padding: 0 0 6px 0;`,
            });
            orig.clutter_text.ellipsize = Pango.EllipsizeMode.END;
            this._detail.add_child(orig);
        }
        if (fmt === 'cor') {
            const hex = histCorParaHex(h.cor || text);
            const rgb = histCorParaRgb(h.cor || text);
            const hsl = histCorParaHsl(h.cor || text);
            const card = compat.box({vertical: true, x_align: Clutter.ActorAlign.CENTER,
                style: 'background-color: rgba(255,255,255,0.04); border-radius: 10px; padding: 8px; spacing: 6px;'});
            card.add_child(new St.Widget({style: `background-color: ${hex || text}; border-radius: 6px; width: 180px; height: 120px;`}));
            card.add_child(new St.Label({text: hex?.toUpperCase() ?? text, style: TX.label}));
            if (rgb)
                card.add_child(new St.Label({text: `rgb(${rgb.r}, ${rgb.g}, ${rgb.b})`, style: TX.small}));
            if (hsl)
                card.add_child(new St.Label({text: `hsl(${hsl.h}, ${hsl.s}%, ${hsl.l}%)`, style: TX.small}));
            this._detail.add_child(card);
        } else if ((fmt === 'imagem' || h.tipo === 'image') && h.imagem) {
            const img = new St.Widget({
                style: `background-image: url("file://${h.imagem}"); background-size: contain;
                    background-position: center; border-radius: 8px;`,
                x_expand: true, height: this._zoom ? 470 : 320,
            });
            this._detail.add_child(img);
            if (h.ocr && h.ocr.length > 15 && !this._zoom) {
                const o = new St.Label({text: h.ocr.slice(0, 400), style: TX.small});
                o.clutter_text.line_wrap = true;
                o.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
                this._detail.add_child(o);
            }
        } else if (fmt === 'arquivos' && h.arquivos?.length) {
            for (const p of h.arquivos.slice(0, this._zoom ? 40 : 12)) {
                const row = new St.BoxLayout({style: LSTYLE.infoRow});
                const nome = p.split('/').pop() || p;
                const tipo = Gio.content_type_guess(nome, null)[0];
                row.add_child(new St.Icon({gicon: Gio.content_type_get_icon(tipo), icon_size: 16,
                    y_align: Clutter.ActorAlign.CENTER}));
                const col = compat.box({vertical: true, x_expand: true});
                col.add_child(new St.Label({text: nome, style: LSTYLE.sideText}));
                col.add_child(new St.Label({text: p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '', style: LSTYLE.sideSub}));
                row.add_child(col);
                this._detail.add_child(row);
            }
            if (h.arquivos.length > 12 && !this._zoom)
                this._detail.add_child(new St.Label({text: `+${h.arquivos.length - 12} arquivos`, style: TX.tiny}));
        } else if (fmt === 'json') {
            const label = new St.Label({text: histJsonPreview(text, this._zoom ? 3000 : 900),
                style: `${LSTYLE.preview} font-family: monospace;`});
            label.clutter_text.line_wrap = true;
            label.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
            this._detail.add_child(label);
        } else if (fmt === 'codigo') {
            const label = new St.Label({text: text.slice(0, this._zoom ? 2500 : 1200),
                style: `${LSTYLE.preview} font-family: monospace;`});
            label.clutter_text.line_wrap = true;
            label.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
            this._detail.add_child(label);
        } else if (fmt === 'url') {
            const label = new St.Label({text: text, style: LSTYLE.preview});
            label.clutter_text.line_wrap = true;
            label.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
            this._detail.add_child(label);
            if (histDominioUrl(text))
                this._detail.add_child(new St.Label({text: histDominioUrl(text), style: `${TX.label} color: ${C.accent};`}));
        } else {
            const label = new St.Label({text: text.slice(0, this._zoom ? 2000 : 1200), style: LSTYLE.preview, y_expand: true});
            label.clutter_text.line_wrap = true;
            label.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
            this._detail.add_child(label);
        }
        this._detail.add_child(new St.Widget({y_expand: true}));
        if (this._zoom)
            return; // ampliado: só a prévia
        this._detail.add_child(new St.Label({text: 'Informações', style: LSTYLE.infoTitle}));
        const nomes = {texto: 'Texto', url: 'Link', email: 'E-mail', cor: 'Cor', arquivos: 'Arquivos',
            caminho: 'Caminho', codigo: 'Código', json: 'JSON', imagem: 'Imagem'};
        const info = [['Tipo', nomes[fmt] ?? fmt], ['Copiado', (h.quando ?? '').replace('T', ' ').slice(0, 16)]];
        if (fmt === 'texto' || fmt === 'email' || fmt === 'caminho')
            info.push(['Caracteres', String([...text].length)]);
        if ((fmt === 'imagem' || h.tipo === 'image') && h.ocr)
            info.push(['Texto na imagem', `${[...h.ocr].length} caracteres`]);
        if (h.formatos?.length)
            info.push(['Formatos', h.formatos.slice(0, 4).join(', ')]);
        for (const [k, v] of info) {
            const r = new St.BoxLayout({style: LSTYLE.infoRow});
            r.add_child(new St.Label({text: k, style: LSTYLE.infoKey, x_expand: true}));
            r.add_child(new St.Label({text: v, style: LSTYLE.infoVal}));
            this._detail.add_child(r);
        }
    }
}

const CLIPPIT_RUN = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit']);
const CAPTURA_PAUSADA_PATH = GLib.build_filenamev([CLIPPIT_RUN, 'captura-pausada']);
const FONTE_COPIA_PATH = GLib.build_filenamev([CLIPPIT_RUN, 'fonte-copia.json']);
const GAME_FLAG_PATH = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-correct', 'modo-jogo']);
const INDICADOR_ICON = GLib.build_filenamev([GLib.get_user_data_dir(), 'gnome-shell', 'extensions',
    'clippit-corretor@clippit', 'icons', 'clippit-indicador-symbolic.svg']);
const FONTE_COPIA_SESSAO = String(Date.now());

function confGravarChave(chave, valor) {
    try {
        GLib.mkdir_with_parents(GLib.path_get_dirname(CONF_PATH), 0o700);
        let linhas = [];
        try {
            linhas = new TextDecoder().decode(GLib.file_get_contents(CONF_PATH)[1]).split('\n');
        } catch (_e) {}
        const rx = new RegExp(`^\\s*${chave.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*=`);
        let achou = false;
        linhas = linhas.map(l => {
            if (rx.test(l)) {
                achou = true;
                return `${chave} = ${valor}`;
            }
            return l;
        });
        if (!achou)
            linhas.push(`${chave} = ${valor}`);
        GLib.file_set_contents(CONF_PATH, `${linhas.join('\n').replace(/\n*$/, '')}\n`);
        _confCache = {stamp: null, values: {}};
        confValue('', null);
    } catch (e) {
        console.log(`${TAG} gravar ${chave}: ${e.message}`);
    }
}

function mostrarIndicadorBarra() {
    return confOn('mostrar_indicador', true);
}

// @agentes:begin (scripts/test-agentes.mjs)
const AgentesFundo = {
    _porId: new Map(),
    _proxId: 1,
    registrarTurno({conversaId, titulo, reply, chat, lancador}) {
        const id = this._proxId++;
        const geracao = {n: 0};
        const turno = {
            id,
            conversaId: String(conversaId),
            titulo: tituloCurtoAgente(titulo),
            reply,
            chat,
            lancador,
            geracao,
            trabalhando: true,
            precisa: false,
        };
        this._porId.set(id, turno);
        reply._turnoId = id;
        this._atualizarIndicador();
        return turno;
    },
    turnoPorReply(reply) {
        for (const t of this._porId.values()) {
            if (t.reply === reply)
                return t;
        }
        return null;
    },
    pararTurno(reply) {
        const t = this.turnoPorReply(reply);
        if (t)
            t.geracao.n += 1;
        this._porId.delete(t?.id);
        this._atualizarIndicador();
    },
    finalizarTurno(turno, {precisa = false, agente = 'Agente', erro = false} = {}) {
        if (!turno)
            return;
        turno.trabalhando = false;
        turno.precisa = !!precisa;
        const visivel = conversaVisivelNoLancador(turno.lancador, turno.conversaId);
        if (!visivel) {
            let tipo = null;
            if (precisa)
                tipo = 'precisa';
            else if (erro)
                tipo = 'falhou';
            else if (!turno.reply?.stopped)
                tipo = 'terminou';
            if (tipo) {
                // O log só diz o tipo do aviso: o texto da conversa não vai para o diário do sistema.
                console.log(`${TAG} agentes: aviso ${tipo}`);
                const frase = {
                    precisa: `${agente} precisa da sua aprovação: ${turno.titulo}`,
                    falhou: `${agente} falhou: ${turno.titulo}`,
                    terminou: `${agente} terminou: ${turno.titulo}`,
                }[tipo];
                Main.notify('Clippit', frase);
            }
        }
        if (precisa)
            this._atualizarIndicador();
        else {
            this._porId.delete(turno.id);
            this._atualizarIndicador();
        }
    },
    resolverPrecisa(conversaId) {
        for (const [id, t] of this._porId) {
            if (t.conversaId === String(conversaId) && t.precisa)
                this._porId.delete(id);
        }
        this._atualizarIndicador();
    },
    contagens() {
        let agentes = 0;
        let precisa = 0;
        for (const t of this._porId.values()) {
            if (t.trabalhando)
                agentes += 1;
            else if (t.precisa)
                precisa += 1;
        }
        return {agentes, precisa};
    },
    _atualizarIndicador() {
        const {agentes, precisa} = this.contagens();
        Indicador?.definir?.('agentes', agentes);
        Indicador?.definir?.('precisa', precisa);
    },
};

function tituloCurtoAgente(texto, max = 60) {
    const t = String(texto ?? '').replace(/\s+/g, ' ').trim();
    if (!t)
        return 'Conversa';
    return t.length <= max ? t : `${t.slice(0, max - 1)}…`;
}

function conversaVisivelNoLancador(lancador, conversaId) {
    if (!lancador?._panel || lancador._view !== 'ia')
        return false;
    return String(lancador._chatId ?? '') === String(conversaId ?? '');
}

function agenteRotuloNotificacao(data) {
    const p = `${data?.provedor ?? ''}${data?.agente ?? ''}${data?.modelo ?? ''}`.toLowerCase();
    if (p.includes('codex'))
        return 'Codex';
    if (p.includes('claude'))
        return 'Claude Code';
    return 'Agente';
}

function rotuloEstadoSessaoAgente(estado) {
    const mapa = {trabalhando: 'trabalhando…', aguardando: 'aguardando você', pronta: 'pronta', erro: 'falhou'};
    return mapa[estado] ?? '';
}
// @agentes:end

// @indicador:begin (scripts/test-indicador.mjs)
function truncarTituloJanela(titulo, max = 120) {
    const t = String(titulo ?? '');
    return t.length <= max ? t : t.slice(0, max);
}

function clipSensivel(tipos) {
    return (tipos ?? []).some(m => String(m).split(';')[0].trim() === 'x-kde-passwordManagerHint');
}

function montarFonteCopiaJson({seq, sessao, ts_ms, tipos, app_id, wm_class, titulo, proprio, segredo}) {
    const tiposLista = [...(tipos ?? [])];
    return {
        seq,
        sessao,
        ts_ms,
        tipos: tiposLista,
        sensivel: clipSensivel(tiposLista),
        app_id: app_id ?? '',
        wm_class: wm_class ?? '',
        titulo: truncarTituloJanela(titulo),
        proprio: !!proprio,
        segredo: !!segredo,
    };
}

function capturaPausadaParse(conteudo, agoraMs = Date.now()) {
    if (conteudo == null)
        return {pausado: false};
    const bruto = String(conteudo);
    if (!bruto.trim())
        return {pausado: true, ate_ms: null};
    try {
        const j = JSON.parse(bruto.trim());
        if (j && typeof j === 'object' && j.ate_ms != null && Number.isFinite(Number(j.ate_ms))) {
            const ate = Number(j.ate_ms);
            if (ate <= agoraMs)
                return {pausado: false, expirado: true, ate_ms: ate};
            return {pausado: true, ate_ms: ate};
        }
    } catch (_e) {}
    if (bruto.trim())
        return {pausado: true, ate_ms: null, invalido: true};
    return {pausado: false};
}

function textoEstadoCaptura(pausa, agoraMs = Date.now()) {
    if (!pausa?.pausado)
        return 'Capturando o histórico';
    if (pausa.ate_ms != null) {
        const d = new Date(pausa.ate_ms);
        const hh = String(d.getHours()).padStart(2, '0');
        const mm = String(d.getMinutes()).padStart(2, '0');
        return `Captura pausada até ${hh}:${mm}`;
    }
    return 'Captura pausada';
}

function textoEstadoIa(ia) {
    const mapa = {desligada: 'IA desligada', carregando: 'IA carregando…', pronta: 'IA pronta'};
    return mapa[ia] ?? 'IA';
}

function indicadorIconeModo(estado) {
    if (Number(estado?.precisa) > 0)
        return 'precisa';
    if (estado?.ditando)
        return 'gravando';
    if (estado?.pausado)
        return 'pausado';
    return 'normal';
}
// @indicador:end

// @ocrregiao:begin (scripts/test-ocrregiao.mjs)
const OCR_REGIAO_MIN = 8;

function ocrRegiaoNormalizar(x0, y0, x1, y1) {
    const x = Math.min(x0, x1);
    const y = Math.min(y0, y1);
    return {x, y, width: Math.abs(x1 - x0), height: Math.abs(y1 - y0)};
}

function ocrRegiaoMonitorEm(x, y, monitors) {
    const lista = monitors ?? [];
    for (const m of lista) {
        if (x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height)
            return m;
    }
    return lista[0] ?? null;
}

function ocrRegiaoLimitar(rect, mon) {
    if (!mon)
        return rect;
    const x1 = Math.max(mon.x, rect.x);
    const y1 = Math.max(mon.y, rect.y);
    const x2 = Math.min(mon.x + mon.width, rect.x + rect.width);
    const y2 = Math.min(mon.y + mon.height, rect.y + rect.height);
    return {x: x1, y: y1, width: Math.max(0, x2 - x1), height: Math.max(0, y2 - y1)};
}

function ocrRegiaoPequena(rect, min = OCR_REGIAO_MIN) {
    return !rect || rect.width < min || rect.height < min;
}

function ocrRegiaoNotificacaoPreview(texto, maxPalavras = 8) {
    const t = String(texto ?? '').trim().replace(/\s+/g, ' ');
    if (!t)
        return '';
    const parts = t.split(' ');
    const prev = parts.slice(0, maxPalavras).join(' ');
    return parts.length > maxPalavras ? `${prev}…` : prev;
}
// @ocrregiao:end

class OcrRegiao {
    constructor(corretor) {
        this._c = corretor;
        this._grabs = new Map();
        this._watchIds = [];
        this._ativo = false;
        this._desligado = false;
    }

    // O atalho global só é reservado com o recurso ligado: com o OCR por região desligado a tecla
    // continua livre para os outros programas. Liga e desliga na hora (confere a cada 2 s).
    enable() {
        let atual;
        let avisouDe;
        const aplicar = () => {
            const quer = confOn('ocr_regiao', false) ? keyOf('ocr_regiao') : 'desligado';
            if (quer === atual)
                return GLib.SOURCE_CONTINUE;
            if (atual && atual !== 'desligado')
                this._setKey(atual, false, undefined, 'ocr_regiao');
            atual = undefined;
            if (quer !== 'desligado' && !this._setKey(quer, true, () => this._abrirOverlay(), 'ocr_regiao', avisouDe === quer)) {
                avisouDe = quer; // o GNOME não deixou reservar; tenta de novo na próxima conferida, sem repetir o aviso
                return GLib.SOURCE_CONTINUE;
            }
            avisouDe = undefined;
            atual = quer;
            return GLib.SOURCE_CONTINUE;
        };
        aplicar();
        this._watchIds.push(GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 2, aplicar));
    }

    disable() {
        this._desligado = true;
        for (const id of this._watchIds)
            GLib.source_remove(id);
        this._watchIds = [];
        this._destruirOverlay();
        for (const accel of [...this._grabs.keys()])
            this._setKey(accel, false);
        if (this._accelId) {
            global.display.disconnect(this._accelId);
            this._accelId = 0;
        }
    }

    _setKey(accel, want, fn, id = null, quiet = false) {
        return setGrab(this, '_grabs', accel, want, fn, id, 'ocr: ', quiet);
    }

    _abrirOverlay() {
        if (!confOn('ocr_regiao', false)) {
            Main.notify('Clippit',
                'OCR por região está desligado. Ligue em Configurações do Clippit → Geral → Imagens.');
            return;
        }
        if (this._ativo)
            return;
        this._ativo = true;
        this._layers = [];
        this._monAtual = null;
        this._arrastando = false;
        this._origem = null;
        // Um só ator cobre todos os monitores: o modal fica nele e o arrasto vale em qualquer tela
        // (com um modal em cada camada, só a primeira receberia os cliques).
        const raiz = new St.Widget({name: 'clippit-ocr-regiao', reactive: true, can_focus: true, track_hover: false});
        raiz.set_position(0, 0);
        raiz.set_size(global.stage.width, global.stage.height);
        for (const m of Main.layoutManager.monitors) {
            const layer = new St.Widget({
                reactive: true, track_hover: false,
                style: 'background-color: rgba(0, 0, 0, 0.35);',
            });
            layer.set_position(m.x, m.y);
            layer.set_size(m.width, m.height);
            const sel = new St.Widget({
                visible: false, reactive: false,
                style: 'border: 2px solid #4c9dff; background-color: rgba(76, 157, 255, 0.15);',
            });
            layer.add_child(sel);
            layer._clippitSel = sel;
            layer._clippitMon = m;
            layer.connect('button-press-event', (_a, ev) => this._press(ev, layer));
            layer.connect('button-release-event', (_a, ev) => this._release(ev));
            layer.connect('motion-event', (_a, ev) => this._motion(ev));
            raiz.add_child(layer);
            this._layers.push(layer);
        }
        raiz.connect('key-press-event', (_a, ev) => this._key(ev));
        Main.layoutManager.addTopChrome(raiz);
        this._raiz = raiz;
        this._grab = Main.pushModal(raiz, {actionMode: Shell.ActionMode.POPUP});
        if (!this._grab) {
            this._destruirOverlay();
            Main.notify('Clippit — OCR', 'Não consegui ler a tela agora (outra janela está segurando o teclado).');
            return;
        }
        raiz.grab_key_focus();
    }

    _press(ev, layer) {
        if (ev.get_button() !== 1)
            return Clutter.EVENT_PROPAGATE;
        const [gx, gy] = ev.get_coords();
        this._arrastando = true;
        this._origem = {x: gx, y: gy};
        this._monAtual = layer._clippitMon;
        this._moverSelecao(gx, gy);
        return Clutter.EVENT_STOP;
    }

    _motion(ev) {
        if (!this._arrastando || !this._origem)
            return Clutter.EVENT_PROPAGATE;
        const [gx, gy] = ev.get_coords();
        this._moverSelecao(gx, gy);
        return Clutter.EVENT_STOP;
    }

    _moverSelecao(x1, y1) {
        if (!this._ativo || !this._layers?.length || !this._monAtual)
            return;
        let rect = ocrRegiaoNormalizar(this._origem.x, this._origem.y, x1, y1);
        rect = ocrRegiaoLimitar(rect, this._monAtual);
        const layer = this._layers.find(l => l._clippitMon === this._monAtual);
        const sel = layer?._clippitSel;
        if (!sel)
            return;
        sel.visible = rect.width > 0 && rect.height > 0;
        sel.set_position(rect.x - this._monAtual.x, rect.y - this._monAtual.y);
        sel.set_size(rect.width, rect.height);
        this._retangulo = rect;
    }

    _release(ev) {
        if (ev.get_button() !== 1)
            return Clutter.EVENT_PROPAGATE;
        if (!this._arrastando) {
            this._destruirOverlay();
            return Clutter.EVENT_STOP;
        }
        const rect = this._retangulo;
        this._destruirOverlay();
        if (!rect || ocrRegiaoPequena(rect)) {
            console.log(`${TAG} ocr região: cancelado (região pequena demais ou sem arrastar)`);
            return Clutter.EVENT_STOP;
        }
        this._processar(rect).catch(e => console.log(`${TAG} ocr região: ${e.message}`));
        return Clutter.EVENT_STOP;
    }

    _key(ev) {
        if (ev.get_key_symbol() === Clutter.KEY_Escape) {
            this._destruirOverlay();
            return Clutter.EVENT_STOP;
        }
        return Clutter.EVENT_PROPAGATE;
    }

    _destruirOverlay() {
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        if (this._raiz) {
            try {
                Main.layoutManager.removeChrome(this._raiz);
                this._raiz.destroy();
            } catch (_e) {}
            this._raiz = null;
        }
        this._layers = [];
        this._ativo = false;
        this._arrastando = false;
        this._origem = null;
        this._retangulo = null;
        this._monAtual = null;
    }

    _caminhoPng() {
        const dir = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor']);
        GLib.mkdir_with_parents(dir, 0o700);
        return GLib.build_filenamev([dir, `ocr-regiao-${Date.now()}.png`]);
    }

    _screenshotArea(rect, path) {
        return new Promise((resolve, reject) => {
            const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
            new Shell.Screenshot().screenshot_area(rect.x, rect.y, rect.width, rect.height, stream, (o, res) => {
                try {
                    o.screenshot_area_finish(res);
                    stream.close(null);
                    try {
                        Gio.File.new_for_path(path).set_attribute_uint32('unix::mode', 0o600,
                            Gio.FileQueryInfoFlags.NONE, null);
                    } catch (_e) {}
                    resolve();
                } catch (e) {
                    try {
                        stream.close(null);
                    } catch (_e2) {}
                    reject(e);
                }
            });
        });
    }

    // A imagem fica só em $XDG_RUNTIME_DIR (0600) e é apagada aqui mesmo, com sucesso ou erro.
    async _processar(rect) {
        const path = this._caminhoPng();
        try {
            await sleep(120); // deixa o GNOME redesenhar sem o escurecimento antes de fotografar
            await this._screenshotArea(rect, path);
            let texto = '';
            try {
                texto = (await runProcess([CORRECTOR_CMD, '--ocr-texto', path], null, 90)).trim();
            } catch (e) {
                if (this._desligado)
                    return;
                const msg = String(e.message ?? e);
                if (msg.includes('Tesseract') || msg.includes('tesseract'))
                    Main.notify('Clippit — OCR', msg);
                else
                    Main.notify('Clippit — OCR', `Não consegui ler a região: ${msg}`);
                return;
            }
            if (this._desligado)
                return;
            if (!texto) {
                Main.notify('Clippit — OCR', 'Não achei texto nessa região.');
                return;
            }
            marcarCopiaPropria();
            St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, texto);
            const prev = ocrRegiaoNotificacaoPreview(texto);
            Main.notify('Clippit — OCR', prev ? `Copiado: ${prev}` : 'Texto copiado.');
            console.log(`${TAG} ocr região: ${texto.length} caracteres copiados `
                + `(${rect.width}x${rect.height}+${rect.x}+${rect.y})`);
            this._ultimoTextoOcr = texto;
        } finally {
            try {
                if (GLib.file_test(path, GLib.FileTest.EXISTS))
                    GLib.unlink(path);
            } catch (_e) {}
        }
    }
}

// @captura:begin (scripts/test-captura.mjs)
// A captura de tela (Alt+P) é um programa à parte, o clippit-captura: ele desenha a seleção, o editor e as ações
// de IA. A extensão só reserva o atalho, abre o programa e, quando ele pede (D-Bus `Capturar`), fotografa cada
// monitor por dentro do Shell: o único jeito de congelar a tela no GNOME sem o diálogo de permissão do portal.
const CAPTURA_APP_ID = 'com.clippit.Captura';
const CAPTURA_PASTA = 'clippit-captura';

// A pasta de trabalho que o programa pede: só uma pasta logo abaixo de $XDG_RUNTIME_DIR/clippit-captura/.
// Um caminho qualquer que chegue pelo D-Bus nunca é escrito (nada de `..`, de outro lugar ou de subpasta).
function capturaPastaValida(pasta, runtime) {
    if (typeof pasta !== 'string' || typeof runtime !== 'string' || !runtime.startsWith('/'))
        return false;
    const base = `${runtime.replace(/\/+$/, '')}/${CAPTURA_PASTA}/`;
    if (!pasta.startsWith(base))
        return false;
    return /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/.test(pasta.slice(base.length).replace(/\/+$/, ''));
}

// O que o programa recebe: um item por monitor, com a posição e o tamanho lógicos (os mesmos do Shell), a
// escala e o PNG daquele monitor. A imagem pode ter mais pixels que `largura × altura` (telas HiDPI).
function capturaManifesto(monitores, pasta) {
    const base = pasta.replace(/\/+$/, '');
    return monitores.map((m, i) => ({
        x: m.x, y: m.y, largura: m.width, altura: m.height,
        escala: m.escala > 0 ? m.escala : 1,
        arquivo: `${base}/mon${i}.png`,
    }));
}

// A janela da captura é a nossa? (o `app_id` do GTK vira o wm_class no Wayland)
function capturaEhJanelaDela(wmClass) {
    return wmClass === CAPTURA_APP_ID;
}

// Entre as janelas da captura (uma por monitor), a que está sob o ponteiro: é nela que a pessoa vai usar o teclado.
// Sem nenhuma sob o ponteiro, a primeira.
function capturaJanelaSobPonteiro(retangulos, x, y) {
    const i = retangulos.findIndex(r => x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height);
    return i >= 0 ? i : 0;
}

// A foto tirada no instante do Alt+P vale por poucos segundos: o programa a pede logo que sobe (uma fração de
// segundo). Uma mais velha que isso é de outro momento da tela e não pode ser entregue como se fosse a de agora.
// Os tempos são os do GLib.get_monotonic_time(), em microssegundos.
const CAPTURA_FOTO_VALIDADE_MS = 8000;

function capturaFotoValida(tiradaEm, agora, validadeMs = CAPTURA_FOTO_VALIDADE_MS) {
    return Number.isFinite(tiradaEm) && Number.isFinite(agora) && tiradaEm > 0 && agora >= tiradaEm
        && (agora - tiradaEm) / 1000 <= validadeMs;
}

// O instante em que a tecla foi apertada, no relógio monotônico (µs): o carimbo (ms, 32 bits) que o Shell dá ao atalho,
// completado a partir de `agoraUs`. Um carimbo ausente, do futuro ou de mais de 5 s atrás não é desta tecla (ou é de
// outro relógio) e não serve: vale `agoraUs`. É só para a linha do tempo da depuração.
const CAPTURA_TECLA_MAX_ATRASO_MS = 5000;

function capturaInstanteDaTecla(carimboMs, agoraUs) {
    if (!Number.isFinite(carimboMs) || carimboMs <= 0 || !Number.isFinite(agoraUs))
        return agoraUs;
    const volta = 4294967296; // o carimbo tem 32 bits: dá a volta a cada 49,7 dias
    const atrasoMs = (((Math.floor(agoraUs / 1000) - carimboMs) % volta) + volta) % volta;
    return atrasoMs <= CAPTURA_TECLA_MAX_ATRASO_MS ? agoraUs - atrasoMs * 1000 : agoraUs;
}
// @captura:end

// Foto de um retângulo da tela num PNG de uso só do dono (0600). Resolve quando o arquivo está pronto.
function fotografarArea(rect, caminho) {
    return new Promise((resolve, reject) => {
        let stream;
        try {
            stream = Gio.File.new_for_path(caminho).replace(null, false, Gio.FileCreateFlags.PRIVATE, null);
        } catch (e) {
            reject(e);
            return;
        }
        new Shell.Screenshot().screenshot_area(rect.x, rect.y, rect.width, rect.height, stream, (o, res) => {
            try {
                o.screenshot_area_finish(res);
                resolve();
            } catch (e) {
                reject(e);
            } finally {
                try {
                    stream.close(null);
                } catch (_e) {}
            }
        });
    });
}

// Os monitores como o Shell os vê: posição e tamanho lógicos e a escala (o que vai para o manifesto das fotos).
function capturaMonitores() {
    return Main.layoutManager.monitors.map(m => ({
        x: m.x, y: m.y, width: m.width, height: m.height, escala: m.geometryScale,
    }));
}

// Alt+P demora a abrir? `touch $XDG_RUNTIME_DIR/clippit-captura/depurar` liga a linha do tempo da captura no journal
// (`journalctl --user -b | grep 'captura: +'`): os ms desde a tecla de cada etapa, na extensão e no programa. O arquivo
// fica no runtime do usuário (some ao sair da sessão), então a depuração não fica ligada por esquecimento.
function capturaDepurando() {
    return GLib.file_test(GLib.build_filenamev([GLib.get_user_runtime_dir(), CAPTURA_PASTA, 'depurar']),
        GLib.FileTest.EXISTS);
}

// Foto de um retângulo da tela como PNG na memória (GLib.Bytes): nada vai para o disco enquanto ninguém pedir.
function fotografarEmMemoria(rect) {
    return new Promise((resolve, reject) => {
        const stream = Gio.MemoryOutputStream.new_resizable();
        new Shell.Screenshot().screenshot_area(rect.x, rect.y, rect.width, rect.height, stream, (o, res) => {
            try {
                o.screenshot_area_finish(res);
                stream.close(null);
                resolve(stream.steal_as_bytes());
            } catch (e) {
                try {
                    stream.close(null);
                } catch (_e) {}
                reject(e);
            }
        });
    });
}

// Grava a foto (PNG) num arquivo de uso só do dono (0600).
function gravarFoto(caminho, bytes) {
    Gio.File.new_for_path(caminho).replace_contents(bytes.toArray(), null, false, Gio.FileCreateFlags.PRIVATE, null);
}

// Uma foto por monitor direto na pasta de trabalho do programa: o jeito de quando ninguém tirou antes (o programa aberto
// fora do Alt+P, por exemplo). Cada uma é gravada numa linha de execução própria, então com vários monitores o tempo é
// o do maior, não a soma. Nada sai da tela para a foto: o que estiver aberto, inclusive o lançador do Clippit, aparece.
async function capturaFotografarAgora(pasta) {
    const monitores = capturaMonitores();
    if (!monitores.length)
        throw new Error('nenhum monitor');
    const manifesto = capturaManifesto(monitores, pasta);
    await Promise.all(monitores.map((m, i) => fotografarArea(m, manifesto[i].arquivo)));
    return JSON.stringify(manifesto);
}

// As fotos dos monitores tiradas no instante do Alt+P, antes de o programa subir (ver Captura._abrir). O que some quando
// outra janela chega — o lançador e o histórico do Clippit, um menu, uma dica — ainda está nelas; se a foto saísse só
// quando o programa a pedisse, a captura nunca pegaria essas coisas. Ficam na memória (nenhum PNG no disco até o
// programa pedir) e só valem por CAPTURA_FOTO_VALIDADE_MS.
class FotosDaCaptura {
    constructor() {
        this._pronta = null;
        this._prazoId = 0;
    }

    // Começa a fotografar todos os monitores já. Uma foto anterior que ainda estava guardada é trocada.
    tirar() {
        this.descartar();
        const monitores = capturaMonitores();
        if (!monitores.length)
            return;
        const fotos = Promise.all(monitores.map(m => fotografarEmMemoria(m)));
        fotos.catch(() => {}); // quem pedir depois vê a falha e fotografa de novo; sem ninguém pedindo não é erro solto
        this._pronta = {em: GLib.get_monotonic_time(), monitores, fotos};
        this._prazoId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, CAPTURA_FOTO_VALIDADE_MS, () => {
            this._prazoId = 0;
            this._pronta = null;
            return GLib.SOURCE_REMOVE;
        });
    }

    descartar() {
        if (this._prazoId) {
            GLib.source_remove(this._prazoId);
            this._prazoId = 0;
        }
        this._pronta = null;
    }

    // O programa pediu (D-Bus Capturar): grava em `pasta` as fotos guardadas, se ainda valem, e devolve o manifesto
    // (JSON). Sem elas, ou se a foto falhou, fotografa na hora. Cada foto guardada é entregue uma vez só.
    async entregar(pasta) {
        const pronta = this._pronta;
        this.descartar();
        if (pronta && capturaFotoValida(pronta.em, GLib.get_monotonic_time())) {
            try {
                const fotos = await pronta.fotos;
                const manifesto = capturaManifesto(pronta.monitores, pasta);
                fotos.forEach((bytes, i) => gravarFoto(manifesto[i].arquivo, bytes));
                return JSON.stringify(manifesto);
            } catch (e) {
                console.log(`${TAG} captura: a foto do Alt+P falhou (${e.message}); fotografando de novo`);
            }
        }
        return capturaFotografarAgora(pasta);
    }
}

// Alt+P: abre a captura de tela. O atalho só é reservado com `captura = true` no corretor.conf (como no OCR por
// região): com o recurso desligado a tecla continua livre para os outros programas. Liga e desliga na hora.
// Vem ligada de fábrica (sem a chave no arquivo vale `true`).
class Captura {
    constructor(corretor = null) {
        this._corretor = corretor; // o Clippit: o lançador e o painel do assistente saem da frente quando a captura abre
        this.fotos = new FotosDaCaptura();
        this._liberarId = 0;    // prazo para soltar a tela se a janela da captura demorar a ser desenhada
        this._pintadas = 0;     // quantas janelas da captura já foram desenhadas
        this._pintouDono = {};  // dono das ligações do primeiro quadro (separado de `this`: as de `this` são das janelas)
        this._grabs = new Map();
        this._janelaId = 0;     // 'window-created' enquanto espera a janela da captura aparecer
        this._prazoId = 0;
        this._focoIds = new Set();
        this._observadas = [];  // janelas novas à espera de dizer quem são (o wm_class chega logo depois de criadas)
        this._observador = {};  // dono das ligações acima (separado de `this`, que é dono das ligações das janelas da captura)
        this._minhas = [];      // as janelas da captura (uma por monitor)
        this._t0 = 0;           // instante da tecla (µs, relógio monotônico) enquanto a linha do tempo está ligada
    }

    // Linha do tempo da abertura (só com a depuração ligada, ver capturaDepurando): ms desde a tecla.
    _marca(etapa) {
        if (this._t0)
            console.log(`${TAG} captura: +${Math.round((GLib.get_monotonic_time() - this._t0) / 1000)} ms ${etapa}`);
    }

    // Enquanto a linha do tempo está ligada, vigia o laço principal do Shell: um intervalo bem maior que o pedido (20 ms)
    // é o Shell travado (trabalho síncrono, coleta de lixo, disco lento), e isso atrasa qualquer etapa. A marca sai
    // quando a travada termina e diz quanto ela durou.
    _vigiarTravadas() {
        let ultimo = GLib.get_monotonic_time();
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
            const agora = GLib.get_monotonic_time();
            if (agora - ultimo > 100_000)
                this._marca(`o Shell ficou ${Math.round((agora - ultimo) / 1000)} ms sem responder`);
            ultimo = agora;
            return this._t0 ? GLib.SOURCE_CONTINUE : GLib.SOURCE_REMOVE;
        });
    }

    enable() {
        bindShortcuts(this, [['captura', () => this._abrir(), () => confOn('captura', true)]]);
    }

    disable() {
        this._t0 = 0; // encerra a linha do tempo (e o vigia dela)
        unbindShortcuts(this);
        this._soltarEspera();
        this._soltarLiberar();
        this.fotos.descartar();
        for (const w of this._minhas)
            this._desligar(w);
        this._minhas = [];
        for (const accel of [...this._grabs.keys()])
            this._setKey(accel, false);
        if (this._accelId) {
            global.display.disconnect(this._accelId);
            this._accelId = 0;
        }
    }

    _setKey(accel, want, fn, id = null, quiet = false) {
        return setGrab(this, '_grabs', accel, want, fn, id, 'captura: ', quiet);
    }

    _abrir() {
        const agora = GLib.get_monotonic_time();
        const depurando = capturaDepurando();
        // Na linha do tempo o zero é a tecla apertada de verdade, não o instante em que o Shell chamou a extensão.
        const t0 = depurando ? capturaInstanteDaTecla(ultimoAtalhoMs, agora) : agora;
        const cmd = clippitTool('clippit-captura');
        if (!GLib.file_test(cmd, GLib.FileTest.IS_EXECUTABLE)) {
            Main.notify('Clippit — Captura',
                'O programa da captura de tela não está instalado. Rode o scripts/install.sh de novo para atualizar o Clippit.');
            return;
        }
        // Fotografa já, antes de o programa subir: o que some quando a janela dele aparece (o lançador e o histórico do
        // Clippit, um menu, uma dica) ainda entra na foto, e é a foto que a captura mostra. Com a captura já na tela
        // este Alt+P só avisa o programa, que fecha: não há nada a fotografar (a foto sairia com a própria captura).
        if (!this._minhas.length)
            this.fotos.tirar();
        this._esperarJanela();
        if (depurando) {
            this._t0 = t0;
            this._marca('o Shell chamou a extensão');
            this._vigiarTravadas();
        }
        this._marca('fotos disparadas');
        try {
            // Com o contexto de lançamento do Shell e a flag de startup notification o programa nasce com o "ticket"
            // de ativação: o GNOME deixa a janela dele pegar o foco (sem isso o Esc podia não chegar nela). Sem a
            // flag o ticket não é criado; a fumaça confere que ele chega.
            const app = Gio.AppInfo.create_from_commandline(GLib.shell_quote(cmd), 'Clippit — Captura',
                Gio.AppInfoCreateFlags.SUPPORTS_STARTUP_NOTIFICATION);
            const contexto = global.create_app_launch_context(global.get_current_time(), -1);
            if (depurando) {
                // O programa conta os ms dele a partir da mesma tecla (mesmo relógio) e escreve no stderr.
                contexto.setenv('CLIPPIT_CAPTURA_DEBUG', '1');
                contexto.setenv('CLIPPIT_CAPTURA_T0', String(t0));
            }
            app.launch([], contexto);
            this._marca('programa lançado');
        } catch (e) {
            this.fotos.descartar();
            this._soltarEspera();
            console.log(`${TAG} captura: ${e.message}`);
            Main.notify('Clippit — Captura', `Não consegui abrir a captura: ${e.message}`);
        }
    }

    // Quando as janelas da captura aparecem o Shell cuida de duas coisas:
    //  - sem animação: a captura é uma foto da tela exatamente onde ela está, então tem que aparecer e sumir
    //    sem se mexer (o GNOME faria a janela "crescer" de baixo para cima ao abrir e encolher ao fechar);
    //  - com foco: o GNOME nem sempre deixa uma janela nova, que não nasceu de um clique, pegar o teclado.
    // O wm_class só chega depois que a janela é criada (e antes de ela aparecer): cada janela nova espera por ele.
    _esperarJanela() {
        this._soltarEspera();
        this._janelaId = global.display.connect('window-created', (_d, win) => {
            if (this._conferir(win))
                return;
            this._observadas.push(win);
            win.connectObject('notify::wm-class', () => this._conferir(win), this._observador);
        });
        this._prazoId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 10, () => {
            this._prazoId = 0;
            this._t0 = 0; // a janela não veio: a linha do tempo desta abertura acabou
            this._soltarEspera();
            return GLib.SOURCE_REMOVE;
        });
    }

    // A janela é da captura? Se for, tira a animação dela e agenda o foco. Devolve true se for.
    _conferir(win) {
        if (this._minhas.includes(win))
            return true;
        if (!capturaEhJanelaDela(win.get_wm_class()))
            return false;
        this._minhas.push(win);
        const ator = win.get_compositor_private();
        this._marca(`janela ${this._minhas.length} da captura criada (ator ${ator ? 'pronto' : 'ainda não existe'})`);
        if (ator) {
            Main.wm.skipNextEffect?.(ator);
            try {
                win.connectObject('unmanaging', () => Main.wm.skipNextEffect?.(ator), this);
            } catch (_e) {} // sinal que o GNOME antigo não tem: só fica a animação de fechar
        }
        win.connectObject('unmanaged', () => {
            this._minhas = this._minhas.filter(w => w !== win);
        }, this);
        this._esperarPintar(ator);
        if (!this._focoIds.size)
            this._agendarFoco([150, 450]);
        return true;
    }

    // Pede o foco para a captura depois de cada atraso (ms). Vale quando o Shell não deixa uma janela nova pegar o
    // teclado de primeira, e de novo depois que o lançador do Clippit solta o dele.
    _agendarFoco(atrasos) {
        for (const ms of atrasos) {
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
                this._focoIds.delete(id);
                this._darFoco();
                return GLib.SOURCE_REMOVE;
            });
            this._focoIds.add(id);
        }
    }

    // O lançador do Clippit (ou o histórico, ou o painel do assistente, ou a Visão Geral do GNOME) que estava aberto já
    // está na foto, e é a foto que a captura mostra: ele sai da frente quando a captura é desenhada. Se ficasse, continuaria
    // por cima da foto (e pegaria os cliques de quem vai marcar uma área) e, com o grab modal dele, o Shell não entregaria
    // o teclado nem o mouse a nenhuma janela de programa (o Esc e o arrasto da captura não chegariam). A saída espera todas as janelas (uma por monitor) serem desenhadas, para a tela não ficar
    // um instante sem o lançador e sem a foto; se alguma demorar demais (ou o GNOME não tiver o sinal) vale o prazo.
    _esperarPintar(ator) {
        if (!this._liberarId) {
            this._liberarId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 1500, () => {
                this._liberarId = 0;
                this._liberarTela();
                return GLib.SOURCE_REMOVE;
            });
        }
        if (!ator)
            return;
        try {
            ator.connectObject('first-frame', () => {
                ator.disconnectObject(this._pintouDono);
                this._marca(`janela da captura na tela (${this._pintadas + 1} de ${Main.layoutManager.monitors.length})`);
                if (++this._pintadas >= Main.layoutManager.monitors.length)
                    this._liberarTela();
            }, this._pintouDono);
        } catch (_e) {} // sem o sinal só vale o prazo
    }

    _liberarTela() {
        this._soltarLiberar();
        this._marca('tela liberada do que estava aberto');
        this._t0 = 0; // fim da linha do tempo desta abertura
        try {
            const c = this._corretor;
            if (c?._lancador?._panel)
                c._lancador._close();
            if (c?._assistente?._panel)
                c._assistente._close();
            if (Main.overview.visible)
                Main.overview.hide();
        } catch (e) {
            console.log(`${TAG} captura: não consegui tirar da frente o que estava aberto (${e.message})`);
        }
        // Soltar o grab devolve o foco ao programa que estava por baixo: a captura pede de novo.
        this._agendarFoco([30, 250]);
    }

    _soltarLiberar() {
        if (this._liberarId) {
            GLib.source_remove(this._liberarId);
            this._liberarId = 0;
        }
        this._pintadas = 0;
        for (const w of this._minhas) {
            try {
                w.get_compositor_private()?.disconnectObject(this._pintouDono);
            } catch (_e) {}
        }
    }

    // Foco para a janela que está sob o ponteiro: é nela que a pessoa vai usar o teclado. Duas conferidas, a
    // segunda para o caso de as janelas dos outros monitores terem aparecido depois da primeira.
    _darFoco() {
        try {
            if (!this._minhas.length)
                return;
            const [x, y] = global.get_pointer();
            const alvo = this._minhas[capturaJanelaSobPonteiro(this._minhas.map(w => w.get_frame_rect()), x, y)];
            if (global.display.focus_window !== alvo)
                alvo.activate(global.get_current_time());
        } catch (_e) {}
    }

    _desligar(win) {
        try {
            win.disconnectObject(this);
        } catch (_e) {}
    }

    _soltarEspera() {
        if (this._janelaId) {
            global.display.disconnect(this._janelaId);
            this._janelaId = 0;
        }
        if (this._prazoId) {
            GLib.source_remove(this._prazoId);
            this._prazoId = 0;
        }
        for (const id of this._focoIds)
            GLib.source_remove(id);
        this._focoIds.clear();
        // As que ainda não se identificaram não interessam mais; as da captura seguem ligadas (a animação de
        // fechar é tirada só no fim, e o prazo de espera pode acabar antes de a pessoa terminar a captura).
        for (const w of this._observadas) {
            try {
                w.disconnectObject(this._observador);
            } catch (_e) {}
        }
        this._observadas = [];
    }
}

function clippitRunGarantir() {
    GLib.mkdir_with_parents(CLIPPIT_RUN, 0o700);
}

function clippitEscritaAtomica(caminho, conteudo) {
    clippitRunGarantir();
    const tmp = `${caminho}.tmp-${Date.now()}-${Math.floor(Math.random() * 1e6)}`;
    try {
        GLib.file_set_contents(tmp, conteudo);
        try {
            Gio.File.new_for_path(tmp).set_attribute_uint32('unix::mode', 0o600,
                Gio.FileQueryInfoFlags.NONE, null);
        } catch (_e) {}
        GLib.rename(tmp, caminho);
    } catch (e) {
        try {
            GLib.unlink(tmp);
        } catch (_e2) {}
        throw e;
    }
}

function indicadorEstadoIa() {
    if (!confOn('ia'))
        return 'desligada';
    if (_iaRotulos.carregando)
        return 'carregando';
    return 'pronta';
}

function jogoLigado() {
    return GLib.file_test(GAME_FLAG_PATH, GLib.FileTest.EXISTS);
}

function capturaPausadaLerArquivo() {
    try {
        if (!GLib.file_test(CAPTURA_PAUSADA_PATH, GLib.FileTest.EXISTS))
            return {pausado: false};
        const raw = new TextDecoder().decode(GLib.file_get_contents(CAPTURA_PAUSADA_PATH)[1]);
        const r = capturaPausadaParse(raw);
        if (r.expirado) {
            GLib.unlink(CAPTURA_PAUSADA_PATH);
            return {pausado: false};
        }
        return r;
    } catch (_e) {
        return {pausado: false};
    }
}

let _indicadorInstancia = null;
const Indicador = {
    definir(chave, valor) {
        const ok = new Set(['pausado', 'ia', 'jogo', 'ditando', 'agentes', 'precisa']);
        if (!ok.has(chave))
            return;
        _indicadorInstancia?.atualizarChave(chave, valor);
    },
};

class FonteCopiaRastreador {
    constructor() {
        this._seq = 0;
        this._ownerSig = 0;
    }

    enable() {
        try {
            const sel = global.display.get_selection();
            this._ownerSig = sel.connect('owner-changed', (_s, tipo) => {
                if (tipo !== Meta.SelectionType.SELECTION_CLIPBOARD)
                    return;
                this._registrar();
            });
        } catch (e) {
            console.log(`${TAG} fonte-copia: ${e.message}`);
        }
    }

    destruir() {
        if (this._ownerSig) {
            try {
                global.display.get_selection().disconnect(this._ownerSig);
            } catch (_e) {}
            this._ownerSig = 0;
        }
    }

    _registrar() {
        // A troca de dono acabou de chegar: o evento precisa estar no arquivo antes de o daemon ler o
        // conteúdo novo (ele consulta de 80 em 80 ms), então tudo aqui é síncrono. `proprio` é consumido
        // na hora (vale para uma troca só), mesmo que a gravação falhe.
        const {proprio, segredo} = consumirMarcasCopia();
        const tipos = this._tiposClipboard();
        this._gravar(tipos, proprio, segredo);
        if (!proprio && !segredo && FilaColagem.coleta && !clipSensivel(tipos) && !capturaPausadaLerArquivo().pausado)
            this._coletarTextoFila();
    }

    _coletarTextoFila() {
        St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_c, texto) => {
            const r = filaColetaDoTexto(FilaColagem.items, texto, FilaColagem._ultimoTexto);
            if (r.fila === FilaColagem.items)
                return;
            FilaColagem._ultimoTexto = r.ultimo;
            FilaColagem.items = r.fila;
            Main.notify('Clippit', `Fila: ${FilaColagem.items.length} item${FilaColagem.items.length === 1 ? '' : 's'}`);
        });
    }

    // Lista os MIME types oferecidos agora. No GNOME 46 `St.Clipboard.get_mimetypes` é síncrono. Se não der
    // para listar, cai no texto simples: o daemon confere o aviso `x-kde-passwordManagerHint` por conta própria.
    _tiposClipboard() {
        try {
            const tipos = St.Clipboard.get_default().get_mimetypes(St.ClipboardType.CLIPBOARD);
            if (Array.isArray(tipos) && tipos.length)
                return [...tipos];
        } catch (_e) {}
        return ['text/plain;charset=utf-8'];
    }

    _gravar(tipos, proprio, segredo = false) {
        try {
            const win = global.display.focus_window;
            let wm_class = '';
            let titulo = '';
            let app_id = '';
            if (win) {
                wm_class = win.get_wm_class() ?? '';
                titulo = win.get_title() ?? '';
                const app = Shell.WindowTracker.get_default().get_window_app(win);
                app_id = (app?.get_id() ?? '').replace(/\.desktop$/i, '');
            }
            this._seq += 1;
            const doc = montarFonteCopiaJson({
                seq: this._seq,
                sessao: FONTE_COPIA_SESSAO,
                ts_ms: Date.now(),
                tipos,
                app_id,
                wm_class,
                titulo,
                proprio,
                segredo,
            });
            clippitEscritaAtomica(FONTE_COPIA_PATH, JSON.stringify(doc));
        } catch (e) {
            console.log(`${TAG} fonte-copia escrever: ${e.message}`);
        }
    }
}

const ClippitIndicadorButton = GObject.registerClass(
class ClippitIndicadorButton extends PanelMenu.Button {
    _init(corretor) {
        super._init(0.0, 'Clippit', false);
        this._corretor = corretor;
        this._estado = {
            pausado: false, ia: 'pronta', jogo: false, ditando: false, agentes: 0, precisa: 0,
        };
        this._tickId = 0;
        this._pauseMon = null;
        this._gameBusy = false;

        this._icon = new St.Icon({
            gicon: Gio.icon_new_for_string(INDICADOR_ICON),
            icon_size: 16,
            style: 'icon-size: 16px;',
        });
        this._dot = new St.DrawingArea({width: 6, height: 6, visible: false});
        this._dot.connect('repaint', a => {
            const cr = a.get_context();
            const [w, h] = a.get_surface_size();
            const c = this._dotCor ?? [0.298, 0.616, 1, 1];
            cr.setSourceRGBA(...c);
            cr.arc(w / 2, h / 2, Math.min(w, h) / 2 - 0.5, 0, 2 * Math.PI);
            cr.fill();
            cr.$dispose();
        });
        const empilha = new St.BoxLayout({style: 'spacing: 2px;'});
        empilha.add_child(this._icon);
        empilha.add_child(this._dot);
        this.add_child(empilha);

        this._header = new PopupMenu.PopupMenuItem('Clippit');
        this._header.reactive = false;
        this._header.can_focus = false;
        this._header.label.style = 'font-weight: 600;';
        this.menu.addMenuItem(this._header);
        this._statusItem = new PopupMenu.PopupMenuItem('');
        this._statusItem.reactive = false;
        this._statusItem.can_focus = false;
        this._statusItem.label.style = 'font-size: 9pt;';
        this.menu.addMenuItem(this._statusItem);

        this._pauseRoot = new PopupMenu.PopupSubMenuMenuItem('Pausar captura');
        this._pauseRoot.menu.addAction('15 minutos', () => this._pausarPor(15 * 60 * 1000));
        this._pauseRoot.menu.addAction('1 hora', () => this._pausarPor(60 * 60 * 1000));
        this._pauseRoot.menu.addAction('Até eu religar', () => this._pausarPor(null));
        this.menu.addMenuItem(this._pauseRoot);
        this._resumeItem = new PopupMenu.PopupMenuItem('Retomar captura');
        this._resumeItem.visible = false;
        this._resumeItem.connect('activate', () => this._retomarCaptura());
        this.menu.addMenuItem(this._resumeItem);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction('Abrir histórico', () => this._corretor._lancador?.toggleView('historico'));
        this.menu.addAction('Abrir IA', () => this._corretor._lancador?.toggleView('ia'));
        this.menu.addAction('Configurações', () => {
            try {
                Gio.Subprocess.new([clippitTool('clippit-dashboard')], Gio.SubprocessFlags.NONE);
            } catch (e) {
                console.log(`${TAG} dashboard: ${e.message}`);
            }
        });
        this._jogoItem = new PopupMenu.PopupSwitchMenuItem('Modo jogo', jogoLigado());
        this._jogoItem.connect('activate', () => this._toggleJogo());
        this.menu.addMenuItem(this._jogoItem);
        this._iaInfo = new PopupMenu.PopupMenuItem('');
        this._iaInfo.reactive = false;
        this._iaInfo.can_focus = false;
        this._iaInfo.label.style = 'font-size: 9pt;';
        this.menu.addMenuItem(this._iaInfo);

        this._agentesItem = new PopupMenu.PopupMenuItem('');
        this._agentesItem.reactive = false;
        this._agentesItem.visible = false;
        this._agentesItem.label.style = 'font-size: 9pt;';
        this.menu.addMenuItem(this._agentesItem);
        this._precisaItem = new PopupMenu.PopupMenuItem('');
        this._precisaItem.reactive = false;
        this._precisaItem.visible = false;
        this._precisaItem.label.style = 'font-size: 9pt;';
        this.menu.addMenuItem(this._precisaItem);
        this._conversasItem = new PopupMenu.PopupMenuItem('Abrir conversas');
        this._conversasItem.visible = false;
        this._conversasItem.connect('activate', () => {
            const l = this._corretor?._lancador;
            if (!l)
                return;
            if (!l._panel)
                l.open('ia');
            l._convs = null;
            l._enterView('conversas');
        });
        this.menu.addMenuItem(this._conversasItem);

        this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this.menu.addAction('Ocultar este ícone', () => {
            confGravarChave('mostrar_indicador', 'false');
            this._destruirBotao();
        });

        Indicador._impl = this;
        _indicadorInstancia = this;
        this._iniciarObservadores();
        this._atualizarTudo();
    }

    atualizarChave(chave, valor) {
        this._estado[chave] = valor;
        this._atualizarTudo();
    }

    _iniciarObservadores() {
        try {
            clippitRunGarantir();
            const dir = Gio.File.new_for_path(CLIPPIT_RUN);
            this._pauseMon = dir.monitor_directory(Gio.FileMonitorFlags.NONE, null);
            this._pauseMon.connect('changed', () => this._atualizarTudo());
        } catch (_e) {}
        this._tickId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 3, () => {
            this._atualizarTudo();
            return GLib.SOURCE_CONTINUE;
        });
    }

    destruir() {
        if (this._tickId) {
            GLib.source_remove(this._tickId);
            this._tickId = 0;
        }
        this._pauseMon?.cancel();
        this._pauseMon = null;
        if (_indicadorInstancia === this)
            _indicadorInstancia = null;
        try {
            this.destroy();
        } catch (_e) {}
    }

    _destruirBotao() {
        const botao = Main.panel.statusArea['clippit-indicador'];
        if (botao === this)
            delete Main.panel.statusArea['clippit-indicador'];
        this.destruir();
    }

    _pausarPor(ms) {
        try {
            if (ms == null)
                clippitEscritaAtomica(CAPTURA_PAUSADA_PATH, '');
            else
                clippitEscritaAtomica(CAPTURA_PAUSADA_PATH, JSON.stringify({ate_ms: Date.now() + ms}));
        } catch (e) {
            console.log(`${TAG} pausar captura: ${e.message}`);
        }
        this._atualizarTudo();
    }

    _retomarCaptura() {
        try {
            if (GLib.file_test(CAPTURA_PAUSADA_PATH, GLib.FileTest.EXISTS))
                GLib.unlink(CAPTURA_PAUSADA_PATH);
        } catch (e) {
            console.log(`${TAG} retomar captura: ${e.message}`);
        }
        this._atualizarTudo();
    }

    async _toggleJogo() {
        if (this._gameBusy)
            return;
        this._gameBusy = true;
        const ligar = !jogoLigado();
        try {
            await runProcess([CORRECTOR_CMD, '--modo-jogo', ligar ? 'on' : 'off'], null, 30);
        } catch (e) {
            console.log(`${TAG} modo jogo: ${e.message}`);
        } finally {
            this._gameBusy = false;
            this._jogoItem.setToggleState(jogoLigado());
            this._atualizarTudo();
        }
    }

    _atualizarTudo() {
        const pausa = capturaPausadaLerArquivo();
        this._estado.pausado = !!pausa.pausado;
        this._estado.ia = indicadorEstadoIa();
        this._estado.jogo = jogoLigado();
        const statusTxt = textoEstadoCaptura(pausa);
        this._statusItem.label.text = statusTxt;
        this._pauseRoot.visible = !pausa.pausado;
        this._resumeItem.visible = !!pausa.pausado;
        this._jogoItem.setToggleState(this._estado.jogo);
        this._iaInfo.label.text = textoEstadoIa(this._estado.ia);
        const ag = Number(this._estado.agentes) || 0;
        const pr = Number(this._estado.precisa) || 0;
        this._agentesItem.visible = ag > 0;
        this._precisaItem.visible = pr > 0;
        if (ag > 0)
            this._agentesItem.label.text = `${ag} agente${ag === 1 ? '' : 's'} trabalhando`;
        if (pr > 0)
            this._precisaItem.label.text = `${pr} precisam de você`;
        this._conversasItem.visible = ag > 0 || pr > 0;
        this._pintarIcone();
    }

    _pintarIcone() {
        const modo = indicadorIconeModo(this._estado);
        this._icon.opacity = modo === 'pausado' ? 120 : 255;
        if (modo === 'gravando') {
            this._dot.visible = true;
            this._dotCor = [0.95, 0.25, 0.25, 1];
        } else if (modo === 'precisa') {
            this._dot.visible = true;
            this._dotCor = [0.298, 0.616, 1, 1];
        } else {
            this._dot.visible = false;
        }
        this._dot.queue_repaint();
    }
});

function indicadorInstalar(corretor) {
    try {
        const antigo = Main.panel.statusArea['clippit-indicador'];
        if (antigo) {
            antigo.destruir?.();
            delete Main.panel.statusArea['clippit-indicador'];
        }
    } catch (_e) {}
    if (!mostrarIndicadorBarra())
        return null;
    const btn = new ClippitIndicadorButton(corretor);
    Main.panel.addToStatusArea('clippit-indicador', btn);
    return btn;
}

function indicadorRemover(inst, fonte) {
    inst?.destruir?.();
    fonte?.destruir?.();
    try {
        const antigo = Main.panel.statusArea['clippit-indicador'];
        if (antigo) {
            antigo.destruir?.();
            delete Main.panel.statusArea['clippit-indicador'];
        }
    } catch (_e) {}
}


class CofreAutoTrava {
    constructor() {
        this._ids = [];
        this._shieldId = 0;
        this._desligado = false;
        this._loginManager = null;
    }

    enable() {
        if (!confOn('cofre', true))
            return;
        try {
            if (Main.screenShield?.connect) {
                this._shieldId = Main.screenShield.connect('locked-changed', (_o, locked) => {
                    if (locked)
                        this._travar();
                });
            }
        } catch (_e) {}
        try {
            const lm = getLoginManager();
            this._loginManager = lm;
            const id = lm.connect('prepare-for-sleep', (_s, sleeping) => {
                if (sleeping)
                    this._travar();
            });
            this._ids.push({obj: lm, id});
        } catch (_e) {}
    }

    disable() {
        if (this._shieldId && Main.screenShield?.disconnect) {
            try {
                Main.screenShield.disconnect(this._shieldId);
            } catch (_e) {}
            this._shieldId = 0;
        }
        for (const h of this._ids) {
            try {
                h.obj.disconnect(h.id);
            } catch (_e) {}
        }
        this._ids = [];
        this._loginManager = null;
        void cofreCli(['travar'], null, 3).catch(() => {});
        this._desligado = true;
    }

    travarAgora() {
        return this._travar();
    }

    _travar() {
        if (this._desligado)
            return Promise.resolve();
        return cofreCli(['travar'], null, 3).catch(() => {});
    }
}

export class Corretor {
    get indicadorApi() {
        return Indicador;
    }

    enable() {
        this._im = Main.inputMethod;
        this._cache = new Map();      // texto inteiro (flat) → corrigido, depois de aplicar
        this._chunkCache = new Map(); // trecho → trecho corrigido
        this._queue = [];
        this._working = false;
        this._inFlight = null;
        this._ignored = new Set();    // chaves "de→para" ignoradas
        this._checkId = 0;
        this._watchId = 0;
        this._hideId = 0;
        this._okHideId = 0;
        this._resultSig = '';
        this._reqId = 0;
        this._state = 'idle';
        this._result = null;          // {text, corrected, sugs}

        // Selo: (carregando)  [N sugestões]  [✓]
        // O carregando e o ✓ ficam fora do cartão, um de cada lado.
        this._badge = new St.BoxLayout({style: 'spacing: 6px;', visible: false});

        // Sempre ocupa o espaço (só fica transparente) para o selo não pular de lugar.
        this._ringBox = new St.Bin({style: STYLE.ring, y_align: Clutter.ActorAlign.CENTER, opacity: 0});
        this._ringBox.set_size(BADGE_H, BADGE_H);
        this._ring = new St.DrawingArea({width: 14, height: 14, x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER});
        this._ring.connect('repaint', area => {
            const cr = area.get_context();
            const [w, h] = area.get_surface_size();
            const r = Math.min(w, h) / 2 - 1.5;
            cr.setLineWidth(2);
            cr.setSourceRGBA(1, 1, 1, 0.12);
            cr.arc(w / 2, h / 2, r, 0, 2 * Math.PI);
            cr.stroke();
            cr.setSourceRGBA(0.298, 0.616, 1, 1); // azul do Clippit
            cr.arc(w / 2, h / 2, r, -Math.PI / 2, Math.PI / 4);
            cr.stroke();
            cr.$dispose();
        });
        this._ring.set_pivot_point(0.5, 0.5);
        this._ringBox.set_child(this._ring);
        this._badge.add_child(this._ringBox);

        this._badgeBtn = new St.Button({can_focus: false, track_hover: true, reactive: true, y_align: Clutter.ActorAlign.CENTER});
        this._badgeLabel = new St.Label({y_align: Clutter.ActorAlign.CENTER, x_align: Clutter.ActorAlign.CENTER});
        this._badgeBtn.set_child(this._badgeLabel);
        this._badgeBtn.set_height(BADGE_H);
        this._badgeBtn.connect('clicked', () => this._onBadgeClicked());
        this._badgeBtn.connect('notify::hover', () => this._paintBadge());
        this._badge.add_child(this._badgeBtn);

        this._fixBtn = new St.Button({
            can_focus: false, track_hover: true, reactive: true, visible: false, style: STYLE.fix,
            y_align: Clutter.ActorAlign.CENTER,
            child: new St.Icon({
                icon_name: 'object-select-symbolic', icon_size: 14,
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
            }),
        });
        this._fixBtn.set_size(Math.round(BADGE_H * 1.5), BADGE_H); // mais largo que alto
        this._fixBtn.connect('notify::hover', () => {
            this._fixBtn.style = this._fixBtn.hover ? STYLE.fixHover : STYLE.fix;
        });
        this._fixBtn.connect('clicked', () => this._apply(this._pending()));
        this._badge.add_child(this._fixBtn);

        this._badge.connect('notify::visible', () => this._updateKeyGrabs());
        Main.layoutManager.addTopChrome(this._badge);

        this._im.connectObject('surrounding-text-set', () => this._onSurroundingChanged(), this);
        this._assistente = new Assistente(this);
        this._assistente.enable();
        this._lancador = new Lancador(this);
        this._lancador.enable();
        this._ditadoGlobal = new DitadoGlobal(this, this._lancador);
        this._ditadoGlobal.enable();
        global.display.connectObject('notify::focus-window', () => this._reset(), this);
        this._fonteCopia = new FonteCopiaRastreador();
        this._fonteCopia.enable();
        this._ocrRegiao = new OcrRegiao(this);
        this._ocrRegiao.enable();
        this._captura = new Captura(this);
        this._captura.enable();
        this._cofreAutoTrava = new CofreAutoTrava();
        this._cofreAutoTrava.enable();
        this._indicadorBtn = indicadorInstalar(this);
        console.log(`${TAG} habilitada`);
        // Foto do painel do corretor com sugestões de exemplo (só para conferir o visual).
        const probe = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-corretor', 'selftest-corretor-foto']);
        if (GLib.file_test(probe, GLib.FileTest.EXISTS)) {
            const dir = new TextDecoder().decode(GLib.file_get_contents(probe)[1]).trim();
            GLib.unlink(probe);
            this._selftestFotoOuterId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 700, () => {
                this._selftestFotoOuterId = 0;
                if (!this._im)
                    return GLib.SOURCE_REMOVE;
                try {
                    this._result = {text: 'quais processo estao masi consumindo', sugs: [
                        {key: 'processo→processos', from: 'processo', to: 'processos', before: 'quais ', after: ' estao masi'},
                        {key: 'estao→estão', from: 'estao', to: 'estão', before: 'processo ', after: ' masi consumindo'},
                        {key: 'masi→mais', from: 'masi', to: 'mais', before: 'estao ', after: ' consumindo'},
                    ]};
                    this._openPanel();
                    this._selftestFotoInnerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 600, () => {
                        this._selftestFotoInnerId = 0;
                        if (!this._im)
                            return GLib.SOURCE_REMOVE;
                        if (this._panel)
                            shootActor(this._panel, `${dir}/corretor.png`).then(() => {
                                this._closePanel();
                                this._result = null;
                                console.log(`${TAG} foto do corretor pronta`);
                            });
                        else
                            console.log(`${TAG} foto do corretor: painel fechou antes`);
                        return GLib.SOURCE_REMOVE;
                    });
                } catch (e) {
                    console.log(`${TAG} foto do corretor falhou: ${e.message}`);
                }
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    // Cada passo roda por conta própria: um que lance erro (a recarga a quente já deixou uma versão presa no Alt+P por
    // causa de um) não pode impedir os seguintes, e um componente que falha tem os recursos globais soltos à força.
    disable() {
        const passo = (nome, fn, componente = null) => {
            try {
                fn();
            } catch (e) {
                console.log(`${TAG} erro ao desligar ${nome}: ${e.message}`);
                if (componente)
                    soltarRecursosGlobais(componente);
            }
        };
        passo('indicador', () => indicadorRemover(this._indicadorBtn, this._fonteCopia));
        this._indicadorBtn = null;
        this._fonteCopia = null;
        for (const campo of ['_ditadoGlobal', '_lancador', '_assistente', '_ocrRegiao', '_captura', '_cofreAutoTrava']) {
            const componente = this[campo];
            if (componente)
                passo(campo, () => componente.disable(), componente);
            this[campo] = null;
        }
        passo('painel', () => this._closePanel());
        passo('teclas do corretor', () => this._ungrabKeys());
        passo('temporizadores', () => {
            this._clearTimers();
            this._clearSelftestTimers();
        });
        passo('ouvintes', () => {
            this._im?.disconnectObject(this);
            global.display.disconnectObject(this);
        });
        passo('selo', () => {
            if (this._badge) {
                Main.layoutManager.removeChrome(this._badge);
                this._badge.destroy();
                this._badge = null;
            }
        });
        this._vk = null;
        this._im = null;
    }

    _clearTimers() {
        for (const id of ['_checkId', '_watchId', '_hideId', '_okHideId']) {
            if (this[id]) {
                GLib.source_remove(this[id]);
                this[id] = 0;
            }
        }
    }

    // Os timers da foto de autoteste só caem no disable(): o _reset() roda a cada troca de foco e não pode
    // cancelar a foto no meio.
    _clearSelftestTimers() {
        for (const id of ['_selftestFotoOuterId', '_selftestFotoInnerId']) {
            if (this[id]) {
                GLib.source_remove(this[id]);
                this[id] = 0;
            }
        }
    }

    _appIgnorado() {
        try {
            const app = Shell.WindowTracker.get_default().focus_app;
            const desktop = (app?.get_id() ?? '').replace(/\.desktop$/i, '');
            const wm = global.display.focus_window?.get_wm_class() ?? '';
            return corretorAppIgnorado(desktop, wm);
        } catch (_e) {
            return false;
        }
    }

    _syncResultSignature() {
        const sig = corretorResultSignature();
        if (sig === this._resultSig)
            return;
        this._resultSig = sig;
        this._cache.clear();
        this._chunkCache.clear();
    }

    _scheduleOkHide() {
        if (this._okHideId) {
            GLib.source_remove(this._okHideId);
            this._okHideId = 0;
        }
        const ms = corretorSeloSomeOkMs();
        if (this._state !== 'ok' || !ms)
            return;
        this._okHideId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._okHideId = 0;
            if (this._state === 'ok' && !this._panel)
                this._badge?.hide();
            return GLib.SOURCE_REMOVE;
        });
    }

    // Com o lançador aberto, o selo e os atalhos do campo de trás saem do
    // caminho (senão o Alt+O abriria outro painel por cima do lançador).
    setSuspended(on) {
        this._suspended = on;
        this._reset();
        if (on) {
            for (const k of [...(this._keyGrabs?.keys() ?? [])])
                this._setKey(k, false);
        } else {
            this._updateKeyGrabs();
        }
    }

    _reset() {
        if (this._writing)
            return;
        this._clearTimers();
        this._closePanel();
        this._badge?.hide();
        this._result = null;
        this._reqId++;
    }

    // ";gatilho" + espaço em qualquer campo vira o texto do snippet.
    _expandSnippet() {
        if (this._expanding || this._isSensitive())
            return false;
        const snippets = loadSnippets();
        if (!snippets.length)
            return false;
        let text, cursor;
        try {
            [text, cursor] = this._im.getSurroundingText();
        } catch (_e) {
            return false;
        }
        if (!text || cursor < 2)
            return false;
        const m = text.slice(0, cursor).match(/(?:^|\s)(;[^\s;]+) $/);
        const sn = m && snippets.find(x => x.gatilho === m[1]);
        if (!sn)
            return false;
        this._expanding = true;
        (async () => {
            try {
                const out = await expandSnippet(sn.texto);
                const n = m[1].length + 1;
                this._im.delete_surrounding(-n, n);
                if (out.includes('\n'))
                    await pasteViaClipboard(out); // várias linhas: cola
                else
                    this._im.commit(`${out} `);
                console.log(`${TAG} snippet ${sn.gatilho} expandido`);
            } catch (e) {
                console.log(`${TAG} snippet falhou: ${e.message}`);
            } finally {
                await sleep(300);
                this._expanding = false;
            }
        })();
        return true;
    }

    _appName() {
        const win = global.display.focus_window;
        return win ? (win.get_wm_class() ?? '?') : '(sem janela)';
    }

    _isSensitive() {
        const purpose = this._im._purpose ?? 0;
        const hints = this._im._hints ?? 0;
        return purpose === IBus.InputPurpose.PASSWORD ||
            purpose === IBus.InputPurpose.PIN ||
            (hints & IBus.InputHints.PRIVATE) !== 0;
    }

    _readField() {
        const [text, cursor] = this._im.getSurroundingText();
        return {text, cursor, rect: this._im._cursorRect ?? null};
    }

    _usable(field) {
        if (!confOn('ativo'))
            return false; // desligado no painel do Clippit
        if (this._appIgnorado())
            return false;
        const t = field.text?.trim() ?? '';
        const r = field.rect;
        return this._im.currentFocus && !this._isSensitive() &&
            t.length >= MIN_CHARS && /\s/.test(t) &&
            r && !(r.x === 0 && r.y === 0 && r.width === 0 && r.height === 0);
    }

    // ---- Ciclo: digitou → pausa → verifica → selo ------------------------

    _onSurroundingChanged() {
        if (this._suspended)
            return;
        if (this._writing)
            return; // estados intermediários da nossa própria escrita
        if (this._expandSnippet())
            return;
        const field = this._readField();

        if (this._panel) {
            if (this._result && flat(field.text) === flat(this._result.text))
                return; // nada mudou de verdade (só cursor/representação)
            this._closePanel();
        }

        // Entrou num campo de texto: já começa a carregar o modelo, para a
        // primeira correção não esperar (ele desliga sozinho se não usar).
        const focus = this._im.currentFocus;
        this._syncResultSignature();
        if (focus && focus !== this._warmFocus && confOn('ativo') && !this._isSensitive() && !this._appIgnorado()) {
            this._warmFocus = focus;
            const now = GLib.get_monotonic_time();
            if (now - (this._lastWarm ?? 0) > 20_000_000) {
                this._lastWarm = now;
                learn(['--warm']);
            }
        }

        if (!this._usable(field)) {
            this._badge.hide();
            return;
        }

        // Correção inteira já conhecida (ex.: logo depois de aplicar).
        const whole = this._cache.get(flat(field.text));
        if (whole !== undefined) {
            this._setResult(field.text, whole);
            this._placeBadge(field.rect);
            return;
        }

        this._refreshFromChunks(field);
        this._placeBadge(field.rect);
        if (!corretorModoAuto())
            return;

        const modo = corretorVerificarModo();
        // Trechos completos (longe do cursor) entram na fila na hora;
        // o trecho onde está o cursor espera uma pausa curta (modo digitando) ou pontuação final (frase).
        const {lines, current} = this._split(field);
        for (const line of lines) {
            for (const ch of line.chunks) {
                if (ch === current)
                    continue;
                if (modo === 'frase' && !corretorChunkFrasePronta(ch, {s: ch.lineS, e: ch.lineE}, false))
                    continue;
                this._enqueue(ch);
            }
        }
        if (this._checkId)
            GLib.source_remove(this._checkId);
        const delay = corretorPausaMs();
        this._checkId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, delay, () => {
            this._checkId = 0;
            if (current) {
                const line = {s: current.lineS, e: current.lineE};
                if (modo !== 'frase' || corretorChunkFrasePronta(current, line, true))
                    this._enqueue(current);
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _split(field) {
        const lines = chunksOf(field.text);
        let cursor = field.cursor ?? 0;
        let current = null;
        for (const line of lines) {
            for (const ch of line.chunks) {
                // O trecho em que o cursor está (ou logo antes dele) ainda pode mudar.
                if (cursor >= ch.s && cursor <= ch.e + 1)
                    current = ch;
            }
        }
        return {lines, current};
    }

    // Recalcula as sugestões com o que já está no cache de trechos.
    _refreshFromChunks(field) {
        const {lines} = this._split(field);
        const corrected = assemble(lines, this._chunkCache);
        const missing = lines.some(l => l.chunks.some(ch => !this._chunkCache.has(ch.key)));
        this._setResult(field.text, corrected, missing);
    }

    _enqueue(ch) {
        if (this._chunkCache.has(ch.key) || this._queue.some(q => q.key === ch.key) || this._inFlight === ch.key)
            return;
        this._queue.push({key: ch.key, ctx: ch.ctx, text: ch.text});
        this._work();
    }

    async _work() {
        if (this._working)
            return;
        this._working = true;
        this._setBusy(true);
        try {
            while (this._queue.length && this._im) {
                const chunk = this._queue.shift();
                // Pula trechos que já sumiram do campo (você apagou/editou).
                const field = this._readField();
                if (!field.text || !field.text.includes(chunk.text) || this._chunkCache.has(chunk.key))
                    continue;
                if (this._state !== 'issues')
                    this._setState('checking');
                this._inFlight = chunk.key;
                let out;
                try {
                    const raw = await this._runCorrector(chunk.ctx ? `${chunk.ctx} ${chunk.text}` : chunk.text);
                    out = takeChunkPart(chunk.ctx, chunk.text, raw);
                } catch (e) {
                    console.log(`${TAG} corretor falhou: ${e.message}`);
                    this._setState('error');
                    this._queue = [];
                    break;
                } finally {
                    this._inFlight = null;
                }
                this._chunkCache.set(chunk.key, out);
                while (this._chunkCache.size > CHUNK_CACHE_SIZE)
                    this._chunkCache.delete(this._chunkCache.keys().next().value);

                const now = this._readField();
                if (!this._im || this._writing || this._panel || !this._usable(now))
                    continue;
                this._refreshFromChunks(now);
            }
        } finally {
            this._working = false;
            this._setBusy(false);
        }
        if (this._openWhenDone && this._im && !this._panel) {
            this._openWhenDone = false;
            if (this._pending().length)
                this._openPanel();
        }
    }

    // Clique no selo antes de verificar: verifica tudo agora e abre o painel.
    _check(openAfter) {
        const field = this._readField();
        if (!this._usable(field))
            return;
        this._openWhenDone = openAfter;
        for (const line of chunksOf(field.text)) {
            for (const ch of line.chunks)
                this._enqueue(ch);
        }
        if (!this._working && openAfter && this._pending().length)
            this._openPanel();
    }

    _remember(key, corrected) {
        this._cache.set(key, corrected);
        while (this._cache.size > CACHE_SIZE)
            this._cache.delete(this._cache.keys().next().value);
    }

    _setResult(text, corrected, missing = false) {
        const sugs = suggestions(text, corrected);
        if (!sugs)
            console.log(`${TAG} não alinhei as linhas da correção, ignorando`);
        this._result = {text, corrected, sugs: sugs ?? []};
        this._setState(this._pending().length ? 'issues'
            : !missing ? 'ok' : (this._working || this._queue.length) ? 'checking' : 'idle');
    }

    _pending() {
        return (this._result?.sugs ?? []).filter(s => !this._ignored.has(s.key));
    }

    // ---- Selo -----------------------------------------------------------

    _textoAvisoCorretor(maxSeg = 600) {
        try {
            const path = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'clippit-correct', 'corretor-aviso']);
            const [, bytes] = GLib.file_get_contents(path);
            const aviso = JSON.parse(new TextDecoder().decode(bytes).trim() || '{}');
            const quando = aviso.quando ?? 0;
            if (!aviso.texto || (Date.now() / 1000 - quando) > maxSeg)
                return '';
            return String(aviso.texto).trim();
        } catch (_e) {
            return '';
        }
    }

    _rotuloErroCorretor() {
        const aviso = this._textoAvisoCorretor(600);
        if (!aviso)
            return '⚠  Corretor indisponível';
        const curto = aviso.split(/(?<=[.!?])\s+/)[0] ?? aviso;
        return curto.length > 72 ? `${curto.slice(0, 69)}…` : curto;
    }

    _setState(state) {
        this._state = state;
        const n = this._pending().length;
        const full = {
            idle: '✎  Verificar',
            checking: 'Verificando',
            ok: '✓  Sem erros',
            issues: `${n} ${n === 1 ? 'sugestão' : 'sugestões'}`,
            error: this._rotuloErroCorretor(),
        }[state];
        const compact = corretorSeloTamanho() === 'compacto';
        this._badgeLabel.text = corretorBadgeLabelText(state, full);
        if (state === 'error' && full !== '⚠  Corretor indisponível')
            this._badgeLabel.tooltip_text = compact ? full : this._textoAvisoCorretor(600);
        else if (compact)
            this._badgeLabel.tooltip_text = full;
        else
            this._badgeLabel.tooltip_text = '';
        this._paintBadge();
        if (state === 'ok')
            this._scheduleOkHide();
        else if (this._okHideId) {
            GLib.source_remove(this._okHideId);
            this._okHideId = 0;
        }
    }

    _paintBadge() {
        if (!this._badge)
            return;
        const scale = corretorBadgeScale();
        const h = Math.round(BADGE_H * scale);
        const extra = corretorSeloTamanho() === 'grande' ? ' padding: 0 11px;' : corretorSeloTamanho() === 'compacto' ? ' padding: 0 7px; min-width: 18px;' : '';
        const base = `${STYLE.badge[this._state] ?? STYLE.badge.idle}${extra}`;
        if (scale !== 1) {
            const pt = Math.round(10 * scale);
            this._badgeBtn.style = (this._badgeBtn.hover ? `${base} ${STYLE.badgeHover}` : base).replace(/font-size: [^;]+;/, `font-size: ${pt}pt;`);
        } else
            this._badgeBtn.style = this._badgeBtn.hover ? `${base} ${STYLE.badgeHover}` : base;
        this._badgeBtn.set_height(h);
        this._ringBox.set_size(h, h);
        // Aplicar tudo direto, sem abrir o painel.
        this._fixBtn.visible = this._state === 'issues' && !this._writing;
        this._setBusy(this._working);
        this._updateKeyGrabs();
    }

    // Carregando à esquerda enquanto houver trecho sendo verificado,
    // inclusive quando já existem sugestões na tela.
    _setBusy(busy) {
        if (!this._ring)
            return;
        if (busy && !this._busy) {
            this._busy = true;
            this._ringBox.opacity = 255;
            const spin = new Clutter.PropertyTransition({
                property_name: 'rotation-angle-z', duration: 800, repeat_count: -1,
            });
            spin.set_from(0);
            spin.set_to(360);
            this._ring.add_transition('spin', spin);
        } else if (!busy && this._busy) {
            this._busy = false;
            this._ring.remove_transition('spin');
            this._ringBox.opacity = 0;
        }
    }

    _placeBadge(rect) {
        if (this._suspended) {
            this._badge?.hide();
            return;
        }
        const monitor = this._monitorFor(rect);
        const [, w] = this._badge.get_preferred_width(-1);
        const [, h] = this._badge.get_preferred_height(-1);
        let x = rect.x + rect.width + 8;
        const abaixo = corretorSeloPosicao() === 'abaixo';
        let y = abaixo ? rect.y + rect.height + 6 : rect.y - h - 6;
        x = Math.min(Math.max(x, monitor.x + 4), monitor.x + monitor.width - w - 8);
        if (abaixo && y + h > monitor.y + monitor.height - 4)
            y = rect.y - h - 6;
        else if (!abaixo && y < monitor.y + 4)
            y = rect.y + rect.height + 6;
        this._badge.set_position(Math.round(x), Math.round(y));
        if (!this._panel)
            this._badge.show();
        this._shownFocus = this._im.currentFocus;
        this._startWatch();
    }

    _monitorFor(rect) {
        return Main.layoutManager.monitors.find(m =>
            rect.x >= m.x && rect.x < m.x + m.width &&
            rect.y >= m.y && rect.y < m.y + m.height) ?? Main.layoutManager.primaryMonitor;
    }

    _startWatch() {
        if (this._watchId)
            return;
        this._watchId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, WATCH_INTERVAL_MS, () => {
            if (!this._writing && this._im.currentFocus !== this._shownFocus) {
                this._watchId = 0;
                this._reset();
                return GLib.SOURCE_REMOVE;
            }
            if (this._badge.visible || this._panel || this._writing)
                return GLib.SOURCE_CONTINUE;
            this._watchId = 0;
            return GLib.SOURCE_REMOVE;
        });
    }

    _onBadgeClicked() {
        if (this._panel) {
            this._dismissPanel();
            return;
        }
        if (this._state === 'issues')
            this._openPanel();
        else if (this._state === 'idle' || this._state === 'error')
            this._check(true);
    }

    // ---- Painel ---------------------------------------------------------

    _openPanel() {
        this._closePanel();
        const pending = this._pending();
        if (!pending.length)
            return;

        const panel = compat.box({vertical: true, reactive: true, style: STYLE.panel});
        addGlass(panel);
        panel.set_width(PANEL_WIDTH);

        const header = new St.BoxLayout({style: STYLE.header});
        header.add_child(new St.Label({text: 'Sugestões', style: STYLE.title, y_align: Clutter.ActorAlign.CENTER}));
        header.add_child(new St.Label({text: String(pending.length), style: STYLE.count, y_align: Clutter.ActorAlign.CENTER}));
        header.add_child(new St.Widget({x_expand: true}));
        const fixAll = new St.Button({label: 'Corrigir tudo', can_focus: false, track_hover: true, y_align: Clutter.ActorAlign.CENTER});
        fixAll.style = STYLE.fixAll;
        fixAll.connect('notify::hover', () => {
            fixAll.style = fixAll.hover ? STYLE.fixAllHover : STYLE.fixAll;
        });
        fixAll.connect('clicked', () => this._apply(this._pending()));
        header.add_child(fixAll);
        header.add_child(iconButton('window-close-symbolic', STYLE.close, STYLE.closeHover, () => this._dismissPanel()));
        panel.add_child(header);

        const list = compat.box({vertical: true, style: STYLE.list});
        for (const sug of pending)
            list.add_child(this._item(sug));
        const scroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER,
            vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: false,
        });
        if (scroll.set_child)
            scroll.set_child(list);
        else
            scroll.add_actor(list);
        panel.add_child(scroll);

        // Rodapé padrão (o mesmo do lançador).
        const foot = makeFooter();
        const footActions = [{label: 'Corrigir tudo', key: keyLabel('aplicar')}, {label: 'Fechar', key: 'Esc'}];
        // "Corretor · IA local · Qwen 3.5 0.8B": o rodapé diz quem corrige de verdade.
        const refazerRodape = () => {
            try {
                if (this._panel === panel)
                    foot.set(iaRodapeTarefa('corretor', 'Corretor', refazerRodape), 'tools-check-spelling-symbolic', footActions,
                        iaUsoBarras('corretor', refazerRodape));
            } catch (_e) {} // o painel já foi fechado
        };
        foot.set('Corretor', 'tools-check-spelling-symbolic', footActions);
        panel.add_child(foot.actor);

        this._panel = panel;
        refazerRodape();
        this._updateKeyGrabs();
        Main.layoutManager.addTopChrome(panel);

        // Tamanho e posição: acima do cursor se couber, senão abaixo.
        const rect = this._readField().rect ?? {x: 0, y: 0, width: 0, height: 0};
        const monitor = this._monitorFor(rect);
        const spaceAbove = rect.y - monitor.y - 16;
        const spaceBelow = monitor.y + monitor.height - (rect.y + rect.height) - 16;
        const maxH = Math.min(460, Math.max(spaceAbove, spaceBelow));
        const [, natH] = panel.get_preferred_height(PANEL_WIDTH);
        if (natH > maxH) {
            const [, listH] = scroll.get_preferred_height(PANEL_WIDTH);
            scroll.set_height(Math.max(120, listH - (natH - maxH)));
        }
        const [, h] = panel.get_preferred_height(PANEL_WIDTH);
        const x = Math.min(Math.max(rect.x - 20, monitor.x + 12), monitor.x + monitor.width - PANEL_WIDTH - 12);
        const y = spaceAbove >= h ? rect.y - h - 10 : rect.y + rect.height + 10;
        panel.set_position(Math.round(x), Math.round(y));
        this._badge.hide();
        this._startWatch();
    }

    _item(sug) {
        const row = new St.BoxLayout({reactive: true, track_hover: true, style: STYLE.item});
        row.connect('notify::hover', () => {
            row.style = row.hover ? STYLE.itemHover : STYLE.item;
        });

        const textBox = compat.box({vertical: true, x_expand: true, y_align: Clutter.ActorAlign.CENTER});
        textBox.add_child(new St.Label({text: kindOf(sug), style: STYLE.kind}));

        const ctx = new St.Label({style: STYLE.context, x_expand: true});
        const parts = [];
        if (sug.before)
            parts.push(`${esc(sug.before)} `);
        if (sug.from)
            parts.push(`<span foreground="${C.danger}" strikethrough="true">${esc(sug.from)}</span>`);
        if (sug.from && sug.to)
            parts.push(' ');
        if (sug.to)
            parts.push(`<span foreground="${C.ok}" weight="bold">${esc(sug.to)}</span>`);
        if (sug.after)
            parts.push(` ${esc(sug.after)}`);
        ctx.clutter_text.set_markup(parts.join(''));
        ctx.clutter_text.line_wrap = true;
        ctx.clutter_text.line_wrap_mode = Pango.WrapMode.WORD_CHAR;
        ctx.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        textBox.add_child(ctx);
        row.add_child(textBox);

        row.add_child(iconButton('object-select-symbolic', STYLE.iconBtn, STYLE.iconBtnOk, () => this._apply([sug])));
        row.add_child(iconButton('window-close-symbolic', STYLE.iconBtn, STYLE.iconBtnNo, () => this._ignore(sug)));
        return row;
    }

    // Teclas reservadas só enquanto fazem sentido; no resto do tempo voltam
    // para o app:
    //  - Esc: com o painel aberto;
    //  - Alt+O: abre/fecha o painel quando o selo está na tela;
    //  - Alt+S: com o painel aberto ou com o selo mostrando sugestões, em qualquer app;
    //  - Ctrl+S: igual, menos em apps onde Ctrl+S é salvar arquivo (editores etc.).
    _updateKeyGrabs() {
        if (!this._im || this._suspended)
            return;
        const panel = Boolean(this._panel);
        const issues = Boolean(this._badge?.visible) && this._state === 'issues';
        const applyAll = () => this._apply(this._pending());
        this._setKey('Escape', panel, () => this._dismissPanel(), 'escape');
        // Alt+O: abre o painel (ou verifica e abre); com ele aberto, fecha.
        const badgeUp = Boolean(this._badge?.visible) && ['issues', 'idle', 'error'].includes(this._state);
        // Atalho trocado no painel: solta o antigo antes de pegar o novo.
        const open = keyOf('sugestoes'), all = keyOf('aplicar');
        for (const k of [...(this._keyGrabs?.keys() ?? [])]) {
            if (![open, all, 'Escape', '<Control>s'].includes(k))
                this._setKey(k, false);
        }
        if (open !== 'desligado')
            this._setKey(open, panel || badgeUp, () => this._onBadgeClicked(), 'sugestoes');
        if (all !== 'desligado')
            this._setKey(all, panel || issues, applyAll, 'aplicar');
        this._setKey('<Control>s', panel || (issues && !SAVE_APPS.test(this._appName())), applyAll, 'ctrl-s');
    }

    _setKey(accel, want, fn, id = null, quiet = false) {
        return setGrab(this, '_keyGrabs', accel, want, fn, id, 'a tecla ', quiet);
    }

    _ungrabKeys() {
        for (const accel of [...(this._keyGrabs?.keys() ?? [])])
            this._setKey(accel, false);
        if (this._accelId) {
            global.display.disconnect(this._accelId);
            this._accelId = 0;
        }
    }

    // Fechado por você (✕, Esc, Alt+O, clique no selo): o selo volta para a
    // tela, para dar para abrir de novo.
    _dismissPanel() {
        this._closePanel();
        const field = this._readField();
        if (this._usable(field)) {
            this._setState(this._pending().length ? 'issues' : this._state);
            this._placeBadge(field.rect);
        }
    }

    _closePanel() {
        if (this._panel) {
            Main.layoutManager.removeChrome(this._panel);
            this._panel.destroy();
            this._panel = null;
        }
        this._updateKeyGrabs();
    }

    // ---- Ações ----------------------------------------------------------

    _ignore(sug) {
        this._ignored.add(sug.key);
        // Ignorar uma palavra = ela está certa para você (nome, gíria): vai para o dicionário.
        if (sug.from && !sug.from.includes(' '))
            learn(['--learn-word', sug.from]);
        this._afterChange();
    }

    async _apply(sugs) {
        if (!sugs.length || this._writing)
            return;
        // Trocas aceitas viram aprendizado (vc → você): depois de algumas vezes, saem sozinhas.
        for (const sg of sugs) {
            if (sg.from && sg.to && !sg.from.includes(' ') && !sg.to.includes(' '))
                learn(['--learn-fix', sg.from, sg.to]);
        }
        const field = this._readField();
        if (!this._result || flat(field.text) !== flat(this._result.text)) {
            console.log(`${TAG} texto mudou, ação cancelada`);
            this._closePanel();
            return;
        }
        const text = field.text;
        const cps = [...text];
        let cursor = field.cursor;
        const bytes = utf8Length(text);
        if (bytes !== cps.length && cursor > cps.length)
            cursor = byteToCharOffset(text, cursor);

        const newText = applyEdits(cps, sugs);
        // Aplicou tudo o que faltava: vira caso da prova do corretor (antes → depois).
        if (sugs.length === this._pending().length)
            learn(['--learn-case'], JSON.stringify({antes: text, depois: newText}));
        const lo = Math.min(cursor, ...sugs.map(s => s.s));
        const hi = Math.max(cursor, ...sugs.map(s => s.e));
        const sameLine = !cps.slice(lo, hi).includes('\n');

        this._writing = true;
        try {
            if (sameLine) {
                // Troca só o trecho [lo, hi), que encosta no cursor.
                const span = applyEdits(cps.slice(lo, hi), sugs.map(s => ({...s, s: s.s - lo, e: s.e - lo})));
                this._im.delete_surrounding(lo - cursor, hi - lo);
                this._im.commit(span);
                console.log(`${TAG} corrigido na linha do cursor app=${this._appName()} edições=${sugs.length}`);
            } else if (cps.length <= MAX_PASTE_CHARS) {
                await this._pasteAll(newText);
                console.log(`${TAG} corrigido por colagem app=${this._appName()} edições=${sugs.length} ` +
                    `linhas=${text.split('\n').length}`);
            } else {
                console.log(`${TAG} texto longo demais para colar (${cps.length} chars)`);
                return;
            }
        } finally {
            await sleep(250);
            this._writing = false;
        }

        // O corrigido continua valendo para o texto novo.
        this._remember(flat(newText), this._result.corrected);
        const now = this._readField();
        this._setResult(now.text ?? newText, this._result.corrected);
        this._afterChange();
    }

    // Seleciona tudo no campo e cola o texto novo; devolve o clipboard antigo.
    async _pasteAll(newText) {
        const cb = St.Clipboard.get_default();
        const old = await new Promise(r => cb.get_text(St.ClipboardType.CLIPBOARD, (_c, t) => r(t)));
        marcarCopiaPropria();
        cb.set_text(St.ClipboardType.CLIPBOARD, newText);
        this._vk ??= Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const key = (kv, down) => this._vk.notify_keyval(GLib.get_monotonic_time(), kv,
            down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
        await sleep(30);
        key(Clutter.KEY_Control_L, true);
        key(Clutter.KEY_a, true);
        key(Clutter.KEY_a, false);
        await sleep(40);
        key(Clutter.KEY_v, true);
        key(Clutter.KEY_v, false);
        key(Clutter.KEY_Control_L, false);
        await sleep(500);
        if (old !== null) {
            marcarCopiaPropria();
            cb.set_text(St.ClipboardType.CLIPBOARD, old);
        }
    }

    _afterChange() {
        const n = this._pending().length;
        this._setState(n ? 'issues' : 'ok');
        if (n) {
            this._openPanel();
            return;
        }
        this._closePanel();
        const field = this._readField();
        if (field.rect && this._usable(field))
            this._placeBadge(field.rect);
    }

    _runCorrector(text) {
        return new Promise((resolve, reject) => {
            let proc;
            try {
                proc = Gio.Subprocess.new([CORRECTOR_CMD],
                    Gio.SubprocessFlags.STDIN_PIPE |
                    Gio.SubprocessFlags.STDOUT_PIPE |
                    Gio.SubprocessFlags.STDERR_PIPE);
            } catch (e) {
                reject(e);
                return;
            }
            const timeoutId = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, CORRECT_TIMEOUT_S, () => {
                proc.force_exit();
                return GLib.SOURCE_REMOVE;
            });
            proc.communicate_utf8_async(text, null, (p, res) => {
                GLib.source_remove(timeoutId);
                try {
                    const [, stdout, stderr] = p.communicate_utf8_finish(res);
                    if (!p.get_successful())
                        throw new Error(`saiu com erro: ${(stderr ?? '').trim().slice(0, 200)}`);
                    resolve((stdout ?? '').replace(/\n+$/, ''));
                } catch (e) {
                    reject(e);
                }
            });
        });
    }
}

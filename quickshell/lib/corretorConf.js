.pragma library

// Mesma lógica do trecho @corretorconf em core.js (Conf.value / Conf.on).

const RESULT_KEYS = [
    "corrigir_ortografia", "corrigir_acentos", "corrigir_pontuacao", "corrigir_maiusculas", "corrigir_girias", "idiomas_corretor",
];

function clampInt(raw, min, max, def) {
    const n = parseInt(String(raw !== undefined && raw !== null ? raw : "").trim(), 10);
    if (!isFinite(n))
        return def;
    return Math.min(max, Math.max(min, n));
}

function pausaMs(Conf) {
    return clampInt(Conf.value("pausa_ms", 500), 150, 3000, 500);
}

function chunkWords(Conf) {
    return clampInt(Conf.value("trecho_palavras", 16), 6, 40, 16);
}

function verificarModo(Conf) {
    if (!Conf.on("verificar_sozinho"))
        return "manual";
    const raw = String(Conf.value("verificar_modo", "") || "").trim().toLowerCase();
    if (!raw)
        return "digitando";
    if (raw === "digitando" || raw === "frase" || raw === "manual")
        return raw;
    return "digitando";
}

function modoAuto(Conf) {
    const m = verificarModo(Conf);
    return m === "digitando" || m === "frase";
}

function chunkFrasePronta(ch, line, isCurrent) {
    if (!isCurrent)
        return true;
    const t = ch.text.replace(/\s+$/, "");
    if (/[.!?…]$/.test(t))
        return true;
    if (ch.e >= line.e)
        return true;
    return false;
}

function appsIgnorados(Conf) {
    return String(Conf.value("apps_ignorados", "") || "").split(",").map(s => s.trim().toLowerCase()).filter(Boolean);
}

function appIgnorado(Conf, appId, title) {
    const list = appsIgnorados(Conf);
    if (!list.length)
        return false;
    const id = String(appId || "").trim().toLowerCase();
    const tit = String(title || "").trim().toLowerCase();
    // Wayland: Compositor.focused() expõe app (app_id / classe Hypr) e title; não há .desktop id separado.
    return list.some(a => a === id || (tit && a === tit));
}

function resultSignature(Conf) {
    const base = RESULT_KEYS.map(k => String(Conf.value(k, ""))).join("\u0001");
    return base + "\u0001" + String(chunkWords(Conf));
}

function seloTamanho(Conf) {
    const raw = String(Conf.value("selo_tamanho", "") || "").trim().toLowerCase();
    if (raw === "compacto" || raw === "grande")
        return raw;
    return "normal";
}

function seloSomeOkMs(Conf) {
    return clampInt(Conf.value("selo_some_ok", 0), 0, 60, 0) * 1000;
}

function badgeLabel(Conf, state, full) {
    if (seloTamanho(Conf) === "compacto") {
        return {compacto: "✎", checking: "…", ok: "✓", issues: "!", error: "⚠"}[state] || "✎";
    }
    return full;
}
// Espelha o bloco @aprovacao do core.js (mantenha igual; o teste Node valida o original).

.pragma library

var CHAT_PERGUNTAR_TIMEOUT = 480;
var CHAT_APPROVE_GUARD_MS = 600;
var CHAT_APROVACAO_CANCEL_TIMEOUT = 5;

function parseAprovar(raw) {
    if (raw == null || typeof raw !== "object")
        return null;
    var id = typeof raw.id === "string" ? raw.id.trim() : "";
    var titulo = typeof raw.titulo === "string" ? raw.titulo : "";
    var detalhe = typeof raw.detalhe === "string" ? raw.detalhe : "";
    var tipo = typeof raw.tipo === "string" ? raw.tipo : "permissao";
    var opcoes = Array.isArray(raw.opcoes)
        ? raw.opcoes.map(function (o) {
            return o && typeof o === "object"
                ? {id: typeof o.id === "string" ? o.id : "", rotulo: typeof o.rotulo === "string" ? o.rotulo : ""}
                : null;
        }).filter(function (o) { return o && o.id; })
        : [];
    if (!opcoes.length)
        opcoes = [{id: "negar", rotulo: "Negar"}];
    if (!id && !titulo && !detalhe)
        return null;
    return {id: id || "sem-id", tipo: tipo, titulo: titulo || "Permissão necessária", detalhe: detalhe, opcoes: opcoes};
}

function bodyPerguntar(pergunta, historico, confirmado, anexos, aprovacao, conversa) {
    var body = {
        pergunta: pergunta,
        historico: historico,
        confirmado: confirmado == null ? null : confirmado,
        anexos: anexos || [],
        aprovacao: aprovacao == null ? null : aprovacao,
    };
    if (conversa)
        body.conversa = conversa;
    return body;
}

function bodyAprovacaoCancelar(id) {
    return bodyPerguntar("", [], null, [], {id: id, decisao: "cancelar"});
}

function approveEnterAllowed(nowMs, answeredAt, guardMs) {
    if (guardMs === undefined)
        guardMs = CHAT_APPROVE_GUARD_MS;
    if (answeredAt == null || !isFinite(answeredAt))
        return false;
    return nowMs - answeredAt >= guardMs;
}

function approveOpcaoNegar(m) {
    var ops = m && m.approve && m.approve.opcoes ? m.approve.opcoes : [];
    for (var i = 0; i < ops.length; i++)
        if (ops[i] && ops[i].id === "negar")
            return ops[i];
    return null;
}

function approveStateLabel(state) {
    if (state === "permitir")
        return "Permitido.";
    if (state === "sessao")
        return "Permitido nesta conversa.";
    if (state === "negar")
        return "Negado.";
    if (state === "cancelado")
        return "Cancelado.";
    if (state === "no")
        return "Não respondido.";
    return "";
}

function approveOffersButtons(m) {
    return !!(m && m.approve && !m.approveState);
}

function convMsgAprovacao(m) {
    if (!m || typeof m !== "object")
        return m;
    var approve = m.approve ? (parseAprovar(m.approve) || m.approve) : undefined;
    var approveState = m.approveState;
    if (approve && approveState == null)
        approveState = "no";
    var out = {};
    for (var k in m)
        if (Object.prototype.hasOwnProperty.call(m, k))
            out[k] = m[k];
    if (approve !== undefined)
        out.approve = approve;
    out.approveState = approveState;
    return out;
}

function saveFieldsAprovacao(m) {
    return {
        approve: m.approve,
        approveState: m.approveState || (m.approve ? "no" : undefined),
    };
}
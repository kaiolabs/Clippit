// Arquivos que um passo da IA gerou ou mexeu: miniatura para imagem, atalho para o resto.
// Espelha os helpers do bloco @passos do core.js (mantenha igual; o teste Node compara os dois).

.pragma library

var MAX_POR_PASSO = 6;
var MINI_MAX_L = 560;
var MINI_MAX_A = 340;
// A imagem é decodificada em até o dobro da caixa da miniatura (nítida em tela 2x) e nunca maior: o Qt só encolhe
// imagem raster que passa disso, e isso limita a memória de uma imagem enorme.
var DECODIFICAR_L = 2 * MINI_MAX_L;
var DECODIFICAR_A = 2 * MINI_MAX_A;

function arquivosValidos(passo) {
    var lista = passo && passo.arquivos;
    if (!Array.isArray(lista))
        return [];
    var vistos = {};
    var saida = [];
    for (var i = 0; i < lista.length && saida.length < MAX_POR_PASSO; i++) {
        var a = lista[i];
        var caminho = a && typeof a.caminho === "string" ? a.caminho.trim() : "";
        if (caminho.charAt(0) !== "/" || vistos[caminho])
            continue;
        vistos[caminho] = true;
        saida.push({
            caminho: caminho,
            nome: (typeof a.nome === "string" && a.nome.trim()) || caminho.slice(caminho.lastIndexOf("/") + 1),
            tipo: a.tipo === "imagem" ? "imagem" : "arquivo",
            acao: typeof a.acao === "string" ? a.acao : ""
        });
    }
    return saida;
}

function imagensDaResposta(msg) {
    var passos = msg && Array.isArray(msg.steps) ? msg.steps : [];
    var vistos = {};
    var saida = [];
    for (var i = 0; i < passos.length; i++) {
        var arquivos = arquivosValidos(passos[i]);
        for (var j = 0; j < arquivos.length; j++) {
            if (arquivos[j].tipo === "imagem" && !vistos[arquivos[j].caminho]) {
                vistos[arquivos[j].caminho] = true;
                saida.push(arquivos[j]);
            }
        }
    }
    return saida;
}

function rotuloDoArquivo(arquivo) {
    return arquivo.acao ? arquivo.nome + " · " + arquivo.acao : arquivo.nome;
}

// A caixa da miniatura enquanto o tamanho real não é conhecido (a rolagem não pula quando a imagem carrega).
function miniaturaProvisoria() {
    return {largura: MINI_MAX_L, altura: Math.round(MINI_MAX_L * 9 / 16)};
}

// Cabe no teto sem esticar: nunca passa do tamanho natural da imagem.
function tamanhoMiniatura(largura, altura) {
    largura = Number(largura);
    altura = Number(altura);
    if (!(largura > 0 && altura > 0))
        return miniaturaProvisoria();
    var escala = Math.min(1, MINI_MAX_L / largura, MINI_MAX_A / altura);
    return {largura: Math.max(1, Math.round(largura * escala)), altura: Math.max(1, Math.round(altura * escala))};
}

// file:// com cada trecho codificado (espaço, #, ?, %, aspas, parênteses): vale para Image.source, xdg-open e CSS.
function urlDoArquivo(caminho) {
    var trechos = String(caminho).split("/").filter(function (t) { return t.length; });
    return "file:///" + trechos.map(function (t) {
        return encodeURIComponent(t).replace(/[!'()*]/g, function (c) {
            return "%" + c.charCodeAt(0).toString(16).toUpperCase();
        });
    }).join("/");
}

function pastaDe(caminho) {
    return String(caminho).replace(/\/[^/]*$/, "") || "/";
}

function mimePorCaminho(caminho) {
    var tipos = {png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp", gif: "image/gif",
                 bmp: "image/bmp", svg: "image/svg+xml"};
    var ext = String(caminho).split(".").pop().toLowerCase();
    return tipos.hasOwnProperty(ext) ? tipos[ext] : "";
}

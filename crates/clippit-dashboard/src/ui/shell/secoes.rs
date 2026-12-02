//! A tabela de navegação: as seções da barra lateral e as subpáginas que abrem por cima delas.
//!
//! É o único lugar que diz "esta tela fica aqui, com este nome e este ícone". Cada página só sabe se montar.

use crate::ui::kit::Destino;
use crate::ui::{
    agentes_externos, assistente, cofre, documentos, escrita, funcionalidades, general, hotkeys,
    ia, lancador, modelos, privacy, provedores, regras, teclas_fixas,
};
use rust_i18n::t;

/// Uma entrada da barra lateral.
pub struct Secao {
    pub destino: Destino,
    pub icone: &'static str,
    pub titulo: fn() -> String,
    pub raiz: fn() -> gtk::Widget,
}

/// Uma tela que abre por cima de uma seção, com o botão de voltar.
pub struct SubPagina {
    pub destino: Destino,
    pub secao: Destino,
    pub titulo: fn() -> String,
    pub construir: fn() -> gtk::Widget,
}

pub fn secoes() -> Vec<Secao> {
    vec![
        Secao {
            destino: Destino::Geral,
            icone: "preferences-system-symbolic",
            titulo: || t!("dash.nav.geral").to_string(),
            raiz: general::create_page,
        },
        Secao {
            destino: Destino::Atalhos,
            icone: "input-keyboard-symbolic",
            titulo: || t!("dash.nav.atalhos").to_string(),
            raiz: hotkeys::create_page,
        },
        Secao {
            destino: Destino::Privacidade,
            icone: "security-high-symbolic",
            titulo: || t!("dash.nav.privacidade").to_string(),
            raiz: privacy::create_page,
        },
        Secao {
            destino: Destino::Escrita,
            icone: "tools-check-spelling-symbolic",
            titulo: || t!("dash.nav.escrita").to_string(),
            raiz: escrita::create_page,
        },
        Secao {
            destino: Destino::Ia,
            icone: "starred-symbolic",
            titulo: || t!("dash.nav.ia").to_string(),
            raiz: ia::create_page,
        },
        Secao {
            destino: Destino::Lancador,
            icone: "view-app-grid-symbolic",
            titulo: || t!("dash.nav.lancador").to_string(),
            raiz: lancador::create_page,
        },
    ]
}

pub fn subpaginas() -> Vec<SubPagina> {
    vec![
        SubPagina {
            destino: Destino::AtalhosLancador,
            secao: Destino::Atalhos,
            titulo: || t!("dash.nav.atalhos_lancador").to_string(),
            construir: hotkeys::create_page_lancador,
        },
        SubPagina {
            destino: Destino::AtalhosFixas,
            secao: Destino::Atalhos,
            titulo: || t!("dash.nav.atalhos_fixas").to_string(),
            construir: teclas_fixas::create_page,
        },
        SubPagina {
            destino: Destino::PrivacidadeRegras,
            secao: Destino::Privacidade,
            titulo: || t!("dash.nav.regras").to_string(),
            construir: regras::create_page,
        },
        SubPagina {
            destino: Destino::PrivacidadeCofre,
            secao: Destino::Privacidade,
            titulo: || t!("dash.nav.cofre").to_string(),
            construir: cofre::create_page,
        },
        SubPagina {
            destino: Destino::PrivacidadeApps,
            secao: Destino::Privacidade,
            titulo: || t!("dash.nav.privacidade_apps").to_string(),
            construir: privacy::create_page_apps,
        },
        SubPagina {
            destino: Destino::EscritaSelo,
            secao: Destino::Escrita,
            titulo: || t!("dash.nav.escrita_selo").to_string(),
            construir: escrita::selo::create_page,
        },
        SubPagina {
            destino: Destino::EscritaApps,
            secao: Destino::Escrita,
            titulo: || t!("dash.nav.escrita_apps").to_string(),
            construir: escrita::apps::create_page,
        },
        SubPagina {
            destino: Destino::EscritaDesempenho,
            secao: Destino::Escrita,
            titulo: || t!("dash.nav.escrita_desempenho").to_string(),
            construir: escrita::desempenho::create_page,
        },
        SubPagina {
            destino: Destino::EscritaQualidade,
            secao: Destino::Escrita,
            titulo: || t!("dash.nav.escrita_qualidade").to_string(),
            construir: escrita::qualidade::create_page,
        },
        SubPagina {
            destino: Destino::IaModelos,
            secao: Destino::Ia,
            titulo: || t!("dash.nav.modelos").to_string(),
            construir: modelos::create_page,
        },
        SubPagina {
            destino: Destino::IaNuvem,
            secao: Destino::Ia,
            titulo: || t!("dash.nav.nuvem").to_string(),
            construir: provedores::create_page,
        },
        SubPagina {
            destino: Destino::IaAssistente,
            secao: Destino::Ia,
            titulo: || t!("dash.nav.assistente").to_string(),
            construir: assistente::create_page,
        },
        SubPagina {
            destino: Destino::IaDocumentos,
            secao: Destino::Ia,
            titulo: || t!("dash.nav.documentos").to_string(),
            construir: documentos::create_page,
        },
        SubPagina {
            destino: Destino::IaAgentes,
            secao: Destino::Ia,
            titulo: || t!("dash.nav.agentes").to_string(),
            construir: agentes_externos::create_page,
        },
        SubPagina {
            destino: Destino::LancadorGuia,
            secao: Destino::Lancador,
            titulo: || t!("dash.nav.guia").to_string(),
            construir: funcionalidades::create_page,
        },
    ]
}

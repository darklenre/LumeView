//! The keyboard shortcuts dialog (F1).

use super::Outcome;
use crate::{dialog_art, i18n::t, icons, platform, shortcuts};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

/// Lists the shortcuts with the kitten artwork overlaid beside the Page Down row.
pub(super) fn show(ui: &mut egui::Ui, shortcuts_art: Option<&egui::TextureHandle>) -> Outcome {
    ui.set_width(650.0);
    egui::ScrollArea::vertical().max_height(500.0).show(ui,|ui|{
        ui.label(format!("LumeView {}",env!("CARGO_PKG_VERSION")));ui.separator();
        let mut art_bounds=None;
        for(k,v)in [
            ("← / →","Imagem anterior / próxima; com seleção, mover recorte"),("↑ / ↓","Mover imagem verticalmente; com seleção, mover recorte"),
            ("Espaço / Backspace","Próxima / anterior"),("Page Down / Page Up","Rolar para baixo / cima; novo pressionamento no limite muda a imagem"),("Ctrl + navegação","Pular 5 imagens"),
            ("Ctrl + 0–9","Avançar N (0 = 10); Shift inverte"),("Ctrl+Home / Ctrl+End","Primeira / última imagem"),
            ("+ ou = / −","Ampliar / reduzir"),("1–7","Modos de ajuste, conforme menu Exibir"),("Enter / F","Tela cheia / janela"),("Duplo clique esquerdo","Tela cheia / janela"),("T","Mostrar / ocultar título da arte (tela cheia)"),
            ("Esc","Cancelar seleção, sair da tela cheia ou fechar"),("F2 / F6","Renomear, incluindo extensão"),("F5","Recarregar imagem e pasta"),
            ("F7 / F8","Mover / copiar arquivo"),("Del / Shift+Del","Lixeira / exclusão permanente, com confirmação"),("F11","Ocultar / mostrar cursor em tela cheia"),
            ("B / H / J / S / I","Pintura: pincel / mão / correção localizada / carimbo / conta-gotas"),
            ("M ou V / C / G / T","Pintura: selecionar e mover / recortar / balde de tinta / texto"),
            ("U / Shift+U","Pintura: última forma / alternar entre formas"),
            ("Shift+J","Pintura: alternar correção localizada / remover"),
            ("R","Girar exibição 90° à direita"),("L","Girar exibição 90° à esquerda"),("F12","Painel de pintura"),("I","Informações da imagem"),("P","Preferências"),("C","Alternar zoom entre centro e canto superior esquerdo"),("E","Exportar JPEG"),("W","Exportar WebP"),("Q","Exportar PNG"),("X","Exportar JPEG XL"),("Ctrl+P","Imprimir"),("Ctrl+O","Abrir imagem"),("Ctrl+S","Salvar imagem"),("Ctrl+A","Selecionar / desselecionar tudo"),
            ("Enter / Ctrl+Y","Aplicar recorte selecionado"),("Ctrl+Shift+L","Iniciar recorte JPEG sem perdas"),("Ctrl + setas","Redimensionar seleção proporcionalmente"),
            ("Shift + setas","Mover seleção em passos maiores"),("Alt + setas","Alterar largura / altura da seleção"),
            ("Ctrl+Z / Ctrl+J","Desfazer / refazer edições"),("Ctrl+C / Ctrl+Insert","Copiar imagem ou seleção"),("Ctrl+V","Colar como nova imagem"),
            ("Alt + arrastar botão direito","Ajustar tamanho: pincel, carimbo e correção localizada; dureza: somente pincel"),
            ("Ctrl+H","Tamanho original"),("Ctrl+G","Escala de cinza"),("Ctrl+R","Redimensionar"),("Ctrl+F","Procurar na pasta"),
            ("Ctrl+M","Imagem aleatória"),("Ctrl+N","Abrir em outra janela"),("Ctrl+W","Iniciar / parar apresentação"),
            ("F9","Pausar / continuar apresentação"),
            ("Pause (Windows)","Pausar apresentação; outra tecla continua"),
        ].into_iter().filter(|(k,_)|platform::PAUSE_KEY_AVAILABLE||*k!="Pause (Windows)"){
            ui.horizontal_wrapped(|ui|{icons::shortcut(ui,&shortcuts::current_label(&t(k)));ui.label(t(v));});
            if k=="Page Down / Page Up" {
                art_bounds=Some(Rect::from_min_size(
                    Pos2::new(ui.max_rect().right()-dialog_art::DISPLAY_SIZE,ui.cursor().top()),
                    Vec2::splat(dialog_art::DISPLAY_SIZE)));
            }
        }
        ui.separator();ui.label(t("Edições comuns ficam em memória até exportar. Navegar descarta essas edições. Recorte JPEG sem perdas salva uma cópia com sufixo _crop, _crop1, _crop2, preservando o original. JPEG com orientação EXIF diferente de 1 usa recorte comum nesta versão."));
        ui.label(t("Imagens animadas e multipáginas: apenas o primeiro quadro. Sem OCR, miniaturas, impressão, captura de tela, filtros 8BF ou edição IPTC nesta versão."));
        if let (Some(texture),Some(bounds))=(&shortcuts_art,art_bounds) {
            // Overlay within the scrolling content; do not push shortcut rows down.
            ui.painter().image(texture.id(),bounds,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.0,1.0)),Color32::WHITE);
        }
    });
    Outcome::Keep
}

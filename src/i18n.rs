use std::cell::Cell;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Language {
    #[default]
    Portuguese,
    English,
    Spanish,
    French,
    Italian,
}

thread_local! { static LANGUAGE: Cell<Language> = const { Cell::new(Language::Portuguese) }; }
pub fn set_language(language: Language) {
    LANGUAGE.set(language);
}

fn language_for_locale(locale: &str) -> Language {
    match locale.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase().as_str() {
        "pt" => Language::Portuguese,
        "es" => Language::Spanish,
        "fr" => Language::French,
        "it" => Language::Italian,
        _ => Language::English,
    }
}

/// Local OS setting only: no network or telemetry. Saved preferences take precedence.
pub fn system_language() -> Language {
    crate::platform::system_locale().map(|locale| language_for_locale(&locale)).unwrap_or(Language::English)
}

#[cfg(test)]
mod locale_tests {
    use super::*;
    #[test]
    fn regional_languages_and_fallback() {
        assert!(language_for_locale("pt-BR") == Language::Portuguese);
        assert!(language_for_locale("pt-PT") == Language::Portuguese);
        assert!(language_for_locale("es-MX") == Language::Spanish);
        assert!(language_for_locale("fr-CA") == Language::French);
        assert!(language_for_locale("en-US") == Language::English);
        assert!(language_for_locale("ja-JP") == Language::English);
        assert!(language_for_locale("it_IT.UTF-8") == Language::Italian);
        assert!(language_for_locale("it-CH") == Language::Italian);
        assert!(language_for_locale("pt_BR.UTF-8") == Language::Portuguese);
        assert!(language_for_locale("fr_FR@euro") == Language::French);
    }
}

pub fn t(text: &str) -> String {
    let text = text.trim_end_matches("...").trim_end_matches('…');
    let language = LANGUAGE.get();
    if language == Language::Portuguese {
        return text.to_owned();
    }
    let value = english(text);
    if language == Language::English {
        return value;
    }
    static TRANSLATIONS: std::sync::OnceLock<std::collections::HashMap<String, [String; 3]>> =
        std::sync::OnceLock::new();
    let translations = TRANSLATIONS
        .get_or_init(|| serde_json::from_str(include_str!("translations.json")).expect("Valid translations"));
    // translations.json maps each English text to [Spanish, French, Italian].
    let index = match language {
        Language::Spanish => 0,
        Language::French => 1,
        _ => 2,
    };
    let translate = |key: &str| translations.get(key).map(|v| v[index].as_str());
    if let Some(translated) = translate(&value) {
        return translated.to_owned();
    }
    if let Some(rest) = value.strip_prefix("Export ") {
        return format!(
            "{} {}",
            translate("Export").unwrap(),
            rest.replace("Qlt", translate("Qlt").unwrap())
                .replace("lossless", translate("lossless").unwrap())
        );
    }
    if let Some(rest) = value.strip_prefix("Selection saved: ") {
        return format!("{}: {rest}", translate("Selection saved").unwrap());
    }
    if let Some(rest) = value.strip_prefix("Manual zoom") {
        return format!("{}{rest}", translate("Manual zoom").unwrap());
    }
    value.replace(
        " · lossless JPEG · aspect ratio ",
        match language {
            Language::Spanish => " · JPEG sin pérdidas · proporción ",
            Language::French => " · JPEG sans perte · rapport ",
            _ => " · JPEG senza perdita · proporzioni ",
        },
    )
}

fn english(text: &str) -> String {
    let text = text.trim_end_matches("...").trim_end_matches('…');
    let pairs = [
        ("Cor", "Color"),
        ("Espessura", "Thickness"),
        ("Contorno", "Outline"),
        ("Preenchimento", "Fill"),
        ("Opções da ferramenta", "Tool options"),
        ("Pintura: pincel / mão / correção localizada / carimbo / conta-gotas", "Paint: brush / hand / spot healing / clone stamp / eyedropper"),
        ("Pintura: selecionar e mover / recortar / balde de tinta / texto", "Paint: select and move / crop / paint bucket / text"),
        ("Pintura: última forma / alternar entre formas", "Paint: last shape / cycle shapes"),
        ("Mão", "Hand"),
        ("Alt + arrastar botão direito", "Alt + right-drag"),
        ("Ajustar tamanho: pincel, carimbo e correção localizada; dureza: somente pincel", "Adjust size: brush, clone stamp and spot healing; hardness: brush only"),
        ("Negativo", "Negative"),
        ("Brilho e contraste", "Brightness and contrast"),
        ("Brilho", "Brightness"),
        ("Contraste", "Contrast"),
        ("Saturação", "Saturation"),
        ("Tons quentes ou frios", "Warm or cool tones"),
        ("Temperatura", "Temperature"),
        ("Negativo: frio · Positivo: quente", "Negative: cool · Positive: warm"),
        ("Posterizar", "Posterize"),
        ("Níveis por canal", "Levels per channel"),

        ("Efeitos", "Effects"),
        ("Preto e branco", "Black and white"),
        ("Sépia", "Sepia"),
        ("Texto", "Text"),
        ("Digite o texto", "Type your text"),
        ("Escolher fonte", "Choose font"),
        ("Não foi possível carregar a fonte.", "Could not load the font."),
        ("Escolha um arquivo de fonte.", "Choose a font file."),
        ("O texto é grande demais. Reduza o tamanho ou divida em linhas.", "The text is too large. Reduce its size or split it into lines."),

        ("Linha", "Line"),
        ("Selecionar e mover", "Select and move"),
        ("Qualidade JPEG / WebP", "JPEG / WebP quality"),
        ("Carimbo", "Clone stamp"),
        ("Alt+clique define a origem do carimbo.", "Alt+click sets the clone source."),
        ("Painel de pintura", "Paint dialog"),
        ("Conta-gotas", "Eyedropper"),
        ("Copiar código hexadecimal", "Copy hexadecimal color code"),
        ("Seta", "Arrow"),
        ("Edição", "Editing"),
        ("Pincel", "Brush"),
        ("Balde de tinta", "Paint bucket"),
        ("Correção localizada", "Spot healing"),
        ("Remover", "Remove"),
        ("Pintura: alternar correção localizada / remover", "Paint: cycle spot healing / remove"),
        ("Use a ferramenta Remover em uma área menor.", "Use the Remove tool on a smaller area."),
        ("Marque uma área menor e deixe pixels do fundo ao redor.", "Mark a smaller area and leave background pixels around it."),
        ("Retângulo", "Rectangle"),
        ("Elipse", "Ellipse"),
        ("Tamanho (pixels da imagem)", "Size (image pixels)"),
        ("Dureza", "Hardness"),
        ("Tolerância", "Tolerance"),
        ("Preencher forma", "Fill shape"),
        ("Shift: quadrado ou círculo", "Shift: square or circle"),
        ("Ctrl+Z desfaz · Ctrl+J refaz", "Ctrl+Z undo · Ctrl+J redo"),
        ("Use a correção localizada em uma área menor.", "Use spot healing on a smaller area."),

        ("Transparência do fundo do texto", "Text background transparency"),
        ("Barra de título", "Title bar"),
        ("Girar exibição", "Rotate view"),
        ("Girar exibição 90° à direita", "Rotate view 90° clockwise"),
        ("Girar exibição 90° à esquerda", "Rotate view 90° counterclockwise"),
        ("Restaurar orientação da exibição", "Reset view orientation"),
        ("Iniciar zoom no canto superior esquerdo (C)", "Start zoom at the top-left corner (C)"),
        ("Alternar zoom entre centro e canto superior esquerdo", "Toggle zoom between center and top-left corner"),
        ("Zoom: canto superior esquerdo", "Zoom: top-left corner"),
        ("Zoom: centro", "Zoom: center"),
        ("Formatos adicionais (ImageMagick)", "Additional formats (ImageMagick)"),
        ("Não foi possível abrir o ICO. O arquivo está inválido ou corrompido.", "Could not open the ICO. The file is invalid or corrupted."),
        ("O arquivo ICO mudou no disco. Use F5 para reabrir.", "The ICO file has changed on disk. Press F5 to reopen it."),
        ("Rolar para baixo / cima; novo pressionamento no limite muda a imagem", "Scroll down / up; press again at the edge to change image"),
        ("Ir para imagem", "Go to image"),
        ("Número da imagem", "Image number"),
        ("Ir", "Go"),
        ("Mantém o formato original e salva cópias na pasta de saída.", "Keeps the original format and saves copies to the output folder."),
        ("Converter imagens", "Convert images"),
        ("Pixels", "Pixels"),
        ("Porcentagem", "Percentage"),
        ("50% reduz largura e altura pela metade.", "50% halves both width and height."),
        ("Renomear em lote", "Batch rename"),
        ("Nome base", "Base name"),
        ("Número de dígitos", "Number of digits"),
        ("Número inicial", "Starting number"),
        ("A numeração será aplicada aos arquivos exportados; originais preservados.", "Numbering applies to exported files; originals are preserved."),
        ("Sem conversão, renomeia os arquivos originais na própria pasta e mantém a extensão.", "Without conversion, renames original files in their own folder and keeps their extensions."),
        ("Executar lote", "Run batch"),
        ("Nome ou numeração inválidos.", "Invalid name or numbering."),
        ("Porcentagem inválida.", "Invalid percentage."),
        ("Pausar animação GIF", "Pause GIF animation"),
        ("Redimensionar em lote", "Batch resize"),
        ("Com proporção mantida, as dimensões são os limites da imagem final.", "With aspect ratio preserved, dimensions bound the output image."),
        ("Atalhos personalizáveis", "Custom shortcuts"),
        ("Digite a tecla ou combinação, por exemplo Alt+K ou Ctrl+Shift+R.", "Type a key or combination, such as Alt+K or Ctrl+Shift+R."),
        ("Navegação, área de transferência, Esc e Enter mantêm os atalhos padrão.", "Navigation, clipboard, Esc and Enter keep standard shortcuts."),
        ("Atalho inválido, reservado ou repetido. Os padrões serão usados até corrigir.", "Invalid, reserved or duplicate shortcut. Defaults apply until corrected."),
        ("Restaurar atalhos padrão", "Restore default shortcuts"),
        ("GIF grande demais.", "GIF exceeds the animation memory or frame limit."),
        ("GIF sem quadros.", "GIF contains no frames."),
        ("Imagens animadas e multipáginas: apenas o primeiro quadro. Sem OCR, miniaturas, impressão, captura de tela, filtros 8BF ou edição IPTC nesta versão.", "GIF animation is supported. Other multipage images display the first page. OCR, thumbnails, screen capture, 8BF filters and IPTC editing are not available."),
        ("Transformar", "Transform"),
        ("Adicionar imagem aberta", "Add open image"),
        // Noun ("the opened image"); "Open image" is the verb (Abrir imagem) in translations.json.
        ("Imagem aberta", "Opened image"),
        ("Mover para cima", "Move up"),
        ("Mover para baixo", "Move down"),
        ("Criar panorama", "Create panorama"),
        ("Adicionar imagens", "Add images"),
        ("A ordem abaixo define a sequência das imagens.", "The order below defines the image sequence."),
        ("Remover da lista", "Remove from list"),
        ("Horizontal", "Horizontal"),
        ("Vertical", "Vertical"),
        ("Espaçamento (px)", "Gap (px)"),
        ("Cor do espaçamento e fundo", "Gap and background color"),
        ("Mantém o tamanho original e centraliza imagens de tamanhos diferentes.", "Keeps original sizes and centers images of different sizes."),
        ("O panorama abre como nova imagem. Use Salvar para gravar.", "The panorama opens as a new image. Use Save to write it to disk."),
        ("Selecione pelo menos duas imagens.", "Select at least two images."),
        ("Panorama grande demais.", "The panorama is too large (512 MiB memory limit)."),
        ("Falha na verificação de integridade da página (CRC). Provavelmente há um erro ou corrupção no arquivo ZIP/CBZ. Teste o arquivo com o 7-Zip ou obtenha uma nova cópia.", "Page integrity check failed (CRC). The ZIP/CBZ archive probably contains an error or corrupted data. Test the archive with 7-Zip or obtain a new copy."),
        ("Não foi possível abrir o CBZ. O arquivo está corrompido ou não é um arquivo ZIP válido.", "Could not open the CBZ. The file is corrupted or is not a valid ZIP archive."),
        ("Não foi possível ler as páginas do CBZ. O arquivo pode estar corrompido ou protegido por senha.", "Could not read the CBZ pages. The file may be corrupted or password-protected."),
        ("O quadrinho não contém imagens compatíveis.", "The comic contains no supported images."),
        ("O quadrinho mudou no disco. Use F5 para reabrir.", "The comic file has changed on disk. Press F5 to reopen it."),
        ("Página grande demais.", "The page is too large."),

        ("Formato", "Format"),
        ("Salvar imagem", "Save image"),
        ("PNG preserva a imagem sem perdas; não usa qualidade percentual.", "PNG preserves the image losslessly; percentage quality does not apply."),

        ("Duplo clique esquerdo", "Left double-click"),
        ("Atalhos", "Shortcuts"),
        ("Fim da pasta", "End of folder"),
        ("Você chegou à última imagem desta pasta.", "You have reached the last image in this folder."),
        ("Deseja voltar à primeira imagem ou abrir outra imagem?", "Return to the first image or open another image?"),
        ("Reiniciar", "Restart"),
        ("Abrir outra imagem", "Open another image"),
        ("Reiniciar automaticamente ao chegar ao fim da pasta", "Automatically restart at the end of the folder"),
        ("Tab ou setas: escolher · Enter: confirmar · Esc: cancelar", "Tab or arrows: select · Enter: confirm · Esc: cancel"),

        ("Criado em", "Created"), ("Data de criação do arquivo no sistema", "File creation time on the filesystem"),
        ("Conteúdo de IA copiado.", "AI content copied."),

        ("Barra de ferramentas", "Toolbar"), ("Barra de status", "Status bar"),
        ("Anterior", "Previous"), ("Próxima", "Next"), ("Ajustar", "Fit to window"),
        ("Nenhuma imagem aberta", "No image open"), ("Modificada", "Modified"),

        ("Cancelar", "Cancel"), ("Fechar", "Close"),
        ("Este arquivo será excluído permanentemente.", "This file will be permanently deleted."),
        ("Você poderá restaurar o arquivo pela lixeira.", "You can restore the file from the recycle bin."),
        ("Enter: confirmar opção · Tab: alternar · Esc: cancelar", "Enter: confirm choice · Tab: switch · Esc: cancel"),
        ("Copiar tudo", "Copy all"), ("Metadados copiados.", "Metadata copied."),
        ("Parâmetros de IA", "AI Parameters"),
        ("Salvar WebP com parâmetros de IA (80%)", "Save WebP with AI parameters (80%)"),
        ("Preservar parâmetros de IA (EXIF)", "Preserve AI parameters (EXIF)"),
        ("Salvando imagem", "Saving image"),
        ("A imagem ainda está sendo salva.", "The image is still being saved."),
        ("Fechar agora pode interromper o salvamento e deixar um arquivo temporário.", "Closing now may interrupt saving and leave a temporary file."),
        ("Aguardar", "Wait"),
        ("Fechar mesmo assim", "Close anyway"),
        ("O programa fechará quando o salvamento terminar.", "The app will close when saving finishes."),
        ("Sem perdas (WebP / JPEG XL)", "Lossless (WebP / JPEG XL)"),
        ("Personalizada (digite abaixo)", "Custom (type below)"),
        ("Digite uma qualidade de 1 a 100.", "Enter a quality from 1 to 100."),
        ("A opção sem perdas está disponível para WebP e JPEG XL.", "Lossless mode is available for WebP and JPEG XL."),
        ("Sem perdas", "Lossless"),
        ("Geração por IA · parameters", "AI generation · parameters"),
        ("Geração por IA · prompt", "AI generation · prompt"),
        ("Geração por IA · workflow", "AI generation · workflow"),

        ("Exportar WebP", "Export WebP"),
        ("Salvar no formato original…", "Save in original format…"), ("Salvar no formato original", "Save in original format"),
        ("Informações da imagem…", "Image information…"), ("Informações da imagem", "Image information"),
        ("Substituir o arquivo atual pelas alterações?", "Replace the current file with your changes?"),
        ("O formato real será mantido. Formatos com perdas serão recomprimidos e os metadados serão removidos.", "The actual format will be retained. Lossy formats will be recompressed and metadata will be removed."),
        ("Salvar", "Save"), ("Imagem salva.", "Image saved."),
        ("Fundo quadriculado para transparência", "Checkerboard background for transparency"),
        ("Preservar metadados", "Preserve metadata"),
        ("Os metadados excedem o limite EXIF do JPEG. Escolha outro formato.", "Metadata exceeds the JPEG EXIF limit. Choose another format."),
        ("Dimensões", "Dimensions"), ("Transparência", "Transparency"), ("Arquivo", "File"),
        ("Tamanho", "Size"), ("Formato real", "Actual format"), ("Origem", "Source"),
        ("Documento em memória", "In-memory document"), ("Sim", "Yes"), ("Não", "No"),

        ("Mostrar título da arte (T, somente em tela cheia)", "Show artwork title (T, fullscreen only)"),
        ("Ocultar cursor em tela cheia (F11)", "Hide mouse cursor in fullscreen (F11)"),
        ("Intervalo da apresentação", "Slideshow interval"),
        ("Modo de zoom (1–7)", "Zoom mode (1–7)"),

        ("Tela cheia / Apresentação", "Fullscreen / Slideshow"),
        ("Exportação", "Export"), ("Cor da tela", "Screen color"),
        ("Escolher…", "Choose…"), ("Tamanho do texto", "Text size"),
        ("Posição do texto", "Text position"), ("Alinhamento do texto", "Text alignment"),
        ("Topo", "Top"), ("Meio", "Middle"), ("Embaixo", "Bottom"),
        ("Esquerda", "Left"), ("Centro", "Center"), ("Direita", "Right"),
        ("Mostrar título da arte (somente em tela cheia)", "Show artwork title (fullscreen only)"),
        ("Ocultar cursor em tela cheia", "Hide mouse cursor in fullscreen"),

        ("Selecionar imagem inteira", "Select entire image"),
        ("Sobre", "About"),
        ("Sobre o LumeView", "About LumeView"),
        ("Um visualizador de imagens simples e rápido.", "A simple, fast image viewer."),
        ("Este gatinho se chama Lume.", "This kitten is called Lume."),
        ("Não há uma imagem na área de transferência.", "There is no image on the clipboard."),
        ("Não foi possível acessar a área de transferência.", "Could not access the clipboard."),
        ("Criado por flavw · CC0 1.0", "Created by flavw · CC0 1.0"),
        ("Software open source · CC0 1.0", "Open source software · CC0 1.0"),

        ("Cor do título em tela cheia", "Fullscreen title color"),
        ("Mostrar / ocultar título da arte (tela cheia)", "Show / hide artwork filename (fullscreen)"),
        ("Tamanho original", "Original size"),
        ("Selecionar / desselecionar tudo", "Select / deselect all"),
        ("Imagem anterior / próxima; com seleção, mover recorte", "Previous / next image; with a selection, move it"),
        ("Mover imagem verticalmente; com seleção, mover recorte", "Pan vertically; with a selection, move it"),
        ("Próxima / anterior", "Next / previous"),
        ("Pular 5 imagens", "Jump 5 images"),
        ("Avançar N (0 = 10); Shift inverte", "Advance N images (0 = 10); Shift reverses"),
        ("Primeira / última imagem", "First / last image"),
        ("Ampliar / reduzir", "Zoom in / out"),
        ("Modos de ajuste, conforme menu Exibir", "Fit modes listed in the View menu"),
        ("Cancelar seleção, sair da tela cheia ou fechar", "Cancel selection, exit fullscreen or close"),
        ("Renomear, incluindo extensão", "Rename, including extension"),
        ("Mover / copiar arquivo", "Move / copy file"),
        ("Lixeira / exclusão permanente, com confirmação", "Recycle bin / permanent deletion, with confirmation"),
        ("Ocultar / mostrar cursor em tela cheia", "Hide / show cursor in fullscreen"),
        ("Exportar JPEG / WebP", "Export JPEG / WebP"),
        ("Aplicar recorte selecionado", "Apply selection"),
        ("Iniciar recorte JPEG sem perdas", "Start lossless JPEG selection"),
        ("Redimensionar seleção proporcionalmente", "Resize selection proportionally"),
        ("Mover seleção em passos maiores", "Move selection in larger steps"),
        ("Alterar largura / altura da seleção", "Change selection width / height"),
        ("Desfazer / refazer edições", "Undo / redo edits"),
        ("Copiar imagem ou seleção", "Copy image or selection"),
        ("Procurar na pasta", "Find in folder"),
        ("Abrir em outra janela", "Open in another window"),
        ("Iniciar / parar apresentação", "Start / stop slideshow"),
        ("Pausar apresentação; outra tecla continua", "Pause slideshow; another key resumes"),
        ("Espaço / Backspace", "Space / Backspace"),
        ("Ctrl + navegação", "Ctrl + navigation"),
        ("LumeView 0.7 · Visualizador minimalista em Rust", "LumeView 0.7 · Minimal image viewer in Rust"),
        ("Edições comuns ficam em memória até exportar. Navegar descarta essas ediçōes.", "Edits remain in memory until exported. Navigation discards them."),
        ("Edições comuns ficam em memória até exportar. Navegar descarta essas edições. Recorte JPEG sem perdas salva uma cópia com sufixo _crop, _crop1, _crop2, preservando o original. JPEG com orientação EXIF diferente de 1 usa recorte comum nesta versão.", "Edits remain in memory until exported. Navigation discards them. Lossless JPEG selections save a separate _crop, _crop1, _crop2 file and preserve the original. JPEGs with EXIF orientation other than 1 require a regular selection in this version."),
        ("Imagens animadas e multipáginas: apenas o primeiro quadro. Sem OCR, miniaturas, impressão, captura de tela, filtros 8BF ou edição IPTC nesta versão.", "Animated and multipage images: first frame only. OCR, thumbnails, printing, screen capture, 8BF filters and IPTC editing are not available in this version."),
        ("JPEG/WebP são abertos diretamente. ImageMagick atende formatos adicionais e exportação sob demanda. jpegtran realiza recorte JPEG sem recompressão.", "JPEG/WebP open directly. ImageMagick handles additional formats and export on demand. jpegtran saves JPEG selections without recompression."),
        ("Linux: instale ImageMagick 7 com suporte AVIF/WebP e libjpeg-turbo. Variáveis LUMEVIEW_MAGICK e LUMEVIEW_JPEGTRAN permitem indicar os executáveis.", "Linux: install ImageMagick 7 with AVIF/WebP support and libjpeg-turbo. LUMEVIEW_MAGICK and LUMEVIEW_JPEGTRAN specify alternative executable paths."),
        ("Converte os arquivos originais. Nomes existentes recebem um sufixo numérico.", "Converts original files. Existing names receive a numeric suffix."),
        ("Excluir permanentemente este arquivo?", "Permanently delete this file?"),
        ("Enviar este arquivo à lixeira?", "Move this file to the recycle bin?"),
        ("Arquivo não encontrado.", "File not found."),
        ("Imagem copiada.", "Image copied."),
        ("Exportação concluída.", "Export completed."),
        ("Lote concluído.", "Batch completed."),
        ("Lote cancelado. Arquivos concluídos foram mantidos.", "Batch canceled. Completed files were kept."),
        ("Recorte: Enter ou Ctrl+Y aplica em memória; Esc cancela.", "Selection: Enter or Ctrl+Y applies in memory; Esc cancels."),
        ("Recorte JPEG sem perdas: Enter ou Ctrl+Y salva uma cópia na mesma pasta; Esc cancela.", "Lossless JPEG selection: Enter or Ctrl+Y saves a copy in the same folder; Esc cancels."),
        ("Esta versão exige JPEG com orientação EXIF normal (1) para crop sem perdas. Use o recorte comum.", "Lossless JPEG selections require normal EXIF orientation (1). Use a regular selection."),
        ("O recorte JPEG sem perdas exige a imagem original, sem edições em memória. Recarregue com F5.", "Lossless JPEG selections require the unedited original. Reload with F5."),
        ("O recorte sem perdas está disponível apenas para arquivos JPEG.", "Lossless selections are available only for JPEG files."),
        ("Limite desta versão: 100 megapixels.", "Limit in this version: 100 megapixels."),
        ("Arquivo renomeado. O conteúdo e o formato não foram convertidos.", "File renamed. Its content and format were not converted."),
        ("Já existe um arquivo com esse nome. Nenhum arquivo foi substituído.", "A file with this name already exists. No file was replaced."),
        ("O destino já existe. Nenhum arquivo foi substituído.", "The destination already exists. No file was replaced."),
        ("Copiar para pasta", "Copy to folder"),
        ("Mover para pasta", "Move to folder"),
        ("imagens selecionadas", "images selected"),
        ("proporção", "aspect ratio"),
        ("Cancelar após a imagem atual", "Cancel after the current image"),
        ("Português", "Português"),
        ("English", "English"),
        ("1  Tamanho original (1:1)", "1  Original size (1:1)"),
        (
            "2  Ajustar apenas imagens grandes",
            "2  Fit large images only",
        ),
        ("3  Ajustar todas à janela", "3  Fit all images to window"),
        ("4  Esticar à janela", "4  Stretch to window"),
        ("5  Ajustar largura", "5  Fit width"),
        ("6  Ajustar altura", "6  Fit height"),
        ("7  Ajustar lado menor", "7  Fit shorter side"),
        (
            "Preferências são salvas ao fechar o aplicativo.",
            "Preferences are saved when the app closes.",
        ),
        (
            "Nome completo, incluindo a extensão:",
            "Full filename, including extension:",
        ),
        (
            "Alterar a extensão não converte o formato da imagem.",
            "Changing the extension does not convert the image format.",
        ),
        ("Recorte JPEG sem perdas", "Lossless JPEG selection"),
        (
            "Recortar (última proporção)",
            "Select area (last aspect ratio)",
        ),
        ("Aplicar recorte", "Apply selection"),
        ("Cancelar seleção", "Cancel selection"),
        ("Inverter proporção", "Invert aspect ratio"),
        ("Recarregar imagem e pasta", "Reload image and folder"),
        ("Procurar na pasta", "Find in folder"),
        ("Imagem aleatória", "Random image"),
        ("Iniciar apresentação", "Start slideshow"),
        ("Parar apresentação", "Stop slideshow"),
        ("Sair da tela cheia", "Exit fullscreen"),
        ("Tela cheia / janela", "Fullscreen / window"),
        ("Imagem anterior", "Previous image"),
        ("Próxima imagem", "Next image"),
        ("Modo de zoom", "Zoom mode"),
        ("Fechar programa", "Close app"),
        ("Espelhar horizontalmente", "Flip horizontally"),
        ("Espelhar verticalmente", "Flip vertically"),
        ("Girar 90° à direita", "Rotate 90° clockwise"),
        ("Girar 90° à esquerda", "Rotate 90° counterclockwise"),
        ("Escala de cinza", "Grayscale"),
        ("Redimensionar", "Resize"),
        ("Copiar imagem / seleção", "Copy image / selection"),
        ("Colar como nova imagem", "Paste as new image"),
        ("Exportar", "Export"),
        ("Qld", "Qlt"),
        ("sem perdas", "lossless"),
        ("Converter em lote", "Batch conversion"),
        ("Mover arquivo", "Move file"),
        ("Copiar arquivo", "Copy file"),
        ("Enviar à lixeira", "Move to recycle bin"),
        ("Excluir permanentemente", "Delete permanently"),
        ("Abrir imagem", "Open image"),
        ("Renomear", "Rename"),
        ("Renomear arquivo", "Rename file"),
        ("Alt + setas", "Alt + arrows"),
        ("Ctrl + setas", "Ctrl + arrows"),
        ("Shift + setas", "Shift + arrows"),
        ("Carregando", "Loading"),
        ("Ctrl+O abrir • Ctrl+V colar", "Ctrl+O open • Ctrl+V paste"),
        ("M ou V / C / G / T", "M or V / C / G / T"),
        ("Pausar / continuar apresentação", "Pause / resume slideshow"),
        ("Imagem enviada para a impressora.", "Image sent to the printer."),
        ("A impressão requer o xdg-desktop-portal.", "Printing requires xdg-desktop-portal."),
        ("Excluir arquivo", "Delete file"),
        ("LumeView · Atalhos", "LumeView · Shortcuts"),
        ("Imagens", "Images"),
        ("JPEG/WebP são abertos diretamente. ImageMagick atende formatos adicionais e exportação sob demanda. jpegtran realiza recorte e rotação JPEG sem recompressão.", "JPEG/WebP open directly. ImageMagick handles additional formats and export on demand. jpegtran crops and rotates JPEG without recompression."),
        ("Abrir", "Open"),
        ("Desfazer", "Undo"),
        ("Refazer", "Redo"),
        ("Rotação JPEG sem perdas", "Lossless JPEG rotation"),
        ("Girar 180°", "Rotate 180°"),
        ("Recorte JPEG", "JPEG crop"),
        ("Transparência dos menus", "Menu transparency"),
        ("Alterações não salvas", "Unsaved changes"),
        ("Esta imagem tem alterações não salvas. Deseja descartá-las?", "This image has unsaved changes. Discard them?"),
        ("Descartar alterações", "Discard changes"),
        ("Novo nome:", "New name:"),
        ("Extensão:", "Extension:"),
        ("Neon + preto", "Neon + black"),
        ("Proporção manual", "Custom aspect ratio"),
        ("Proporção largura : altura", "Width : height ratio"),
        ("Inverter", "Swap"),
        ("Cor neon", "Neon color"),
        ("Imprimir", "Print"),
        ("Recortar", "Crop"),
        ("Proporção", "Aspect ratio"),
        ("Sombra suave", "Soft shadow"),
        ("Recortar sem perdas", "Lossless crop"),
        ("Copiar", "Copy"),
        ("Colar", "Paste"),
        ("Arquivo", "File"),
        ("Editar", "Edit"),
        ("Imagem", "Image"),
        ("Opções", "Options"),
        ("Exibir", "View"),
        ("Ajuda", "Help"),
        ("Preferências", "Preferences"),
        ("Aparência", "Appearance"),
        ("Tema", "Theme"),
        ("Idioma", "Language"),
        ("Escuro", "Dark"),
        ("Claro", "Light"),
        ("Sistema", "System"),
        ("Qualidade de exportação", "Export quality"),
        (
            "JPEG e WebP • qualidade padrão",
            "JPEG and WebP • default quality",
        ),
        ("Visualização", "Viewing"),
        ("Apresentação", "Slideshow"),
        ("Intervalo entre imagens", "Time between images"),
        ("segundos", "seconds"),
        ("Modo inicial", "Startup mode"),
        ("Atalhos", "Shortcuts"),
        ("Dependências", "Dependencies"),
        ("Fechar / cancelar", "Close / cancel"),
        ("Largura", "Width"),
        ("Altura", "Height"),
        ("Manter proporção", "Keep aspect ratio"),
        ("Aplicar", "Apply"),
        ("Substituir", "Replace"),
        ("Aviso", "Notice"),
        ("Selecionar imagens", "Select images"),
        (
            "Usar imagens da pasta atual",
            "Use images from current folder",
        ),
        ("Escolher pasta de saída", "Choose output folder"),
        ("Qualidade", "Quality"),
        ("Destino", "Destination"),
        ("Converter", "Convert"),
        ("Parte do nome do arquivo", "Part of filename"),
        ("Livre", "Free"),
        ("Continuar", "Resume"),
        ("Pausar", "Pause"),
        ("Sair", "Exit"),
        ("Ampliar", "Zoom in"),
        ("Reduzir", "Zoom out"),
        ("Processando", "Processing"),
        ("Convertendo", "Converting"),
        ("Zoom manual", "Manual zoom"),
        ("Recorte salvo", "Selection saved"),
        ("Imagem copiada.", "Image copied."),
        ("Novo documento", "Untitled image"),
        (
            "Abra uma imagem ou cole da área de transferência.",
            "Open an image or paste from the clipboard.",
        ),
        (
            "Arraste um arquivo para a janela • Ctrl+O abrir • Ctrl+V colar",
            "Drop a file here • Ctrl+O open • Ctrl+V paste",
        ),
    ];
    if let Some((_, english)) = pairs.iter().find(|(pt, _)| pt.trim_end_matches('…') == text) {
        return english.trim_end_matches('…').to_owned();
    }
    if let Some(label) = text.strip_suffix('…') {
        return format!("{}…", t(label));
    }
    if let Some(rest) = text.strip_prefix("Exportar ") {
        return format!("Export {}", rest.replace("Qld", "Qlt").replace("sem perdas", "lossless"));
    }
    if let Some(rest) = text.strip_prefix("Recorte salvo: ") {
        return format!("Selection saved: {rest}");
    }
    if let Some(rest) = text.strip_prefix("Zoom manual") {
        return format!("Manual zoom{rest}");
    }
    if text.contains(" · JPEG sem perdas · proporção ") {
        return text.replace(" · JPEG sem perdas · proporção ", " · lossless JPEG · aspect ratio ");
    }
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_switch_and_quality_labels() {
        set_language(Language::English);
        assert_eq!(t("Exportar WebP (Qld 80%)…"), "Export WebP (Qlt 80%)");
        assert_eq!(t("5  Ajustar largura"), "5  Fit width");
        set_language(Language::Spanish);
        assert_eq!(t("Arquivo"), "Archivo");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "Exportar WebP (Cal. 80%)");
        assert_eq!(t("Recorte salvo: photo_crop.jpg"), "Recorte guardado: photo_crop.jpg");
        set_language(Language::French);
        assert_eq!(t("Arquivo"), "Fichier");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "Exporter WebP (Qual. 80%)");
        assert_eq!(
            t("Não há uma imagem na área de transferência."),
            "Le presse-papiers ne contient aucune image."
        );
        for language in [Language::Spanish, Language::French] {
            let saved = serde_json::to_string(&language).unwrap();
            assert!(serde_json::from_str::<Language>(&saved).unwrap() == language);
        }
        assert_eq!(t("Excluir arquivo"), "Supprimer le fichier");
        assert_eq!(t("Imagens"), "Images");
        set_language(Language::English);
        for (source, english) in
            [("Renomear arquivo", "Rename file"), ("LumeView · Atalhos", "LumeView · Shortcuts")]
        {
            assert_eq!(t(source), english);
        }
        set_language(Language::Italian);
        assert_eq!(t("Arquivo"), "File");
        assert_eq!(t("Exportar WebP (Qld 80%)"), "Esporta WebP (Qual. 80%)");
        assert_eq!(t("Recorte salvo: photo_crop.jpg"), "Selezione salvata: photo_crop.jpg");
        assert_eq!(t("Não há uma imagem na área de transferência."), "Non ci sono immagini negli appunti.");
        assert_eq!(t("Pausar / continuar apresentação"), "Pausa / riprendi presentazione");
        assert_eq!(t("Shift + setas"), "Maiusc + frecce");
        assert_eq!(t("M ou V / C / G / T"), "M o V / C / G / T");
        assert_eq!(t("Imagem aberta"), "Immagine aperta");
        assert_eq!(t("Abrir imagem"), "Apri immagine");
        let saved = serde_json::to_string(&Language::Italian).unwrap();
        assert!(serde_json::from_str::<Language>(&saved).unwrap() == Language::Italian);
        set_language(Language::Portuguese);
        assert_eq!(t("Arquivo"), "Arquivo");
    }

    /// `tests/fixtures/i18n_golden.json` records the output of `t()` in every language for every
    /// string literal of `src/` and for the run-time forms of the templates.
    #[test]
    fn golden_translations_unchanged() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/i18n_golden.json");
        let golden: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut differences = Vec::new();
        for (source, expected) in &golden {
            set_language(Language::Portuguese);
            assert_eq!(t(source), source.trim_end_matches("...").trim_end_matches('…'));
            for (code, language) in [
                ("en", Language::English),
                ("es", Language::Spanish),
                ("fr", Language::French),
                ("it", Language::Italian),
            ] {
                set_language(language);
                let actual = t(source);
                if actual != expected[code] {
                    differences.push(format!("{code} {source:?}: {actual:?} != {:?}", expected[code]));
                }
            }
        }
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }
}

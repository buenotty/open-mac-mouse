// English is the key; Portuguese is looked up. Anything missing shows in English.
use objc2_foundation::NSLocale;
use std::sync::atomic::{AtomicBool, Ordering};

static PORTUGUESE: AtomicBool = AtomicBool::new(false);

pub fn set_language(choice: &str) {
    let pt = match choice {
        "pt" => true,
        "en" => false,
        _ => NSLocale::preferredLanguages().firstObject().is_some_and(|l| l.to_string().starts_with("pt")),
    };
    PORTUGUESE.store(pt, Ordering::Relaxed);
}

pub fn tr(english: &'static str) -> &'static str {
    if !PORTUGUESE.load(Ordering::Relaxed) {
        return english;
    }
    PT.iter().find(|(en, _)| *en == english).map_or(english, |(_, pt)| pt)
}

const PT: &[(&str, &str)] = &[
    ("Open Settings…", "Abrir Ajustes…"),
    ("Quit Open Mac Mouse", "Encerrar Open Mac Mouse"),
    ("General", "Geral"),
    ("Buttons", "Botões"),
    ("Scrolling", "Rolagem"),
    ("Pointer", "Ponteiro"),
    ("Apps", "Apps"),
    ("About", "Sobre"),
    ("Accessibility Access granted", "Acesso de Acessibilidade concedido"),
    ("Enable Open Mac Mouse", "Ativar Open Mac Mouse"),
    ("Keeps working in the background after you close this window", "Continua funcionando em segundo plano depois de fechar esta janela"),
    ("Locked until Accessibility Access is granted (see the steps above)", "Bloqueado até liberar o acesso de Acessibilidade (veja os passos acima)"),
    ("Open at Login", "Abrir ao iniciar a sessão"),
    ("Show in Menu Bar", "Mostrar na barra de menus"),
    ("Without the icon, open the app again to see this window", "Sem o ícone, abra o app de novo para ver esta janela"),
    ("Check for Updates", "Procurar atualizações"),
    ("Asks GitHub for the latest version when this window opens", "Consulta a versão mais recente no GitHub ao abrir esta janela"),
    ("A new version is available:", "Há uma nova versão disponível:"),
    ("Download", "Baixar"),
    ("Language", "Idioma"),
    ("Automatic", "Automático"),
    ("Accessibility Access is off: the app can't change your mouse yet", "Acesso de Acessibilidade desligado: o app ainda não pode alterar o mouse"),
    ("1. Click the button below, then choose \"Open System Settings\".", "1. Clique no botão abaixo e escolha \"Abrir Ajustes do Sistema\"."),
    ("2. In Privacy & Security > Accessibility, switch Open Mac Mouse on.", "2. Em Privacidade e Segurança > Acessibilidade, ligue o Open Mac Mouse."),
    ("3. Not listed? Click \"+\" under the list and pick the app.", "3. Não está na lista? Clique em \"+\" abaixo dela e escolha o app."),
    ("4. Come back here: this window notices within a second.", "4. Volte aqui: a janela percebe em um segundo."),
    ("Still locked after an update? Remove the app from the list and add it again.", "Continua bloqueado depois de atualizar? Remova o app da lista e adicione de novo."),
    ("Ask macOS for permission", "Pedir permissão ao macOS"),
    ("Open Accessibility Settings", "Abrir Ajustes de Acessibilidade"),
    ("Show this app in Finder", "Mostrar o app no Finder"),
    ("Extra buttons (middle and side buttons)", "Botões extras (do meio e laterais)"),
    ("Add", "Adicionar"),
    ("Remove", "Remover"),
    ("Lock the pointer during click and drag", "Travar o ponteiro ao clicar e arrastar"),
    ("Restore defaults:", "Restaurar padrões:"),
    ("3-button mouse", "Mouse de 3 botões"),
    ("5+ button mouse", "Mouse de 5+ botões"),
    ("Click", "Clicar"),
    ("Double click", "Clique duplo"),
    ("Hold", "Segurar"),
    ("Drag", "Arrastar"),
    ("Scroll", "Rolar"),
    ("Button", "Botão"),
    ("Middle button", "Botão do meio"),
    ("Back", "Voltar"),
    ("Forward", "Avançar"),
    ("Mission Control", "Mission Control"),
    ("Application Windows", "Janelas do app"),
    ("Show Desktop", "Mostrar a Mesa"),
    ("Move Left a Space", "Ir para a mesa à esquerda"),
    ("Move Right a Space", "Ir para a mesa à direita"),
    ("Look Up", "Consultar no dicionário"),
    ("Primary Click", "Clique principal"),
    ("Secondary Click", "Clique secundário"),
    ("Middle Click", "Clique do meio"),
    ("Spaces & Mission Control", "Mesas e Mission Control"),
    ("Scroll & Navigate", "Rolar e navegar"),
    ("Desktop & Apps", "Mesa e Apps"),
    ("Zoom In or Out", "Aumentar ou diminuir zoom"),
    ("Move Between Spaces", "Alternar entre mesas"),
    ("Smoothness", "Suavidade"),
    ("Speed", "Velocidade"),
    ("Off", "Desligado"),
    ("Use system scroll speed", "Usar a velocidade do sistema"),
    ("Reverse Direction", "Inverter direção"),
    ("Trackpad Simulation", "Simular trackpad"),
    ("Sends smooth scrolling as trackpad gestures", "Envia a rolagem suave como gesto de trackpad"),
    ("Scroll Precisely", "Rolagem precisa"),
    ("Keyboard modifiers", "Teclas modificadoras"),
    ("Scroll Horizontally", "Rolar na horizontal"),
    ("Scroll Swiftly", "Rolar rápido"),
    ("Change the pointer speed", "Alterar a velocidade do ponteiro"),
    ("Off: the value from System Settings is used", "Desligado: vale o valor dos Ajustes do Sistema"),
    ("Tracking speed", "Velocidade de rastreamento"),
    ("Turn off acceleration", "Desligar a aceleração"),
    ("Applies to mice only. Quitting the app restores your system value.", "Vale só para mouses. Encerrar o app restaura o valor do sistema."),
    ("Different behaviour while a given app is in front.", "Comportamento diferente enquanto um app está em primeiro plano."),
    ("Add an app that is open", "Adicionar um app aberto"),
    ("No app profiles yet.", "Nenhum perfil de app ainda."),
    ("Version", "Versão"),
    ("Free and open source.", "Gratuito e de código aberto."),
    ("Inspired by Mac Mouse Fix by Noah Nuebling. Not affiliated.", "Inspirado no Mac Mouse Fix, de Noah Nuebling. Sem afiliação."),
];

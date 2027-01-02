//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Elsewhere", Said("De outro lugar")),
    ("installed", Said("instalado")),
    ("Install", Said("Instalar")),
    (
        "Install {n} programs",
        Counted(&[(One, "Instalar {n} programa"), (Other, "Instalar {n} programas")]),
    ),
    ("Where to save the list", Said("Onde salvar a lista")),
    ("Writing the list", Said("Gravando a lista")),
    ("“{file}” is in “{folder}”", Said("“{file}” está em “{folder}”")),
    ("The folder with the list", Said("A pasta com a lista")),
    (
        "There is no list of programs in “{folder}”",
        Said("Não há nenhuma lista de programas em “{folder}”"),
    ),
    (
        "Save the list of your programs, take it to another PC, and install them there from this page.",
        Said("Salve a lista dos seus programas, leve-a para outro computador e instale-os lá por esta página."),
    ),
    ("Save the list…", Said("Salvar a lista…")),
    ("Open a list…", Said("Abrir uma lista…")),
    (
        "Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first",
        Said("Alguns são do Scoop, que não está neste computador. Obtenha-o primeiro em scoop.sh"),
    ),
    ("Program", Said("Programa")),
    ("From", Said("De")),
    ("Asking what is installed", Said("Consultando o que está instalado")),
    ("Find", Said("Encontrar")),
    ("A part of the name", Said("Uma parte do nome")),
    ("Version", Said("Versão")),
    ("{n} of {all} programs", Said("{n} de {all} programas")),
    ("Show more", Said("Mostrar mais")),
    ("Remove…", Said("Remover…")),
    ("Programs of winget.json", Said("Programas do winget.json")),
    ("Programs of Scoop.json", Said("Programas do Scoop.json")),
    (
        "Asking {manager} about “{name}”",
        Said("Perguntando ao {manager} sobre “{name}”"),
    ),
    ("On this PC", Said("Neste computador")),
    ("Folder", Said("Pasta")),
    ("What is new", Said("Novidades")),
    ("Back", Said("Voltar")),
    ("Update", Said("Atualizar")),
    ("Don't skip it any more", Said("Não ignorar mais")),
    ("Skip this one", Said("Ignorar esta versão")),
    ("Remove “{name}”", Said("Remover “{name}”")),
    (
        "Scoop deletes the program's folder. Its settings stay, for the next time you install it.",
        Said("O Scoop exclui a pasta do programa. As configurações ficam, para a próxima vez que você o instalar."),
    ),
    ("Remove its settings, too", Said("Remover também as configurações")),
    (
        "Windows removes it with all that it has saved for itself.",
        Said("O Windows o remove com tudo o que ele salvou para si."),
    ),
    (
        "Its own uninstaller does this, and can ask you something. What it saved often stays.",
        Said("O próprio desinstalador dele faz isso e pode perguntar algo. O que ele salvou costuma ficar."),
    ),
    ("Remove", Said("Remover")),
    ("Looking for “{words}”", Said("Procurando “{words}”")),
    ("Scoop is still looking", Said("O Scoop ainda está procurando")),
    (
        "Nothing was found for “{words}”",
        Said("Nada foi encontrado para “{words}”"),
    ),
    (
        "There are more than these. Another word finds fewer.",
        Said("Há mais do que estes. Outra palavra reduz os resultados."),
    ),
    (
        "Programs worth having. They are free, and so is their code.",
        Said("Programas que vale a pena ter. São gratuitos e de código aberto."),
    ),
    ("What it is for", Said("Para que serve")),
    ("Look for", Said("Procurar")),
    ("A name, or what it is for", Said("Um nome ou para que serve")),
    ("Search", Said("Pesquisar")),
    ("Clear", Said("Limpar")),
    ("Updates", Said("Atualizações")),
    ("Installed", Said("Instalados")),
    ("Get more", Said("Obter mais")),
    ("Take along", Said("Levar junto")),
    ("Programs", Said("Programas")),
    ("Show", Said("Mostrar")),
    ("winget isn't on this PC", Said("O winget não está neste computador")),
    (
        "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        Said("Ele vem com o “App Installer” da [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1)."),
    ),
    (
        "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store",
        Said(
            "Este winget é antigo e corta nomes longos, por isso faltam programas. Atualize o “App Installer” na Microsoft Store",
        ),
    ),
    (
        "The sources of winget have terms. It says nothing before you agree to them",
        Said("As fontes do winget têm termos. Ele não informa nada antes que você os aceite"),
    ),
    ("I agree", Said("Aceito")),
    (
        "Its own installer failed, with the code {code}",
        Said("O próprio instalador dele falhou, com o código {code}"),
    ),
    ("It didn't say why", Said("Ele não disse por quê")),
    (
        "Scoop's lists of programs are old, so newer versions can be missing",
        Said("As listas de programas do Scoop são antigas, então podem faltar versões mais recentes"),
    ),
    (
        "Scoop couldn't look for new lists of programs, so newer versions can be missing",
        Said("O Scoop não conseguiu procurar listas de programas novas, então podem faltar versões mais recentes"),
    ),
    ("{name}: {what}", Said("{name}: {what}")),
    (
        "Scoop doesn't say what it has: {reason}",
        Said("O Scoop não diz o que tem: {reason}"),
    ),
    ("Looking for newer versions", Said("Procurando versões mais recentes")),
    ("Get new lists", Said("Obter listas novas")),
    ("Newest", Said("Mais recente")),
    (
        "Open one to see what is new in it, or to skip it.",
        Said("Abra um para ver o que há de novo nele ou para ignorá-lo."),
    ),
    ("Everything is up to date", Said("Tudo está atualizado")),
    ("Look again", Said("Procurar de novo")),
    (
        "Update {n} programs",
        Counted(&[(One, "Atualizar {n} programa"), (Other, "Atualizar {n} programas")]),
    ),
    ("Update to {version}", Said("Atualizar para {version}")),
    ("Add this bucket to Scoop", Said("Adicionar este bucket ao Scoop")),
    ("All is done", Said("Tudo pronto")),
    ("{done} of {all} are done", Said("{done} de {all} prontos")),
    ("What", Said("O quê")),
    ("State", Said("Estado")),
    ("What came of it", Said("Resultado")),
    ("What was written for {name}", Said("O que foi escrito sobre {name}")),
    (
        "Keep this page open until all is done. Windows can ask for your permission in between.",
        Said("Mantenha esta página aberta até tudo terminar. O Windows pode pedir sua permissão nesse meio-tempo."),
    ),
    ("waits", Said("aguarda")),
    ("under way", Said("em andamento")),
    ("done", Said("pronto")),
    ("failed", Said("falhou")),
    ("not begun", Said("não iniciado")),
    ("Stop after this one", Said("Parar depois deste")),
    (
        "Agree to the terms and try again",
        Said("Aceitar os termos e tentar novamente"),
    ),
    ("Try the rest again", Said("Tentar o restante novamente")),
    ("Newest version", Said("Versão mais recente")),
    ("Publisher", Said("Editor")),
    ("License", Said("Licença")),
    ("Released", Said("Lançado em")),
    ("Home page", Said("Página inicial")),
    ("Help", Said("Ajuda")),
    ("Privacy", Said("Privacidade")),
    ("Newer versions", Said("Versões mais recentes")),
    (
        "The version on this PC isn't known",
        Said("A versão neste computador não é conhecida"),
    ),
    ("These update themselves", Said("Estes se atualizam sozinhos")),
    ("Skipped", Said("Ignorados")),
    (
        "Windows asked for permission, and the answer was no",
        Said("O Windows pediu permissão, e a resposta foi não"),
    ),
    (
        "This winget is too old. Update “App Installer” in the Microsoft Store",
        Said("Este winget é antigo demais. Atualize o “App Installer” na Microsoft Store"),
    ),
    ("It was stopped", Said("Foi interrompido")),
    (
        "It couldn't be downloaded. Look at your connection, then try again",
        Said("Não foi possível baixar. Verifique sua conexão e tente novamente"),
    ),
    ("It has nothing for this PC", Said("Não há nada para este computador")),
    (
        "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
        Said("O que foi baixado não é o que o editor anunciou, então não foi aberto. Tente novamente em alguns dias"),
    ),
    ("winget doesn't know it any more", Said("O winget não o conhece mais")),
    (
        "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”",
        Said(
            "O winget conhece mais de um programa com este nome. Faça isso nas configurações do Windows, em “Aplicativos instalados”",
        ),
    ),
    (
        "It takes an administrator. Do it in a terminal that runs as one",
        Said("É preciso um administrador. Faça isso em um terminal executado como administrador"),
    ),
    (
        "This PC allows no programs from the Microsoft Store",
        Said("Este computador não permite programas da Microsoft Store"),
    ),
    (
        "The Microsoft Store couldn't install it",
        Said("A Microsoft Store não conseguiu instalá-lo"),
    ),
    (
        "Nothing newer fits this PC",
        Said("Não há nada mais recente que sirva neste computador"),
    ),
    (
        "Windows' check for harmful files refused it",
        Said("A verificação de arquivos nocivos do Windows o recusou"),
    ),
    (
        "The download was cut off. Try again",
        Said("O download foi interrompido. Tente novamente"),
    ),
    (
        "It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”",
        Said("Ele não diz como é removido. Faça isso nas configurações do Windows, em “Aplicativos instalados”"),
    ),
    (
        "This PC doesn't allow it. Ask whoever looks after it",
        Said("Este computador não permite isso. Fale com quem cuida dele"),
    ),
    (
        "It has terms that you have to agree to first",
        Said("Ele tem termos que você precisa aceitar primeiro"),
    ),
    (
        "winget can't reach its sources. Look at your connection, then try again",
        Said("O winget não consegue acessar as fontes dele. Verifique sua conexão e tente novamente"),
    ),
    (
        "What there is isn't newer than what is here",
        Said("O que existe não é mais recente do que o que está aqui"),
    ),
    (
        "Nobody knows which version is here",
        Said("Não se sabe qual versão está aqui"),
    ),
    (
        "Its files couldn't be put in their place",
        Said("Não foi possível colocar os arquivos dele no lugar"),
    ),
    (
        "It can't be installed by an administrator. Start Glint as you are, then try again",
        Said("Um administrador não pode instalá-lo. Inicie o Glint normalmente e tente novamente"),
    ),
    (
        "Its files couldn't be removed. Close what uses them, then try again",
        Said("Não foi possível remover os arquivos dele. Feche o que os usa e tente novamente"),
    ),
    ("It is installed already", Said("Já está instalado")),
    (
        "winget was told to keep this version. In a terminal, “winget pin remove” ends that",
        Said("O winget foi instruído a manter esta versão. Em um terminal, “winget pin remove” desfaz isso"),
    ),
    (
        "The Microsoft Store is busy. Try again later",
        Said("A Microsoft Store está ocupada. Tente novamente mais tarde"),
    ),
    (
        "The download was empty. Try again later",
        Said("O download veio vazio. Tente novamente mais tarde"),
    ),
    (
        "The new version installs in another way. Remove the old one first, then install the new one",
        Said("A nova versão é instalada de outro jeito. Remova primeiro a antiga e depois instale a nova"),
    ),
    (
        "It is running. Close it, then try again",
        Said("Ele está em execução. Feche-o e tente novamente"),
    ),
    (
        "Another installation is under way. Try again when that is done",
        Said("Outra instalação está em andamento. Tente novamente quando ela terminar"),
    ),
    (
        "One of its files is in use. Close what uses it, then try again",
        Said("Um dos arquivos dele está em uso. Feche o que o usa e tente novamente"),
    ),
    (
        "It needs another program that isn't here",
        Said("Ele precisa de outro programa que não está aqui"),
    ),
    ("The disk is full", Said("O disco está cheio")),
    (
        "There isn't enough memory. Close a few programs, then try again",
        Said("Não há memória suficiente. Feche alguns programas e tente novamente"),
    ),
    (
        "Its installer needs the internet. Look at your connection, then try again",
        Said("O instalador dele precisa da internet. Verifique sua conexão e tente novamente"),
    ),
    ("Restart Windows to finish it", Said("Reinicie o Windows para concluir")),
    (
        "Restart Windows first, then try again",
        Said("Reinicie o Windows primeiro e tente novamente"),
    ),
    (
        "Windows restarts to finish it",
        Said("O Windows será reiniciado para concluir"),
    ),
    ("It was cancelled", Said("Foi cancelado")),
    (
        "Another version of it is here already",
        Said("Já existe outra versão dele aqui"),
    ),
    (
        "A newer version of it is here already",
        Said("Já existe uma versão mais recente dele aqui"),
    ),
    (
        "Something that it needs couldn't be installed",
        Said("Não foi possível instalar algo de que ele precisa"),
    ),
    (
        "Another program uses it. Close that, then try again",
        Said("Outro programa o está usando. Feche-o e tente novamente"),
    ),
    ("It doesn't run on this Windows", Said("Ele não funciona neste Windows")),
    (
        "It can't be updated. Remove it first, then install it anew",
        Said("Não é possível atualizá-lo. Remova-o primeiro e instale-o de novo"),
    ),
    (
        "It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one",
        Said(
            "Ele foi instalado para todos os usuários, então é preciso um administrador. Faça isso em um terminal executado como administrador",
        ),
    ),
    ("Scoop doesn't know it any more", Said("O Scoop não o conhece mais")),
    (
        "Scoop needs Git for that. Install Git with it first",
        Said("O Scoop precisa do Git para isso. Instale primeiro o Git com ele"),
    ),
    ("It isn't installed any more", Said("Não está mais instalado")),
    ("Web and mail", Said("Web e e-mail")),
    ("Reading and writing", Said("Leitura e escrita")),
    ("Pictures", Said("Imagens")),
    ("Music and video", Said("Música e vídeo")),
    ("Files and disks", Said("Arquivos e discos")),
    ("Passwords and privacy", Said("Senhas e privacidade")),
    ("Windows itself", Said("O próprio Windows")),
    ("Learning and code", Said("Estudo e código")),
    ("Browser", Said("Navegador")),
    ("Mail, calendar and contacts", Said("E-mail, calendário e contatos")),
    (
        "Private messages, with your phone",
        Said("Mensagens privadas, com o seu celular"),
    ),
    (
        "Documents, tables and slides",
        Said("Documentos, planilhas e apresentações"),
    ),
    (
        "Small and fast reader for PDF and e-books",
        Said("Leitor pequeno e rápido de PDF e e-books"),
    ),
    (
        "Library for e-books, which it also converts",
        Said("Biblioteca de e-books, que ele também converte"),
    ),
    ("Notes, on the phone too", Said("Notas, no celular também")),
    (
        "Text editor for code and very long files",
        Said("Editor de texto para código e arquivos muito longos"),
    ),
    ("Edits photos and other pictures", Said("Edita fotos e outras imagens")),
    ("Develops raw photos", Said("Revela fotos RAW")),
    ("Painting", Said("Pintura")),
    (
        "Drawings and logos that can have any size",
        Said("Desenhos e logotipos de qualquer tamanho"),
    ),
    ("Models and films in 3D", Said("Modelos e filmes em 3D")),
    (
        "Takes pictures and films of the screen",
        Said("Captura imagens e vídeos da tela"),
    ),
    (
        "Plays nearly every video and sound",
        Said("Reproduz quase todo vídeo e som"),
    ),
    ("Makes videos smaller", Said("Deixa os vídeos menores")),
    ("Cuts videos", Said("Edita vídeos")),
    (
        "Records and streams the screen and cameras",
        Said("Grava e transmite a tela e as câmeras"),
    ),
    ("Records and cuts sound", Said("Grava e edita som")),
    (
        "Packs and unpacks archives of all kinds",
        Said("Compacta e extrai arquivos de todos os tipos"),
    ),
    (
        "Sends files to phones and PCs nearby",
        Said("Envia arquivos para celulares e computadores próximos"),
    ),
    ("Downloads torrents", Said("Baixa torrents")),
    ("Shows what fills a disk", Said("Mostra o que ocupa um disco")),
    ("Tells how healthy a disk is", Said("Informa a saúde de um disco")),
    (
        "Makes USB sticks that a PC can start from",
        Said("Cria pen drives que iniciam um computador"),
    ),
    (
        "Keeps passwords in a file of your own",
        Said("Guarda as senhas em um arquivo seu"),
    ),
    (
        "Keeps passwords for all your devices",
        Said("Guarda as senhas para todos os seus dispositivos"),
    ),
    (
        "Locks disks and folders with a password",
        Said("Protege discos e pastas com uma senha"),
    ),
    (
        "Small helpers: window layouts, a color picker, other keys",
        Said("Pequenas ajudas: layouts de janelas, seletor de cores, outras teclas"),
    ),
    ("Keys and scripts of your own", Said("Teclas e scripts seus")),
    ("Remembers all that you copied", Said("Lembra tudo o que você copiou")),
    (
        "Learns with cards, a few each day",
        Said("Estudo com cartões, alguns por dia"),
    ),
    (
        "Keeps every version of your code",
        Said("Guarda cada versão do seu código"),
    ),
    (
        "Code editor, as VS Code without what reports to Microsoft",
        Said("Editor de código, como o VS Code sem o que envia dados à Microsoft"),
    ),
];

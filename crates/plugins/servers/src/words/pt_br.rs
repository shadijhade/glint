//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("Você não deixou o plugin acessar {host}"),
    ),
    (
        "The server doesn't take this user and password",
        Said("O servidor não aceita este usuário e senha"),
    ),
    (
        "This address doesn't speak WebDAV",
        Said("Este endereço não oferece suporte a WebDAV"),
    ),
    (
        "The folder that it goes into isn't there",
        Said("A pasta de destino não existe"),
    ),
    (
        "It is locked on the server, as somebody has it open",
        Said("Está bloqueado no servidor porque alguém o está usando"),
    ),
    (
        "The server wants a user and a password",
        Said("O servidor pede um usuário e uma senha"),
    ),
    (
        "This server can't do that",
        Said("Este servidor não consegue fazer isso"),
    ),
    (
        "The server didn't rename all that is in it",
        Said("O servidor não renomeou tudo o que há dentro"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("O servidor não removeu tudo o que há dentro"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("O servidor pede uma forma de login que este plugin não tem"),
    ),
    ("Servers", Said("Servidores")),
    ("Download…", Said("Baixar…")),
    ("Rename…", Said("Renomear…")),
    ("Copy a link…", Said("Copiar um link…")),
    ("Delete…", Said("Excluir…")),
    ("New folder…", Said("Nova pasta…")),
    ("All servers", Said("Todos os servidores")),
    ("Delete from “{name}”?", Said("Excluir de “{name}”?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("A maioria dos servidores não tem Lixeira. O que é excluído lá se perde"),
    ),
    ("Files", Said("Arquivos")),
    ("Folders", Said("Pastas")),
    ("Size", Said("Tamanho")),
    ("Name", Said("Nome")),
    ("Delete for good", Said("Excluir definitivamente")),
    ("Cancel", Said("Cancelar")),
    ("“{name}”: {reason}", Said("“{name}”: {reason}")),
    ("Download to", Said("Baixar para")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} arquivo está em “{folder}”"),
            (Other, "{n} arquivos estão em “{folder}”"),
        ]),
    ),
    ("Open the folder", Said("Abrir a pasta")),
    (
        "Fill in the server's name or address",
        Said("Preencha o nome ou o endereço do servidor"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("“{address}” não é o nome de um servidor"),
    ),
    (
        "Fill in the address of the server",
        Said("Preencha o endereço do servidor"),
    ),
    (
        "“{address}” isn't the address of a server",
        Said("“{address}” não é o endereço de um servidor"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("Preencha o usuário e a senha abaixo, não no endereço"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "{n} arquivo ou pasta até agora"),
            (Other, "{n} arquivos e pastas até agora"),
        ]),
    ),
    ("There is nothing in it.", Said("Não há nada aqui.")),
    ("Find", Said("Encontrar")),
    ("A part of the name", Said("Uma parte do nome")),
    ("Changed", Said("Alterado")),
    ("Open", Said("Abrir")),
    ("Shown: {n} of {all}", Said("Mostrando: {n} de {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("Preencha a senha de novo. A anterior era de outro servidor"),
    ),
    ("Change “{name}”", Said("Alterar “{name}”")),
    ("Add a server", Said("Adicionar um servidor")),
    ("Kind", Said("Tipo")),
    ("Name in the list", Said("Nome na lista")),
    ("Empty: the one that it has itself", Said("Vazio: o que ele já tem")),
    ("Save", Said("Salvar")),
    ("Add", Said("Adicionar")),
    ("Keep it anyway", Said("Manter mesmo assim")),
    (
        "Stays as it is while this is empty",
        Said("Fica como está enquanto isto estiver vazio"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("Para servidores Linux, hospedagem e NAS. O próprio ssh do Windows entra com a sua chave."),
    ),
    ("Server", Said("Servidor")),
    ("User", Said("Usuário")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("Vazio: como nas suas configurações de SSH, ou o seu nome aqui"),
    ),
    ("Port", Said("Porta")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("Vazio: 22, ou como nas suas configurações de SSH"),
    ),
    ("Key file", Said("Arquivo da chave")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("Vazio: as chaves da sua pasta .ssh e as do ssh-agent"),
    ),
    ("Folder to begin in", Said("Pasta inicial")),
    ("Empty: your home folder", Said("Vazio: a sua pasta pessoal")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "É preciso uma chave, não uma senha. Se você ainda não tem uma, execute `ssh-keygen` em um terminal. Depois adicione a linha de `.ssh\\id_ed25519.pub` a `~/.ssh/authorized_keys` no servidor. Uma chave com frase secreta precisa estar no ssh-agent: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("Para Nextcloud, ownCloud, NAS e outros servidores web."),
    ),
    ("Address", Said("Endereço")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("O Nextcloud mostra em “Arquivos”, nas configurações no canto inferior esquerdo"),
    ),
    ("Password", Said("Senha")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("Com um segundo fator, crie uma senha de aplicativo nas configurações da sua conta lá"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("Para Amazon S3, Cloudflare R2, Backblaze B2, MinIO e todos os serviços compatíveis."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("Muitas vezes chamado de endpoint. O da Amazon tem a sua região, e o da Cloudflare, a sua conta"),
    ),
    ("Key ID", Said("ID da chave")),
    (
        "Empty: only what everybody may see",
        Said("Vazio: só o que todos podem ver"),
    ),
    ("Secret key", Said("Chave secreta")),
    ("Bucket", Said("Bucket")),
    (
        "Empty: all that the key can list",
        Said("Vazio: todos os que a chave pode listar"),
    ),
    (
        "The address is that of this bucket alone",
        Said("O endereço é só deste bucket"),
    ),
    ("Region", Said("Região")),
    (
        "Empty: the one in the address, or what the service says",
        Said("Vazio: a do endereço, ou a que o serviço informar"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("Com http, outros na mesma rede podem ler o que é enviado. Use https se o servidor oferecer"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("Link copiado. Quem o abrir precisa fazer login"),
    ),
    ("1 hour", Said("1 hora")),
    ("1 day", Said("1 dia")),
    ("7 days", Said("7 dias")),
    ("A link to “{name}”", Said("Um link para “{name}”")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("Quem o tiver pode baixar o arquivo sem chave até o tempo acabar."),
    ),
    ("It holds for", Said("Vale por")),
    ("Copy", Said("Copiar")),
    ("The link is copied", Said("Link copiado")),
    ("Your servers", Said("Seus servidores")),
    ("In your SSH settings", Said("Nas suas configurações de SSH")),
    ("Change…", Said("Alterar…")),
    ("Remove…", Said("Remover…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("Ainda não há nenhum servidor. Adicione um com SFTP, WebDAV ou S3 para ver os arquivos dele aqui."),
    ),
    ("Add a server…", Said("Adicionar um servidor…")),
    ("Remove “{name}”?", Said("Remover “{name}”?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("Ele sai desta lista, com a senha ou chave. No servidor em si nada muda."),
    ),
    ("Remove", Said("Remover")),
    ("Back", Said("Voltar")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("Não há o que ver aqui de um arquivo assim. Baixe-o para abri-lo"),
    ),
    ("This is its beginning.", Said("Este é o começo.")),
    ("New folder in “{folder}”", Said("Nova pasta em “{folder}”")),
    ("Make it", Said("Criar")),
    ("Rename “{name}”", Said("Renomear “{name}”")),
    ("Rename", Said("Renomear")),
    (
        "{n} files so far",
        Counted(&[(One, "{n} arquivo até agora"), (Other, "{n} arquivos até agora")]),
    ),
    ("Fill in a name", Said("Preencha um nome")),
    ("A name can't have a “/” in it", Said("Um nome não pode conter “/”")),
    ("A name can't be only dots", Said("Um nome não pode ser só pontos")),
    ("Send to a server", Said("Enviar para um servidor")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "{n} arquivo enviado para “{server}”"),
            (Other, "{n} arquivos enviados para “{server}”"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[(One, "{n} arquivo já estava lá"), (Other, "{n} arquivos já estavam lá")]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("“{name}” vai para a pasta que está aberta aqui."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "{n} item vai para a pasta que está aberta aqui."),
            (Other, "{n} itens vão para a pasta que está aberta aqui."),
        ]),
    ),
    ("Keep both", Said("Manter os dois")),
    ("Replace", Said("Substituir")),
    ("Skip", Said("Ignorar")),
    ("Send to “{name}”", Said("Enviar para “{name}”")),
    ("When a name is taken", Said("Quando um nome já existe")),
    ("Send here", Said("Enviar para cá")),
    ("Not all is there yet", Said("Ainda não está tudo lá")),
    (
        "Files that are done: {n} of {all}.",
        Said("Arquivos concluídos: {n} de {all}."),
    ),
    ("What is wrong", Said("O que deu errado")),
    ("Try the rest again", Said("Tentar o restante novamente")),
    ("Is it still the right server?", Said("Ainda é o servidor certo?")),
    ("Is it the right server?", Said("É o servidor certo?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "“{name}” mostra uma chave diferente da anterior. Ou ele foi configurado de novo, ou outra pessoa responde no lugar dele. Pergunte a quem o administra antes de continuar",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("Este computador vê “{name}” pela primeira vez. A chave com que ele prova quem é:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "Compare-a com o que quem administra o servidor lhe disser. No próprio servidor, isto mostra as chaves dele: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("Aceitar a nova chave")),
    ("It is the right one", Said("É o certo")),
    (
        "There is no such file or folder on the server",
        Said("Não há esse arquivo ou pasta no servidor"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("O servidor não permite que você faça isso"),
    ),
    (
        "There is something with this name already",
        Said("Já existe algo com este nome"),
    ),
    (
        "There is no room left on the server",
        Said("Não há mais espaço no servidor"),
    ),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("O Glint não deixa um plugin gravar arquivos deste tipo, pois podem ser programas"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("Ninguém pode pedi-lo, pois uma parte do caminho é só pontos"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("Não é possível enviar ao S3 arquivos com mais de {size}"),
    ),
    (
        "This key isn't allowed to do that",
        Said("Esta chave não tem permissão para isso"),
    ),
    (
        "There is no bucket with this name",
        Said("Não há um bucket com este nome"),
    ),
    (
        "The service doesn't know this key ID",
        Said("O serviço não conhece este ID de chave"),
    ),
    ("The secret key is wrong", Said("A chave secreta está errada")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("O relógio deste computador está errado. Acerte-o, pois o serviço o compara com o dele"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("Está em um arquivamento. Peça antes ao serviço para trazê-lo de volta"),
    ),
    (
        "The service didn't do it: {words}",
        Said("O serviço não fez isso: {words}"),
    ),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("Este bucket está na região {region}. Use o endereço dessa região"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("Esta chave não pode listar os buckets. Preencha o nome do seu"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("Este é o endereço de um só bucket. Preencha também o nome dele"),
    ),
    (
        "This address doesn't speak S3",
        Said("Este endereço não oferece suporte a S3"),
    ),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("O S3 não muda o nome de um arquivo com mais de 5 GB"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("Não é possível colocar o novo arquivo lá. O antigo agora se chama “{name}”"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("O novo arquivo está lá. O antigo não pode ser removido e agora se chama “{name}”"),
    ),
    (
        "The server's answer is broken",
        Said("A resposta do servidor está corrompida"),
    ),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said("O servidor escreve “{text}” quando deveria usar SFTP. Muitas vezes um comando no .bashrc dele faz isso"),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("O servidor não fez isso e não diz por quê"),
    ),
    (
        "The server didn't do it: {words}",
        Said("O servidor não fez isso: {words}"),
    ),
    (
        "The server doesn't speak SFTP",
        Said("O servidor não oferece suporte a SFTP"),
    ),
    ("The server has hung up", Said("O servidor encerrou a conexão")),
    (
        "The server shows another key than before",
        Said("O servidor mostra uma chave diferente da anterior"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("Este computador ainda não conhece o servidor"),
    ),
    ("There is no key at {path}", Said("Não há chave em {path}")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said("Outros podem ler o seu arquivo de chave, então o ssh não o usa. Deixe que só você possa lê-lo"),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "O servidor não aceita nenhuma das suas chaves. A pública precisa estar lá em ~/.ssh/authorized_keys. Se a sua tem frase secreta, adicione-a antes ao ssh-agent",
        ),
    ),
    (
        "There is no server called “{host}”",
        Said("Não há um servidor chamado “{host}”"),
    ),
    (
        "The server takes no SSH there. Is the port right?",
        Said("O servidor não aceita SSH aí. A porta está certa?"),
    ),
    ("The server doesn't answer", Said("O servidor não responde")),
    ("The server has no SFTP", Said("O servidor não tem SFTP")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "Não é possível informar a este ssh a chave de um servidor. Execute “{command}” uma vez em um terminal, aceite a chave e tente aqui de novo",
        ),
    ),
    (
        "ssh can't connect: {words}",
        Said("O ssh não consegue se conectar: {words}"),
    ),
    (
        "The server doesn't show its key",
        Said("O servidor não mostra a chave dele"),
    ),
    (
        "It is a link to another folder. Choose that one itself",
        Said("É um link para outra pasta. Escolha a própria pasta"),
    ),
    ("{done} of {all}: {name}", Said("{done} de {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("O servidor não aceita arquivos tão grandes"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("O servidor encaminha para {address}. Tente esse endereço"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("O servidor não entende isso. Talvez aceite só https aí"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("O servidor não fez isso. A resposta dele foi {status}"),
    ),
    (
        "The server's answer can't be read",
        Said("Não é possível ler a resposta do servidor"),
    ),
];

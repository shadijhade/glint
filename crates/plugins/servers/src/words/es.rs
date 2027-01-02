//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("No dejaste que el complemento acceda a {host}"),
    ),
    (
        "The server doesn't take this user and password",
        Said("El servidor no acepta este usuario y contraseña"),
    ),
    (
        "This address doesn't speak WebDAV",
        Said("Esta dirección no admite WebDAV"),
    ),
    (
        "The folder that it goes into isn't there",
        Said("La carpeta de destino no existe"),
    ),
    (
        "It is locked on the server, as somebody has it open",
        Said("Está bloqueado en el servidor porque alguien lo tiene abierto"),
    ),
    (
        "The server wants a user and a password",
        Said("El servidor pide un usuario y una contraseña"),
    ),
    ("This server can't do that", Said("Este servidor no puede hacer eso")),
    (
        "The server didn't rename all that is in it",
        Said("El servidor no cambió el nombre de todo lo que contiene"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("El servidor no eliminó todo lo que contiene"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("El servidor pide una forma de iniciar sesión que este complemento no tiene"),
    ),
    ("Servers", Said("Servidores")),
    ("Download…", Said("Descargar…")),
    ("Rename…", Said("Cambiar nombre…")),
    ("Copy a link…", Said("Copiar un enlace…")),
    ("Delete…", Said("Eliminar…")),
    ("New folder…", Said("Nueva carpeta…")),
    ("All servers", Said("Todos los servidores")),
    ("Delete from “{name}”?", Said("¿Eliminar de “{name}”?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("La mayoría de los servidores no tienen Papelera. Lo que se elimina allí se pierde"),
    ),
    ("Files", Said("Archivos")),
    ("Folders", Said("Carpetas")),
    ("Size", Said("Tamaño")),
    ("Name", Said("Nombre")),
    ("Delete for good", Said("Eliminar definitivamente")),
    ("Cancel", Said("Cancelar")),
    ("“{name}”: {reason}", Said("“{name}”: {reason}")),
    ("Download to", Said("Descargar en")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} archivo está en “{folder}”"),
            (Other, "{n} archivos están en “{folder}”"),
        ]),
    ),
    ("Open the folder", Said("Abrir la carpeta")),
    (
        "Fill in the server's name or address",
        Said("Escribe el nombre o la dirección del servidor"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("“{address}” no es el nombre de un servidor"),
    ),
    (
        "Fill in the address of the server",
        Said("Escribe la dirección del servidor"),
    ),
    (
        "“{address}” isn't the address of a server",
        Said("“{address}” no es la dirección de un servidor"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("Escribe el usuario y la contraseña abajo, no en la dirección"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "{n} archivo o carpeta hasta ahora"),
            (Other, "{n} archivos y carpetas hasta ahora"),
        ]),
    ),
    ("There is nothing in it.", Said("No hay nada dentro.")),
    ("Find", Said("Buscar")),
    ("A part of the name", Said("Una parte del nombre")),
    ("Changed", Said("Modificado")),
    ("Open", Said("Abrir")),
    ("Shown: {n} of {all}", Said("Se muestran: {n} de {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("Escribe la contraseña otra vez. La anterior era de otro servidor"),
    ),
    ("Change “{name}”", Said("Cambiar “{name}”")),
    ("Add a server", Said("Agregar un servidor")),
    ("Kind", Said("Tipo")),
    ("Name in the list", Said("Nombre en la lista")),
    ("Empty: the one that it has itself", Said("Vacío: el que ya tiene")),
    ("Save", Said("Guardar")),
    ("Add", Said("Agregar")),
    ("Keep it anyway", Said("Conservarlo de todos modos")),
    (
        "Stays as it is while this is empty",
        Said("Se queda como está mientras esto esté vacío"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("Para servidores Linux, alojamiento web y un NAS. El propio ssh de Windows inicia sesión con tu clave."),
    ),
    ("Server", Said("Servidor")),
    ("User", Said("Usuario")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("Vacío: el de tu configuración de SSH, o como te llamas aquí"),
    ),
    ("Port", Said("Puerto")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("Vacío: 22, o el de tu configuración de SSH"),
    ),
    ("Key file", Said("Archivo de clave")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("Vacío: las claves de tu carpeta .ssh y las de ssh-agent"),
    ),
    ("Folder to begin in", Said("Carpeta inicial")),
    ("Empty: your home folder", Said("Vacío: tu carpeta personal")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "Usa una clave, no una contraseña. Si aún no tienes ninguna, ejecuta `ssh-keygen` en un terminal. Luego agrega la línea de `.ssh\\id_ed25519.pub` a `~/.ssh/authorized_keys` en el servidor. Una clave con frase de contraseña tiene que estar en ssh-agent: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("Para Nextcloud, ownCloud, un NAS y otros servidores web."),
    ),
    ("Address", Said("Dirección")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("Nextcloud la muestra en “Archivos”, en los ajustes de abajo a la izquierda"),
    ),
    ("Password", Said("Contraseña")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("Si usas un segundo factor, crea una contraseña de aplicación en los ajustes de tu cuenta"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("Para Amazon S3, Cloudflare R2, Backblaze B2, MinIO y todos los servicios compatibles."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("A menudo se llama endpoint. La de Amazon lleva tu región, y la de Cloudflare tu cuenta"),
    ),
    ("Key ID", Said("ID de clave")),
    (
        "Empty: only what everybody may see",
        Said("Vacío: solo lo que cualquiera puede ver"),
    ),
    ("Secret key", Said("Clave secreta")),
    ("Bucket", Said("Bucket")),
    (
        "Empty: all that the key can list",
        Said("Vacío: todos los que la clave puede ver"),
    ),
    (
        "The address is that of this bucket alone",
        Said("La dirección es solo de este bucket"),
    ),
    ("Region", Said("Región")),
    (
        "Empty: the one in the address, or what the service says",
        Said("Vacío: la de la dirección, o la que diga el servicio"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("Con http, otros en la misma red pueden leer lo que se envía. Usa https si el servidor lo tiene"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("Enlace copiado. Quien lo abra tiene que iniciar sesión"),
    ),
    ("1 hour", Said("1 hora")),
    ("1 day", Said("1 día")),
    ("7 days", Said("7 días")),
    ("A link to “{name}”", Said("Un enlace a “{name}”")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("Quien lo tenga puede descargar el archivo sin clave hasta que se acabe el tiempo."),
    ),
    ("It holds for", Said("Vale durante")),
    ("Copy", Said("Copiar")),
    ("The link is copied", Said("Enlace copiado")),
    ("Your servers", Said("Tus servidores")),
    ("In your SSH settings", Said("En tu configuración de SSH")),
    ("Change…", Said("Cambiar…")),
    ("Remove…", Said("Quitar…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("Todavía no hay ningún servidor. Agrega uno con SFTP, WebDAV o S3 para ver aquí sus archivos."),
    ),
    ("Add a server…", Said("Agregar un servidor…")),
    ("Remove “{name}”?", Said("¿Quitar “{name}”?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("Se va de esta lista, con su contraseña o clave. En el propio servidor no cambia nada."),
    ),
    ("Remove", Said("Quitar")),
    ("Back", Said("Atrás")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("De un archivo así no hay nada que ver aquí. Descárgalo para abrirlo"),
    ),
    ("This is its beginning.", Said("Este es el principio.")),
    ("New folder in “{folder}”", Said("Nueva carpeta en “{folder}”")),
    ("Make it", Said("Crear")),
    ("Rename “{name}”", Said("Cambiar el nombre de “{name}”")),
    ("Rename", Said("Cambiar nombre")),
    (
        "{n} files so far",
        Counted(&[(One, "{n} archivo hasta ahora"), (Other, "{n} archivos hasta ahora")]),
    ),
    ("Fill in a name", Said("Escribe un nombre")),
    ("A name can't have a “/” in it", Said("Un nombre no puede contener “/”")),
    ("A name can't be only dots", Said("Un nombre no puede ser solo puntos")),
    ("Send to a server", Said("Enviar a un servidor")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "{n} archivo enviado a “{server}”"),
            (Other, "{n} archivos enviados a “{server}”"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[
            (One, "{n} archivo ya estaba allí"),
            (Other, "{n} archivos ya estaban allí"),
        ]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("“{name}” va a la carpeta que está abierta aquí."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "{n} elemento va a la carpeta que está abierta aquí."),
            (Other, "{n} elementos van a la carpeta que está abierta aquí."),
        ]),
    ),
    ("Keep both", Said("Conservar ambos")),
    ("Replace", Said("Reemplazar")),
    ("Skip", Said("Omitir")),
    ("Send to “{name}”", Said("Enviar a “{name}”")),
    ("When a name is taken", Said("Si un nombre ya existe")),
    ("Send here", Said("Enviar aquí")),
    ("Not all is there yet", Said("Aún no está todo")),
    (
        "Files that are done: {n} of {all}.",
        Said("Archivos listos: {n} de {all}."),
    ),
    ("What is wrong", Said("Qué falla")),
    ("Try the rest again", Said("Reintentar el resto")),
    (
        "Is it still the right server?",
        Said("¿Sigue siendo el servidor correcto?"),
    ),
    ("Is it the right server?", Said("¿Es el servidor correcto?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "“{name}” muestra una clave distinta de la de antes. O se configuró de nuevo, o alguien responde en su lugar. Pregunta a quien lo administra antes de seguir",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("Este equipo ve “{name}” por primera vez. La clave con la que demuestra quién es:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "Compárala con lo que te diga quien administra el servidor. En el propio servidor, esto muestra sus claves: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("Aceptar la clave nueva")),
    ("It is the right one", Said("Es el correcto")),
    (
        "There is no such file or folder on the server",
        Said("No existe ese archivo ni carpeta en el servidor"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("El servidor no te permite hacer eso"),
    ),
    (
        "There is something with this name already",
        Said("Ya hay algo con este nombre"),
    ),
    (
        "There is no room left on the server",
        Said("No queda espacio en el servidor"),
    ),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint no deja que un complemento escriba archivos de este tipo, porque pueden ser programas"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("Nadie puede pedirlo, porque una parte de su ruta son solo puntos"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("No se pueden enviar a S3 archivos de más de {size}"),
    ),
    (
        "This key isn't allowed to do that",
        Said("Esta clave no tiene permiso para eso"),
    ),
    (
        "There is no bucket with this name",
        Said("No hay ningún bucket con este nombre"),
    ),
    (
        "The service doesn't know this key ID",
        Said("El servicio no conoce este ID de clave"),
    ),
    ("The secret key is wrong", Said("La clave secreta es incorrecta")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("El reloj de este equipo está mal. Ponlo en hora, porque el servicio lo compara con el suyo"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("Está en un archivo de almacenamiento. Haz que el servicio lo recupere primero"),
    ),
    (
        "The service didn't do it: {words}",
        Said("El servicio no lo hizo: {words}"),
    ),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("Este bucket está en la región {region}. Usa la dirección de esa región"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("Esta clave no puede ver la lista de buckets. Escribe el nombre del tuyo"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("Esta es la dirección de un solo bucket. Escribe también su nombre"),
    ),
    ("This address doesn't speak S3", Said("Esta dirección no admite S3")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("S3 no cambia el nombre de un archivo de más de 5 GB"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("No se puede poner allí el archivo nuevo. El anterior se llama ahora “{name}”"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("El archivo nuevo ya está. El anterior no se puede quitar y se llama ahora “{name}”"),
    ),
    (
        "The server's answer is broken",
        Said("La respuesta del servidor está dañada"),
    ),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said("El servidor escribe “{text}” donde debería usar SFTP. A menudo lo hace un comando de su .bashrc"),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("El servidor no lo hizo y no dice por qué"),
    ),
    (
        "The server didn't do it: {words}",
        Said("El servidor no lo hizo: {words}"),
    ),
    ("The server doesn't speak SFTP", Said("El servidor no admite SFTP")),
    ("The server has hung up", Said("El servidor cortó la conexión")),
    (
        "The server shows another key than before",
        Said("El servidor muestra una clave distinta de la de antes"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("Este equipo aún no conoce el servidor"),
    ),
    ("There is no key at {path}", Said("No hay ninguna clave en {path}")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said("Otros pueden leer tu archivo de clave, así que ssh no lo usa. Haz que solo tú puedas leerlo"),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "El servidor no acepta ninguna de tus claves. La pública tiene que estar allí en ~/.ssh/authorized_keys. Si la tuya tiene frase de contraseña, agrégala antes a ssh-agent",
        ),
    ),
    (
        "There is no server called “{host}”",
        Said("No hay ningún servidor llamado “{host}”"),
    ),
    (
        "The server takes no SSH there. Is the port right?",
        Said("El servidor no acepta SSH ahí. ¿Es correcto el puerto?"),
    ),
    ("The server doesn't answer", Said("El servidor no responde")),
    ("The server has no SFTP", Said("El servidor no tiene SFTP")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "A este ssh no se le puede indicar la clave de un servidor. Ejecuta “{command}” una vez en un terminal, acepta la clave e inténtalo aquí otra vez",
        ),
    ),
    ("ssh can't connect: {words}", Said("ssh no puede conectarse: {words}")),
    (
        "The server doesn't show its key",
        Said("El servidor no muestra su clave"),
    ),
    (
        "It is a link to another folder. Choose that one itself",
        Said("Es un enlace a otra carpeta. Elige esa misma"),
    ),
    ("{done} of {all}: {name}", Said("{done} de {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("El servidor no acepta archivos tan grandes"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("El servidor te redirige a {address}. Prueba esa dirección"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("El servidor no lo entiende. Quizá ahí solo acepte https"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("El servidor no lo hizo. Su respuesta fue {status}"),
    ),
    (
        "The server's answer can't be read",
        Said("No se puede leer la respuesta del servidor"),
    ),
];

//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Elsewhere", Said("De otro sitio")),
    ("installed", Said("instalado")),
    ("Install", Said("Instalar")),
    (
        "Install {n} programs",
        Counted(&[(One, "Instalar {n} programa"), (Other, "Instalar {n} programas")]),
    ),
    ("Where to save the list", Said("Dónde guardar la lista")),
    ("Writing the list", Said("Escribiendo la lista")),
    ("“{file}” is in “{folder}”", Said("“{file}” está en “{folder}”")),
    ("The folder with the list", Said("La carpeta con la lista")),
    (
        "There is no list of programs in “{folder}”",
        Said("No hay ninguna lista de programas en “{folder}”"),
    ),
    (
        "Save the list of your programs, take it to another PC, and install them there from this page.",
        Said("Guarda la lista de tus programas, llévala a otro equipo e instálalos allí desde esta página."),
    ),
    ("Save the list…", Said("Guardar la lista…")),
    ("Open a list…", Said("Abrir una lista…")),
    (
        "Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first",
        Said("Algunos son de Scoop, que no está en este equipo. Consíguelo primero en scoop.sh"),
    ),
    ("Program", Said("Programa")),
    ("From", Said("De")),
    ("Asking what is installed", Said("Consultando qué hay instalado")),
    ("Find", Said("Buscar")),
    ("A part of the name", Said("Una parte del nombre")),
    ("Version", Said("Versión")),
    ("{n} of {all} programs", Said("{n} de {all} programas")),
    ("Show more", Said("Mostrar más")),
    ("Remove…", Said("Quitar…")),
    ("Programs of winget.json", Said("Programas de winget.json")),
    ("Programs of Scoop.json", Said("Programas de Scoop.json")),
    (
        "Asking {manager} about “{name}”",
        Said("Preguntando a {manager} por “{name}”"),
    ),
    ("On this PC", Said("En este equipo")),
    ("Folder", Said("Carpeta")),
    ("What is new", Said("Novedades")),
    ("Back", Said("Atrás")),
    ("Update", Said("Actualizar")),
    ("Don't skip it any more", Said("Dejar de omitirla")),
    ("Skip this one", Said("Omitir esta versión")),
    ("Remove “{name}”", Said("Quitar “{name}”")),
    (
        "Scoop deletes the program's folder. Its settings stay, for the next time you install it.",
        Said("Scoop borra la carpeta del programa. Su configuración se queda, para la próxima vez que lo instales."),
    ),
    ("Remove its settings, too", Said("Quitar también su configuración")),
    (
        "Windows removes it with all that it has saved for itself.",
        Said("Windows lo quita con todo lo que ha guardado para sí."),
    ),
    (
        "Its own uninstaller does this, and can ask you something. What it saved often stays.",
        Said("Lo hace su propio desinstalador, que puede preguntarte algo. Lo que guardó suele quedarse."),
    ),
    ("Remove", Said("Quitar")),
    ("Looking for “{words}”", Said("Buscando “{words}”")),
    ("Scoop is still looking", Said("Scoop sigue buscando")),
    (
        "Nothing was found for “{words}”",
        Said("No se encontró nada para “{words}”"),
    ),
    (
        "There are more than these. Another word finds fewer.",
        Said("Hay más que estos. Con otra palabra salen menos."),
    ),
    (
        "Programs worth having. They are free, and so is their code.",
        Said("Programas que vale la pena tener. Son gratuitos, y su código es abierto."),
    ),
    ("What it is for", Said("Para qué sirve")),
    ("Look for", Said("Buscar")),
    ("A name, or what it is for", Said("Un nombre, o para qué sirve")),
    ("Search", Said("Buscar")),
    ("Clear", Said("Limpiar")),
    ("Updates", Said("Actualizaciones")),
    ("Installed", Said("Instalados")),
    ("Get more", Said("Conseguir más")),
    ("Take along", Said("Llevar contigo")),
    ("Programs", Said("Programas")),
    ("Show", Said("Mostrar")),
    ("winget isn't on this PC", Said("winget no está en este equipo")),
    (
        "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        Said("Viene con “App Installer” de [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1)."),
    ),
    (
        "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store",
        Said(
            "Este winget es antiguo y corta los nombres largos, así que faltan programas. Actualiza “App Installer” en Microsoft Store",
        ),
    ),
    (
        "The sources of winget have terms. It says nothing before you agree to them",
        Said("Los orígenes de winget tienen condiciones. No dice nada hasta que las aceptes"),
    ),
    ("I agree", Said("Acepto")),
    (
        "Its own installer failed, with the code {code}",
        Said("Su propio instalador falló, con el código {code}"),
    ),
    ("It didn't say why", Said("No dijo por qué")),
    (
        "Scoop's lists of programs are old, so newer versions can be missing",
        Said("Las listas de programas de Scoop son antiguas, así que pueden faltar versiones más recientes"),
    ),
    (
        "Scoop couldn't look for new lists of programs, so newer versions can be missing",
        Said("Scoop no pudo buscar listas de programas nuevas, así que pueden faltar versiones más recientes"),
    ),
    ("{name}: {what}", Said("{name}: {what}")),
    (
        "Scoop doesn't say what it has: {reason}",
        Said("Scoop no dice qué tiene: {reason}"),
    ),
    ("Looking for newer versions", Said("Buscando versiones más recientes")),
    ("Get new lists", Said("Obtener listas nuevas")),
    ("Newest", Said("Más reciente")),
    (
        "Open one to see what is new in it, or to skip it.",
        Said("Abre uno para ver qué trae de nuevo, o para omitirlo."),
    ),
    ("Everything is up to date", Said("Todo está actualizado")),
    ("Look again", Said("Buscar de nuevo")),
    (
        "Update {n} programs",
        Counted(&[(One, "Actualizar {n} programa"), (Other, "Actualizar {n} programas")]),
    ),
    ("Update to {version}", Said("Actualizar a {version}")),
    ("Add this bucket to Scoop", Said("Agregar este bucket a Scoop")),
    ("All is done", Said("Todo está hecho")),
    ("{done} of {all} are done", Said("{done} de {all} listos")),
    ("What", Said("Qué")),
    ("State", Said("Estado")),
    ("What came of it", Said("Resultado")),
    ("What was written for {name}", Said("Lo que se escribió sobre {name}")),
    (
        "Keep this page open until all is done. Windows can ask for your permission in between.",
        Said("Deja esta página abierta hasta que todo esté hecho. Windows puede pedirte permiso entretanto."),
    ),
    ("waits", Said("espera")),
    ("under way", Said("en curso")),
    ("done", Said("hecho")),
    ("failed", Said("falló")),
    ("not begun", Said("sin empezar")),
    ("Stop after this one", Said("Parar después de este")),
    (
        "Agree to the terms and try again",
        Said("Aceptar las condiciones y reintentar"),
    ),
    ("Try the rest again", Said("Reintentar el resto")),
    ("Newest version", Said("Versión más reciente")),
    ("Publisher", Said("Editor")),
    ("License", Said("Licencia")),
    ("Released", Said("Publicado")),
    ("Home page", Said("Página principal")),
    ("Help", Said("Ayuda")),
    ("Privacy", Said("Privacidad")),
    ("Newer versions", Said("Versiones más recientes")),
    (
        "The version on this PC isn't known",
        Said("No se conoce la versión de este equipo"),
    ),
    ("These update themselves", Said("Estos se actualizan solos")),
    ("Skipped", Said("Omitidos")),
    (
        "Windows asked for permission, and the answer was no",
        Said("Windows pidió permiso y la respuesta fue no"),
    ),
    (
        "This winget is too old. Update “App Installer” in the Microsoft Store",
        Said("Este winget es demasiado antiguo. Actualiza “App Installer” en Microsoft Store"),
    ),
    ("It was stopped", Said("Se detuvo")),
    (
        "It couldn't be downloaded. Look at your connection, then try again",
        Said("No se pudo descargar. Revisa tu conexión y vuelve a intentarlo"),
    ),
    ("It has nothing for this PC", Said("No tiene nada para este equipo")),
    (
        "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
        Said(
            "Lo que se descargó no es lo que anunció su editor, así que no se abrió. Vuelve a intentarlo en unos días",
        ),
    ),
    ("winget doesn't know it any more", Said("winget ya no lo conoce")),
    (
        "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”",
        Said(
            "winget conoce más de un programa con este nombre. Hazlo en la configuración de Windows, en “Aplicaciones instaladas”",
        ),
    ),
    (
        "It takes an administrator. Do it in a terminal that runs as one",
        Said("Hace falta un administrador. Hazlo en un terminal que se ejecute como administrador"),
    ),
    (
        "This PC allows no programs from the Microsoft Store",
        Said("Este equipo no permite programas de Microsoft Store"),
    ),
    (
        "The Microsoft Store couldn't install it",
        Said("Microsoft Store no pudo instalarlo"),
    ),
    (
        "Nothing newer fits this PC",
        Said("No hay nada más reciente que sirva para este equipo"),
    ),
    (
        "Windows' check for harmful files refused it",
        Said("La comprobación de archivos dañinos de Windows lo rechazó"),
    ),
    (
        "The download was cut off. Try again",
        Said("La descarga se cortó. Vuelve a intentarlo"),
    ),
    (
        "It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”",
        Said("No dice cómo se quita. Hazlo en la configuración de Windows, en “Aplicaciones instaladas”"),
    ),
    (
        "This PC doesn't allow it. Ask whoever looks after it",
        Said("Este equipo no lo permite. Pregunta a quien lo administra"),
    ),
    (
        "It has terms that you have to agree to first",
        Said("Tiene condiciones que debes aceptar primero"),
    ),
    (
        "winget can't reach its sources. Look at your connection, then try again",
        Said("winget no llega a sus orígenes. Revisa tu conexión y vuelve a intentarlo"),
    ),
    (
        "What there is isn't newer than what is here",
        Said("Lo que hay no es más reciente que lo que tienes aquí"),
    ),
    (
        "Nobody knows which version is here",
        Said("No se sabe qué versión hay aquí"),
    ),
    (
        "Its files couldn't be put in their place",
        Said("No se pudieron colocar sus archivos en su sitio"),
    ),
    (
        "It can't be installed by an administrator. Start Glint as you are, then try again",
        Said("Un administrador no puede instalarlo. Inicia Glint de forma normal y vuelve a intentarlo"),
    ),
    (
        "Its files couldn't be removed. Close what uses them, then try again",
        Said("No se pudieron quitar sus archivos. Cierra lo que los usa y vuelve a intentarlo"),
    ),
    ("It is installed already", Said("Ya está instalado")),
    (
        "winget was told to keep this version. In a terminal, “winget pin remove” ends that",
        Said("Se le dijo a winget que conservara esta versión. En un terminal, “winget pin remove” lo anula"),
    ),
    (
        "The Microsoft Store is busy. Try again later",
        Said("Microsoft Store está ocupado. Vuelve a intentarlo más tarde"),
    ),
    (
        "The download was empty. Try again later",
        Said("La descarga estaba vacía. Vuelve a intentarlo más tarde"),
    ),
    (
        "The new version installs in another way. Remove the old one first, then install the new one",
        Said("La versión nueva se instala de otra manera. Quita primero la antigua e instala después la nueva"),
    ),
    (
        "It is running. Close it, then try again",
        Said("Se está ejecutando. Ciérralo y vuelve a intentarlo"),
    ),
    (
        "Another installation is under way. Try again when that is done",
        Said("Hay otra instalación en curso. Vuelve a intentarlo cuando termine"),
    ),
    (
        "One of its files is in use. Close what uses it, then try again",
        Said("Uno de sus archivos está en uso. Cierra lo que lo usa y vuelve a intentarlo"),
    ),
    (
        "It needs another program that isn't here",
        Said("Necesita otro programa que no está aquí"),
    ),
    ("The disk is full", Said("El disco está lleno")),
    (
        "There isn't enough memory. Close a few programs, then try again",
        Said("No hay memoria suficiente. Cierra algunos programas y vuelve a intentarlo"),
    ),
    (
        "Its installer needs the internet. Look at your connection, then try again",
        Said("Su instalador necesita internet. Revisa tu conexión y vuelve a intentarlo"),
    ),
    ("Restart Windows to finish it", Said("Reinicia Windows para terminar")),
    (
        "Restart Windows first, then try again",
        Said("Reinicia primero Windows y vuelve a intentarlo"),
    ),
    (
        "Windows restarts to finish it",
        Said("Windows se reinicia para terminar"),
    ),
    ("It was cancelled", Said("Se canceló")),
    (
        "Another version of it is here already",
        Said("Ya hay otra versión aquí"),
    ),
    (
        "A newer version of it is here already",
        Said("Ya hay una versión más reciente aquí"),
    ),
    (
        "Something that it needs couldn't be installed",
        Said("No se pudo instalar algo que necesita"),
    ),
    (
        "Another program uses it. Close that, then try again",
        Said("Otro programa lo usa. Ciérralo y vuelve a intentarlo"),
    ),
    ("It doesn't run on this Windows", Said("No funciona en este Windows")),
    (
        "It can't be updated. Remove it first, then install it anew",
        Said("No se puede actualizar. Quítalo primero e instálalo de nuevo"),
    ),
    (
        "It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one",
        Said(
            "Se instaló para todos los usuarios, así que hace falta un administrador. Hazlo en un terminal que se ejecute como administrador",
        ),
    ),
    ("Scoop doesn't know it any more", Said("Scoop ya no lo conoce")),
    (
        "Scoop needs Git for that. Install Git with it first",
        Said("Scoop necesita Git para eso. Instala primero Git con él"),
    ),
    ("It isn't installed any more", Said("Ya no está instalado")),
    ("Web and mail", Said("Web y correo")),
    ("Reading and writing", Said("Leer y escribir")),
    ("Pictures", Said("Imágenes")),
    ("Music and video", Said("Música y video")),
    ("Files and disks", Said("Archivos y discos")),
    ("Passwords and privacy", Said("Contraseñas y privacidad")),
    ("Windows itself", Said("El propio Windows")),
    ("Learning and code", Said("Aprender y programar")),
    ("Browser", Said("Navegador")),
    ("Mail, calendar and contacts", Said("Correo, calendario y contactos")),
    (
        "Private messages, with your phone",
        Said("Mensajes privados, con tu teléfono"),
    ),
    (
        "Documents, tables and slides",
        Said("Documentos, tablas y presentaciones"),
    ),
    (
        "Small and fast reader for PDF and e-books",
        Said("Lector pequeño y rápido para PDF y libros electrónicos"),
    ),
    (
        "Library for e-books, which it also converts",
        Said("Biblioteca de libros electrónicos, que también convierte"),
    ),
    ("Notes, on the phone too", Said("Notas, también en el teléfono")),
    (
        "Text editor for code and very long files",
        Said("Editor de texto para código y archivos muy largos"),
    ),
    ("Edits photos and other pictures", Said("Edita fotos y otras imágenes")),
    ("Develops raw photos", Said("Revela fotos RAW")),
    ("Painting", Said("Pintura")),
    (
        "Drawings and logos that can have any size",
        Said("Dibujos y logotipos de cualquier tamaño"),
    ),
    ("Models and films in 3D", Said("Modelos y películas en 3D")),
    (
        "Takes pictures and films of the screen",
        Said("Toma capturas y videos de la pantalla"),
    ),
    (
        "Plays nearly every video and sound",
        Said("Reproduce casi cualquier video y sonido"),
    ),
    ("Makes videos smaller", Said("Reduce el tamaño de los videos")),
    ("Cuts videos", Said("Edita videos")),
    (
        "Records and streams the screen and cameras",
        Said("Graba y transmite la pantalla y las cámaras"),
    ),
    ("Records and cuts sound", Said("Graba y edita sonido")),
    (
        "Packs and unpacks archives of all kinds",
        Said("Comprime y extrae archivos de todo tipo"),
    ),
    (
        "Sends files to phones and PCs nearby",
        Said("Envía archivos a teléfonos y equipos cercanos"),
    ),
    ("Downloads torrents", Said("Descarga torrents")),
    ("Shows what fills a disk", Said("Muestra qué llena un disco")),
    ("Tells how healthy a disk is", Said("Dice cómo está de salud un disco")),
    (
        "Makes USB sticks that a PC can start from",
        Said("Crea memorias USB desde las que arranca un equipo"),
    ),
    (
        "Keeps passwords in a file of your own",
        Said("Guarda las contraseñas en un archivo tuyo"),
    ),
    (
        "Keeps passwords for all your devices",
        Said("Guarda las contraseñas para todos tus dispositivos"),
    ),
    (
        "Locks disks and folders with a password",
        Said("Bloquea discos y carpetas con una contraseña"),
    ),
    (
        "Small helpers: window layouts, a color picker, other keys",
        Said("Pequeñas ayudas: diseños de ventanas, selector de color, otras teclas"),
    ),
    ("Keys and scripts of your own", Said("Teclas y scripts propios")),
    (
        "Remembers all that you copied",
        Said("Recuerda todo lo que has copiado"),
    ),
    (
        "Learns with cards, a few each day",
        Said("Aprender con tarjetas, unas pocas cada día"),
    ),
    (
        "Keeps every version of your code",
        Said("Guarda cada versión de tu código"),
    ),
    (
        "Code editor, as VS Code without what reports to Microsoft",
        Said("Editor de código, como VS Code sin lo que informa a Microsoft"),
    ),
];

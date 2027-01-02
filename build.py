#!/usr/bin/env python3
"""Genera index.html (inglés), es/index.html (español) y sitemap.xml. Uso: python3 build.py"""
import datetime, html, json, pathlib, re

ROOT = pathlib.Path(__file__).parent
SITE = "https://braytac.github.io/wlwm/"
REPO = "https://github.com/braytac/wlwm"
VERSION = "0.2.7"  # la release a la que apuntan los botones de descarga: cambiarla en cada versión
FILES = f"{REPO}/releases/download/v{VERSION}/"
LOGO = '<path d="M8 .6 13.9 4 8 7.4 2.1 4Z"/><path d="M1.3 5.3l6 3.4v6.8l-6-3.5Z"/><path d="M14.7 5.3l-6 3.4v6.8l6-3.5Z"/>'

T = {
"en": dict(
  url=SITE, root="", other=("es", "Español", "es/"), readme=f"{REPO}#readme", locale="en_US", other_locale="es_ES",
  title="wlwm: a lightweight Linux desktop that looks like Windows",
  desc="Free, lightweight Linux desktop that looks like Windows 10, 11, 7 or XP. Easy for beginners, older people and anyone who doesn't want to relearn their computer.",
  keywords="Linux desktop that looks like Windows, lightweight Linux desktop, Linux for seniors, Linux for beginners, Linux for Windows users, Windows 10 alternative, Windows XP look Linux, Windows 7 look Linux, Windows 11 look Linux, Wayland desktop environment, old PC, Rust",
  nav=[("#video", "See it change"), ("#programs", "Programs"), ("#light", "How light it is"), ("#try", "Try it"), ("#questions", "Questions")],
  h1="A Linux desktop that looks like the Windows you already know",
  lead="wlwm puts the Start button, the taskbar and the Control Panel where you expect them. It is light, free, and can look like Windows 10, 11, 7 or XP.",
  btn="Try wlwm free", cta="You can open it in a window first, without leaving your current desktop.", news="What's new in version",
  legend="Pick the look you're used to",
  looks=[("w10", "f10", "Windows 10", "linux-desktop-like-windows-10", "wlwm on Linux with the Windows 10 look: Start menu with tiles and a light taskbar", "Programs sorted by category, with tiles on the right."),
         ("w11", "f11", "Windows 11", "linux-desktop-like-windows-11", "wlwm on Linux with the Windows 11 look: centered Start menu and taskbar", "Centered taskbar and Start menu, with the programs you pin."),
         ("w7", "f7", "Windows 7", "linux-desktop-like-windows-7", "wlwm on Linux with the Windows 7 look: two-column Start menu and blue taskbar", "The two-column Start menu, with Documents and Pictures at hand."),
         ("xp", "fxp", "Windows XP", "linux-desktop-like-windows-xp", "wlwm on Linux with the Windows XP look: green Start button and blue Start menu", "The green Start button and the blue menu, on an up-to-date Linux.")],
  who_h="For people who don't want to learn the computer all over again",
  who_p="Changing systems is hard when every button moves. wlwm keeps the layout people have used for twenty years, so the computer can change underneath without the daily routine changing with it.",
  who=[("Parents and grandparents", "Someone who has always clicked Start, then a program, can keep doing exactly that. Choose the Windows they remember and leave it that way."),
       ("First time on Linux", "Your files, the Trash and the clock are where your hand already goes. Familiar shortcuts work too: Alt+Tab, Ctrl+C, Ctrl+Alt+Del."),
       ("PCs that Windows left behind", "Microsoft ended support for Windows 10 on October 14, 2025. If your PC can't move to Windows 11, Linux with wlwm can keep it in use.")],
  video_h="Change the look with a game still open",
  video_p="Open Control Panel, then Appearance, pick a Windows and press Apply. The taskbar, menu, windows and icons change on the spot, and your programs stay open. There is a dark mode too, and a screen scale that makes everything bigger.",
  video_cap="wlwm 0.2.7 going from Windows 10 to 11, 7 and XP. 21 seconds, no sound.",
  video_name="wlwm: one Linux desktop with the look of Windows 10, 11, 7 and XP",
  same_h="Everything where it used to be",
  same=["<strong>My documents, My PC and the Trash</strong> on the desktop, if you want them there",
        "<strong>Start menu</strong> with your programs, and search as soon as you type",
        "<strong>Taskbar</strong> with open windows, volume, network, battery and clock",
        "<strong>Two windows side by side</strong>: drag each one to an edge of the screen",
        "<strong>Control Panel</strong> with the familiar categories from Windows XP",
        "<strong>Videos without interruptions</strong>: the screen stays on while VLC or SMPlayer is playing"],
  desk_alt="Linux desktop with a documents folder and a picture viewer side by side, with the Windows 10 look", desk_cap="Documents on one side and a picture on the other.",
  prog_h="Install programs without typing commands",
  prog_p=["In Control Panel, “Add or Update Programs” searches your distribution's own collection: more than 27,000 entries on Ubuntu 24.04. Type what you are looking for, tick it and install it.",
          "Before adding or updating, it shows everything that will change. To uninstall, choose from a list with icons and sizes, and it warns you if something else depends on that program."],
  prog_alt="Add or Update Programs window in wlwm, with a search for chess games", 
  help_h="If you look after someone else's computer",
  help_p="Updates, programs that start by themselves, accounts, power and even systemd services have their own window. Leave everything ready, choose the look they remember, and they only need the Start button.",
  light_h="Light enough to leave the computer to you",
  light_p="wlwm is written in Rust, with its own taskbar, menu and Control Panel, and no web browser hidden inside. It redraws the screen only when something changes.",
  nums=[("124 MB", "of memory for the whole desktop"), ("0.1 %", "of processor while nothing happens"), ("20 MB", "to download")],
  light_n="Measured on wlwm 0.2.7, 64-bit, on Ubuntu 24.04 at 1280×800, without a graphics card and with no programs open. Processor use was measured over 20 seconds. Figures vary from one computer to another. The package size doesn't include its dependencies, or the icons and wallpapers downloaded at first sign-in.",
  inst_h="Try it today. Your desktop stays as it is.",
  inst_p="wlwm installs next to what you already have. Open it in a window, look around, and decide later.",
  steps_h=("Download it", "Install it", "Open it in a window", "Stay, if you like it"),
  s1="For a regular PC, 64-bit:", arm="ARM computers and other files",
  s2="Open a terminal in the download folder and use the line for your system. On Debian and Ubuntu you can also open the file with GDebi.",
  s3="From a terminal, run <code>wlwm-session</code>. wlwm appears inside a window on your current desktop, and closing the window ends it. Keep the internet connected the first time: it downloads the icons, themes and wallpapers. Shut down and restart inside that window are real, so leave those for later.",
  s4="Sign out, choose “wlwm” on the login screen and sign in. To go back, choose your old desktop in the same place.",
  th=("Distribution", "Install", "Remove"), more="Other distributions, and how to build it", others="Others, with glibc 2.39 or later", arch="extract the recipe and run ",
  extract="extract it and run ", deb="Debian 13, Ubuntu 24.04 or later", rpm="Fedora 44 or later", other_sys="Other distributions",
  q_h="Questions",
  faq=[("Is wlwm a version of Windows?", "No. It is a desktop for Linux with a similar look. It is an independent project, not affiliated with Microsoft."),
       ("Can I use my Windows programs?", "wlwm runs Linux programs. Many well-known ones, such as Firefox, Chrome, LibreOffice and VLC, have a Linux version, but a Windows .exe does not open by itself."),
       ("Is it a good choice for an older person?", "That is one of the reasons it exists: the screen can look like the Windows they already use. We suggest that someone in the family installs it and sets it up the first time."),
       ("Will it work on an old computer?", "It can draw the screen without a graphics card, and the desktop itself uses little memory. The computer needs a 64-bit processor and a recent Linux, such as Debian 13 or Ubuntu 24.04. The browser you use will need more memory than wlwm."),
       ("Do I lose my current desktop or my files?", "No. wlwm installs alongside GNOME, KDE Plasma, Xfce or whichever you have, and you choose which one to use when you sign in. It can be removed with one command."),
       ("How much does it cost?", "Nothing. It is free software under the GPL 3.0 license, and the code is on GitHub.")],
  end_h="Five minutes, one window, and the Start button where you left it", foot=f'wlwm is free software (<a href="{REPO}/blob/main/LICENSE">GPL-3.0-or-later</a>). Independent project, not affiliated with Microsoft. Windows is a trademark of Microsoft.',
  code="Source code on GitHub", issues="Report a problem", shots="Click the picture to see it full size."),
"es": dict(
  url=SITE + "es/", root="../", other=("en", "English", "../"), readme=f"{REPO}/blob/main/README_es.md", locale="es_ES", other_locale="en_US",
  title="wlwm: escritorio Linux liviano parecido a Windows",
  desc="Escritorio Linux gratis y liviano, parecido a Windows 10, 11, 7 o XP. Fácil para principiantes, personas mayores y quienes no quieren aprender todo de nuevo.",
  keywords="Linux parecido a Windows, escritorio Linux liviano, Linux ligero, Linux para personas mayores, Linux para principiantes, Linux para usuarios de Windows, alternativa a Windows 10, Linux con aspecto de Windows XP, Linux con aspecto de Windows 7, entorno de escritorio Wayland, PC antigua, Rust",
  nav=[("#video", "Míralo cambiar"), ("#programs", "Programas"), ("#light", "Qué tan liviano es"), ("#try", "Pruébalo"), ("#questions", "Preguntas")],
  h1="Un escritorio Linux parecido al Windows que ya conoces",
  lead="wlwm pone el botón Inicio, la barra de tareas y el Panel de control donde los esperas. Es liviano, gratuito y puede verse como Windows 10, 11, 7 o XP.",
  btn="Probar wlwm gratis", cta="Puedes abrirlo primero en una ventana, sin salir de tu escritorio actual.", news="Novedades de la versión",
  legend="Elige el aspecto al que estás acostumbrado",
  looks=[("w10", "f10", "Windows 10", "linux-desktop-like-windows-10", "wlwm en Linux con aspecto de Windows 10: menú Inicio con mosaicos y barra de tareas clara", "Los programas por categoría y los mosaicos a la derecha."),
         ("w11", "f11", "Windows 11", "linux-desktop-like-windows-11", "wlwm en Linux con aspecto de Windows 11: menú Inicio y barra de tareas centrados", "Barra y menú Inicio centrados, con los programas que fijes."),
         ("w7", "f7", "Windows 7", "linux-desktop-like-windows-7", "wlwm en Linux con aspecto de Windows 7: menú Inicio de dos columnas y barra azul", "El menú Inicio de dos columnas, con Documentos e Imágenes a mano."),
         ("xp", "fxp", "Windows XP", "linux-desktop-like-windows-xp", "wlwm en Linux con aspecto de Windows XP: botón Inicio verde y menú azul", "El botón Inicio verde y el menú azul, sobre un Linux actualizado.")],
  who_h="Para quienes no quieren aprender a usar la computadora de nuevo",
  who_p="Cambiar de sistema cuesta cuando todos los botones cambian de lugar. wlwm conserva la disposición que la gente usa desde hace veinte años: la computadora cambia por dentro y la rutina de todos los días sigue igual.",
  who=[("Padres y abuelos", "Quien siempre hizo clic en Inicio y después en un programa puede seguir haciendo lo mismo. Elige el Windows que recuerda y déjalo así."),
       ("Primera vez en Linux", "Tus archivos, la Papelera y el reloj están donde ya va la mano. También funcionan los atajos conocidos: Alt+Tab, Ctrl+C, Ctrl+Alt+Supr."),
       ("Equipos que Windows dejó atrás", "Microsoft terminó el soporte de Windows 10 el 14 de octubre de 2025. Si tu PC no puede pasar a Windows 11, Linux con wlwm puede mantenerla en uso.")],
  video_h="Cambia el aspecto con un juego abierto",
  video_p="Abre el Panel de control, entra en Apariencia, elige un Windows y pulsa Aplicar. La barra, el menú, las ventanas y los íconos cambian en el momento y tus programas siguen abiertos. También hay modo oscuro, y una escala de pantalla para ver todo más grande.",
  video_cap="wlwm 0.2.7 pasa de Windows 10 a 11, 7 y XP. 21 segundos, sin sonido.",
  video_name="wlwm: un escritorio Linux con el aspecto de Windows 10, 11, 7 y XP",
  same_h="Todo donde estaba",
  same=["<strong>Mis documentos, Mi PC y la Papelera</strong> en el escritorio, si los quieres ahí",
        "<strong>Menú Inicio</strong> con tus programas, y búsqueda apenas empiezas a escribir",
        "<strong>Barra de tareas</strong> con las ventanas abiertas, el volumen, la red, la batería y el reloj",
        "<strong>Dos ventanas lado a lado</strong>: arrastra cada una a un borde de la pantalla",
        "<strong>Panel de control</strong> con las categorías conocidas de Windows XP",
        "<strong>Videos sin interrupciones</strong>: la pantalla no se apaga mientras VLC o SMPlayer reproducen"],
  desk_alt="Escritorio Linux con una carpeta de documentos y un visor de imágenes lado a lado, con aspecto de Windows 10", desk_cap="Los documentos de un lado y una imagen del otro.",
  prog_h="Instala programas sin escribir comandos",
  prog_p=["En el Panel de control, «Agregar o actualizar programas» busca en la colección de tu propia distribución: más de 27 000 entradas en Ubuntu 24.04. Escribe lo que necesitas, márcalo e instálalo.",
          "Antes de agregar o actualizar, muestra todo lo que va a cambiar. Para desinstalar, eliges de una lista con íconos y tamaños, y te avisa si otra cosa depende de ese programa."],
  prog_alt="Ventana Agregar o actualizar programas de wlwm, con una búsqueda de juegos de ajedrez",
  help_h="Si cuidas la computadora de otra persona",
  help_p="Las actualizaciones, los programas que arrancan solos, las cuentas, la energía y hasta los servicios de systemd tienen su ventana. Deja todo listo, elige el aspecto que esa persona recuerda y solo le hará falta el botón Inicio.",
  light_h="Liviano, para que la computadora quede para ti",
  light_p="wlwm está escrito en Rust, con barra, menú y Panel de control propios, y sin un navegador web escondido adentro. Solo vuelve a dibujar la pantalla cuando algo cambia.",
  nums=[("124 MB", "de memoria para todo el escritorio"), ("0,1 %", "de procesador cuando no pasa nada"), ("20 MB", "de descarga")],
  light_n="Medido con wlwm 0.2.7 de 64 bits en Ubuntu 24.04 a 1280×800, sin placa de video y sin programas abiertos. El uso del procesador se midió durante 20 segundos. Los valores cambian de un equipo a otro. El tamaño del paquete no incluye sus dependencias ni los íconos y fondos que se descargan en el primer inicio de sesión.",
  inst_h="Pruébalo hoy. Tu escritorio queda como está.",
  inst_p="wlwm se instala junto a lo que ya tienes. Ábrelo en una ventana, recórrelo y decide después.",
  steps_h=("Descárgalo", "Instálalo", "Ábrelo en una ventana", "Quédate, si te gusta"),
  s1="Para una PC común, de 64 bits:", arm="Equipos ARM y otros archivos",
  s2="Abre una terminal en la carpeta de la descarga y usa la línea de tu sistema. En Debian y Ubuntu también puedes abrir el archivo con GDebi.",
  s3="Desde una terminal, ejecuta <code>wlwm-session</code>. wlwm aparece dentro de una ventana de tu escritorio actual, y al cerrarla se termina. La primera vez, hazlo con internet: descarga los íconos, los temas y los fondos. Apagar y reiniciar desde esa ventana son de verdad, así que déjalos para otro momento.",
  s4="Cierra la sesión, elige «wlwm» en la pantalla de inicio y vuelve a entrar. Para volver atrás, elige tu escritorio anterior en el mismo lugar.",
  th=("Distribución", "Instalar", "Quitar"), more="Otras distribuciones y cómo compilarlo", others="Otras, con glibc 2.39 o posterior", arch="extrae la receta y ejecuta ",
  extract="extráelo y ejecuta ", deb="Debian 13, Ubuntu 24.04 o posterior", rpm="Fedora 44 o posterior", other_sys="Otras distribuciones",
  q_h="Preguntas frecuentes",
  faq=[("¿wlwm es una versión de Windows?", "No. Es un escritorio para Linux con un aspecto parecido. Es un proyecto independiente, sin relación con Microsoft."),
       ("¿Puedo usar mis programas de Windows?", "wlwm usa programas de Linux. Muchos de los conocidos, como Firefox, Chrome, LibreOffice y VLC, tienen versión para Linux, pero un .exe de Windows no se abre por sí solo."),
       ("¿Sirve para una persona mayor?", "Es una de las razones por las que existe: la pantalla puede verse como el Windows que ya usa. Recomendamos que alguien de la familia lo instale y lo configure la primera vez."),
       ("¿Funciona en una computadora antigua?", "Puede dibujar la pantalla sin placa de video, y el escritorio en sí usa poca memoria. El equipo necesita un procesador de 64 bits y un Linux reciente, como Debian 13 o Ubuntu 24.04. El navegador que uses va a pedir más memoria que wlwm."),
       ("¿Pierdo mi escritorio actual o mis archivos?", "No. wlwm se instala junto a GNOME, KDE Plasma, Xfce o el que tengas, y al iniciar sesión eliges cuál usar. Se quita con un solo comando."),
       ("¿Cuánto cuesta?", "Nada. Es software libre con licencia GPL 3.0 y el código está en GitHub.")],
  end_h="Cinco minutos, una ventana y el botón Inicio donde lo dejaste", foot=f'wlwm es software libre (<a href="{REPO}/blob/main/LICENSE">GPL-3.0 o posterior</a>). Proyecto independiente, sin relación con Microsoft. Windows es una marca registrada de Microsoft.',
  code="Código fuente en GitHub", issues="Informar un problema", shots="Haz clic en la imagen para verla en tamaño completo."),
}

def pic(t, lang, name, alt, eager=False):
    b = f"{t['root']}img/{name}-{lang}"
    load = 'fetchpriority="high"' if eager else 'loading="lazy"'
    return (f'<a href="{b}.webp"><img src="{b}.webp" srcset="{b}-800.webp 800w, {b}.webp 1600w" sizes="(max-width:1120px) 94vw, 1072px" '
            f'width="1600" height="900" alt="{html.escape(alt)}" {load}></a>')

def page(lang):
    t = T[lang]; r = t["root"]; rel = f"{REPO}/releases/latest"
    og = f"{SITE}img/wlwm-{lang}.jpg"
    ld = {"@context": "https://schema.org", "@graph": [
        {"@type": "SoftwareApplication", "name": "wlwm", "description": t["desc"], "url": t["url"], "inLanguage": lang,
         "applicationCategory": "UtilitiesApplication", "applicationSubCategory": "Desktop environment", "operatingSystem": "Linux",
         "downloadUrl": rel, "sameAs": REPO, "license": "https://www.gnu.org/licenses/gpl-3.0.html", "isAccessibleForFree": True,
         "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"}, "keywords": t["keywords"],
         "softwareVersion": VERSION, "screenshot": [f"{SITE}img/{l[3]}-{lang}.webp" for l in t["looks"]], "author": {"@type": "Person", "name": "braytac", "url": "https://github.com/braytac"}},
        {"@type": "VideoObject", "name": t["video_name"], "description": t["video_p"], "inLanguage": lang, "uploadDate": "2027-01-02T00:00:00Z", "duration": "PT21S",
         "thumbnailUrl": f"{SITE}img/video-{lang}.webp", "contentUrl": f"{SITE}img/wlwm-{lang}.mp4"},
        {"@type": "FAQPage", "inLanguage": lang, "mainEntity": [
            {"@type": "Question", "name": q, "acceptedAnswer": {"@type": "Answer", "text": a}} for q, a in t["faq"]]}]}
    looks = "".join(f'<input type="radio" name="look" id="{i}"{" checked" if n == 0 else ""}><label for="{i}">{name}</label>'
                    for n, (i, _, name, *_x) in enumerate(t["looks"]))
    looks += "".join(f'\n<figure class="{c}">{pic(t, lang, f, alt, n == 0)}<figcaption>{cap} {t["shots"]}</figcaption></figure>'
                     for n, (_, c, _n, f, alt, cap) in enumerate(t["looks"]))
    rows = [(t["deb"], "<code>sudo apt install ./wlwm_*.deb</code>", "<code>sudo apt purge wlwm</code>"),
            (t["rpm"], "<code>sudo dnf install ./wlwm-*.rpm</code>", "<code>sudo dnf remove wlwm</code>"),
            ("Arch", t["arch"] + "<code>makepkg -si</code>", "<code>sudo pacman -Rns wlwm-bin</code>"),
            (t["others"], t["extract"] + "<code>sudo ./install.sh</code>", "<code>sudo /usr/share/wlwm/install.sh remove</code>")]
    o = t["other"]
    return f"""<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{t['title']}</title>
<meta name="description" content="{html.escape(t['desc'])}">
<meta name="keywords" content="{t['keywords']}">
<meta name="robots" content="index, follow, max-image-preview:large">
<link rel="canonical" href="{t['url']}">
<link rel="alternate" hreflang="en" href="{SITE}">
<link rel="alternate" hreflang="es" href="{SITE}es/">
<link rel="alternate" hreflang="x-default" href="{SITE}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="wlwm">
<meta property="og:locale" content="{t['locale']}">
<meta property="og:locale:alternate" content="{t['other_locale']}">
<meta property="og:url" content="{t['url']}">
<meta property="og:title" content="{t['title']}">
<meta property="og:description" content="{html.escape(t['desc'])}">
<meta property="og:image" content="{og}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="{t['h1']}">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" type="image/svg+xml" href="{r}favicon.svg">
<link rel="stylesheet" href="{r}style.css">
<script type="application/ld+json">{json.dumps(ld, ensure_ascii=False)}</script>
</head>
<body>
<header class="wrap top">
<a class="brand" href="./"><svg viewBox="0 0 16 16" aria-hidden="true">{LOGO}</svg>wlwm</a>
<nav>{"".join(f'<a href="{h}">{x}</a>' for h, x in t['nav'])}<a href="{o[2]}" lang="{o[0]}" hreflang="{o[0]}">{o[1]}</a></nav>
</header>
<main>
<div class="wrap">
<h1>{t['h1']}</h1>
<p class="lead">{t['lead']}</p>
<div class="cta"><a class="btn" href="#try">{t['btn']}</a><span class="note">{t['cta']}<br><a href="{REPO}/releases/tag/v{VERSION}">{t['news']} {VERSION}</a></span></div>
<fieldset class="looks"><legend>{t['legend']}</legend>
{looks}
</fieldset>
</div>
<section id="video"><div class="wrap split wide">
<div><h2>{t['video_h']}</h2><p>{t['video_p']}</p></div>
<figure><video controls muted playsinline preload="none" width="1280" height="720" poster="{r}img/video-{lang}.webp" aria-label="{t['video_name']}"><source src="{r}img/wlwm-{lang}.mp4" type="video/mp4"></video><figcaption>{t['video_cap']}</figcaption></figure>
</div></section>
<section class="band" id="who"><div class="wrap">
<h2>{t['who_h']}</h2>
<p>{t['who_p']}</p>
<div class="who">{"".join(f'<div><h3>{h}</h3><p>{p}</p></div>' for h, p in t['who'])}</div>
</div></section>
<section id="familiar"><div class="wrap split">
<div><h2>{t['same_h']}</h2>
<ul class="same">{"".join(f'<li>{x}</li>' for x in t['same'])}</ul></div>
<figure>{pic(t, lang, 'linux-windows-side-by-side', t['desk_alt'])}<figcaption>{t['desk_cap']}</figcaption></figure>
</div></section>
<section class="band" id="programs"><div class="wrap split">
<img class="dlg" src="{r}img/install-programs-linux-{lang}.webp" width="676" height="543" alt="{t['prog_alt']}" loading="lazy">
<div><h2>{t['prog_h']}</h2>{"".join(f'<p>{x}</p>' for x in t['prog_p'])}
<h3>{t['help_h']}</h3><p>{t['help_p']}</p></div>
</div></section>
<section id="light"><div class="wrap">
<h2>{t['light_h']}</h2>
<p>{t['light_p']}</p>
<dl class="nums">{"".join(f'<div><dt>{b}</dt><dd>{a}</dd></div>' for a, b in t['nums'])}</dl>
<p class="note">{t['light_n']}</p>
</div></section>
<section class="band" id="try"><div class="wrap">
<h2>{t['inst_h']}</h2>
<p>{t['inst_p']}</p>
<ol class="steps">
<li><h3>{t['steps_h'][0]}</h3><p>{t['s1']}</p>
<div class="files"><a href="{FILES}wlwm_{VERSION}_amd64.deb"><b>.deb</b> {t['deb']}</a><a href="{FILES}wlwm-{VERSION}-1.fc44.x86_64.rpm"><b>.rpm</b> {t['rpm']}</a><a href="{FILES}wlwm-bin-{VERSION}-1.src.tar.gz"><b>PKGBUILD</b> Arch</a><a href="{FILES}wlwm-{VERSION}-x86_64.tar.zst"><b>.tar.zst</b> {t['other_sys']}</a></div>
<p><a href="{rel}">{t['arm']}</a></p></li>
<li><h3>{t['steps_h'][1]}</h3><p>{t['s2']}</p>
<div class="scroll" tabindex="0"><table><thead><tr>{"".join(f'<th scope="col">{x}</th>' for x in t['th'])}</tr></thead>
<tbody>{"".join(f'<tr><th scope="row">{a}</th><td>{b}</td><td>{c}</td></tr>' for a, b, c in rows)}</tbody></table></div>
<p><a href="{t['readme']}">{t['more']}</a></p></li>
<li><h3>{t['steps_h'][2]}</h3><p>{t['s3']}</p></li>
<li><h3>{t['steps_h'][3]}</h3><p>{t['s4']}</p></li>
</ol>
</div></section>
<section id="questions"><div class="wrap">
<h2>{t['q_h']}</h2>
{"".join(f'<details{" open" if n == 0 else ""}><summary>{q}</summary><p>{a}</p></details>' for n, (q, a) in enumerate(t['faq']))}
</div></section>
<section class="band"><div class="wrap">
<h2>{t['end_h']}</h2>
<div class="cta" style="margin-bottom:0"><a class="btn" href="#try">{t['btn']}</a><a href="{REPO}">{t['code']}</a></div>
</div></section>
</main>
<footer><div class="wrap"><p>{t['foot']}</p><p><a href="{REPO}/issues">{t['issues']}</a></p></div></footer>
</body>
</html>
"""

def main():
    for lang, path in (("en", "index.html"), ("es", "es/index.html")):
        (ROOT / path).write_text(page(lang))
    today = datetime.date.today().isoformat()
    alt = f'<xhtml:link rel="alternate" hreflang="en" href="{SITE}"/><xhtml:link rel="alternate" hreflang="es" href="{SITE}es/"/>'
    (ROOT / "sitemap.xml").write_text('<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n'
        + "".join(f"<url><loc>{u}</loc><lastmod>{today}</lastmod>{alt}</url>\n" for u in (SITE, SITE + "es/")) + "</urlset>\n")
    (ROOT / "favicon.svg").write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#0a66c8">{LOGO}</svg>\n')
    (ROOT / ".nojekyll").touch()

main()

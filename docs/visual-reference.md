# Referencias visuales

Las capturas están en `reference/`, fuera del repositorio. Solo sirven para medir y comparar.
Las miré todas antes de aceptarlas. Fecha de descarga: 2026-12-27.

## Resultado

- **53 capturas aceptadas.** Las de Windows 10 y 11 son casi todas JPEG; las de XP son PNG.
- **La cobertura mínima con Windows real no está completa.** Los huecos se cubren con dos
  recreaciones web, y cada valor indica de dónde salió.
- Google Imágenes no entregó resultados a la descarga automática, y Wikimedia Commons,
  TenForums y Pureinfotech rechazaron los pedidos. No intenté evadirlos.
- Todas las de Windows 10 son de Windows Central, y las de Windows 11 de Windows Central y
  ElevenForum. La condición de "dos fuentes distintas" se cumple en pocas celdas: hay
  artículos distintos, pero del mismo sitio.

## Cobertura

Cantidad de capturas útiles. **✗** es un hueco; "color" indica que la imagen está reescalada y
no sirve para geometría.

| Elemento | 10 claro | 10 oscuro | 11 claro | 11 oscuro |
|---|---|---|---|---|
| Barra: normal y activa | 8 | 4 (2 color) | 6 | 3 (2 color) |
| Barra: hover | ✗ | ✗ | ✗ | ✗ |
| Menú inicio | 5 | 4 (2 color) | 2 | 2 (1 color) |
| Todas las aplicaciones | 4 | 2 (1 color) | 3 | 1 (color) |
| Búsqueda | 2 | 1 | ✗ | ✗ |
| Systray | 1 | 5 | 5 | 3 |
| Panel de íconos ocultos | ✗ | ✗ | ✗ | 1 |
| Volumen | ✗ | ✗ | 1 | ✗ |
| Red | ✗ | ✗ | ✗ | ✗ |
| Calendario | ✗ | 1 | 2 | 1 (color) |
| Centro de actividades / ajustes rápidos | 1 | 2 (1 color) | 1 | 2 |
| Notificaciones | ✗ | 2 | 5 | 1 (color) |
| Menús contextuales | 3 | 2 | 4 | 2 (1 color) |
| Bordes y botones de ventana | 1 | 1 | 1 | 1 |

Windows XP: vista por categorías, vista clásica y cinco diálogos, todos PNG al 100 % de una
sola fuente. Falta una segunda fuente.

### Cómo se cubren los huecos

No se van a conseguir más capturas reales. Los huecos se cubren con dos recreaciones web, con la
precedencia del [ADR 0004](adr/0004-recreaciones-como-referencia.md). La tabla de arriba cuenta
solo capturas de Windows real y no cambia.

| Proyecto | Revisión | Licencia | Modos |
|---|---|---|---|
| [Win10online](https://github.com/siquan001/Win10online) | `0d15ba8` | propia, pide atribución | barra y paneles oscuros; ventanas y menú contextual claros |
| [win11React](https://github.com/blueedgetechno/win11React) | `afb02e7` | CC0 | claro y oscuro |

| Hueco | Con qué se cubre |
|---|---|
| Hover de la barra | Win10online (oscuro), win11React |
| Hover de los botones de ventana | Win10online, win11React |
| Volumen, Windows 10 | Win10online (oscuro); Windows 11 usa los ajustes rápidos |
| Búsqueda, Windows 11 | win11React |
| Íconos ocultos, Windows 11 claro | win11React y la captura real oscura |
| Inicio y todas las aplicaciones, Windows 11 oscuro | win11React y la geometría real del claro |
| Volumen, calendario y menú contextual, Windows 11 oscuro | win11React |

**Lo que las recreaciones tampoco muestran completo** se arma con sus propias piezas:

| Elemento | Qué se toma |
|---|---|
| Lista de redes, Windows 10 | panel de red de Win10online (400x600, vacío) con filas de 40 de su menú de energía |
| Lista de redes, Windows 11 | panel de ajustes rápidos real con filas de 42 de win11React |
| Íconos ocultos, Windows 10 | panel de Win10online (80x40, vacío), con celdas de 40 |
| Paneles de Windows 10 claro | geometría del modo oscuro con los colores claros del menú contextual y las ventanas de Win10online |

Windows XP no está en ninguno de los dos: queda con sus ocho capturas reales de una sola fuente.

### Qué tan fieles son las recreaciones

| Medida | Windows real | Recreación |
|---|---|---|
| Windows 11: alto de barra | 48 | 48 |
| Windows 11: separación de botones | 44 | 44 |
| Windows 11: menú Inicio | 640x724 | 640x720 |
| Windows 11: pie del menú | 64 | 64 |
| Windows 11: caja de búsqueda, ancho | 574 | 576 |
| Windows 11: ajustes rápidos | 358x428 | 360x391 |
| Windows 11: botón de ventana, ancho | 46 | 48 |
| Windows 11 oscuro: barra | `#202022` | `#202020` |
| Windows 11 oscuro: Inicio | `#242424` | `#242424` |
| Windows 10: alto de barra | 40 | 45 |
| Windows 10: botón de la barra | 48 | 50 |
| Windows 10: menú Inicio | 648x640 | 600x600 |
| Windows 10: fila de la lista | 36 | 50 |
| Windows 10: centro de actividades | 396 | 400 |
| Windows 10: botón de ventana, ancho | 46 | 50 |

win11React es una buena aproximación. Win10online no sirve para geometría fina: de él se toman
solo valores sin medida real legible. Los colores de la recreación son los de su CSS sin la opacidad.

Los valores salen de ejecutar ambos proyectos con `tools/visual-ref/recreations.js` a 1920x1080
y están en `tools/visual-ref/recreations.json`. Sus capturas van en `reference/win10-recreacion/`
y `reference/win11-recreacion/`, también fuera del repositorio.

## Qué confirman las medidas

| Especificación, sección 7 | Medido |
|---|---|
| Barra de Windows 10 de 40 | 40, en cinco capturas |
| Botón de Windows 10 de 48 | 48 |
| Barra de Windows 11 de 48 | 47 o 48, según el borde superior de 1 px se distinga o no |
| Botón de Windows 11 de ~44 | 44 de separación entre botones (a ojo sobre la captura), con fondo visible de 39 a 40 |

El botón de ventana mide 46 de ancho en los dos Windows (45,5 a 46,7 en cuatro capturas).

Otros valores: menú de Windows 11 de 640x724 a 13 px de la barra; ajustes rápidos de 358 de
ancho; centro de actividades de Windows 10 de 396; mosaicos de 48, 100 y 204 con 4 de
separación. Los bordes semitransparentes de 1 px explican diferencias de 1 o 2 px. Los radios
de 8 en paneles de Windows 11 coinciden con la guía de Microsoft; los de 4 en botones salen de
esa guía y la medición no alcanza para confirmarlos.

## Límites de los colores

La transparencia mezcla el fondo de pantalla: la barra clara de Windows 11 midió `#cfeef2` y
`#d7eac1` en dos capturas. Solo la barra oscura de Windows 11 coincide en tres (`#201f24`,
`#212123`, `#202022`). En `skin.toml`, los demás fondos salen de
las recreaciones. El único fondo que queda "mezclado" es la barra clara de Windows 10, que
Win10online no tiene.

## Comparación de la Fase 4

`tools/visual-ref/compare.py` mide los mismos bordes y zonas planas en la captura de Windows y en la
de wlwm, dibujada al mismo tamaño y escala. Las posiciones van en píxeles.

| Captura | Elemento | Windows | wlwm | Diferencia | |
|---|---|---|---|---|---|
| dark.png | menú: arriba | 78 | 78 | 0 px | ✓ |
| dark.png | menú: derecha | 648 | 648 | 0 px | ✓ |
| dark.png | barra: arriba | 718 | 718 | 0 px | ✓ |
| dark.png | botón inicio: derecha | 48 | 48 | 0 px | ✓ |
| dark.png | mosaicos medianos y anchos, x | 324 424 428 632 | 324 424 428 632 | 0 px | ✓ |
| dark.png | mosaicos y grupos, y | 127 227 231 331 371 471 | 127 227 231 331 371 471 | 0 px | ✓ |
| dark.png | mosaicos chicos, x | 428 476 480 528 | 428 476 480 528 | 0 px | ✓ |
| dark.png | mosaicos chicos, y | 371 419 423 471 | 371 419 423 471 | 0 px | ✓ |
| dark.png | marcas de abierto, x | 151 191 200 240 | 151 191 200 240 | 0 px | ✓ |
| dark.png | marca de abierto, y | 756 | 756 | 0 px | ✓ |
| dark.png | marca de abierto | #81b2da | #77b8e8 | ΔE 2.9 | ✓ |
| dark.png | fondo del menú | #34241d | #2b2b2b | ΔE 9.7 | ✗ |
| dark.png | fondo de la barra | #150e04 | #101010 | ΔE 4.7 | ✗ |
| dark.png | botón inicio, abierto | #433a35 | #404040 | ΔE 5.7 | ✗ |
| dark-menu.png | menú contextual: ancho | 577 835 | 577 835 | 0 px | ✓ |
| dark-menu.png | fila elegida, y | 0 30 | 0 30 | 0 px | ✓ |
| light.png | menú: arriba | 168 | 168 | 0 px | ✓ |
| light.png | menú: derecha | 972 | 972 | 0 px | ✓ |
| light.png | mosaicos, x | 324 424 428 528 532 632 648 748 752 852 856 956 | 324 424 428 528 532 632 648 748 752 852 856 956 | 0 px | ✓ |
| light.png | mosaicos, y | 217 317 321 421 425 525 529 629 | 217 317 321 421 425 525 529 629 | 0 px | ✓ |
| light.png | marca de abierto, x | 0 40 | 0 40 | 0 px | ✓ |
| light.png | marca de abierto, y | 0 | 0 | 0 px | ✓ |
| light.png | marca de abierto | #0e5b9a | #0063b1 | ΔE 3.6 | ✗ |
| light.png | fondo del menú | #e9d8c9 | #e4e4e4 | ΔE 8.9 | ✗ |
| light.png | fondo de la barra | #ecdfd7 | #dadddc | ΔE 7.6 | ✗ |
| light.png | mosaico | #f3e9df | #efefef | ΔE 5.8 | ✗ |
| light-menu.png | menú contextual: ancho | 0 258 | 0 258 | 0 px | ✓ |
| light-menu.png | fila elegida, y | 0 30 | 0 30 | 0 px | ✓ |
| dark-search.png | fondo de la búsqueda | #2e2e2e | #2b2b2b | ΔE 1.0 | ✓ |
| dark-search.png | tarjeta del resultado | #4c4c4c | #4b4b4b | ΔE 0.3 | ✓ |

23 de 30 dentro de 1 px y ΔE 3

Lo que no llega son fondos translúcidos: Windows deja ver el fondo de pantalla y wlwm usa un color
sólido ([ADR 0011](adr/0011-barra-y-menu.md)). La marca clara mide 2 px y la compresión JPEG la mezcla con la
barra; en los mosaicos, que son planos, el mismo acento mide `#0063b1`.

## Comparación de Windows 7 y XP

`compare.py --list=compare-7-xp.json` hace lo mismo con estas dos skins. XP se comparó a 800x600 y Windows 7 a
1024x768, los tamaños de las capturas.

| Captura | Elemento | Windows | wlwm | Diferencia | |
|---|---|---|---|---|---|
| xp-menu.png | menú: arriba, encabezado y pie | 93 157 529 | 92 157 529 | 1 px | ✓ |
| xp-menu.png | menú: columnas y derecha | 190 378 380 | 190 378 380 | 0 px | ✓ |
| xp-menu.png | primera línea de la derecha | 329 | 329 | 0 px | ✓ |
| xp-menu.png | botón inicio: derecha | 97 | 97 | 0 px | ✓ |
| xp-menu.png | barra: arriba | 570 | 570 | 0 px | ✓ |
| xp-menu.png | encabezado, arriba | #0f61cc | #1062cd | ΔE 0.4 | ✓ |
| xp-menu.png | encabezado, abajo | #3d89e7 | #3d89e7 | ΔE 0.0 | ✓ |
| xp-menu.png | columna izquierda | #ffffff | #ffffff | ΔE 0.0 | ✓ |
| xp-menu.png | columna derecha | #d3e5fa | #d3e5fa | ΔE 0.0 | ✓ |
| xp-menu.png | pie, arriba | #3e89e3 | #3e88e4 | ΔE 0.3 | ✓ |
| xp-menu.png | pie, abajo | #1266d3 | #1266d4 | ΔE 0.3 | ✓ |
| xp-menu.png | barra, arriba | #245dd7 | #245dd7 | ΔE 0.0 | ✓ |
| xp-menu.png | barra, medio | #245ddb | #245edc | ΔE 0.2 | ✓ |
| xp-menu.png | barra, abajo | #245edc | #245edb | ΔE 0.1 | ✓ |
| xp-menu.png | zona de notificación | #0e89e7 | #0e8be8 | ΔE 0.7 | ✓ |
| xp-window.png | botón inicio, arriba | #2a862a | #2a872a | ΔE 0.6 | ✓ |
| xp-window.png | botón inicio, medio | #1a901a | #178a18 | ΔE 2.1 | ✓ |
| xp-window.png | título: alto | 0 28 | 0 29 | 1 px | ✓ |
| xp-window.png | botón cerrar, x | 0 21 | 0 21 | 0 px | ✓ |
| xp-window.png | botón cerrar, y | 0 20 | 0 20 | 0 px | ✓ |
| xp-window.png | título, arriba | #0372ff | #016bfd | ΔE 2.5 | ✓ |
| xp-window.png | título, medio | #0055ea | #0056e6 | ΔE 0.6 | ✓ |
| xp-window.png | título, abajo | #0168fe | #0165fd | ΔE 0.9 | ✓ |
| xp-window.png | borde | #166aee | #0855dd | ΔE 7.3 | ✗ |
| win7-menu.png | menú: arriba y parte blanca | 253 261 | 253 260 | 1 px | ✓ |
| win7-menu.png | menú: columnas y derecha | 9 259 411 | 8 258 410 | 1 px | ✓ |
| win7-menu.png | línea de «Todos los programas» | 643 | 643 | 0 px | ✓ |
| win7-menu.png | pie: arriba | 674 | 674 | 0 px | ✓ |
| win7-menu.png | campo de búsqueda, x | 22 242 | 23 243 | 1 px | ✓ |
| win7-menu.png | campo de búsqueda, y | 687 707 | 686 708 | 1 px | ✓ |
| win7-menu.png | botón de apagado: izquierda | 268 | 268 | 0 px | ✓ |
| win7-menu.png | barra: arriba | 729 | 729 | 0 px | ✓ |
| win7-menu.png | «Mostrar escritorio» | 1009 | 1009 | 0 px | ✓ |
| win7-menu.png | columna izquierda | #ffffff | #ffffff | ΔE 0.0 | ✓ |
| win7-menu.png | columna derecha, arriba | #617181 | #637282 | ΔE 0.6 | ✓ |
| win7-menu.png | columna derecha, medio | #434d57 | #444e58 | ΔE 0.3 | ✓ |
| win7-menu.png | columna derecha, abajo | #6c7d8e | #6d7e8e | ΔE 0.3 | ✓ |
| win7-menu.png | pie, izquierda | #f2f5fe | #eff4fb | ΔE 1.6 | ✓ |
| win7-menu.png | barra | #a7c1dc | #a7c0da | ΔE 0.4 | ✓ |
| win7-window.png | título: alto | 0 29 | 0 29 | 0 px | ✓ |
| win7-window.png | botones, x | 0 29 55 103 109 | 0 29 55 103 110 | 1 px | ✓ |
| win7-window.png | botones, abajo | 0 19 | 0 18 | 1 px | ✓ |

41 de 42 dentro de 1 px y ΔE 3

El borde de las ventanas de XP tiene cuatro tonos; wlwm usa uno. La ventana de Windows 7 de la captura es
translúcida: de ahí solo salen medidas. No se compararon los paneles de red, volumen y calendario, que son los de
Windows 10 con otros colores.

## Capturas

| Archivo | Versión | Escala | Elementos | Nota | Imagen | Página |
|---|---|---|---|---|---|---|
| `win10/dark/start-context.jpeg` | Win10 vista previa 19H1 (18282) | 100 % | barra,inicio,lista,contextual,indicadores |  | [ver](https://cdn.mos.cms.futurecdn.net/cXTPn4FpnvaAHv3PvreyuS.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18282-pc-everything-you-need-know) |
| `win10/dark/start-rail.jpeg` | Win10 vista previa 19H1 (18282) | 100 % | inicio,riel |  | [ver](https://cdn.mos.cms.futurecdn.net/nDarBDsmivyJ46Urw8EwNF.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18282-pc-everything-you-need-know) |
| `win10/dark/action-center.jpeg` | Win10 vista previa 19H1 (18282) | 100 % | centro de actividades,systray | recuadro rojo del artículo | [ver](https://cdn.mos.cms.futurecdn.net/3wAPqTdR86pWqjJVX4w3tP.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18282-pc-everything-you-need-know) |
| `win10/dark/calendar.jpeg` | Win10 vista previa 20H1 (18956) | 100 % | calendario,systray | recuadro rojo; barra de 42 px: posible reescalado | [ver](https://cdn.mos.cms.futurecdn.net/yHU6uQNfzUfszWQSYtertY.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18956-and-earlier-everything-you-need-know) |
| `win10/dark/notification-menu.jpeg` | Win10 vista previa 20H1 (18956) | 100 % | notificación,contextual | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/5kwAmiK5ihPp6b7UaPuJqj.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18956-and-earlier-everything-you-need-know) |
| `win10/dark/tray-onedrive.jpeg` | Win10 vista previa 19H1 | 100 % | systray |  | [ver](https://cdn.mos.cms.futurecdn.net/eVNhQLMoPR2TTJkW8L7ar4.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18282-pc-everything-you-need-know) |
| `win10/dark/search.jpeg` | Win10 vista previa (20215) | 100 % | búsqueda |  | [ver](https://cdn.mos.cms.futurecdn.net/k3uGyvHfPMbfZKmzMFuCUP.jpg) | [ver](https://www.windowscentral.com/windows-10-build-20215-brings-dark-theme-taskbar-searches) |
| `win10/dark/toast-2x.jpeg` | Win10 20H2 | 200 % | notificación,systray | 200 % | [ver](https://cdn.mos.cms.futurecdn.net/MBKEvmYoWQo9RLRpDQSYXP.jpg) | [ver](https://www.windowscentral.com/windows-10-october-2020-update-review) |
| `win10/dark/start-ac.jpeg` | Win10 19H2 | reescalada | barra,inicio,centro de actividades | 3:2 reescalada: solo color | [ver](https://cdn.mos.cms.futurecdn.net/q2Mg6pY7WiZT7KVnjMZ9Mm.jpg) | [ver](https://www.windowscentral.com/windows-10-november-2019-update-review) |
| `win10/dark/start-20h2.jpeg` | Win10 20H2 | reescalada | barra,inicio,lista | 3:2 reescalada: solo color | [ver](https://cdn.mos.cms.futurecdn.net/tWBuLA7AceRw9tdmqDULN.jpg) | [ver](https://www.windowscentral.com/windows-10-october-2020-update-review) |
| `win10/dark/taskbar-window.jpeg` | Win10 22H2 | 100 % | barra,ventana clara |  | [ver](https://cdn.mos.cms.futurecdn.net/YK9pMzFSuRMhCZyJsEZLLe.jpg) | [ver](https://www.windowscentral.com/whats-new-start-menu-windows-10-may-2019-update) |
| `win10/dark/explorer.png` | Win10 1903 | 175 % | ventana | 175 % | [ver](https://cdn.mos.cms.futurecdn.net/nUrNMgrdgZW3JB9xJnMF4d.png) | [ver](https://www.windowscentral.com/windows-10-may-2019-update-review) |
| `win10/light/start-ac.jpeg` | Win10 1903 | 125 % | barra,inicio,lista,centro de actividades | 125 % | [ver](https://cdn.mos.cms.futurecdn.net/iEeMmoVrzq6DcqdUREcKx9.jpg) | [ver](https://www.windowscentral.com/windows-10-may-2019-update-review) |
| `win10/light/search.jpeg` | Win10 1903 | 125 % | búsqueda,barra | 125 % | [ver](https://cdn.mos.cms.futurecdn.net/xfoCaF56Vypp2ADFCkaJ9R.jpg) | [ver](https://www.windowscentral.com/windows-10-may-2019-update-review) |
| `win10/light/search-home.jpeg` | Win10 1903 | 125 % | búsqueda,barra | 125 % | [ver](https://cdn.mos.cms.futurecdn.net/rTiQ2bondc25nJyjHJU37m.jpg) | [ver](https://www.windowscentral.com/windows-10-may-2019-update-review) |
| `win10/light/window.jpeg` | Win10 1903 | 150 % | ventana,barra | 150 % | [ver](https://cdn.mos.cms.futurecdn.net/qWXDB6LM28MwXE8S3kNwYN.jpg) | [ver](https://www.windowscentral.com/windows-10-may-2019-update-review) |
| `win10/light/taskbar.jpeg` | Win10 vista previa 19H1 | 125 % | barra,systray | 125 % | [ver](https://cdn.mos.cms.futurecdn.net/2QmdPcuDvhD2DhekEPRK2T.jpg) | [ver](https://www.windowscentral.com/microsoft-introduces-system-wide-light-theme-windows-10-19h1) |
| `win10/light/start-context.jpeg` | Win10 1903 | 100 % | inicio,lista,contextual |  | [ver](https://cdn.mos.cms.futurecdn.net/LhFtLN9gZrQHCT7RET88uV.jpg) | [ver](https://www.windowscentral.com/whats-new-start-menu-windows-10-may-2019-update) |
| `win10/light/start-context-18282.jpeg` | Win10 vista previa 19H1 (18282) | 100 % | barra,inicio,contextual |  | [ver](https://cdn.mos.cms.futurecdn.net/CqFUwWLrr9mqbBpPGkBC84.jpg) | [ver](https://www.windowscentral.com/windows-10-build-18282-pc-everything-you-need-know) |
| `win10/light/start-pin.jpeg` | Win10 20H2 | 100 % | inicio,lista,contextual,barra | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/oqAqWc8EqGqqDFaDdMaKJd.jpg) | [ver](https://www.windowscentral.com/how-customize-your-start-menu-windows-10) |
| `win10/light/start.jpeg` | Win10 20H2 | 100 % | inicio,lista,barra |  | [ver](https://cdn.mos.cms.futurecdn.net/9SkhabohCi5CduvhnYBg5H.jpg) | [ver](https://www.windowscentral.com/how-customize-your-start-menu-windows-10) |
| `win11/light/start.jpeg` | Win11 22H2 (vista previa) | 100 % | barra,inicio,notificaciones |  | [ver](https://cdn.mos.cms.futurecdn.net/fZKsQmjQaAXTMziSFTLyh4.jpg) | [ver](https://www.windowscentral.com/whats-new-taskbar-windows-11-version-22h2) |
| `win11/light/all-apps.jpeg` | Win11 23H2 | 100 % | lista,barra | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/mBcvYzojNGn8pwSrnixgvE.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/whats-new-with-the-start-menu-on-windows-11-september-26-2023-update) |
| `win11/light/all-apps-22h2.jpeg` | Win11 22H2 | 100 % | lista,barra |  | [ver](https://cdn.mos.cms.futurecdn.net/WzKx9EchoUvqaCjzubjAv3.jpg) | [ver](https://www.windowscentral.com/whats-new-taskbar-windows-11-version-22h2) |
| `win11/light/start-context.jpeg` | Win11 23H2 | 100 % | lista,contextual,barra | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/e5dPpgG3Waq2tfDL35RGcd.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/how-to-change-settings-for-taskbar-on-windows-11) |
| `win11/light/start-24h2.jpeg` | Win11 24H2 (menú anterior) | 100 % | inicio,contextual,barra | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/ooqahNDKdRYgHu79gVkVMa.jpg) | [ver](https://www.windowscentral.com/how-change-look-and-feel-windows-11) |
| `win11/light/quick-settings.jpeg` | Win11 22H2 | 100 % | ajustes rápidos,systray | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/2RAYNyGajwmKKhH6nVzoQ4.jpg) | [ver](https://www.windowscentral.com/whats-new-taskbar-windows-11-version-22h2) |
| `win11/light/volume.jpeg` | Win11 vista previa 23H2 | 100 % | volumen,systray | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/Gp4dvKqZeTs5988w3EBo8S.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/whats-new-with-taskbar-and-start-menu-on-windows-11-2023-update) |
| `win11/light/notifications-calendar.jpeg` | Win11 21H2 | 100 % | notificaciones,calendario,systray |  | [ver](https://cdn.mos.cms.futurecdn.net/FMBsX3Pr2pvAp5pTKnbr7o.jpg) | [ver](https://www.windowscentral.com/whats-new-action-center-windows-11) |
| `win11/light/calendar.jpeg` | Win11 22H2 | 100 % | calendario,notificaciones | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/8d299wvBkfqTe4BaAP2rEE.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/whats-new-with-the-desktop-interface-on-windows-11-2022-update) |
| `win11/light/notification-center.jpeg` | Win11 22H2 | 100 % | notificaciones,systray | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/BdcNj7v8dyygMqWw5eWv44.jpg) | [ver](https://www.windowscentral.com/whats-new-taskbar-windows-11-version-22h2) |
| `win11/light/toast.jpeg` | Win11 22H2 | 100 % | notificación,systray |  | [ver](https://cdn.mos.cms.futurecdn.net/QxtG88ACGbVvjP2L6khNe4.jpg) | [ver](https://www.windowscentral.com/whats-new-taskbar-windows-11-version-22h2) |
| `win11/light/desktop-menu.png` | Win11 | 125 % | contextual | 125 %; marca de agua | [ver](https://www.elevenforum.com/attachments/show_more_options-png.36487/) | [ver](https://www.elevenforum.com/t/add-choose-light-or-dark-mode-context-menu-in-windows-11.8316/post-199337) |
| `win11/light/winx.jpeg` | Win11 22H2 | 100 % | contextual | recuadro rojo | [ver](https://cdn.mos.cms.futurecdn.net/sijhSy7qYcSd9YWJPixLs3.jpg) | [ver](https://www.windowscentral.com/whats-new-taskbar-windows-11-version-22h2) |
| `win11/light/windows.jpeg` | Win11 22H2 | 100 % | ventana,barra |  | [ver](https://cdn.mos.cms.futurecdn.net/9eitnvDJitu7rHWqG8xrfK.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/whats-new-with-the-desktop-interface-on-windows-11-2022-update) |
| `win11/dark/start.jpeg` | Win11 23H2/24H2 | reescalada | inicio,barra | reescalada a 600 px: solo color; marca de agua | [ver](https://www.elevenforum.com/attachments/all_apps_jump_lists-1-jpg.102653/) | [ver](https://www.elevenforum.com/t/open-jump-lists-in-windows-11.27192/) |
| `win11/dark/all-apps.jpeg` | Win11 23H2/24H2 | reescalada | lista,contextual,barra | reescalada: solo color; marca de agua | [ver](https://www.elevenforum.com/attachments/all_apps_jump_lists-2-jpg.102654/) | [ver](https://www.elevenforum.com/t/open-jump-lists-in-windows-11.27192/) |
| `win11/dark/start-es.webp` | Win11 24H2 (menú anterior, en español) | 100 % | inicio |  | [ver](https://www.elevenforum.com/attachments/1739379581635-webp.125180/) | [ver](https://www.elevenforum.com/t/enable-or-disable-recommended-tips-shortcuts-new-apps-and-more-on-start-menu-in-windows-11.14346/) |
| `win11/dark/jumplist.jpeg` | Win11 23H2/24H2 | 100 % | contextual,barra | marca de agua | [ver](https://www.elevenforum.com/attachments/taskbar_jump_lists-jpg.102656/) | [ver](https://www.elevenforum.com/t/open-jump-lists-in-windows-11.27192/) |
| `win11/dark/quick-settings-21h2.jpeg` | Win11 21H2 | 100 % | ajustes rápidos,systray | marca de agua | [ver](https://www.elevenforum.com/attachments/quick_settings_on_desktop-jpg.3036/) | [ver](https://www.elevenforum.com/t/open-quick-settings-in-windows-11.243) |
| `win11/dark/quick-settings.webp` | Win11 22H2 | 100 % | ajustes rápidos |  | [ver](https://www.elevenforum.com/attachments/1734459351917-webp.119668/) | [ver](https://www.elevenforum.com/t/open-quick-settings-in-windows-11.243) |
| `win11/dark/notifications-calendar.webp` | Win11 | reescalada | notificaciones,calendario | reescalada: solo color; marca de agua | [ver](https://www.elevenforum.com/attachments/notification_center-webp.147541/) | [ver](https://www.elevenforum.com/t/open-notification-center-in-windows-11.6444/latest) |
| `win11/dark/tray-overflow.png` | Win11 (22572) | 125 % | systray,íconos ocultos | 125 %; anotada | [ver](https://www.elevenforum.com/attachments/hidden_icon_menu-on-png.23917/) | [ver](https://www.elevenforum.com/t/turn-on-or-off-hidden-icon-menu-on-taskbar-system-tray-in-windows-11.5132/post-100874) |
| `win11/dark/tray.png` | Win11 21H2 | 100 % | systray |  | [ver](https://www.elevenforum.com/attachments/drag-2-png.3600/) | [ver](https://www.elevenforum.com/t/hide-or-show-notification-icons-on-taskbar-system-tray-in-windows-11.415/post-294203) |
| `win11/dark/window.png` | Win11 | 150 % | ventana | 150 % | [ver](https://cdn.mos.cms.futurecdn.net/WVRbcBdgsZGFaV5nJpsCH9.png) | [ver](https://www.windowscentral.com/software-apps/windows-11/its-2022-and-windows-11s-dark-mode-is-still-frustratingly-incomplete) |
| `win7/aero/win7menu.jpg` | Windows 7 | 100 % | barra,inicio | JPEG | [ver](https://cdn.mos.cms.futurecdn.net/h8s2BKn2mgaZYbQTRWYDa6.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/how-the-windows-start-menu-has-evolved-in-the-last-50-years-of-microsoft) |
| `win7/aero/tb*.png` | Windows 7 | 100 % | barra | guía de Microsoft; varias |  | [ver](https://learn.microsoft.com/windows/win32/uxguide/winenv-taskbar) |
| `win7/aero/nt*.png` | Windows 7 | 100 % | zona de notificación | guía de Microsoft; varias |  | [ver](https://learn.microsoft.com/windows/win32/uxguide/winenv-notification) |
| `win7/aero/wf*.png` | Windows 7 | 100 % | ventana | guía de Microsoft; varias |  | [ver](https://learn.microsoft.com/windows/win32/uxguide/win-window-frames) |
| `win7/aero/dk*.png` | Windows 7 | 100 % | escritorio | guía de Microsoft; varias |  | [ver](https://learn.microsoft.com/windows/win32/uxguide/winenv-desktop) |
| `win7/aero/cm*.png` | Windows 7 | 100 % | menús | guía de Microsoft; varias |  | [ver](https://learn.microsoft.com/windows/win32/uxguide/cmd-menus) |
| `winxp/luna/firstrun-x-2-1.png` | Windows XP Professional | 100 % | barra,inicio | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/desktop/firstrun/winxppro-2-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/xpmenu.jpg` | Windows XP | 100 % | inicio | JPEG; solo para mirar | [ver](https://cdn.mos.cms.futurecdn.net/FpCzCLiqjLiuyafcWoKQdT.jpg) | [ver](https://www.windowscentral.com/software-apps/windows-11/how-the-windows-start-menu-has-evolved-in-the-last-50-years-of-microsoft) |
| `winxp/luna/desktop_full.png` | Windows XP Professional | 100 % | escritorio | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/desktop/full/winxppro.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/appearance-1-1.png` | Windows XP Professional | 100 % | diálogo | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/appearance/winxppro-1-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/keyboard-1-1.png` | Windows XP Professional | 100 % | diálogo | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/keyboard/winxppro-1-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/menu-1-1.png` | Windows XP Professional | 100 % | panel de control | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/menu/winxppro-1-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/menu-1-2.png` | Windows XP Professional | 100 % | panel de control | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/menu/winxppro-1-2.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/mouse-1-1.png` | Windows XP Professional | 100 % | diálogo | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/mouse/winxppro-1-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/power-1-1.png` | Windows XP Professional | 100 % | diálogo | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/power/winxppro-1-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |
| `winxp/luna/timedate-1-1.png` | Windows XP Professional | 100 % | diálogo | PNG sin pérdida | [ver](https://guidebookgallery.org/pics/gui/settings/timedate/winxppro-1-1.png) | [ver](https://guidebookgallery.org/screenshots/winxppro/) |

La suma SHA-256 de cada archivo está en `tools/visual-ref/captures.json`.

## Medidas

Generadas con `tools/visual-ref/measure.py --md`. Longitudes en px lógicos al 100 %. "Calidad"
es la fuerza del borde más débil en las longitudes (más es mejor) y la dispersión en los
colores y separaciones (menos es mejor).

| Medida | Valor | Calidad | Captura |
|---|---|---|---|
| win10.taskbar.height | 40.0 | 470 | `win10/dark/start-context.jpeg` |
| win10.taskbar.start_button.width | 48.0 | 146 | `win10/dark/start-context.jpeg` |
| win10.taskbar.indicator.width | 40.0 | 472 | `win10/dark/start-context.jpeg` |
| win10.taskbar.indicator.height | 2.0 | 474 | `win10/dark/start-context.jpeg` |
| win10.start.width | 648.0 | 392 | `win10/dark/start-context.jpeg` |
| win10.start.height | 640.0 | 76 | `win10/dark/start-context.jpeg` |
| win10.start.tile.medium | 100.0 | 118 | `win10/dark/start-context.jpeg` |
| win10.start.tile.gap | 4.0 | 123 | `win10/dark/start-context.jpeg` |
| win10.start.tile.wide | 204.0 | 116 | `win10/dark/start-context.jpeg` |
| win10.start.tile.small | 48.0 | 133 | `win10/dark/start-context.jpeg` |
| win10.start.list.row | 36.0 | 124 | `win10/dark/start-context.jpeg` |
| win10.start.list.icon | 32.0 | 126 | `win10/dark/start-context.jpeg` |
| win10.dark.taskbar.bg | #141007 | 0.9 | `win10/dark/start-context.jpeg` |
| win10.dark.start.bg | #30291f | 0.9 | `win10/dark/start-context.jpeg` |
| win10.dark.accent.tile | #0063b1 | 1.3 | `win10/dark/start-context.jpeg` |
| win10.dark.indicator | #85b1d4 | 4.1 | `win10/dark/start-context.jpeg` |
| win10.dark.start_button.open | #433a35 | 0.7 | `win10/dark/start-context.jpeg` |
| win10.dark.taskbar.bg (2) | #1f2629 | 1.4 | `win10/dark/start-ac.jpeg` |
| win10.taskbar.height (2) | 40.0 | 138 | `win10/dark/taskbar-window.jpeg` |
| win10.dark.taskbar.bg (3) | #1c2c3f | 0.9 | `win10/dark/taskbar-window.jpeg` |
| win10.action_center.width | 396.0 | 30 | `win10/dark/action-center.jpeg` |
| win10.action_center.tile.width | 88.0 | 117 | `win10/dark/action-center.jpeg` |
| win10.action_center.tile.pitch | 92.0 | 114 | `win10/dark/action-center.jpeg` |
| win10.action_center.tile.height | 64.0 | 109 | `win10/dark/action-center.jpeg` |
| win10.taskbar.height (3) | 40.0 | 463 | `win10/dark/action-center.jpeg` |
| win10.dark.action_center.bg | #33221c | 1.5 | `win10/dark/action-center.jpeg` |
| win10.dark.action_center.tile.on | #0162b1 | 0.5 | `win10/dark/action-center.jpeg` |
| win10.dark.action_center.tile.off | #574e47 | 0.4 | `win10/dark/action-center.jpeg` |
| win10.dark.calendar.bg | #2e3038 | 2.5 | `win10/dark/calendar.jpeg` |
| win10.dark.calendar.today | #0262b0 | 2.6 | `win10/dark/calendar.jpeg` |
| win10.dark.taskbar.bg (4) | #222322 | 0.8 | `win10/dark/calendar.jpeg` |
| win10.search.header.height | 52.0 | 80 | `win10/dark/search.jpeg` |
| win10.search.list.width | 343.0 | 40 | `win10/dark/search.jpeg` |
| win10.dark.search.list.bg | #2e2e2e | 0.7 | `win10/dark/search.jpeg` |
| win10.dark.search.panel.bg | #4c4c4c | 0.2 | `win10/dark/search.jpeg` |
| win10.dark.search.header.bg | #232323 | 0.7 | `win10/dark/search.jpeg` |
| win10.toast.width | 364.0 | 44 | `win10/dark/toast-2x.jpeg` |
| win10.toast.button.height | 32.0 | 126 | `win10/dark/toast-2x.jpeg` |
| win10.dark.toast.bg | #1f262c | 1.1 | `win10/dark/toast-2x.jpeg` |
| win10.dark.toast.button | #4b5157 | 0.8 | `win10/dark/toast-2x.jpeg` |
| win10.taskbar.height (125%) | 40.0 | 322 | `win10/light/start-ac.jpeg` |
| win10.action_center.width (125%) | 396.0 | 266 | `win10/light/start-ac.jpeg` |
| win10.light.taskbar.bg | #d2e2ee | 1.2 | `win10/light/start-ac.jpeg` |
| win10.light.action_center.bg | #cad4e6 | 1.6 | `win10/light/start-ac.jpeg` |
| win10.light.start.bg | #c4e0eb | 1.7 | `win10/light/start-ac.jpeg` |
| win10.light.taskbar.bg (2) | #dadddc | 1.2 | `win10/light/taskbar.jpeg` |
| win10.taskbar.height (claro) | 40.0 | 94 | `win10/light/start-context-18282.jpeg` |
| win10.light.taskbar.bg (3) | #f4e7d5 | 3.1 | `win10/light/start-context-18282.jpeg` |
| win10.light.search.list.bg | #d6eaf1 | 9.0 | `win10/light/search.jpeg` |
| win10.caption_button.pitch (150%) | 46.0 | 0.0 | `win10/light/window.jpeg` |
| win10.caption_button.pitch (175%) | 46.3 | 0.0 | `win10/dark/explorer.png` |
| win11.taskbar.height | 47.0 | 146 | `win11/light/start.jpeg` |
| win11.start.width | 640.0 | 410 | `win11/light/start.jpeg` |
| win11.start.height | 724.0 | 269 | `win11/light/start.jpeg` |
| win11.start.gap_to_taskbar | 13.0 | 183 | `win11/light/start.jpeg` |
| win11.start.search.width | 574.0 | 81 | `win11/light/start.jpeg` |
| win11.start.footer.height | 64.0 | 51 | `win11/light/start.jpeg` |
| win11.taskbar.start_hover.width | 39.0 | 63 | `win11/light/start.jpeg` |
| win11.light.taskbar.bg | #cfeef2 | 2.1 | `win11/light/start.jpeg` |
| win11.light.start.bg | #def6fa | 1.3 | `win11/light/start.jpeg` |
| win11.light.start.footer.bg | #cdf4f4 | 0.7 | `win11/light/start.jpeg` |
| win11.quick.width | 358.0 | 312 | `win11/light/quick-settings.jpeg` |
| win11.quick.height | 428.0 | 322 | `win11/light/quick-settings.jpeg` |
| win11.quick.button.width | 96.0 | 396 | `win11/light/quick-settings.jpeg` |
| win11.quick.button.height | 48.0 | 398 | `win11/light/quick-settings.jpeg` |
| win11.quick.button.pitch_y | 96.0 | 49 | `win11/light/quick-settings.jpeg` |
| win11.quick.gap_to_taskbar | 14.0 | 146 | `win11/light/quick-settings.jpeg` |
| win11.taskbar.height (2) | 47.0 | 144 | `win11/light/quick-settings.jpeg` |
| win11.light.accent | #0067c0 | 0.7 | `win11/light/quick-settings.jpeg` |
| win11.light.quick.bg | #e5f8d9 | 1.1 | `win11/light/quick-settings.jpeg` |
| win11.light.quick.button | #f7fdf3 | 0.4 | `win11/light/quick-settings.jpeg` |
| win11.notifications.width | 334.0 | 248 | `win11/light/notifications-calendar.jpeg` |
| win11.calendar.height | 403.0 | 280 | `win11/light/notifications-calendar.jpeg` |
| win11.notifications.gap | 15.0 | 214 | `win11/light/notifications-calendar.jpeg` |
| win11.taskbar.height (3) | 48.0 | 80 | `win11/light/notifications-calendar.jpeg` |
| win11.light.notifications.bg | #e8e4e5 | 0.2 | `win11/light/notifications-calendar.jpeg` |
| win11.light.calendar.bg | #f3eff0 | 1.5 | `win11/light/notifications-calendar.jpeg` |
| win11.toast.width | 362.0 | 295 | `win11/light/toast.jpeg` |
| win11.toast.height | 184.0 | 276 | `win11/light/toast.jpeg` |
| win11.taskbar.height (4) | 48.0 | 355 | `win11/light/all-apps.jpeg` |
| win11.light.taskbar.bg (2) | #d7eac1 | 2.6 | `win11/light/all-apps.jpeg` |
| win11.dark.start.bg | #242424 | 0.0 | `win11/dark/start-es.webp` |
| win11.dark.start.bg (2) | #322e32 | 1.7 | `win11/dark/start.jpeg` |
| win11.dark.taskbar.bg (reescalada) | #27242c | 1.6 | `win11/dark/start.jpeg` |
| win11.quick.width (oscuro) | 359.0 | 57 | `win11/dark/quick-settings-21h2.jpeg` |
| win11.quick.button.width (oscuro) | 96.0 | 69 | `win11/dark/quick-settings-21h2.jpeg` |
| win11.dark.quick.bg | #28282a | 0.6 | `win11/dark/quick-settings-21h2.jpeg` |
| win11.dark.quick.button | #353537 | 0.6 | `win11/dark/quick-settings-21h2.jpeg` |
| win11.dark.taskbar.bg | #201f24 | 0.6 | `win11/dark/quick-settings-21h2.jpeg` |
| win11.dark.accent (deslizador) | #5fbbf0 | 1.0 | `win11/dark/quick-settings-21h2.jpeg` |
| win11.taskbar.height (oscuro) | 48.0 | 83 | `win11/dark/tray.png` |
| win11.dark.taskbar.bg (2) | #212123 | 0.8 | `win11/dark/tray.png` |
| win11.dark.taskbar.bg (3) | #202022 | 0.8 | `win11/dark/tray-overflow.png` |
| win11.caption_button.pitch | 45.5 | 1.0 | `win11/light/windows.jpeg` |
| win11.caption_button.pitch (150%) | 46.7 | 2.0 | `win11/dark/window.png` |
| xp.titlebar.height | 30.0 | 439 | `winxp/luna/menu-1-1.png` |
| xp.sidebar.width | 211.0 | 43 | `winxp/luna/menu-1-1.png` |
| xp.menubar.height | 23.0 | 150 | `winxp/luna/menu-1-1.png` |
| xp.toolbar.height | 41.0 | 150 | `winxp/luna/menu-1-1.png` |
| xp.addressbar.height | 23.0 | 150 | `winxp/luna/menu-1-1.png` |
| xp.sidebar.box.width | 185.0 | 264 | `winxp/luna/menu-1-1.png` |
| xp.sidebar.box.header.height | 25.0 | 191 | `winxp/luna/menu-1-1.png` |
| xp.category.bg | #6375d6 | 0.0 | `winxp/luna/menu-1-1.png` |
| xp.sidebar.top | #7aa1e6 | 0.0 | `winxp/luna/menu-1-1.png` |
| xp.sidebar.bottom | #6477d6 | 0.4 | `winxp/luna/menu-1-1.png` |
| xp.chrome.bg | #f0eee5 | 2.0 | `winxp/luna/menu-1-1.png` |
| xp.box.body | #eff3ff | 0.0 | `winxp/luna/menu-1-1.png` |
| xp.classic.bg | #ffffff | 0.0 | `winxp/luna/menu-1-2.png` |
| xp.dialog.button.width | 73.0 | 475 | `winxp/luna/mouse-1-1.png` |
| xp.dialog.button.height | 20.0 | 516 | `winxp/luna/mouse-1-1.png` |
| xp.dialog.bg | #ece9d8 | 0.0 | `winxp/luna/mouse-1-1.png` |
| xp.dialog.tabpage | #f4f3ee | 0.0 | `winxp/luna/mouse-1-1.png` |
| xp.dialog.group_title | #0046d5 | 0.0 | `winxp/luna/mouse-1-1.png` |

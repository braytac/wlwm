# Skins

Una skin es una carpeta con un archivo `skin.toml`. No contiene código ni comandos: solo medidas,
colores, tipografías y nombres de temas de íconos.

## Dónde van

wlwm busca `wlwm/skins/<id>/skin.toml` primero en `~/.local/share` y después en las carpetas de
`$XDG_DATA_DIRS` (por ejemplo `/usr/share`). Las skins `win10`, `win11`, `win7` y `winxp` vienen además
dentro del programa, así que siempre hay una disponible. Un archivo en disco con el mismo `id` gana sobre la incluida.

La skin y el modo se eligen en `~/.config/wlwm/config.toml`, y el cambio se aplica al guardar:

```toml
[appearance]
skin = "win11"         # win10, win11, win7, winxp o la carpeta de otra
mode = "dark"
```

También se aplica al guardar si editás el `skin.toml` que está en uso. No se cierra ninguna ventana.

Los programas GTK siguen a la skin: ver [Temas de otros programas](#temas-de-otros-programas).

## Crear una skin

La forma más corta es heredar de otra y cambiar solo lo necesario. Este archivo va en
`~/.local/share/wlwm/skins/verde/skin.toml`; el `id` tiene que coincidir con la carpeta.

```toml
id = "verde"
name = "Verde"
version = "1.0.0"
inherits = "win10"

[window]
titlebar_height = 40

[colors.light]
accent = "#107c10"
```

La herencia se resuelve clave por clave y la skin hija gana. La cadena admite hasta ocho skins, y
un ciclo es un error que nombra las skins involucradas.

`modes` lista los modos de color que tiene la skin: `["light", "dark"]`, que es lo normal, `["light"]` o `["dark"]`. Si la
configuración pide uno que no está, se usa el que hay, y el panel de control no deja elegir.

`wallpaper` es la clave de su fondo por defecto en [`wallpapers.toml`](../data/wallpapers.toml), donde va la dirección de
la que se descarga. Una skin nueva puede inventar una clave y ponerla en `~/.config/wlwm/wallpapers.toml`. Vacía, usa el
fondo que trae wlwm.

Conviene heredar siempre. Una skin sin `inherits` tiene que declarar todas las claves, y una versión nueva de
wlwm puede sumar alguna: deja de valer hasta que se la agregues.

## Errores

Una skin inválida nunca impide arrancar. Al iniciar se usa la incluida; si el error aparece al
cambiar de skin, sigue la que estaba. El registro indica el archivo y el campo. Una clave
desconocida en una sección en uso también es un error, para detectar errores de tipeo.

## Secciones en uso

Las medidas son enteros en píxeles lógicos: el monitor las multiplica por su escala.

| Sección | Clave | Significado |
|---|---|---|
| `fonts` | `family` | tipografías en orden de preferencia; gana la primera instalada |
| | `size` | tamaño del texto |
| `themes.light`, `themes.dark` | `gtk`, `icons`, `cursor` | temas en orden de preferencia; gana el primero instalado. En `icons`, lo que le falta sale de los siguientes, y si falta el primero que conoce `wlwm-themes`, se descarga al aplicar la skin |
| `radius` | `window` | esquinas de las ventanas flotantes; cero las deja rectas |
| | `panel`, `menu`, `control` | esquinas de paneles, menús y botones |
| | `window_square_bottom` | deja rectas las esquinas de abajo de las ventanas |
| `shadow` | `window`, `panel` | sombras: `size`, cuánto se extienden, y `offset`, hacia abajo |
| `window` | `titlebar_height` | alto de la barra de título |
| | `caption_button_width` | ancho de minimizar, maximizar y cerrar |
| | `border_width` | borde de la ventana |
| | `title_margin`, `icon_size` | espacio antes del ícono y su tamaño |
| | `title_bold`, `title_covers_border` | título en negrita, y su fondo hasta el borde de la ventana en vez de adentro del marco |
| | `caption` | botones que no ocupan todo el alto del título: `height`, `close_width`, `top`, `right`, `gap`, `radius` y `glyph` (lado del dibujo y grosor) |
| | `snap_layouts` | panel de diseños de acople; sin la clave no aparece: `width`, `height`, `columns`, `gap`, `padding` |
| `context_menu` | `width`, `row_height` | ancho del menú y alto de cada fila |
| | `padding_y` | espacio arriba y abajo |
| | `separator_height` | alto del separador |
| | `text_margin`, `icon_margin` | espacio antes del texto y antes del ícono |
| | `inset` | lo que se achica la fila elegida, `[a lo ancho, a lo alto]` |
| | `text_size`, `full_separator` | tamaño del texto, y si la línea cruza todo el menú |
| `panel_menu` | las de `context_menu` | menús de la barra y del menú inicio |
| `taskbar` | `height` | alto de la barra |
| | `button_width`, `icon_size` | botón y su ícono |
| | `button_inset`, `symbol_size` | lo que se achica el fondo de un botón, y tamaño de los símbolos |
| | `margin` | espacio antes del primer botón, si van a la izquierda |
| | `task_margin`, `task_gap` | espacio antes de los programas y entre uno y otro |
| | `alignment` | `left` o `center` |
| | `indicator` | marca de programa abierto: `open_width`, `active_width`, `height`, `bottom`, `rounded`, `split` |
| | `clock_width`, `show_desktop_width` | reloj y botón del extremo |
| | `clock_align`, `clock_lines` | `center` o `right`, y altura del centro de cada renglón |
| | `extra_buttons` | si la skin tiene botones de búsqueda y de vista de tareas |
| | `label_width` | ancho de un programa abierto con su título; cero: solo el ícono |
| | `start` | botón inicio con forma propia: `width`, `shape` (izquierda, arriba, ancho y alto del fondo), `radius`, `icon_left`, `text_left` y `text_size` (cero: sin la palabra). Sin la clave es como los demás |
| | `start_logo` | logotipo del botón inicio que viene con wlwm: `windows-11`. Sin la clave es el del tema de íconos |
| | `preview` | miniaturas: `width`, `height`, `padding`, `gap` |
| `start_menu` | `layout` | nombre del diseño: `tiles`, `pinned-grid` o `two-column` |
| `lock_screen` | `centered` | hora arriba en el centro, o abajo a la izquierda |
| | `margin` | desde el borde hasta la hora, `[a lo ancho, a lo alto]` |
| | `time_size`, `date_size`, `name_size` | tamaño de la hora, la fecha y el nombre |
| | `picture`, `field` | imagen del usuario, y `[ancho, alto]` del cuadro de la contraseña |
| `overview` | `thumbnail_height` | alto de una ventana en Alt+Tab y en la vista de tareas |
| | `padding`, `title_height`, `gap`, `margin` | espacios de cada tarjeta |
| | `desktop_height` | alto de los escritorios virtuales |
| `desktop` | `cell_width`, `cell_height` | celda de la cuadrícula de íconos |
| | `icon_size` | tamaño del ícono |
| | `label_lines` | líneas de texto si el ícono no está seleccionado |

El resto de `start_menu` depende del diseño. Los de `tiles`:

| Clave | Significado |
|---|---|
| `width`, `height` | tamaño inicial del menú |
| `rail_width`, `rail_open_width` | columna de la izquierda, plegada y desplegada |
| `list_width`, `list_top`, `row_height`, `icon_size` | lista de programas |
| `tile` | mosaicos: `small`, `medium`, `wide`, `gap` |
| `tiles_left`, `tiles_top`, `group_header`, `group_gap` | lugar de los grupos |

Los de `pinned-grid`:

| Clave | Significado |
|---|---|
| `width`, `height`, `margin` | tamaño del menú y distancia a la barra. Si la pantalla es baja, pierde filas |
| `top`, `side`, `search_height` | lugar y alto de la búsqueda |
| `heading`, `heading_side` | centro y margen del título «Anclado» |
| `pinned` | anclados: `left`, `top`, `columns`, `rows`, `cell_width`, `cell_height`, `icon_size` |
| `recommended` | recomendado: lo mismo, y `heading` |
| `list` | todas las aplicaciones: `top`, `row_height`, `icon_size`, `text_left` |
| `footer_height`, `footer_button` | franja de abajo y sus botones |

Los de `two-column`, el de Windows 7 y XP:

| Clave | Significado |
|---|---|
| `width`, `height`, `border` | tamaño del menú y marco alrededor de las columnas |
| `header_height` | franja de arriba con el usuario. Cero: su imagen va sobre la columna derecha |
| `picture` | lado de esa imagen |
| `footer_height`, `search_field` | franja de abajo, y si tiene el campo de búsqueda. Si no, aparece al escribir |
| `left`, `right` | programas y lugares: `width` (cero: lo que sobra), `top`, `row_height`, `icon_size` (cero: sin íconos) y `text_size` |
| `list` | todos los programas y resultados: `row_height`, `icon_size` |
| `all_height` | alto de «Todos los programas» |
| `cascade` | si la lista va por categorías, las abre en menús desplegables al costado, como XP. Sin la clave, adentro del menú |

En `[tray]`, `layout` decide el diseño de los indicadores: `separate`, uno por botón y cada uno con su
panel, o `grouped`, todos juntos con un panel de ajustes rápidos.

| Clave de `[tray]` | Significado |
|---|---|
| `cell`, `icon_size` | ancho que ocupa cada ícono, y su tamaño |
| `chevron_width`, `language_width`, `notices_width` | flecha de ocultos, idioma y notificaciones |
| `padding`, `inset`, `gap` | a los lados de los indicadores, hasta el borde de la barra, y hasta el reloj |
| `hidden_cell`, `hidden_columns` | panel de íconos ocultos |

| Sección | Significado |
|---|---|
| `[action_center]` | centro lateral de `separate`: `width`, `side`, `bottom` y `tile` (`width`, `height`, `gap`) |
| `[volume_flyout]` | panel de volumen de `separate`: `width`, `height` |
| `[quick_settings]` | panel de `grouped`: `width`, `side`, `button` (`width`, `height`, y `pitch_x`, `pitch_y` de uno a otro), `slider_height`, `slider_margin` (arriba y abajo de los deslizantes) y `footer` |
| `[notification_center]` | historial de `grouped`: `width`, y `gap` hasta el calendario |
| `[network_flyout]` | lista de redes y de dispositivos: `width`, `height`, `row_height` |
| `[calendar]` | `width`, `height`, `header`; alturas de `month`, `weekdays` y `first_week`; `row`, `column`, `left`; marca de `today`; lugar de `arrows` y si van llenas (`filled_arrows`). `time_size = 0` no muestra la hora |
| `[notification]` | aviso: `width`, `right` y `bottom` hasta los bordes, `side`, `header` (centro del nombre), `content` (título), `line`, `text_size`, `button_height`, `button_margin`, `button_gap`, `padding` |
| `[on_screen_display]` | aviso de volumen y brillo: `width`, `height`, `margin`. `vertical` lo pone arriba a la izquierda; si no, abajo y centrado |

### Transparencia

`[opacity]` lleva la opacidad de `taskbar` y de `panel`, de 0 a 1. Solo se usa si está activada la
transparencia en `[appearance]`; si no, todo es sólido. El color de énfasis elegido por la persona
reemplaza a `accent`, y `accent_text` pasa a blanco o negro, el que se lea mejor.

Con `blur = true`, wlwm muestra borroso lo que hay detrás. No depende de la skin.

## Colores

Van en `[colors.light]` y `[colors.dark]`, como `#rrggbb` o `#rrggbbaa`. Un color puede usar el
nombre de otro de la misma sección, por ejemplo `window_border = "accent"`.

Todos son obligatorios, propios o heredados.

### Degradados

`[gradients.light]` y `[gradients.dark]` cambian un color liso por un degradado de arriba hacia abajo, de 2 a 16
paradas con su porcentaje:

```toml
[gradients.light]
taskbar_background = [[0, "#3168d5"], [10, "#4993e6"], [100, "#1941a5"]]
```

El color con ese nombre sigue siendo obligatorio. Una skin que hereda un degradado y solo cambia el color sigue
mostrando el degradado: para quitarlo, declará uno con las dos paradas iguales.

Lo admiten `window_title_background` y su `_inactive`; `caption_button` y `close_button` con sus `_hover` e
`_inactive`; `taskbar_background`; `taskbar_button` con `_hover` y `_active`; `tray_background`; `start_button`
con `_hover` y `_open`; `start_frame`, `start_header`, `start_places`, `start_row_hover`, `start_places_hover`,
`start_power`, `start_power_hover` y `panel_footer`.

### Lista

| Color | Dónde se ve |
|---|---|
| `accent` | color de énfasis; otros colores suelen nombrarlo |
| `window_title_background` | barra de título |
| `window_title_text` | título de la ventana activa |
| `window_title_text_inactive` | título de las demás |
| `window_border` | borde de la ventana activa |
| `window_border_inactive` | borde de las demás |
| `window_title_background_inactive` | barra de título de las demás |
| `window_title_shadow` | sombra o halo del título |
| `window_outline`, `window_outline_inactive` | línea fina en el contorno del marco |
| `caption_button`, `caption_button_inactive`, `caption_button_border` | botones del título, si tienen fondo propio |
| `caption_button_glyph`, `caption_button_glyph_inactive` | sus dibujos |
| `close_button`, `close_button_inactive` | botón de cerrar |
| `caption_button_hover` | minimizar y maximizar bajo el puntero |
| `close_button_hover` | cerrar bajo el puntero |
| `close_button_glyph_hover` | la cruz de cerrar bajo el puntero |
| `menu_background` | fondo del menú |
| `menu_border` | borde y separadores del menú |
| `menu_row_hover` | fila bajo el puntero |
| `menu_text`, `menu_text_hover` | texto del menú, y el de la fila bajo el puntero |
| `menu_text_disabled` | texto de una acción no disponible |
| `snap_preview` | vista previa del acople |
| `snap_zone`, `snap_zone_border` | lugares del panel de diseños de acople |
| `shadow` | sombras, con su opacidad máxima |
| `desktop_background` | se ve hasta que carga el fondo de pantalla |
| `desktop_text` | nombre de los íconos |
| `desktop_text_shadow` | sombra del nombre |
| `desktop_item_hover` | ícono bajo el puntero |
| `desktop_item_selected` | ícono seleccionado |
| `desktop_item_border` | borde del ícono señalado o seleccionado |
| `taskbar_background`, `taskbar_text`, `taskbar_border` | barra de tareas y la línea de arriba |
| `taskbar_start` | símbolo del botón inicio |
| `taskbar_button`, `taskbar_button_border` | programa abierto que no está en uso, y borde de los abiertos |
| `taskbar_button_hover` | botón bajo el puntero |
| `taskbar_button_active` | programa en uso |
| `taskbar_button_open` | botón de inicio con el menú abierto |
| `taskbar_indicator`, `taskbar_indicator_open` | marca del programa en uso y de los demás abiertos |
| `taskbar_separator` | línea antes de «Mostrar escritorio» |
| `tray_background`, `tray_border` | detrás de los íconos junto al reloj, y la línea antes de ellos |
| `start_button`, `start_button_hover`, `start_button_open` | botón inicio con forma propia |
| `panel_background`, `panel_border` | menú inicio, Ejecutar y miniaturas |
| `panel_text`, `panel_text_secondary` | textos de esos paneles |
| `panel_footer` | franja de abajo del menú inicio |
| `start_frame`, `start_header`, `start_header_text` | menú de dos columnas: marco, y franja del usuario |
| `start_places`, `start_places_text`, `start_places_line` | columna derecha, su texto y sus separadores |
| `start_places_hover`, `start_places_text_hover` | lugar bajo el puntero |
| `start_row_hover`, `start_row_text_hover` | programa bajo el puntero |
| `start_arrow` | flecha de «Todos los programas» |
| `start_power`, `start_power_hover`, `start_power_border`, `start_power_text` | botones del pie |
| `control_background`, `control_border` | botones de los paneles |
| `field_background` | cuadro de búsqueda |
| `row_hover`, `row_selected` | fila bajo el puntero, y resultado elegido |
| `rail_background` | columna de la izquierda, desplegada |
| `tile_background`, `tile_text`, `tile_border_hover` | mosaicos |
| `search_card` | detalle del resultado elegido |
| `accent_text` | texto sobre el color de énfasis |
| `quick_tile` | botón apagado de los ajustes rápidos |
| `slider_track` | parte vacía de un control deslizante |
| `panel_link`, `panel_line` | textos que se pueden tocar, y separadores |
| `notification_card` | tarjeta del historial |
| `notification_button`, `notification_button_border` | botones de una notificación |
| `overview_background`, `overview_text` | Alt+Tab y vista de tareas |
| `overview_selected`, `overview_hover` | ventana elegida, y la que está bajo el puntero |

## Temas de otros programas

Cada skin nombra temas de GTK, de íconos y de cursor. wlwm usa el primero que esté instalado, y si
no hay ninguno deja el que estaba. No los incluye ni los descarga
([ADR 0003](adr/0003-temas-externos.md)).

El tema de GTK del modo oscuro tiene que ser oscuro por sí mismo y decir «dark» en el nombre: así los programas
abiertos cambian al momento. El último de la lista puede ser `wlwm-dark`, que viene con wlwm
([ADR 0041](adr/0041-oscuro-sin-preferencia.md)).

El primer inicio de sesión descarga solo lo de las cuatro apariencias, empezando por Windows 10, y lo anota en la
sección `[setup]` de `config.toml` ([ADR 0042](adr/0042-primer-inicio.md)).

Los que elijas en las pestañas «Íconos» y «GTK» de «Apariencia del escritorio» van antes que los de la skin, hasta
que vuelvas a poner «Según la apariencia». Son `icon_theme` y `gtk_theme` en `[appearance]`.

Si el tema de íconos en uso trae `start-here.png`, el botón inicio lo muestra en lugar del cubo. La skin de
Windows 11 usa siempre el suyo
([ADR 0034](adr/0034-logotipo-del-tema.md)).

Cuando es la sesión, wlwm escribe `~/.config/gtk-3.0/settings.ini` y las
claves de `org.gnome.desktop.interface`. Los programas GTK abiertos cambian sin reiniciarse. Lo que
había antes queda en `~/.local/state/wlwm/gtk-backup.toml`.

Dentro de una ventana de otro escritorio no toca nada de eso, porque la configuración es la de esa
sesión; `gtk = true` en `[appearance]` lo fuerza.

Para recuperar lo anterior, poné `gtk = false` y guardá: vuelve cada valor y se borra el respaldo. Conviene
hacerlo antes de desinstalar wlwm.

## Elegir una skin

El applet «Apariencia del escritorio» del panel de control muestra todas las que se puedan leer, con
una vista previa hecha con sus colores. Alcanza con poner la carpeta en su lugar.

## Skins incluidas

| Skin | Estado |
|---|---|
| `win10` | en uso, con modo claro y oscuro |
| `win11` | en uso, con modo claro y oscuro |
| `win7` | básica, solo clara: esa versión no tuvo modo oscuro |
| `winxp` | básica, solo clara, con el tema azul |

En `win7` y `winxp`, los paneles de red, volumen y calendario tienen la forma de los de Windows 10 con otros colores.

En sus archivos, los comentarios indican de dónde salió cada valor. Los marcados «propio» no se
midieron de Windows.

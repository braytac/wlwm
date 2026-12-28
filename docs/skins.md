# Skins

Una skin es una carpeta con un archivo `skin.toml`. No contiene código ni comandos: solo medidas,
colores, tipografías y nombres de temas de íconos.

## Dónde van

wlwm busca `wlwm/skins/<id>/skin.toml` primero en `~/.local/share` y después en las carpetas de
`$XDG_DATA_DIRS` (por ejemplo `/usr/share`). Las skins `win10` y `win11` vienen además dentro del
programa, así que siempre hay una disponible. Un archivo en disco con el mismo `id` gana sobre la incluida.

La skin y el modo se eligen en `~/.config/wlwm/config.toml`, y el cambio se aplica al guardar:

```toml
[appearance]
skin = "win11"         # win10, win11 o la carpeta de otra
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
| `themes.light`, `themes.dark` | `gtk`, `icons`, `cursor` | temas en orden de preferencia; gana el primero instalado. En `icons`, lo que le falta sale de los siguientes |
| `radius` | `window` | esquinas de las ventanas flotantes; cero las deja rectas |
| | `panel`, `menu`, `control` | esquinas de paneles, menús y botones |
| `shadow` | `window`, `panel` | sombras: `size`, cuánto se extienden, y `offset`, hacia abajo |
| `window` | `titlebar_height` | alto de la barra de título |
| | `caption_button_width` | ancho de minimizar, maximizar y cerrar |
| | `border_width` | borde de la ventana |
| | `title_margin`, `icon_size` | espacio antes del ícono y su tamaño |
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
| | `preview` | miniaturas: `width`, `height`, `padding`, `gap` |
| `start_menu` | `layout` | nombre del diseño: `tiles` o `pinned-grid` |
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

## Colores

Van en `[colors.light]` y `[colors.dark]`, como `#rrggbb` o `#rrggbbaa`. Un color puede usar el
nombre de otro de la misma sección, por ejemplo `window_border = "accent"`.

Todos son obligatorios, propios o heredados.

| Color | Dónde se ve |
|---|---|
| `accent` | color de énfasis; otros colores suelen nombrarlo |
| `window_title_background` | barra de título |
| `window_title_text` | título de la ventana activa |
| `window_title_text_inactive` | título de las demás |
| `window_border` | borde de la ventana activa |
| `window_border_inactive` | borde de las demás |
| `caption_button_hover` | minimizar y maximizar bajo el puntero |
| `close_button_hover` | cerrar bajo el puntero |
| `close_button_glyph_hover` | la cruz de cerrar bajo el puntero |
| `menu_background` | fondo del menú |
| `menu_border` | borde y separadores del menú |
| `menu_row_hover` | fila bajo el puntero |
| `menu_text` | texto del menú |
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
| `taskbar_button_hover` | botón bajo el puntero |
| `taskbar_button_active` | programa en uso |
| `taskbar_button_open` | botón de inicio con el menú abierto |
| `taskbar_indicator`, `taskbar_indicator_open` | marca del programa en uso y de los demás abiertos |
| `taskbar_separator` | línea antes de «Mostrar escritorio» |
| `panel_background`, `panel_border` | menú inicio, Ejecutar y miniaturas |
| `panel_text`, `panel_text_secondary` | textos de esos paneles |
| `panel_footer` | franja de abajo del menú inicio |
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

En sus archivos, los comentarios indican de dónde salió cada valor. Los marcados «propio» no se
midieron de Windows.

# Skins

Una skin es una carpeta con un archivo `skin.toml`. No contiene código ni comandos: solo medidas,
colores, tipografías y nombres de temas de íconos.

## Dónde van

wlwm busca `wlwm/skins/<id>/skin.toml` primero en `~/.local/share` y después en las carpetas de
`$XDG_DATA_DIRS` (por ejemplo `/usr/share`). La skin `win10` viene además dentro del programa, así
que siempre hay una disponible. Un archivo en disco con el mismo `id` gana sobre la incluida.

La skin y el modo se eligen en `~/.config/wlwm/config.toml`, y el cambio se aplica al guardar:

```toml
[appearance]
skin = "win10"
mode = "dark"
```

Si editás el `skin.toml` que está en uso, el cambio se ve al reiniciar wlwm o al volver a elegir
la skin.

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
| `icons` | `theme` | temas de íconos en orden de preferencia |
| `window` | `titlebar_height` | alto de la barra de título |
| | `caption_button_width` | ancho de minimizar, maximizar y cerrar |
| | `border_width` | borde de la ventana |
| | `title_margin` | espacio antes del título |
| `context_menu` | `width`, `row_height` | ancho del menú y alto de cada fila |
| | `padding_y` | espacio arriba y abajo |
| | `separator_height` | alto del separador |
| | `text_margin` | espacio antes del texto |
| `desktop` | `cell_width`, `cell_height` | celda de la cuadrícula de íconos |
| | `icon_size` | tamaño del ícono |
| | `label_lines` | líneas de texto si el ícono no está seleccionado |

`action_center`, `hidden_icons`, `network_flyout`, `network_list`, `notification`,
`notification_center`, `quick_settings`, `radius`, `start_menu`, `taskbar` y `volume_flyout`
guardan medidas de fases futuras. Se aceptan, pero todavía no se validan ni tienen efecto.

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
| `desktop_background` | se ve hasta que carga el fondo de pantalla |
| `desktop_text` | nombre de los íconos |
| `desktop_text_shadow` | sombra del nombre |
| `desktop_item_hover` | ícono bajo el puntero |
| `desktop_item_selected` | ícono seleccionado |
| `desktop_item_border` | borde del ícono señalado o seleccionado |

## Skins incluidas

| Skin | Estado |
|---|---|
| `win10` | en uso, con modo claro y oscuro |
| `win11` | medidas tomadas, todavía no se puede elegir (Fase 5) |

En sus archivos, los comentarios indican de dónde salió cada valor. Los marcados «propio» no se
midieron de Windows.

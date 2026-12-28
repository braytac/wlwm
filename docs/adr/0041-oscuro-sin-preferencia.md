# 0041. El modo oscuro de los programas GTK va en el nombre del tema

**Estado:** aceptado (2026-12-28)

**Contexto.** Sin los temas de GTK de Windows 10 instalados, los programas se veían al revés que la barra, por dos
motivos que se sumaban:
- `Adwaita-dark` no viene dentro de GTK 3: lo trae `gnome-themes-extra`. Si falta, GTK usa Adwaita claro.
- `gtk-application-prefer-dark-theme` se lee de `settings.ini` una sola vez, al abrir cada programa. Uno abierto en
  oscuro seguía pidiendo la variante oscura (`gtk-dark.css`) después de pasar a claro. El tema `Windows-10` tiene esa
  variante, así que le pasaba también con los temas instalados.

**Decisión.**
- `Adwaita-dark` cuenta solo si está instalado. Detrás va `wlwm-dark`, un tema propio de una línea que importa el
  Adwaita oscuro que GTK trae adentro. Al ser un nombre distinto, los programas abiertos cambian al momento.
- `gtk-application-prefer-dark-theme` vale 1 solo en modo oscuro y con un tema que no diga «dark» en el nombre: uno
  elegido a mano que sirve para los dos modos, o Adwaita si no hay otro.

**Consecuencias.** Un programa abierto con un tema de esos en oscuro sigue oscuro hasta que se lo reinicie. `color-scheme`
sigue indicando el modo a los programas que lo miran.

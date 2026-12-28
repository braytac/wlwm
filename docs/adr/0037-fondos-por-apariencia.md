# 0037. Fondo por defecto de cada apariencia

**Estado:** aceptado (2026-12-28)

**Contexto.** Había un solo fondo por defecto, dibujado para wlwm, para las cuatro apariencias. Se pidió uno por
apariencia, en un archivo que diga de qué dirección se descarga cada uno.

**Decisión.**
- `data/wallpapers.toml` va dentro del programa. `~/.config/wlwm/wallpapers.toml` lo cambia clave por clave, y se aplica
  al guardar. Una dirección vacía deja el fondo que trae wlwm.
- Cada skin nombra su clave (`wallpaper = "wallpaper_xp"`), así el código no nombra ninguna y una skin nueva puede sumar
  la suya.
- Lo descarga `wlwm-desktop`, con `curl`, si no hay un fondo elegido a mano. Reintenta cuatro veces, porque al iniciar la
  sesión puede no haber red. Mientras tanto se ve el que trae wlwm.
- Solo queda si es una imagen que se puede dibujar. Va a `~/.local/share/wlwm/wallpapers`, con un nombre que depende de la
  dirección: al cambiarla se descarga de nuevo.
- Los cuatro son dibujos propios, en la carpeta `wallpapers` y en `crates/wlwm-ui/assets`. Las direcciones llevan la
  revisión de git, así que lo que se descarga no cambia. El de Windows 10 es el que ya se usaba.

**Alternativas.** Enlazar los fondos de Microsoft: su licencia no permite redistribuirlos, y la especificación pide no
usar archivos de Windows. Fotos de Wikimedia Commons: limita las descargas automáticas.

**Consecuencias.** `curl` pasa a ser recomendado, y en Arch, obligatorio. La primera sesión pide una imagen a GitHub.

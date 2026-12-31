# 0046. Los programas Qt siguen el tema de GTK

**Estado:** aceptado (2026-12-31)

**Contexto.** Al cambiar de apariencia, `pcmanfm` cambiaba de íconos y `pcmanfm-qt` no: en la sesión nadie le decía a
Qt de dónde sacar el tema, así que usaba el de respaldo de cada programa.

**Decisión.**
- `wlwm-session` define `QT_QPA_PLATFORMTHEME=gtk3`, salvo que ya esté definida. Qt toma de GTK los íconos, los colores
  y la letra, así que alcanza con lo que ya se escribe (ADR 0013). La barra no toca otra configuración del usuario.
- Los paquetes exigen lo necesario para Qt 6 y recomiendan lo de Qt 5.
- Qt guarda algunos íconos, como las carpetas de `pcmanfm-qt`, hasta que cambia el nombre del tema de GTK, y relee
  los que haya en ese momento. Por eso, cuando cambian los íconos, se escriben primero, después se pasa un momento
  por otro tema y al final va el definitivo. Hace falta también entre apariencias que comparten tema (XP y 7 usan el de 10).
- Con los íconos de las apariencias de Windows, `pcmanfm-qt`, Thunar y Dolphin se muestran en la barra, el menú y las
  ventanas con el mismo ícono que `pcmanfm`. Con un tema de íconos elegido que no sea de esos, cada uno usa el suyo.

- Con esos mismos temas, CopyQ va en la bandeja con el ícono `edit-paste` del tema. Sus tijeras llegan como imagen ya
  dibujada, así que se lo reconoce por su `Id`; con el reemplazo no se ve cuando CopyQ cambia su dibujo, por ejemplo al
  dejar de guardar.

**Alternativas.** `qt6ct` y el complemento de LXQt obligan a escribir otro archivo del usuario, y el segundo solo está
donde hay LXQt.

**Consecuencias.** Los programas Qt usan los diálogos de archivos de GTK. Dolphin toma los colores y la letra, pero
dibuja sus íconos con Breeze. Al cambiar de íconos, los programas GTK
abiertos cambian de tema dos veces en menos de medio segundo. Hay que volver a iniciar sesión después de instalar.

# 0038. Programas por categoría en el menú inicio

**Estado:** aceptado (2026-12-28)

**Decisión.**
- `programs` en `[start_menu]` elige entre `categories`, por defecto, y `all`, la lista de siempre. Se cambia en el
  Panel de control, en «Barra de tareas y menú Inicio», y vale desde la próxima vez que se abre el menú.
- **Las categorías son las principales de freedesktop.org**, las de `Categories` en cada `.desktop`. Un programa que
  declara varias aparece en todas. Los que no declaran ninguna van en «Otros», al final. Una categoría vacía no se ve.
- **En Windows 7, 10 y 11 cada categoría se despliega en su lugar**, como las carpetas de esos menús, y puede haber
  varias abiertas. «Atrás» sigue a la vista en 7 (abajo) y 11 (arriba). El de Windows 10 no tiene «Todos los
  programas»: su lista está siempre a la vista, y es la que pasa a mostrar categorías.
- **En XP son menús desplegables**, con los mismos menús que ya usaba la barra. Lo pide la clave `cascade` de la skin,
  no su nombre. Con `all`, XP se ve igual que antes.
- **Un menú más alto que la pantalla sigue en otra columna**, como en XP. Vale para todos los menús de la barra.
- El ícono de una categoría es el de carpeta del tema de íconos.

**Alternativas.** Leer los archivos `.menu` de freedesktop.org da los mismos grupos con mucho más código, y casi nadie
los edita.

**Consecuencias.** Las demás categorías (`TextEditor`, `Viewer`…) no se muestran.

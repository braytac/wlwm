# 0040. Rotación de monitores

**Estado:** aceptado (2026-12-28)

**Decisión.**
- `rotation` en `[[outputs]]` gira la imagen de un monitor: 0, 90, 180 o 270 grados **hacia la derecha**. Se cambia
  en Propiedades de Pantalla, en «Modo de pantalla», y pasa por la misma prueba de 15 s que la resolución
  ([ADR 0020](0020-prueba-de-monitores.md)).
- Wayland cuenta los giros hacia la izquierda: 90 en la configuración es `270` en `wl_output` y en
  wlr-output-management.
- La resolución que se elige sigue siendo la del monitor sin girar.
- **Con un solo monitor, las posiciones absolutas giran con él.** Son las del puntero en la ventana anidada y en
  las máquinas virtuales. Con varios monitores no se sabe a cuál corresponden, y quedan como estaban.

**Consecuencias.** Espejar la imagen no se ofrece, y se rechaza si lo pide otro programa. Las pantallas táctiles
siguen sin soporte. Nada gira solo al inclinar el equipo.

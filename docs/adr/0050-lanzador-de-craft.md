# 0050. ArtCraft Launcher y los programas de Craft en el menú

**Contexto.** Los programas de Craft se instalan con ArtCraft Launcher, que ninguna distribución trae en sus
repositorios, y sus paquetes piden la contraseña de root.

**Decisión.**

- En el primer inicio, después de los temas, `wlwm-themes --launcher` baja el AppImage de la última publicación a
  `~/Applications`, comprueba su SHA-256 y lo ejecuta con `--version` para que anote su entrada del menú.
- ArtCraft Launcher, WordCraft, GridCraft y PhotoCraft se anclan al menú inicio la primera vez que aparecen.
- Con los aspectos de Windows, los tres últimos usan los íconos de Word, Excel y Photoshop de los temas descargados.
  No van en este repositorio. El tema de Windows 10 no trae el de Photoshop: se usa el de Windows 11.

**Consecuencias.** La versión del lanzador no está fijada, y la suma viene del mismo lugar que el archivo: se confía
en GitHub y en quien publica. Quien ya usaba wlwm recibe el lanzador en el próximo inicio.

**VirtualBox.** Con la aceleración 3D de VirtualBox (GPU `SVGA3D`), el lanzador 0.21.3 queda en negro. Ahí wlwm abre
los programas de Craft con `LIBGL_ALWAYS_SOFTWARE=1`, salvo que la variable ya venga puesta. Lo que abre otro
programa, como un documento desde el gestor de archivos, no la recibe.

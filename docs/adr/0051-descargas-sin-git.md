# 0051. Descargas sin git

**Estado:** aceptado (2027-01-01)

**Contexto.** Los paquetes pedían `git` solo para que `wlwm-themes` bajara los temas. `curl` y `unzip` ya eran
obligatorios, por los fondos y la letra.

**Decisión.**
- `wlwm-themes` baja con `curl` el `.zip` de la rama principal de cada repositorio y lo extrae con `unzip`. `HEAD` en la
  dirección es la rama principal, sin depender de si se llama `main` o `master`.
- Si la descarga o la extracción fallan, sigue con el repositorio de respaldo, como antes.
- `git` deja de ser dependencia de los paquetes y de figurar en el cuadro de lo que falta.
- Los fondos siguen bajando de a uno: son cuatro imágenes sueltas de un repositorio con muchas más.

**Consecuencias.** Un tema ya no está fijado a una revisión: cada instalación nueva recibe lo último que publicó su autor,
sin comprobar que sea lo que se probó. En Windows 11 eso incluye un `install.sh` ajeno, que se ejecuta con los permisos
del usuario. Para volver a fijar uno alcanza con cambiar `HEAD` por la revisión en su dirección.

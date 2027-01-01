# 0055. Crear accesos directos

**Estado:** aceptado (2027-01-01)

**Contexto.** Desde el menú inicio ya se podía enviar un programa al escritorio. Faltaba hacerlo desde el escritorio, y a
una ruta con sus argumentos.

**Decisión.**
- «Nuevo acceso directo…» abre un cuadro de `wlwm-control` (`wlwm-control new-shortcut`): el escritorio no tiene campos
  ni listas.
- Un programa instalado se copia tal cual. Lo demás es un `.desktop` del estándar: `Application`, con `Exec`, `Path`,
  `Terminal` e `Icon`, o `Link` si es un archivo, una carpeta o una dirección. Anda también en otros escritorios.
- Es ejecutable, que es como el escritorio distingue un acceso directo de un archivo cualquiera (ADR 0010).
- El comando no pasa por una terminal: `~` vale al principio del destino y de la carpeta, pero `$HOME`, `|` o `>` en los
  argumentos son texto.
- Un archivo cuenta como programa si tiene el permiso y empieza como uno (`#!` o ELF): en un disco de Windows todos
  tienen el permiso.

**Consecuencias.** Para cambiar uno hay que borrarlo y crearlo de nuevo.

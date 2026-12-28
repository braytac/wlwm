# 0021. Energía

**Estado:** aceptado (2026-12-28)

**Contexto.** Windows apaga las pantallas y suspende según tiempos distintos con batería, y deja elegir
qué hacen el botón de encendido y la tapa.

**Decisión.**
- La barra cuenta el tiempo sin uso con `ext-idle-notify`, y el compositor apaga las pantallas. Un
  programa que reproduce video lo frena con `idle-inhibit`.
- De fábrica: pantallas a los 15 minutos, 5 con batería; suspender a los 20, solo con batería.
- El botón y la tapa los sigue atendiendo systemd-logind, salvo que se elija otra cosa. En ese caso
  la barra toma un inhibidor de logind y hace lo elegido.
- Dentro de otro escritorio no se apagan las pantallas: son de esa sesión.

**Consecuencias.** Si la barra no está, manda logind.

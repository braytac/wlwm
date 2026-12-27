# 0009. Dibujo de la interfaz

**Estado:** aceptado (2026-12-27)

**Decisión.**
- **`wlwm-ui` tiene dos partes.** El dibujo y la ubicación no dependen de Wayland y el compositor
  los usa para el marco y su menú. Las superficies y la lectura de imágenes van en la
  característica `client`.
- **Píxeles BGRA en todos lados.** Es el orden que espera `wl_shm`; se evita convertir cada cuadro.
- **La escena se compara con la anterior** y se redibuja y envía solo la zona que cambió.
- **Un hilo para el disco y otro para el fondo.** Un fondo grande tarda, y no puede demorar los
  íconos.
- **Las imágenes tienen un tamaño máximo** antes de decodificarse, porque pueden venir de
  cualquier lado.

**Consecuencias.** Sin eventos no hay dibujo ni uso de CPU. El búfer del fondo ocupa la memoria de
una pantalla completa por monitor mientras el compositor lo retiene.

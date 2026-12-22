# Propuesta: modo «Root protegido»

Estado: **propuesta, sin implementar**. Es un modo **opcional**, desactivado por defecto.
Quien no lo active sigue igual que ahora.

## Objetivo

Que conseguir root completo exija **contraseña y huella**, y cubrir con medidas propias lo que
la huella no puede proteger.

## Límite que no se puede quitar

La huella protege **la entrada** a root. Quien ya es root en el equipo encendido puede quitar el
requisito, leer la memoria o sustituir el programa, y cifrar la instalación no lo impide
([auditoria.md](auditoria.md), riesgos que se mantienen).

## Qué hay ya

El [modo estricto](modo-estricto.md) exige contraseña y móvil en `sudo`, polkit y SSH con
contraseña. La clave privada del móvil no sale de él: root del PC no puede copiarla.

## 1. Vías a root que hoy quedan abiertas

| Vía | Cómo se cierra |
| --- | --- |
| `su`, o entrar como `root` en la consola | Bloquear la contraseña de root (`passwd -l root`) |
| Reglas `NOPASSWD` de sudoers o reglas polkit que autorizan sin preguntar | Quitarlas |
| `sudo` y polkit recuerdan la autorización unos minutos | `Defaults timestamp_timeout=0`; revisar las acciones polkit `auth_admin_keep` |
| Activar el modo estricto solo en `sudo` | Activarlo también en polkit |
| SSH como root con clave pública (no pasa por el móvil) | `PermitRootLogin no` |
| Claves SSH de otros usuarios administradores | No dan root por sí solas: después hace falta `sudo`, que pide el móvil |
| Grupos `docker`, `lxd` o `disk` (equivalen a root) | Sacar de ellos a los usuarios |

La lista no es completa: un programa con SUID mal configurado o un fallo del sistema también
dan root. Mantener el sistema actualizado sigue siendo necesario.

## 2. Protección según la amenaza

### Robo del portátil o acceso físico

| Medida | Para qué |
| --- | --- |
| Disco cifrado (LUKS) | Sin la clave de disco no se lee ni se modifica nada con el equipo apagado |
| Secure Boot | Dificulta arrancar un sistema alterado |
| Contraseña en GRUB | Impide abrir el modo de recuperación o cambiar los parámetros del kernel |
| Contraseña en la BIOS y arranque desde USB desactivado | Impide arrancar otro sistema |

### Malware o un intruso que intenta conseguir root

Cerrar las vías del apartado 1 y aprobar en el móvil solo lo que se acaba de pedir. Una
solicitud inesperada se rechaza.

### Malware o un intruso que ya es root

No se puede impedir desde este programa. Frenarlo exige cambios del sistema entero (arranque
medido, kernel en *lockdown*, sistema de solo lectura firmado con dm-verity o IMA), que dependen
de la distribución y quedan **fuera de esta propuesta**. Lo que sí cabe es detectarlo
(apartado 4). Si ha pasado, lo seguro es reinstalar.

### Otra persona que usa el equipo

No darle `sudo` completo, solo las órdenes concretas que necesite, revisando que ninguna permita
abrir una terminal o escribir archivos como root. A un administrador legítimo con root completo
no se le puede limitar.

### Copias de seguridad

`/var/lib/mobilelogin/db.sqlite` contiene la clave TLS del PC: las copias que lo incluyan deben
ir cifradas.

## 3. Cómo sería el modo

1. **Diagnóstico** (solo lee): muestra qué vías y medidas de los apartados 1 y 2 están abiertas.
2. **Requisitos antes de activar:** un segundo móvil vinculado, o una recuperación comprobada
   (GRUB, clave del disco).
3. **Aplicar:** modo estricto en `sudo` y polkit, y los demás cambios **uno a uno, con
   confirmación**. GRUB, BIOS, LUKS y Secure Boot solo se explican: no se tocan.
4. **Deshacer:** restaura exactamente la configuración anterior.

La pantalla de inicio sigue sin exigir el móvil. La recuperación es por el menú de arranque,
protegido con la contraseña de GRUB. Hay que probar en cada distribución que el modo de
recuperación sigue funcionando con root bloqueado.

## 4. Extensión posterior: el móvil comprueba el PC

Con el TPM, el PC enviaría al móvil una prueba firmada de cómo ha arrancado. El móvil avisaría
si ha cambiado, antes de aprobar. **Detecta, no impide**, y lo que root cambie después del
arranque no queda reflejado salvo que además se mida con IMA.

La dificultad principal son las actualizaciones de kernel y arranque, que cambian las medidas y
pueden causar falsas alarmas. Necesita un estudio y un prototipo aparte.

## Orden propuesto

| Fase | Contenido | Riesgo de quedarse fuera |
| --- | --- | --- |
| 1 | Documentar el endurecimiento y diagnóstico de solo lectura | Ninguno |
| 2 | Aplicar y deshacer, con los requisitos de recuperación | Alto si se hace mal: probar en máquinas virtuales |
| 3 | Comprobación con TPM | Bajo si solo avisa |

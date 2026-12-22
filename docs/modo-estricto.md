# Contraseña y móvil (modo estricto)

Por defecto, MobileLogin es una **alternativa** a la contraseña: en cada sitio puedes escribirla
o aprobar en el móvil. Quien sepa tu contraseña puede entrar sin el móvil.

En los accesos más delicados puedes exigir **las dos cosas**:

| Sitio | Qué protege |
| --- | --- |
| `sudo` | comandos de administrador en la terminal |
| `polkit` | ventanas «Se requiere autenticación» (instalar programas, ajustes del sistema…) |
| `ssh` | entradas por SSH con contraseña (con clave pública, SSH no pasa por esta comprobación) |

Se activa en la app del PC («Dónde usar el móvil» → «Contraseña y móvil») o en una terminal:

```bash
sudo mobilelogin-gdm strict sudo     # o polkit, ssh, all
sudo mobilelogin-gdm on sudo         # volver a «móvil o contraseña»
sudo mobilelogin-gdm off sudo        # solo contraseña
```

Funciona así: primero se comprueba la contraseña y, si es correcta, el móvil tiene que aprobar.
Si el móvil rechaza, no responde, no está conectado o el servicio no funciona, **no se entra
por ese sitio**.

## Lo que no se protege, a propósito

La **pantalla de inicio de sesión** y la **consola de texto** (Ctrl+Alt+F3) nunca exigen el
móvil. Son el camino para recuperar el equipo si pierdes el móvil. Con la contraseña sigues
entrando en tu sesión, aunque sin poder usar sudo ni las ventanas de administrador si están en
modo estricto.

## Si pierdes el móvil o deja de funcionar

1. Si tienes otro móvil vinculado, apruébalo con él.
2. Si no: reinicia, en el menú de arranque elige **Opciones avanzadas → modo de recuperación →
   root** y ejecuta:

   ```bash
   mount -o remount,rw /
   mobilelogin-gdm on all     # o «off all» para quitar MobileLogin de todos los sitios
   ```
3. Quita el móvil perdido en la app del PC («Tus móviles» → «Quitar») y vincula uno nuevo.

En servidores sin acceso físico, antes de activar el modo estricto en `ssh` y `sudo`,
asegúrate de tener otra vía de administración: una consola del proveedor, otro usuario
administrador o la clave SSH de root.

## Seguridad

Cambiar el modo de cualquier sitio exige ser administrador. Si `sudo` y `polkit` están en modo
estricto, eso incluye el móvil: quien solo sepa tu contraseña no puede desactivarlo.

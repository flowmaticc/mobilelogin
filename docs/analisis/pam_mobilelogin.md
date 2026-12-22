# Análisis línea a línea: `pam/pam_mobilelogin.c`

Fecha: 2026-12-22. 384 líneas. ✅ justificada · ⚠️ justificada con reparo · ❌ hay que corregirla.

## Resultado

| Id | Gravedad | Líneas | Fallo | ¿Reproducido? |
| --- | --- | --- | --- | --- |
| F1 | Alta | 145–153 | `connect()` no tiene plazo: si el servicio está colgado y su cola llena, el módulo se queda bloqueado y **no se llega a pedir la contraseña** | Sí: con `timeout=5` seguía bloqueado a los 40 s |
| F2 | Alta | 63 | `write()` puede lanzar `SIGPIPE` y **matar el programa que usa PAM** | Sí: `pamtester` muere (salida 141) |
| F3 | Media | 126, 342–346 | Un `mode=` mal escrito se trata como `wait`: en `gdm-ovirtcred`, donde va `required`, una aprobación del móvil bastaría en lugar del token | Sí: `mode=tokn` autentica |
| F4 | Baja | 3–16 | La cabecera está desfasada: el ejemplo no usa `mode=notify` y «nunca bloquea» no vale con `require` ni con F1 | Lectura |
| F5 | Baja | 244, 249 | `memset` de datos secretos antes de liberarlos puede eliminarlo el compilador; usar `explicit_bzero` | No |
| F6 | Baja | 56 | `isalnum` depende del idioma del proceso anfitrión; con ciertos juegos de caracteres dejaría pasar bytes no ASCII al JSON | No |

**F1, F2 y F3 corregidos el 2026-12-22** (commit de esta rama), con `scripts/prueba-pam-fallos.sh`: los tres fallan con el código antiguo y pasan con el nuevo. **F4, F5 y F6 corregidos** (cabecera, `explicit_bzero`, rangos ASCII); F5 y F6 no tienen prueba propia: compilan con `-Werror` y no rompen las pruebas.

**Correcciones propuestas:** F1, socket no bloqueante o `SO_SNDTIMEO` antes de
`connect`; F2, `send(..., MSG_NOSIGNAL)`; F3, devolver `PAM_SERVICE_ERR` ante un modo
desconocido; F4, reescribir la cabecera; F5, `explicit_bzero`; F6, comparar rangos ASCII.

## Cómo se probó

En un contenedor Ubuntu 24.04 (no en un PC con GNOME), con `libpam` real, `pamtester`, `strace` y
un servicio falso en Python que no contesta, cierra al instante o responde «aprobado». Para F2,
`strace` retrasó `connect` 0,5 s y así el cierre ocurre siempre antes del `write`.

Compila sin avisos con `-Wall -Wextra -Werror`. Con `-Wconversion` salen dos avisos de signo
(flags de PAM, líneas 341 y 367), sin efecto.

## Línea a línea

| Líneas | Qué hace | Por qué está / qué pasaría sin ello | Estado |
| --- | --- | --- | --- |
| 1 | Licencia SPDX | Requisito de licencias de Debian | ✅ |
| 2–16 | Cabecera: diseño y opciones | Orienta al revisor, pero contiene afirmaciones desfasadas (F4). Falta la opción `require` | ❌ |
| 17 | En blanco | Separación | ✅ |
| 18 | `_GNU_SOURCE` | Expone `struct ucred` (línea 158); sin él no compila | ✅ |
| 19 | `PAM_SM_AUTH` | Declara módulo de autenticación. Linux-PAM actual no lo necesita; es convención | ⚠️ |
| 20–22 | Cabeceras PAM | `pam_ext.h`: `pam_syslog`, `pam_prompt`, `pam_info`, `pam_error`; `pam_modules.h`: interfaz del módulo | ✅ |
| 23–34 | Cabeceras del sistema | `isalnum`, `errno`, `poll`, `snprintf`, `atoi`/`free`, cadenas, sockets, `LOG_*`, `clock_gettime`, `read`/`write`/`close` | ✅ |
| 35 | Ruta del socket | Debe coincidir con la del servicio; `/run/mobilelogin` es de root | ✅ |
| 36 | Plazo por defecto, 25 s | Tiempo para coger el móvil. El valor es una decisión de diseño; `mobilelogin-gdm` siempre pasa `timeout=` | ✅ |
| 37–38 | `STARTS`: compara prefijo | Evita contar longitudes a mano. Solo admite literales (`sizeof`) | ✅ |
| 39–44 | `struct reader` | Guarda lo leído de más entre líneas. 4096 bytes acotan la respuesta | ✅ |
| 45–50 | `now_ms` | Reloj monótono: cambiar la hora del sistema no alarga ni acorta plazos | ✅ |
| 51–55 | `valid_name`: nulo, vacío o más de 32 | El nombre se inserta en JSON sin escapar. 32 es el límite habitual de usuario; nombres de dominio largos o con `@` quedan sin móvil | ⚠️ |
| 56–57 | Lista de caracteres permitidos | Impide inyectar comillas en el JSON. Ver F6 | ⚠️ |
| 58–60 | Fin de `valid_name` | Cierre | ✅ |
| 61–62 | `write_all`: bucle | `write` puede escribir solo una parte | ✅ |
| 63 | `write` | Debe ser `send` con `MSG_NOSIGNAL` (F2) | ❌ |
| 64–74 | Reintento si `EINTR`, avance y fin | Una señal no debe abortar el envío | ✅ |
| 75–78 | Comentario, firma y bucle de `next_line` | `noinline` evita un falso aviso de GCC 15 (según el comentario; aquí no se comprobó, GCC 13) | ⚠️ |
| 79–89 | Si ya hay una línea, la copia y compacta | Rechaza líneas que no caben (`n >= cap`), así `out[n]` no se desborda | ✅ |
| 90–91 | Búfer lleno sin salto de línea | Corta una respuesta desmesurada | ✅ |
| 92–94 | Tiempo restante | Plazo total, no por lectura: un goteo de bytes no lo alarga | ✅ |
| 95–100 | `poll` | Espera datos con plazo; `EINTR` recalcula el tiempo | ✅ |
| 101–107 | `read`, acumula y cierra | Cierre o error del servicio se tratan como fallo | ✅ |
| 108–115 | `struct opts` | Una estructura para las cinco opciones | ✅ |
| 116–118 | Valores por defecto y recorrido | Sin argumentos: `wait`, 25 s, sin `require` | ✅ |
| 119–120 | `timeout=` | `atoi` no detecta basura (da 0, que luego sube a 5) y no se avisa al administrador | ⚠️ |
| 121–124 | `require`, `socket=` | `require` es «contraseña y móvil». `socket=` sirve para pruebas; solo lo fija quien edita PAM (root) | ✅ |
| 125–126 | `mode=` | Acepta cualquier texto (F3) | ❌ |
| 127–131 | `debug` y opción desconocida | Un error de escritura queda en el registro | ✅ |
| 132–138 | Límites 5–300 s | Impide plazos inútiles o esperas indefinidas | ✅ |
| 139–144 | Inicio de `ctl_open` | Comprueba la longitud antes de `strcpy`: sin desbordamiento | ✅ |
| 145–147 | `socket` con `SOCK_CLOEXEC` | El descriptor no lo hereda un programa lanzado después. Falta plazo (F1) | ⚠️ |
| 148–153 | `connect` | Sin plazo (F1) | ❌ |
| 154–165 | Exige que el servicio sea root (`SO_PEERCRED`) | Defensa extra contra un servicio falso; lo certifica el kernel | ✅ |
| 166–174 | Envía la petición | Cierra el descriptor si falla. Hereda F2 | ✅ |
| 175–184 | `read_code` | Valida 6 cifras antes de copiar; si no, «------». No se imprime texto arbitrario del servicio | ✅ |
| 185–187 | Obtiene y valida el usuario | Sin usuario válido no se pide nada | ✅ |
| 188–194 | Nombre del servicio PAM | Se muestra en el móvil para saber qué se aprueba | ✅ |
| 195–211 | `do_notify`: petición | Devuelve `PAM_IGNORE` ante cualquier fallo: la contraseña sigue | ✅ |
| 212–214 | Espera 3 s la respuesta | No retrasa el campo de contraseña más de 3 s (salvo F1) | ✅ |
| 215–221 | Muestra el código | El usuario compara el código con el del móvil. Depende de que el servicio ponga `"event"` primero en el JSON | ⚠️ |
| 222–225 | Cierra y `PAM_IGNORE` | Este modo nunca autentica por sí mismo | ✅ |
| 226–231 | `valid_token` | 16–64 caracteres base64url: sin inyección en el JSON | ✅ |
| 232–237 | `do_token`: comentario y puntero | Canje del token que GNOME recibe por D-Bus | ✅ |
| 238–241 | Pide el token y lo valida | `free(NULL)` es seguro si falla la conversación. Falla cerrando | ✅ |
| 242–247 | Construye la petición y borra el token | El borrado puede desaparecer al optimizar (F5) | ⚠️ |
| 248–251 | Envía y borra la petición | Mismo reparo (F5) | ⚠️ |
| 252–255 | Lee la respuesta (5 s) | Solo sigue si es `redeemed` | ✅ |
| 256–261 | Extrae el usuario | Comprueba el tamaño antes de copiar. Si no cabe, deniega sin registrarlo | ⚠️ |
| 262–264 | Revalida el nombre | No se confía en la respuesta | ✅ |
| 265–267 | Usuario ya fijado: debe coincidir | Evita desbloquear la sesión de otra persona con un token ajeno | ✅ |
| 268–271 | Sin usuario: lo fija el token | Pantalla de inicio sin usuario elegido | ✅ |
| 272–276 | Registro del resultado | Rastro en `auth.log`, sin el token | ✅ |
| 277–280 | Cierra y devuelve | `rc` nace en `PAM_AUTH_ERR`: falla cerrando | ✅ |
| 281–285 | `do_wait`: usuario | Sin usuario válido, contraseña | ✅ |
| 286 | Limita a 120 s | Coincide con el tope del servicio en `authenticate` | ✅ |
| 287–296 | Petición `authenticate` | Comprueba truncamiento; si no hay servicio, contraseña | ✅ |
| 297–302 | Plazo (+5 s) y estado inicial | El margen deja que llegue `expired` del servicio. Por defecto `PAM_IGNORE` | ✅ |
| 303–313 | Mensaje `pending` | Muestra el código y avisa de si el móvil es obligatorio | ✅ |
| 314–316 | `approved` → `PAM_SUCCESS` | Única vía de éxito | ✅ |
| 317–321 | `denied` | `PAM_AUTH_ERR` y explica que queda la contraseña | ✅ |
| 322–324 | `expired` | Nadie respondió | ✅ |
| 325–327 | `no_device` | No aporta nada: `PAM_IGNORE` | ✅ |
| 328–333 | Cualquier otra respuesta | No autentica. Incluye los errores del servicio, cuyo mensaje se pierde | ⚠️ |
| 334–338 | Cierra, registra y devuelve | Rastro de cada intento | ✅ |
| 339–341 | Entrada PAM | Lee opciones y respeta `PAM_SILENT` | ✅ |
| 342–346 | Elige el modo | Todo lo que no sea `notify` o `token` es `wait` (F3) | ❌ |
| 347–356 | `require` | Convierte cualquier no-éxito en denegación | ✅ |
| 357–364 | `setcred`: solo en `notify` | PAM exige la función; en otros modos no hay aviso que cancelar | ✅ |
| 365–368 | Solo al establecer credenciales | `PAM_DELETE_CRED` no debe cancelar el aviso (según el comentario; no probado con GDM) | ⚠️ |
| 369–371 | Usuario válido | Misma regla contra inyección | ✅ |
| 372–376 | Envía `cancel` | Retira el aviso del móvil tras entrar con contraseña | ✅ |
| 377–384 | Espera 2 s la respuesta y sale | Asegura que el servicio la procesó; el resultado no cambia el acceso | ✅ |

## Sin comprobar

- Comportamiento real dentro de GDM, `sudo`, polkit y `sshd` (hace falta un PC o una VM con GNOME).
- Si Ctrl+C interrumpe la espera en `sudo`: el módulo reintenta `poll` tras una señal (línea 97).

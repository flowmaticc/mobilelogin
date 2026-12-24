# Análisis línea a línea: `pam/pam_mobilelogin.c`

Fecha: 2026-12-22. 384 líneas. ✅ justificada · ⚠️ justificada con reparo · ❌ hay que corregirla.

## Resultado

- **F1**: Alta *(Líneas: 145–153)*
  - *Fallo:* `connect()` no tiene plazo: si el servicio está colgado y su cola llena, el módulo se queda bloqueado y **no se llega a pedir la contraseña**
  - *¿Reproducido?:* Sí: con `timeout=5` seguía bloqueado a los 40 s
- **F2**: Alta *(Líneas: 63; ¿Reproducido?: Sí: `pamtester` muere (salida 141))*
  - *Fallo:* `write()` puede lanzar `SIGPIPE` y **matar el programa que usa PAM**
- **F3**: Media *(Líneas: 126, 342–346; ¿Reproducido?: Sí: `mode=tokn` autentica)*
  - *Fallo:* Un `mode=` mal escrito se trata como `wait`: en `gdm-ovirtcred`, donde va `required`, una aprobación del móvil bastaría en lugar del token
- **F4**: Baja *(Líneas: 3–16; ¿Reproducido?: Lectura)*
  - *Fallo:* La cabecera está desfasada: el ejemplo no usa `mode=notify` y «nunca bloquea» no vale con `require` ni con F1
- **F5**: Baja *(Líneas: 244, 249; ¿Reproducido?: No)*
  - *Fallo:* `memset` de datos secretos antes de liberarlos puede eliminarlo el compilador; usar `explicit_bzero`
- **F6**: Baja *(Líneas: 56; ¿Reproducido?: No)*
  - *Fallo:* `isalnum` depende del idioma del proceso anfitrión; con ciertos juegos de caracteres dejaría pasar bytes no ASCII al JSON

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

- **1**: Licencia SPDX *(Por qué está / qué pasaría sin ello: Requisito de licencias de Debian; Estado: ✅)*
- **2–16**: Cabecera: diseño y opciones *(Estado: ❌)*
  - *Por qué está / qué pasaría sin ello:* Orienta al revisor, pero contiene afirmaciones desfasadas (F4). Falta la opción `require`
- **17**: En blanco *(Por qué está / qué pasaría sin ello: Separación; Estado: ✅)*
- **18**: `_GNU_SOURCE` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Expone `struct ucred` (línea 158); sin él no compila
- **19**: `PAM_SM_AUTH` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Declara módulo de autenticación. Linux-PAM actual no lo necesita; es convención
- **20–22**: Cabeceras PAM *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* `pam_ext.h`: `pam_syslog`, `pam_prompt`, `pam_info`, `pam_error`; `pam_modules.h`: interfaz del módulo
- **23–34**: Cabeceras del sistema *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* `isalnum`, `errno`, `poll`, `snprintf`, `atoi`/`free`, cadenas, sockets, `LOG_*`, `clock_gettime`, `read`/`write`/`close`
- **35**: Ruta del socket *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Debe coincidir con la del servicio; `/run/mobilelogin` es de root
- **36**: Plazo por defecto, 25 s *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Tiempo para coger el móvil. El valor es una decisión de diseño; `mobilelogin-gdm` siempre pasa `timeout=`
- **37–38**: `STARTS`: compara prefijo *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Evita contar longitudes a mano. Solo admite literales (`sizeof`)
- **39–44**: `struct reader` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Guarda lo leído de más entre líneas. 4096 bytes acotan la respuesta
- **45–50**: `now_ms` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Reloj monótono: cambiar la hora del sistema no alarga ni acorta plazos
- **51–55**: `valid_name`: nulo, vacío o más de 32 *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* El nombre se inserta en JSON sin escapar. 32 es el límite habitual de usuario; nombres de dominio largos o con `@` quedan sin móvil
- **56–57**: Lista de caracteres permitidos *(Por qué está / qué pasaría sin ello: Impide inyectar comillas en el JSON. Ver F6; Estado: ⚠️)*
- **58–60**: Fin de `valid_name` *(Por qué está / qué pasaría sin ello: Cierre; Estado: ✅)*
- **61–62**: `write_all`: bucle *(Por qué está / qué pasaría sin ello: `write` puede escribir solo una parte; Estado: ✅)*
- **63**: `write` *(Por qué está / qué pasaría sin ello: Debe ser `send` con `MSG_NOSIGNAL` (F2); Estado: ❌)*
- **64–74**: Reintento si `EINTR`, avance y fin *(Por qué está / qué pasaría sin ello: Una señal no debe abortar el envío; Estado: ✅)*
- **75–78**: Comentario, firma y bucle de `next_line` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* `noinline` evita un falso aviso de GCC 15 (según el comentario; aquí no se comprobó, GCC 13)
- **79–89**: Si ya hay una línea, la copia y compacta *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Rechaza líneas que no caben (`n >= cap`), así `out[n]` no se desborda
- **90–91**: Búfer lleno sin salto de línea *(Por qué está / qué pasaría sin ello: Corta una respuesta desmesurada; Estado: ✅)*
- **92–94**: Tiempo restante *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Plazo total, no por lectura: un goteo de bytes no lo alarga
- **95–100**: `poll` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Espera datos con plazo; `EINTR` recalcula el tiempo
- **101–107**: `read`, acumula y cierra *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Cierre o error del servicio se tratan como fallo
- **108–115**: `struct opts` *(Por qué está / qué pasaría sin ello: Una estructura para las cinco opciones; Estado: ✅)*
- **116–118**: Valores por defecto y recorrido *(Por qué está / qué pasaría sin ello: Sin argumentos: `wait`, 25 s, sin `require`; Estado: ✅)*
- **119–120**: `timeout=` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* `atoi` no detecta basura (da 0, que luego sube a 5) y no se avisa al administrador
- **121–124**: `require`, `socket=` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* `require` es «contraseña y móvil». `socket=` sirve para pruebas; solo lo fija quien edita PAM (root)
- **125–126**: `mode=` *(Por qué está / qué pasaría sin ello: Acepta cualquier texto (F3); Estado: ❌)*
- **127–131**: `debug` y opción desconocida *(Por qué está / qué pasaría sin ello: Un error de escritura queda en el registro; Estado: ✅)*
- **132–138**: Límites 5–300 s *(Por qué está / qué pasaría sin ello: Impide plazos inútiles o esperas indefinidas; Estado: ✅)*
- **139–144**: Inicio de `ctl_open` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Comprueba la longitud antes de `strcpy`: sin desbordamiento
- **145–147**: `socket` con `SOCK_CLOEXEC` *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* El descriptor no lo hereda un programa lanzado después. Falta plazo (F1)
- **148–153**: `connect` *(Por qué está / qué pasaría sin ello: Sin plazo (F1); Estado: ❌)*
- **154–165**: Exige que el servicio sea root (`SO_PEERCRED`) *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Defensa extra contra un servicio falso; lo certifica el kernel
- **166–174**: Envía la petición *(Por qué está / qué pasaría sin ello: Cierra el descriptor si falla. Hereda F2; Estado: ✅)*
- **175–184**: `read_code` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Valida 6 cifras antes de copiar; si no, «------». No se imprime texto arbitrario del servicio
- **185–187**: Obtiene y valida el usuario *(Por qué está / qué pasaría sin ello: Sin usuario válido no se pide nada; Estado: ✅)*
- **188–194**: Nombre del servicio PAM *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Se muestra en el móvil para saber qué se aprueba
- **195–211**: `do_notify`: petición *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Devuelve `PAM_IGNORE` ante cualquier fallo: la contraseña sigue
- **212–214**: Espera 3 s la respuesta *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* No retrasa el campo de contraseña más de 3 s (salvo F1)
- **215–221**: Muestra el código *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* El usuario compara el código con el del móvil. Depende de que el servicio ponga `"event"` primero en el JSON
- **222–225**: Cierra y `PAM_IGNORE` *(Por qué está / qué pasaría sin ello: Este modo nunca autentica por sí mismo; Estado: ✅)*
- **226–231**: `valid_token` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* 16–64 caracteres base64url: sin inyección en el JSON
- **232–237**: `do_token`: comentario y puntero *(Por qué está / qué pasaría sin ello: Canje del token que GNOME recibe por D-Bus; Estado: ✅)*
- **238–241**: Pide el token y lo valida *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* `free(NULL)` es seguro si falla la conversación. Falla cerrando
- **242–247**: Construye la petición y borra el token *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* El borrado puede desaparecer al optimizar (F5)
- **248–251**: Envía y borra la petición *(Por qué está / qué pasaría sin ello: Mismo reparo (F5); Estado: ⚠️)*
- **252–255**: Lee la respuesta (5 s) *(Por qué está / qué pasaría sin ello: Solo sigue si es `redeemed`; Estado: ✅)*
- **256–261**: Extrae el usuario *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* Comprueba el tamaño antes de copiar. Si no cabe, deniega sin registrarlo
- **262–264**: Revalida el nombre *(Por qué está / qué pasaría sin ello: No se confía en la respuesta; Estado: ✅)*
- **265–267**: Usuario ya fijado: debe coincidir *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Evita desbloquear la sesión de otra persona con un token ajeno
- **268–271**: Sin usuario: lo fija el token *(Por qué está / qué pasaría sin ello: Pantalla de inicio sin usuario elegido; Estado: ✅)*
- **272–276**: Registro del resultado *(Por qué está / qué pasaría sin ello: Rastro en `auth.log`, sin el token; Estado: ✅)*
- **277–280**: Cierra y devuelve *(Por qué está / qué pasaría sin ello: `rc` nace en `PAM_AUTH_ERR`: falla cerrando; Estado: ✅)*
- **281–285**: `do_wait`: usuario *(Por qué está / qué pasaría sin ello: Sin usuario válido, contraseña; Estado: ✅)*
- **286**: Limita a 120 s *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Coincide con el tope del servicio en `authenticate`
- **287–296**: Petición `authenticate` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Comprueba truncamiento; si no hay servicio, contraseña
- **297–302**: Plazo (+5 s) y estado inicial *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* El margen deja que llegue `expired` del servicio. Por defecto `PAM_IGNORE`
- **303–313**: Mensaje `pending` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Muestra el código y avisa de si el móvil es obligatorio
- **314–316**: `approved` → `PAM_SUCCESS` *(Por qué está / qué pasaría sin ello: Única vía de éxito; Estado: ✅)*
- **317–321**: `denied` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* `PAM_AUTH_ERR` y explica que queda la contraseña
- **322–324**: `expired` *(Por qué está / qué pasaría sin ello: Nadie respondió; Estado: ✅)*
- **325–327**: `no_device` *(Por qué está / qué pasaría sin ello: No aporta nada: `PAM_IGNORE`; Estado: ✅)*
- **328–333**: Cualquier otra respuesta *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* No autentica. Incluye los errores del servicio, cuyo mensaje se pierde
- **334–338**: Cierra, registra y devuelve *(Por qué está / qué pasaría sin ello: Rastro de cada intento; Estado: ✅)*
- **339–341**: Entrada PAM *(Por qué está / qué pasaría sin ello: Lee opciones y respeta `PAM_SILENT`; Estado: ✅)*
- **342–346**: Elige el modo *(Estado: ❌)*
  - *Por qué está / qué pasaría sin ello:* Todo lo que no sea `notify` o `token` es `wait` (F3)
- **347–356**: `require` *(Por qué está / qué pasaría sin ello: Convierte cualquier no-éxito en denegación; Estado: ✅)*
- **357–364**: `setcred`: solo en `notify` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* PAM exige la función; en otros modos no hay aviso que cancelar
- **365–368**: Solo al establecer credenciales *(Estado: ⚠️)*
  - *Por qué está / qué pasaría sin ello:* `PAM_DELETE_CRED` no debe cancelar el aviso (según el comentario; no probado con GDM)
- **369–371**: Usuario válido *(Por qué está / qué pasaría sin ello: Misma regla contra inyección; Estado: ✅)*
- **372–376**: Envía `cancel` *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Retira el aviso del móvil tras entrar con contraseña
- **377–384**: Espera 2 s la respuesta y sale *(Estado: ✅)*
  - *Por qué está / qué pasaría sin ello:* Asegura que el servicio la procesó; el resultado no cambia el acceso

## Sin comprobar

- Comportamiento real dentro de GDM, `sudo`, polkit y `sshd` (hace falta un PC o una VM con GNOME).
- Si Ctrl+C interrumpe la espera en `sudo`: el módulo reintenta `poll` tras una señal (línea 97).

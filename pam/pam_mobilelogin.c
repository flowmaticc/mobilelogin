// SPDX-License-Identifier: Apache-2.0
/*
 * pam_mobilelogin: pide al servicio mobilelogind que el móvil apruebe el acceso.
 *
 * Diseño:
 *  - No tiene red ni criptografía propia: habla con mobilelogind por un socket Unix
 *    de root (/run/mobilelogin/ctl.sock). La firma la verifica el servicio.
 *  - Por defecto no bloquea el acceso por contraseña: si el servicio no está, no hay
 *    móvil o el tiempo se agota, devuelve PAM_IGNORE (o PAM_AUTH_ERR si el móvil rechaza)
 *    y la pila sigue con pam_unix. Para esperar a lo sumo `timeout` segundos al móvil y,
 *    si no llega, seguir con la contraseña (sudo, polkit, ssh):
 *
 *      auth [success=done default=ignore] pam_mobilelogin.so mode=wait timeout=20
 *
 *  - Con `require` es «contraseña Y móvil»: se pone DESPUÉS de la contraseña y, sin la
 *    aprobación del móvil (rechazo, caducidad, sin móvil o sin servicio), se deniega:
 *
 *      auth required pam_mobilelogin.so mode=wait require timeout=30
 *
 *  - Un `mode=` desconocido es un error de configuración (PAM_SERVICE_ERR): no se
 *    interpreta como `wait`. El socket tiene plazo de conexión propio (no se cuelga si
 *    la cola del servicio está llena) y el envío no genera SIGPIPE.
 *
 * Opciones: mode=wait|notify|token, require, timeout=N (s, 5–300), socket=RUTA, debug.
 * GDM usa mode=notify en gdm-password (contraseña en paralelo) y mode=token en
 * gdm-ovirtcred. En modo `require` el aviso y el resultado se muestran con pam_info/pam_error.
 */

#define _GNU_SOURCE /* struct ucred */
#define PAM_SM_AUTH
#include <security/pam_ext.h>
#include <security/pam_modules.h>

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <syslog.h>
#include <time.h>
#include <unistd.h>

#define DEFAULT_SOCKET "/run/mobilelogin/ctl.sock"
#define DEFAULT_TIMEOUT 25
#define STARTS(s, lit) (strncmp((s), (lit), sizeof(lit) - 1) == 0)

struct reader {
    int fd;
    size_t len;
    char buf[4096];
};

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (long)t.tv_sec * 1000L + t.tv_nsec / 1000000L;
}

/* Solo nombres simples: así se pueden poner en JSON sin escapar nada (por eso no se admite «\»).
 * Se admiten «@» y «$» (usuarios de dominio, R7). Debe coincidir con valid_user_name del demonio. */
static int valid_name(const char *s) {
    if (s == NULL || *s == '\0' || strlen(s) > 64)
        return 0;
    for (; *s; s++)
        /* Rangos ASCII explícitos: isalnum() depende del idioma del proceso anfitrión. */
        if (!((*s >= '0' && *s <= '9') || (*s >= 'a' && *s <= 'z') || (*s >= 'A' && *s <= 'Z') || *s == '.' ||
              *s == '_' || *s == '-' || *s == '@' || *s == '$'))
            return 0;
    return 1;
}

static int write_all(int fd, const char *s, size_t n) {
    while (n > 0) {
        ssize_t w = send(fd, s, n, MSG_NOSIGNAL); /* sin SIGPIPE: no debe matar al programa anfitrión */
        if (w < 0) {
            if (errno == EINTR)
                continue;
            return -1;
        }
        s += w;
        n -= (size_t)w;
    }
    return 0;
}

/* Lee una línea completa antes de `deadline`. 0 = línea en `out`; -1 = error, cierre o tiempo.
 * noinline: al integrarla, GCC 15 da un falso aviso de desbordamiento sobre read(). */
__attribute__((noinline)) static int next_line(struct reader *r, char *out, size_t cap, long deadline) {
    for (;;) {
        char *nl = memchr(r->buf, '\n', r->len);
        if (nl != NULL) {
            size_t n = (size_t)(nl - r->buf);
            if (n >= cap)
                return -1;
            memcpy(out, r->buf, n);
            out[n] = '\0';
            memmove(r->buf, nl + 1, r->len - n - 1);
            r->len -= n + 1;
            return 0;
        }
        if (r->len >= sizeof(r->buf))
            return -1;
        long left = deadline - now_ms();
        if (left <= 0)
            return -1;
        struct pollfd p = {.fd = r->fd, .events = POLLIN};
        int k = poll(&p, 1, (int)left);
        if (k < 0 && errno == EINTR)
            continue;
        if (k <= 0)
            return -1;
        ssize_t n = read(r->fd, r->buf + r->len, sizeof(r->buf) - r->len);
        if (n <= 0)
            return -1;
        r->len += (size_t)n;
    }
}

struct opts {
    const char *sock_path;
    const char *mode; /* wait | notify | token */
    int timeout;
    int require; /* «contraseña y móvil»: sin aprobación del móvil, se deniega */
    int debug;
};

static struct opts parse_opts(pam_handle_t *pamh, int argc, const char **argv) {
    struct opts o = {.sock_path = DEFAULT_SOCKET, .mode = "wait", .timeout = DEFAULT_TIMEOUT, .require = 0, .debug = 0};
    for (int i = 0; i < argc; i++) {
        if (strncmp(argv[i], "timeout=", 8) == 0)
            o.timeout = atoi(argv[i] + 8);
        else if (strcmp(argv[i], "require") == 0)
            o.require = 1;
        else if (strncmp(argv[i], "socket=", 7) == 0)
            o.sock_path = argv[i] + 7;
        else if (strncmp(argv[i], "mode=", 5) == 0)
            o.mode = argv[i] + 5;
        else if (strcmp(argv[i], "debug") == 0)
            o.debug = 1;
        else
            pam_syslog(pamh, LOG_WARNING, "opción desconocida: %s", argv[i]);
    }
    if (o.timeout < 5)
        o.timeout = 5;
    if (o.timeout > 300)
        o.timeout = 300;
    return o;
}

/* Conecta con el servicio y envía una petición. -1 si no está disponible. */
static int ctl_open(pam_handle_t *pamh, const struct opts *o, const char *req, size_t n) {
    struct sockaddr_un addr = {.sun_family = AF_UNIX};
    if (strlen(o->sock_path) >= sizeof(addr.sun_path))
        return -1;
    strcpy(addr.sun_path, o->sock_path);
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0)
        return -1;
    /* connect sin bloqueo: en un socket Unix devuelve EAGAIN si la cola del servicio está
     * llena, en vez de dejar colgado el inicio de sesión. Después se vuelve a modo normal. */
    int fl = fcntl(fd, F_GETFL);
    if (fl < 0 || fcntl(fd, F_SETFL, fl | O_NONBLOCK) != 0 ||
        connect(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0 ||
        fcntl(fd, F_SETFL, fl) != 0) {
        if (o->debug)
            pam_syslog(pamh, LOG_DEBUG, "servicio no disponible (%s)", strerror(errno));
        close(fd);
        return -1;
    }
    /* En la ruta del sistema, el servicio tiene que ser root (lo dice el kernel, no el
     * servicio). Solo root puede crear /run/mobilelogin, así que esto es una defensa extra;
     * con socket=RUTA (pruebas) el administrador ya eligió en quién confiar. */
    if (strcmp(o->sock_path, DEFAULT_SOCKET) == 0) {
        struct ucred cred;
        socklen_t len = sizeof(cred);
        if (getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &cred, &len) != 0 || cred.uid != 0) {
            pam_syslog(pamh, LOG_ERR, "el servicio de %s no es de root; se ignora", o->sock_path);
            close(fd);
            return -1;
        }
    }
    if (write_all(fd, req, n) != 0) {
        if (o->debug)
            pam_syslog(pamh, LOG_DEBUG, "servicio no disponible (%s)", strerror(errno));
        close(fd);
        return -1;
    }
    return fd;
}

/* Extrae el código de 6 cifras de una respuesta «pending». */
static void read_code(const char *line, char code[7]) {
    strcpy(code, "------");
    const char *c = strstr(line, "\"code\":\"");
    if (c != NULL && strspn(c + 8, "0123456789") >= 6) {
        memcpy(code, c + 8, 6);
        code[6] = '\0';
    }
}

/* Origen del intento (PAM_RHOST: la IP de quien entra por SSH) para enseñarlo en el móvil. Solo letras,
 * cifras y «.:-_%» (así va en JSON sin escapar); si no hay o no es válido, NULL y no se envía. */
static const char *get_origin(pam_handle_t *pamh) {
    const void *rh = NULL;
    if (pam_get_item(pamh, PAM_RHOST, &rh) != PAM_SUCCESS || rh == NULL)
        return NULL;
    const char *s = (const char *)rh;
    size_t n = strlen(s);
    if (n == 0 || n > 64)
        return NULL;
    for (; *s; s++)
        if (!((*s >= '0' && *s <= '9') || (*s >= 'a' && *s <= 'z') || (*s >= 'A' && *s <= 'Z') || *s == '.' ||
              *s == ':' || *s == '-' || *s == '_' || *s == '%'))
            return NULL;
    return (const char *)rh;
}

static int get_user_service(pam_handle_t *pamh, const char **user, const char **service) {
    if (pam_get_user(pamh, user, NULL) != PAM_SUCCESS || !valid_name(*user))
        return -1;
    const void *svc = NULL;
    *service = "desconocido";
    if (pam_get_item(pamh, PAM_SERVICE, &svc) == PAM_SUCCESS && valid_name((const char *)svc))
        *service = (const char *)svc;
    return 0;
}

/*
 * mode=notify (gdm-password): avisa al móvil y vuelve enseguida, para que la contraseña
 * siga disponible en paralelo. Si el móvil aprueba, el servicio emite un token que GNOME
 * canjea por el servicio gdm-ovirtcred (mode=token).
 */
static int do_notify(pam_handle_t *pamh, const struct opts *o, int quiet) {
    const char *user, *service;
    if (get_user_service(pamh, &user, &service) != 0)
        return PAM_IGNORE;
    char req[384];
    const char *origin = get_origin(pamh);
    char org[96] = "";
    if (origin != NULL)
        snprintf(org, sizeof(org), ",\"origin\":\"%s\"", origin);
    int n = snprintf(req, sizeof(req), "{\"cmd\":\"notify\",\"user\":\"%s\",\"service\":\"%s\",\"timeout_s\":%d%s}\n",
                     user, service, o->timeout, org);
    if (n < 0 || (size_t)n >= sizeof(req))
        return PAM_IGNORE;
    int fd = ctl_open(pamh, o, req, (size_t)n);
    if (fd < 0)
        return PAM_IGNORE;
    struct reader r = {.fd = fd, .len = 0};
    char line[2048];
    if (next_line(&r, line, sizeof(line), now_ms() + 3000) == 0 && STARTS(line, "{\"event\":\"pending\"") && !quiet) {
        char code[7];
        read_code(line, code);
        if (strstr(line, "\"devices\":0") != NULL)
            pam_info(pamh, "Escribe tu contraseña o aprueba en tu móvil cuando se conecte (código %s)", code);
        else
            pam_info(pamh, "Escribe tu contraseña o aprueba en tu móvil · código %s", code);
    }
    close(fd);
    return PAM_IGNORE;
}

/* Token: solo letras, cifras, «-» y «_» (base64url), para poder ponerlo en JSON sin escapar. */
static int valid_token(const char *t) {
    size_t n = t ? strlen(t) : 0;
    return n >= 16 && n <= 64 && strspn(t, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_") == n;
}

/*
 * mode=token (gdm-ovirtcred): GNOME responde a la pregunta con el token que recibió por
 * D-Bus. El servicio lo canjea (un solo uso, 30 s) y dice de qué usuario es.
 */
static int do_token(pam_handle_t *pamh, const struct opts *o) {
    char *token = NULL;
    if (pam_prompt(pamh, PAM_PROMPT_ECHO_OFF, &token, "Token de MobileLogin:") != PAM_SUCCESS || !valid_token(token)) {
        free(token);
        return PAM_AUTH_ERR;
    }
    char req[160];
    int n = snprintf(req, sizeof(req), "{\"cmd\":\"redeem\",\"token\":\"%s\"}\n", token);
    explicit_bzero(token, strlen(token)); /* memset podría eliminarlo el compilador */
    free(token);
    if (n < 0 || (size_t)n >= sizeof(req))
        return PAM_AUTH_ERR;
    int fd = ctl_open(pamh, o, req, (size_t)n);
    explicit_bzero(req, sizeof(req));
    if (fd < 0)
        return PAM_AUTH_ERR;
    struct reader r = {.fd = fd, .len = 0};
    char line[2048];
    int rc = PAM_AUTH_ERR;
    if (next_line(&r, line, sizeof(line), now_ms() + 5000) == 0 && STARTS(line, "{\"event\":\"redeemed\",\"user\":\"")) {
        char user[72];
        const char *u = line + sizeof("{\"event\":\"redeemed\",\"user\":\"") - 1;
        size_t len = strcspn(u, "\"");
        if (len < sizeof(user)) {
            memcpy(user, u, len);
            user[len] = '\0';
            const void *cur = NULL;
            if (!valid_name(user)) {
                rc = PAM_AUTH_ERR;
            } else if (pam_get_item(pamh, PAM_USER, &cur) == PAM_SUCCESS && cur != NULL && *(const char *)cur) {
                /* Pantalla de bloqueo: el usuario ya está fijado y debe coincidir. */
                rc = strcmp((const char *)cur, user) == 0 ? PAM_SUCCESS : PAM_AUTH_ERR;
            } else {
                /* Pantalla de inicio: el token dice quién entra. */
                rc = pam_set_item(pamh, PAM_USER, user) == PAM_SUCCESS ? PAM_SUCCESS : PAM_AUTH_ERR;
            }
            pam_syslog(pamh, LOG_NOTICE, "token de %s: %s", user, rc == PAM_SUCCESS ? "aceptado" : "rechazado");
        }
    } else {
        pam_syslog(pamh, LOG_NOTICE, "token rechazado por el servicio");
    }
    close(fd);
    return rc;
}

/* mode=wait (sudo, pruebas): espera la aprobación bloqueando la conversación. */
static int do_wait(pam_handle_t *pamh, const struct opts *o, int quiet) {
    const char *user, *service;
    if (get_user_service(pamh, &user, &service) != 0)
        return PAM_IGNORE;
    int timeout = o->timeout > 120 ? 120 : o->timeout;
    char req[384];
    const char *origin = get_origin(pamh);
    char org[96] = "";
    if (origin != NULL)
        snprintf(org, sizeof(org), ",\"origin\":\"%s\"", origin);
    int n = snprintf(req, sizeof(req),
                     "{\"cmd\":\"authenticate\",\"user\":\"%s\",\"service\":\"%s\",\"timeout_s\":%d%s%s}\n",
                     user, service, timeout, org, o->require ? ",\"require\":true" : "");
    if (n < 0 || (size_t)n >= sizeof(req))
        return PAM_IGNORE;
    int fd = ctl_open(pamh, o, req, (size_t)n);
    if (fd < 0)
        return PAM_IGNORE;

    struct reader r = {.fd = fd, .len = 0};
    /* En «contraseña y móvil» el PC puede esperar unos segundos a que reconecte el móvil (U4): su tiempo
     * se descuenta del plazo, así que esta espera total sigue siendo timeout + 5 s. */
    long deadline = now_ms() + (long)(timeout + 5) * 1000L;
    char line[2048];
    int rc = PAM_IGNORE;
    const char *outcome = "sin respuesta";

    while (next_line(&r, line, sizeof(line), deadline) == 0) {
        if (STARTS(line, "{\"event\":\"pending\"")) {
            char code[7];
            read_code(line, code);
            if (!quiet && o->require)
                pam_info(pamh, "Aprueba en tu móvil · código %s (obligatorio: tienes %d s)", code, timeout);
            else if (!quiet)
                pam_info(pamh, "Aprueba en tu móvil · código %s (o recházalo, o espera %d s, para usar la contraseña)",
                         code, timeout);
            continue;
        }
        if (STARTS(line, "{\"event\":\"result\",\"outcome\":\"approved\"")) {
            rc = PAM_SUCCESS;
            outcome = "aprobado";
        } else if (STARTS(line, "{\"event\":\"result\",\"outcome\":\"denied\"")) {
            rc = PAM_AUTH_ERR;
            outcome = "rechazado en el móvil";
            if (!quiet && !o->require)
                pam_info(pamh, "Acceso rechazado en el móvil. Puedes usar la contraseña.");
        } else if (STARTS(line, "{\"event\":\"result\",\"outcome\":\"expired\"")) {
            rc = PAM_AUTH_ERR;
            outcome = "caducado";
        } else if (STARTS(line, "{\"event\":\"result\",\"outcome\":\"no_device\"")) {
            rc = PAM_IGNORE;
            outcome = "sin móvil conectado";
        } else {
            rc = PAM_IGNORE;
            outcome = "respuesta no reconocida";
        }
        break;
    }
    close(fd);
    pam_syslog(pamh, LOG_NOTICE, "usuario %s, servicio %s: %s", user, service, outcome);
    return rc;
}

PAM_EXTERN int pam_sm_authenticate(pam_handle_t *pamh, int flags, int argc, const char **argv) {
    struct opts o = parse_opts(pamh, argc, argv);
    int quiet = (flags & PAM_SILENT) != 0;
    if (strcmp(o.mode, "notify") == 0)
        return do_notify(pamh, &o, quiet);
    if (strcmp(o.mode, "token") == 0)
        return do_token(pamh, &o);
    if (strcmp(o.mode, "wait") != 0) {
        /* Modo mal escrito: fallar cerrando, no caer en «wait» (F3). */
        pam_syslog(pamh, LOG_ERR, "mode=%s desconocido", o.mode);
        return PAM_SERVICE_ERR;
    }
    int rc = do_wait(pamh, &o, quiet);
    /* «Contraseña y móvil»: la contraseña ya se comprobó antes en la pila; sin la
     * aprobación del móvil (rechazo, caducidad, sin móvil, sin servicio) se deniega. */
    if (o.require && rc != PAM_SUCCESS) {
        if (!quiet)
            pam_error(pamh, "Este acceso exige además aprobarlo en el móvil, y no se aprobó.");
        return PAM_AUTH_ERR;
    }
    return rc;
}

/*
 * Tras una autenticación correcta (por ejemplo, con la contraseña), en mode=notify se
 * cancela el aviso pendiente para que desaparezca del móvil.
 */
PAM_EXTERN int pam_sm_setcred(pam_handle_t *pamh, int flags, int argc, const char **argv) {
    struct opts o = parse_opts(pamh, argc, argv);
    if (strcmp(o.mode, "notify") != 0)
        return PAM_SUCCESS;
    /* Solo tras entrar de verdad: GDM también llama con PAM_DELETE_CRED al descartar una
     * conversación, y eso no debe cancelar el aviso del móvil. */
    if (!(flags & (PAM_ESTABLISH_CRED | PAM_REINITIALIZE_CRED | PAM_REFRESH_CRED)))
        return PAM_SUCCESS;
    const char *user = NULL;
    if (pam_get_item(pamh, PAM_USER, (const void **)&user) != PAM_SUCCESS || !valid_name(user))
        return PAM_SUCCESS;
    char req[128];
    int n = snprintf(req, sizeof(req), "{\"cmd\":\"cancel\",\"user\":\"%s\"}\n", user);
    if (n > 0 && (size_t)n < sizeof(req)) {
        int fd = ctl_open(pamh, &o, req, (size_t)n);
        if (fd >= 0) {
            struct reader r = {.fd = fd, .len = 0};
            char line[256];
            (void)next_line(&r, line, sizeof(line), now_ms() + 2000);
            close(fd);
        }
    }
    return PAM_SUCCESS;
}

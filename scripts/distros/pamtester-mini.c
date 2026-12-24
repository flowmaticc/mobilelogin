/* SPDX-License-Identifier: Apache-2.0
 * Sustituto mínimo de «pamtester SERVICIO USUARIO authenticate» para las distribuciones que no lo traen
 * (openSUSE): lee la contraseña de la entrada estándar y sale con 0 si PAM autentica. Solo para las pruebas.
 *   gcc -o /usr/local/bin/pamtester scripts/distros/pamtester-mini.c -lpam
 */
#include <security/pam_appl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int conv(int n, const struct pam_message **msg, struct pam_response **resp, void *data) {
    (void)data;
    struct pam_response *r = calloc((size_t)n, sizeof *r);
    if (r == NULL)
        return PAM_BUF_ERR;
    for (int i = 0; i < n; i++) {
        if (msg[i]->msg_style == PAM_PROMPT_ECHO_OFF || msg[i]->msg_style == PAM_PROMPT_ECHO_ON) {
            char line[512];
            if (fgets(line, sizeof line, stdin) == NULL)
                line[0] = '\0';
            line[strcspn(line, "\n")] = '\0';
            r[i].resp = strdup(line);
        } else {
            fprintf(stderr, "%s\n", msg[i]->msg);
        }
    }
    *resp = r;
    return PAM_SUCCESS;
}

int main(int argc, char **argv) {
    if (argc < 4 || strcmp(argv[3], "authenticate") != 0) {
        fprintf(stderr, "uso: %s SERVICIO USUARIO authenticate\n", argv[0]);
        return 2;
    }
    struct pam_conv c = {conv, NULL};
    pam_handle_t *h = NULL;
    if (pam_start(argv[1], argv[2], &c, &h) != PAM_SUCCESS)
        return 2;
    int rc = pam_authenticate(h, 0);
    pam_end(h, rc);
    return rc == PAM_SUCCESS ? 0 : 1;
}

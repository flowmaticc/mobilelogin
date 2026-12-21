# Seguridad / Security

## Cómo informar de un fallo

Si crees haber encontrado un fallo de seguridad en MobileLogin, **no abras un issue público**.
Infórmalo en privado con «Report a vulnerability», en la pestaña **Security** del repositorio
(GitHub Private Vulnerability Reporting).

Incluye, si puedes:

- el componente y el fichero afectados (servicio del PC, módulo PAM, app de Android, instalador…);
- la versión o el commit;
- los pasos para reproducirlo y qué suposición de seguridad rompe;
- si está demostrado o es teórico;
- una propuesta de corrección o una prueba de regresión.

Responderemos lo antes posible. No publiques los detalles hasta que haya una corrección.

*English: please report vulnerabilities privately through GitHub's "Report a vulnerability"
(Security tab), not through public issues. Include affected component, version, reproduction
steps and whether the issue is demonstrated or theoretical.*

## Versiones con soporte

Solo la última versión publicada. El PC y el móvil se actualizan solos, y las versiones van
firmadas ([docs/firma-actualizaciones.md](docs/firma-actualizaciones.md)).

## Modelo de seguridad

La cadena de confianza es esta: la clave del móvil, guardada en el hardware de Android y atestada
por Google, firma con huella un reto ligado al equipo, al usuario y al servicio. El servicio del PC
la verifica y entrega el resultado al módulo PAM, que nunca bloquea la contraseña.

Las revisiones hechas, los riesgos que se mantienen y los límites conocidos están en
[docs/auditoria.md](docs/auditoria.md). Es una revisión interna: **no hay auditoría externa
independiente**.

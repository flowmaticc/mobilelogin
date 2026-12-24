#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Pruebas del responder mDNS propio de packaging/mobilelogin-mdns (el que se usa cuando no hay avahi).

Sin red ni root: construye preguntas y comprueba las respuestas con un decodificador DNS independiente (el del propio
programa solo lee preguntas). La prueba con un móvil real está en docs/pruebas-reales.md.
"""
import importlib.machinery
import importlib.util
import os
import socket
import struct
import sys

here = os.path.dirname(os.path.abspath(__file__))
loader = importlib.machinery.SourceFileLoader("mdns", os.path.join(here, "..", "packaging", "mobilelogin-mdns"))
mdns = importlib.util.module_from_spec(importlib.util.spec_from_loader("mdns", loader))
loader.exec_module(mdns)

fallos = 0
def chk(que, esperado, obtenido):
    global fallos
    if esperado == obtenido:
        print("OK   " + que)
    else:
        print("FALLA %s (obtenido: %r; esperado: %r)" % (que, obtenido, esperado)); fallos = 1

def name_at(b, o):
    labels, end = [], None
    while True:
        n = b[o]
        if n == 0: o += 1; break
        if n & 0xC0 == 0xC0:
            if end is None: end = o + 2
            o = ((n & 0x3F) << 8) | b[o + 1]; continue
        labels.append(b[o + 1:o + 1 + n].decode()); o += 1 + n
    return ".".join(labels), (end or o)

def decode(pkt):
    _i, flags, qd, an, ns, ar = struct.unpack("!HHHHHH", pkt[:12])
    o, recs = 12, []
    for _ in range(an + ns + ar):
        name, o = name_at(pkt, o)
        typ, cls, ttl, ln = struct.unpack("!HHIH", pkt[o:o + 10]); o += 10
        data = pkt[o:o + ln]; o += ln
        if typ == 12: val = name_at(pkt, o - ln)[0]
        elif typ == 33: val = (struct.unpack("!HHH", data[:6]), name_at(pkt, o - ln + 6)[0])
        elif typ == 16:
            val, k = [], 0
            while k < len(data): val.append(data[k + 1:k + 1 + data[k]].decode()); k += 1 + data[k]
        elif typ == 1: val = socket.inet_ntoa(data)
        else: val = data
        recs.append((name, typ, cls, ttl, val))
    return flags, an, ar, recs

def query(name, qtype, qu=False, compress_with=None):
    q = struct.pack("!HHHHHH", 0, 0, 1, 0, 0, 0) + mdns.enc_name(name) + struct.pack("!HH", qtype, 1 | (0x8000 if qu else 0))
    return q

r = mdns.Responder("abc123", "f" * 64, "mi-equipo", 47200, "192.168.1.50")
svc = "_mobilelogin._tcp.local"
inst = r.instance

# 1. PTR del servicio
ans = r.answer(mdns.parse_questions(query(svc, 12)))
flags, an, ar, recs = decode(ans)
chk("respuesta autoritativa (0x8400)", 0x8400, flags)
chk("una respuesta (PTR) y tres adicionales (SRV, TXT, A)", (1, 3), (an, ar))
chk("PTR apunta a la instancia", inst, recs[0][4])
srv = [x for x in recs if x[1] == 33][0]
chk("SRV: puerto 47200", 47200, srv[4][0][2])
chk("SRV: equipo .local", True, srv[4][1].endswith(".local"))
txt = [x for x in recs if x[1] == 16][0]
chk("TXT: versión, id y huella cortada a 16", ["v=1", "id=abc123", "pin=" + "f" * 16], txt[4])
a = [x for x in recs if x[1] == 1][0]
chk("A: la IP", "192.168.1.50", a[4])
chk("SRV, TXT y A con el bit de «borrar caché» y PTR sin él", (True, True, True, False),
    (bool(srv[2] & 0x8000), bool(txt[2] & 0x8000), bool(a[2] & 0x8000), bool(recs[0][2] & 0x8000)))
chk("TTL de PTR y de A", (4500, 120), (recs[0][3], a[3]))

# 2. Otras preguntas
chk("una pregunta ajena no se contesta", None, r.answer(mdns.parse_questions(query("_ssh._tcp.local", 12))))
chk("el tipo AAAA del servicio no se contesta", None, r.answer(mdns.parse_questions(query(svc, 28))))
resp = struct.pack("!HHHHHH", 0, 0x8400, 0, 0, 0, 0)
chk("un paquete que ya es una respuesta se ignora", [], mdns.parse_questions(resp))
chk("la pregunta se acepta en mayúsculas", True, r.answer(mdns.parse_questions(query("_MobileLogin._TCP.local", 12))) is not None)

# 3. SRV, TXT y A directos
for t, n in ((33, "SRV"), (16, "TXT")):
    _f, an2, _ar, recs2 = decode(r.answer(mdns.parse_questions(query(inst, t))))
    chk("pregunta %s de la instancia: una respuesta" % n, (1, t), (an2, recs2[0][1]))
_f, an3, _ar, recs3 = decode(r.answer(mdns.parse_questions(query(r.host, 1))))
chk("pregunta A del equipo", ("192.168.1.50",), (recs3[0][4],))

# 4. Anuncio y despedida
_f, an4, _ar, recs4 = decode(r.announcement())
chk("el anuncio lleva PTR, SRV, TXT y A", (12, 33, 16, 1), tuple(x[1] for x in recs4))
_f, _an, _ar, bye = decode(r.announcement(0))
chk("la despedida pone TTL 0 en todo", {0}, {x[3] for x in bye})

# 5. Nombres comprimidos en una pregunta
base = struct.pack("!HHHHHH", 0, 0, 2, 0, 0, 0) + mdns.enc_name(svc) + struct.pack("!HH", 12, 1)
puntero = struct.pack("!H", 0xC000 | 12) + struct.pack("!HH", 12, 1)   # segunda pregunta = puntero al nombre de la primera
qs = mdns.parse_questions(base + puntero)
chk("pregunta con puntero de compresión", [svc, svc], [q[0] for q in qs])

# 6. Entradas mal formadas: no deben fallar ni colgarse
malos = [b"", b"\x00" * 5, struct.pack("!HHHHHH", 0, 0, 1, 0, 0, 0) + b"\xc0\x0c" + b"\x00\x0c\x00\x01",   # puntero a sí mismo
         struct.pack("!HHHHHH", 0, 0, 1, 0, 0, 0) + b"\x3f" + b"a" * 5,                                   # etiqueta cortada
         struct.pack("!HHHHHH", 0, 0, 60000, 0, 0, 0) + b"\x00"]                                         # muchas preguntas falsas
ok = True
for m in malos:
    try: mdns.parse_questions(m)
    except Exception as e: ok = False; print("   excepción con", m[:12], e)
chk("paquetes mal formados no provocan excepciones", True, ok)
try:
    mdns.enc_name("a" * 64 + ".local"); lo = False
except ValueError:
    lo = True
chk("una etiqueta de más de 63 bytes se rechaza al anunciar", True, lo)

print("TODO CORRECTO" if not fallos else "HAY FALLOS")
sys.exit(fallos)

"""Refaz launcher/catalogo.json, a lista de versões que o launcher lê, a partir dos ramos polar-X.Y.Z e fruki-native-X.Y.Z."""
import json
import os
import re
import urllib.request

REPO = os.environ.get("GITHUB_REPOSITORY", "lquevedo11/PQvdo")


def api(caminho):
    p = urllib.request.Request(f"https://api.github.com/repos/{REPO}/{caminho}", headers={"User-Agent": "catalogo"})
    if t := os.environ.get("GITHUB_TOKEN"):
        p.add_header("Authorization", f"Bearer {t}")
    with urllib.request.urlopen(p, timeout=30) as r:
        return json.load(r)


def arquivo(ramo, f):
    return {
        "arquivo": f["name"],
        "tamanho_bytes": f["size"],
        "url": f"https://raw.githubusercontent.com/{REPO}/{ramo}/{f['path']}",
        "git_blob_sha1": f["sha"],
    }


def ordem(v):
    return [int(n) for n in v["versao"].split(".")]


launchers = []
for f in api("contents/launcher?ref=main"):
    if m := re.fullmatch(r"PadreQuevedo-(\d+\.\d+\.\d+)\.exe", f["name"]):
        launchers.append({"versao": m[1], **arquivo("main", f)})

versoes = []
for r in api("git/matching-refs/heads/polar-?per_page=100"):
    ramo = r["ref"].removeprefix("refs/heads/")
    if not (m := re.fullmatch(r"polar-(\d+\.\d+\.\d+)", ramo)):
        continue
    if not any(d["name"] == "programas" for d in api(f"contents/?ref={ramo}")):
        continue
    pacotes = {}
    for f in api(f"contents/programas?ref={ramo}"):
        if z := re.fullmatch(rf"Polar-{re.escape(m[1])}-(intel|ryzen)\.zip", f["name"]):
            pacotes[z[1]] = arquivo(ramo, f)
    if pacotes:
        versoes.append({"versao": m[1], "ramo": ramo, "pacotes": pacotes})

# O launcher só instala a Fruki com o sha256: vem do arquivo .sha256 ao lado do pacote.
fruki = []
for r in api("git/matching-refs/heads/fruki-native-?per_page=100"):
    ramo = r["ref"].removeprefix("refs/heads/")
    if not (m := re.fullmatch(r"fruki-native-(\d+\.\d+\.\d+)", ramo)):
        continue
    fs = {f["name"]: f for f in api(f"contents/programas?ref={ramo}")}
    nome = f"Fruki-{m[1]}.zip"
    if nome not in fs or nome + ".sha256" not in fs:
        continue
    with urllib.request.urlopen(fs[nome + ".sha256"]["download_url"], timeout=30) as x:
        sha = x.read(200).decode().strip()
    assert re.fullmatch(r"[0-9a-f]{64}", sha), f"sha256 inválido em {ramo}"
    fruki.append({"versao": m[1], "ramo": ramo, "pacote": {**arquivo(ramo, fs[nome]), "sha256": sha}})

assert launchers and versoes, "lista vazia: o catálogo fica como está"
novo = {"schema": 1, "launcher": sorted(launchers, key=ordem), "versoes": sorted(versoes, key=ordem)}
if fruki:
    novo["fruki"] = sorted(fruki, key=ordem)
with open("launcher/catalogo.json", encoding="utf-8") as f:
    if json.load(f) == novo:
        print("nada mudou")
        raise SystemExit
with open("launcher/catalogo.json", "w", encoding="utf-8", newline="\n") as f:
    f.write(json.dumps(novo, ensure_ascii=False, indent=2) + "\n")
print("versões:", ", ".join(v["versao"] for v in novo["versoes"]))

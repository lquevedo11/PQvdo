# Base: o que um programa do GDK chama primeiro

`XGameRuntimeInit`, `XGameRuntimeFeature`, `XError`, `XThread` e `XSystem`: 18 funções e os 2 tipos de retorno, das folhas de [docs.xbox.com](https://docs.xbox.com/reference/system/gc-reference-system-toc) lidas em 30/12/2026. Serve a quem compila a fonte contra `fruki_base.h`. Um programa **já compilado** ainda não chega nela, e nada está ligado ao `fruki.exe`.

**O que as folhas dizem da ligação.** A [de `XGameRuntimeInitializeWithOptions`](https://docs.xbox.com/reference/system/xgameruntimeinit/functions/xgameruntimeinitializewithoptions) explica: a `xgameruntime.lib` fica dentro do programa e, ao iniciar, carrega a **`xgameruntime.dll`**, conferindo a versão de cada interface. O nome da DLL é público, portanto. O que ela exporta, e como a `.lib` lhe pede as interfaces e as versões, não é.

| | |
|---|---|
| Iniciar e sair | repetir não conta. Sair com alça aberta é definitivo: dali em diante iniciar dá `E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS`, como na folha |
| `InitializeWithOptions` | só o padrão. Com um `MicrosoftGame.config` à parte dá `E_NOTIMPL`: a Fruki não o lê |
| `IsFeatureAvailable` | `XError`, `XThread`, `XSystem` e o que o anfitrião disser com `fruki_base_oferecer`. O resto é falso |
| Erros | o retorno do programa decide se as opções agem. `DebugBreakOnError` sem depurador não faz nada: pararia o programa, e para isso há `FailFastOnError` |
| Alças | rastreadas as dos [salvos](../salvos/README.md). As filas são da libHttpClient, que não avisa: `XSystemIsHandleValid` de uma fila **dá falso** |
| Aparelho | `Pc`, com a versão real do Windows. `form` fica vazio: a folha não diz o que vai ali num PC |
| Identificadores | os textos que as folhas dão para PC ou para "não obtido": zeros e `RETAIL`. **Nada identifica a máquina** |
| `XSystemGetRuntimeInfo` | zeros, o que a folha dá a quem não tem o serviço da Microsoft |
| `AllowFullDownloadBandwidth` | sem efeito: é um conselho ao sistema do console |

As folhas não dão o valor de `XSystemConsoleIdBytes` e dos outros dois: aqui o mínimo é o texto com o zero final. Supõe-se um componente só; a contagem entre várias DLLs do mesmo programa não existe.

## Ligar os módulos

    fruki_salvos_observar(fruki_base_alca, fruki_base_erro);
    fruki_base_oferecer(XGameRuntimeFeature::XGameSave);

## Provas

    ./construir.sh <libHttpClient> <saída> [win32]    e rodar prova-base

Em 30/12/2026, Linux e Windows x64 por Wine. No Windows a prova é também um depurador de si mesma: confere o texto que chega, as paradas e o `FailFastOnError`. A `prova-salvos` roda inteira sob esta base: 86 alças criadas, todas fechadas. **Falta** Windows real.

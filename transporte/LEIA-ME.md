# Prova nativa dos componentes novos da Fruki, Windows x64

Três provas sintéticas, num programa de console. **Não roda jogo e não diz nada de jogo.** Não instala, não pede administrador, não muda configuração, não abre janela. Os executáveis são nossos e **não são assinados**: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma.

## Rodar

Só com a autorização do dono do PC. Precisa de Windows 10 ou 11 x64 e uma placa com Direct3D 12.

1. Conferir o SHA-256 do zip com o que veio à parte (`certutil -hashfile fruki-prova-nativa-x64.zip SHA256`) e extraí-lo numa pasta vazia.
2. Para o FSR, baixar da AMD **estas duas**, para uma pasta à parte. Não estão no pacote, e qualquer outra versão é recusada pelo SHA-256:
   - [amd_fidelityfx_loader_dx12.dll](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.dll), `e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb`
   - [amd_fidelityfx_upscaler_dx12.dll](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin/amd_fidelityfx_upscaler_dx12.dll), `aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace`
3. No Prompt de Comando, dentro da pasta do pacote, uma vez:

       provar.exe <pasta das DLLs da AMD> > resultado.txt 2>&1
       echo %ERRORLEVEL% >> resultado.txt

Deve levar menos de um minuto; no pior caso, seis: cada programa tem prazo (HTTP 60 s, DXR 60 s, FSR duas vezes 120 s) e é encerrado se passar. Trazer só o `resultado.txt`. Ele tem o nome das placas; antes de mandar, olhar se não tem caminho de pasta.

## O que faz no PC

- Confere o próprio pacote com o `MANIFESTO-SHA256.txt`. Se algo não bater, nada roda.
- Escreve só em `%TEMP%\fruki-prova-<número>`, que cria e apaga: põe lá o `efeitos.exe` e as duas DLLs da AMD já conferidas, e é a pasta de trabalho dos programas. Antes de apagar, confere que ainda é a mesma pasta; tira só os arquivos soltos nela, sem entrar em subpastas. Fora dela, nada é apagado. Interrompido com Ctrl+C, essa pasta fica e pode ser apagada à mão.
- O servidor HTTP escuta em `127.0.0.1`, numa porta livre, e a prova só fala com ele. Se o Windows usa um proxy configurado, a prova HTTP não roda. Com "detectar configurações automaticamente" ligado, o próprio Windows pode procurar um proxy na rede local: isso o pacote não controla.
- O driver pode guardar os shaders no cache dele, como com qualquer programa.

## O que cada resultado quer dizer

| | HTTP | DXR | FSR |
|---|---|---|---|
| **PASSOU** | os 9 casos, com 2 pedidos ao `/retry` | os 64 raios acertam o calculado à mão | com e sem a Fruki, a mesma imagem byte a byte; alocador do programa e descritor repetido recusados; nenhum objeto sobrou |
| **FALHOU** | um caso falhou; a linha `FRUKI_HTTP_FAIL` diz qual | um raio errou, ou o programa caiu | o controle passou e a Fruki não, ou a imagem difere |
| **NÃO PROVADO** | há proxy | a placa não tem traçado de raios | faltam as DLLs, não são as oficiais, ou o controle falha sem a Fruki |

O código final é 0 se tudo passou, 1 se algo falhou, 3 se nada falhou mas algo ficou por provar, e 2 se nem começou. **Com FALHOU, não repetir:** trazer o texto inteiro.

Num PC com duas placas, os programas usam a que o Windows lhes der, em geral a `placa 0` da lista. O resultado vale para essa.

## O que se sabe hoje

| | Por software (Linux, Wine 9, Direct3D 12 emulado) | Windows de verdade |
|---|---|---|
| HTTP | 8 casos passam. O tempo limite **falha**, porque o WinHTTP do Wine não o cumpre | não provado |
| DXR | passa | não provado |
| FSR 3.1.6 e 2.3.4 | passam | não provado |

**Não é provado aqui, passe o que passar:** Xbox, o GDK, desempenho, HDR, movimento, a máscara de reatividade, HTTPS, traçado de raios pedido por programa de fora, e o vídeo Bink 2, que fica fora do pacote.

## De onde vem

`transporte/montar.sh`, na branch `fruki-transporte-modulos-exp`; o commit está no manifesto. O código provado é o do `b323a0d`, sem mudança: a branch só acrescenta `transporte/`. `provar.exe` é o `transporte/src/main.rs`; `prova-http.exe`, o `http/prova_http.cpp` com a libHttpClient da Microsoft compilada da fonte; `prova-dxr.exe`, os testes do `d3d12/`; `efeitos.exe`, o `prova/efeitos.cpp`. O `fruki.exe` tem outro SHA-256 que o da branch de origem porque aqui se compila com `codegen-units=1`; a fonte é a mesma. As licenças do que não é nosso estão em `AVISOS/`.

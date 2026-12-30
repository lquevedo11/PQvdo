# Fruki: dispatcher de callbacks XMem (prova isolada)

## Limite exato

A Microsoft publica o par de callbacks de alocação/desalocação e o contrato de registro estático:
- [XMEMALLOC_ROUTINE](https://docs.xbox.com/reference/system/xmem/functions/xmemalloc_routine)
- [XMEMFREE_ROUTINE](https://docs.xbox.com/reference/system/xmem/functions/xmemfree_routine)
- [XMEM_ALLOCATION_HOOKS](https://docs.xbox.com/reference/system/xmem/structs/xmem_allocation_hooks)
- [XMEM_SET_ALLOCATION_HOOKS](https://docs.xbox.com/reference/system/xmem/macros/xmem_set_allocation_hooks)
- [XMemSetAllocationHooks, depreciada](https://docs.xbox.com/reference/system/xmem/functions/xmemsetallocationhooks)
- [XMemFreeDefault](https://docs.xbox.com/reference/system/xmem/functions/xmemfreedefault)
- [XMemSetOption](https://docs.xbox.com/reference/system/xmem/functions/xmemsetoption)

No x64, os parâmetros size_t e atributos são de 64 bits. Um par estático
é descrito como dois ponteiros de funções tipados na ordem alocar/liberar.
O macro oficial exporta um símbolo de dados do executável,
__XMemAllocationHooks__, e o sistema vincula o par durante a inicialização.
A documentação exige ambos os callbacks; ausência de override usa um par
padrão do sistema.

Esta prova valida **somente** seleção de pares tipados, manutenção de
atributos opacos sem alteração, propagação de ponteiro/NULL e descarte pelo
mesmo par. É código próprio, sem dependência de headers Xbox. Não usa
qualquer binário, dado, símbolo privado ou memória de jogo.

O par padrão é apenas injetado quando já validado pelo chamador. O
dispatcher não o emula, não supõe atributos zero, não altera heap,
não resolve importações, não copia tabela de exportação de memória não
confiável e não exporta função que se passe pela ABI Xbox. Uma tabela
exportada incompleta ou inválida é recusada mesmo se um fallback estiver
disponível. A recusa de tabela presente com dois nulls é uma decisão
conservadora interna: não atribuímos ao runtime Xbox um retorno específico.
Não há substituição dinâmica de hooks.

Para integração posterior, o chamador precisa comprovar previamente a
origem do símbolo, seu tamanho e alinhamento, sua associação a callbacks
tipados no executável autorizado, o contrato de chamada x64 e a vida útil
do módulo durante todas as alocações. O chamador é responsável por fazer
essa validação fora deste módulo e preservar um par por alocação. Não
encaminhar um ponteiro arbitrário nem converter bytes não validados em
ponteiros de código. O teste usa callbacks C++ gerados localmente, não
a tabela do executável de outro fornecedor.

## Reproduzir

Linux x64, GCC C++17:
```sh
g++ -std=c++17 -O2 -Wall -Wextra -Wpedantic -Werror test_xmem_hooks.cpp -o test-linux
./test-linux
```

Windows x64, MSVC Developer Command Prompt ou cliente clang-cl já equipado
com o SDK público do Windows (sem GDK):
```bat
cl /std:c++17 /O2 /W4 /WX /EHsc /c test_xmem_hooks.cpp /Fo:test-win64.obj
```
Ou substituir 'cl' por 'clang-cl' na mesma receita.
A prova Windows é apenas de compilação de objeto COFF x64, não de
execução, chamada a xmem.dll ou compatibilidade Xbox.

## Ainda bloqueado

A codificação de XALLOC_ATTRIBUTES (tipos de memória, atributos de cache,
páginas, alinhamentos, alocador etc.), o backend padrão XMemAllocDefault/
XMemFreeDefault, memória física/gráfica coerente e compartilhamento de
páginas não são simulados. Documents como XMemSetOption confirmam que
essas propriedades são verificadas no sistema. O exemplo oficial
[XDSP convolution](https://docs.xbox.com/build/console-features/audio/overviews/xdsp-overview-single-stream-convolution)
publica argumentos nomeados do macro de atributos, não o bitfield.
A [documentação de DirectStorage da Xbox](https://docs.xbox.com/reference/system/dstorage/dstorage_members)
apresenta interfaces e métodos, mas a [fábrica](https://docs.xbox.com/reference/system/dstorage/functions/dstoragegetfactory)
não fornece IIDs numéricos completos. XCRD permanece fora deste pacote.
Nenhuma alegação sobre uso por jogo ou cobertura de seus imports.
